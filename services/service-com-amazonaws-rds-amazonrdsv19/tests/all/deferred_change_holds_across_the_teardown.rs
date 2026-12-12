// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the whole flow a client drives around a change DEFERRED to the
//! preferred maintenance window: provision the network, provision the instance, defer a
//! storage change to a window days away, read the instance while it holds, and then tear the
//! estate down.
//!
//! The rules under test, each stated where the model states it:
//!
//! * `ApplyImmediately` is "disabled by default" and "if this parameter is disabled, changes
//!   to the DB instance are applied during the next maintenance window", while
//!   `PendingModifiedValues` "contains changes that will be applied during the next
//!   maintenance window". So the instance goes on reporting the `AllocatedStorage` it RUNS
//!   under and publishes the staged size as pending, on every read taken while no occurrence
//!   of its window is open — and it stays `available`, because a deferred modification applies
//!   nothing it has to go out of service for.
//! * The instance reports the `PreferredMaintenanceWindow` the create asked for, in the
//!   `ddd:hh24:mi-ddd:hh24:mi` form that member documents, and the DB subnet group it was
//!   placed in.
//! * `DeleteDBInstance` "deletes a previously provisioned DB instance", so a client polling
//!   `DescribeDBInstances` for the deleted instance REACHES the modelled
//!   `DBInstanceNotFound`; and `DeleteDBSubnetGroup`'s "the specified database subnet group
//!   must not be associated with any DB instances" is a state the delete of that instance
//!   RELEASES, so a client retrying the group delete while it is refused
//!   `InvalidDBSubnetGroupStateFault` reaches an accepted delete — and nothing in between is
//!   refused for another reason.
//!
//! What this suite adds beside its siblings (`deferred_modification_held_open` holds one
//! setting of a standalone instance, `db_subnet_group_deletion` pins the in-use refusal and
//! its release) is the WHOLE sequence in one estate: the deferral is read across the
//! teardown, and both teardown waits are polls for the condition a client waits on rather
//! than a sleep for the span this service owes a change.
//!
//! Every call goes over the wire through `db_instances::emulator` as a real awsQuery form
//! POST.

use std::time::{Duration, Instant};

use service_com_amazonaws_rds_amazonrdsv19::state::STATUS_TRANSITION_DELAY;

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees};
use crate::pending_modified_values::{pending, poll_instance, window_days_ahead};

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// What every assertion below names.
const CASE: &str = "a storage change deferred to a window days away";

const GROUP: &str = "emu-deferred-teardown-subnets";
const INSTANCE: &str = "emu-deferred-teardown";

/// The storage the instance RUNS under, and the size the deferred modification stages.
const RUNNING_STORAGE: &str = "20";
const STAGED_STORAGE: &str = "30";

/// How long the deferral is read for, and the gap between two reads: several times over the
/// span this service owes a change it has accepted, so a read taken after every instant the
/// clock could have made the staged size due is included. Nothing asserts how long the reads
/// took or how many there were.
fn observation_span() -> Duration {
    STATUS_TRANSITION_DELAY * 8
}
const READ_INTERVAL: Duration = Duration::from_millis(25);

/// How long a teardown poll is given before this suite calls the state unreachable. Generous
/// next to the span the removal is owed in, so a loaded host cannot fail the suite.
const TEARDOWN_DEADLINE: Duration = Duration::from_secs(20);

#[tokio::test]
async fn a_deferred_storage_change_holds_and_the_estate_tears_down() {
    let router = emulator();
    // A window whose next occurrence is days away from the instant this test runs at, so no
    // occurrence of it opens while the test runs and nothing staged against it is due.
    let window = window_days_ahead();

    expect_ok(
        CASE,
        call(
            &router,
            "CreateDBSubnetGroup",
            &params![
                "DBSubnetGroupName" => GROUP,
                "DBSubnetGroupDescription" => "the network the deferred instance sits in",
                "SubnetIds.SubnetIdentifier.1" => "subnet-0123456789abcdef0",
                "SubnetIds.SubnetIdentifier.2" => "subnet-0fedcba987654321f",
            ],
        )
        .await,
    );
    expect_ok(
        CASE,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "Engine" => "mysql",
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => RUNNING_STORAGE,
                "StorageType" => "gp2",
                "PubliclyAccessible" => false,
                "PreferredMaintenanceWindow" => window,
                "DBSubnetGroupName" => GROUP,
                "MasterUsername" => "myadmin",
                "MasterUserPassword" => "a-strong-password-1",
            ],
        )
        .await,
    );

    // The create owes the instance `available`, which is the state a modification needs it in.
    let created = poll_instance(
        &router,
        CASE,
        &format!("{INSTANCE} reaching available"),
        INSTANCE,
        |instance| optional_text(instance, "DBInstanceStatus").as_deref() == Some("available"),
    )
    .await;
    let storage = optional_text(&created, "AllocatedStorage");
    assert_eq!(
        storage.as_deref(),
        Some(RUNNING_STORAGE),
        "case {CASE:?}: expected the created instance to run on {RUNNING_STORAGE:?} GiB, got \
         {storage:?}"
    );
    let reported = optional_text(&created, "PreferredMaintenanceWindow");
    assert_eq!(
        reported.as_deref(),
        Some(window.as_str()),
        "case {CASE:?}: expected the window the create asked for, got {reported:?}"
    );
    let placed = subtrees(&created, "DBSubnetGroup")
        .into_iter()
        .next()
        .and_then(|group| optional_text(&group, "DBSubnetGroupName"));
    assert_eq!(
        placed.as_deref(),
        Some(GROUP),
        "case {CASE:?}: expected the instance to report the group it was placed in, got \
         {placed:?}"
    );

    // The modification the caller did NOT ask to apply immediately: its answer already splits
    // the live size from the staged one.
    let answered = expect_ok(
        CASE,
        call(
            &router,
            "ModifyDBInstance",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "AllocatedStorage" => STAGED_STORAGE,
                "ApplyImmediately" => false,
            ],
        )
        .await,
    );
    let modified = subtrees(&answered, "DBInstance")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {CASE:?}: the modification answers with the instance"));
    assert_held(CASE, &modified, 0);

    // Read after read, for the whole observation span: the live size stays, the staged one is
    // published, and the instance stays in service.
    let until = Instant::now() + observation_span();
    let mut reads = 0usize;
    loop {
        let instance = poll_instance(
            &router,
            CASE,
            &format!("{INSTANCE} answering a read"),
            INSTANCE,
            |_| true,
        )
        .await;
        reads += 1;
        assert_held(CASE, &instance, reads);
        if Instant::now() >= until {
            break;
        }
        tokio::time::sleep(READ_INTERVAL).await;
    }
    assert!(
        reads > 1,
        "case {CASE:?}: the holding must be observed on more than one read, got {reads}"
    );

    // The teardown. The delete is ACCEPTED at once and the instance leaves the store when the
    // removal the clock owes falls due, so a client polls for it to be gone.
    expect_ok(
        CASE,
        call(
            &router,
            "DeleteDBInstance",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "SkipFinalSnapshot" => true,
            ],
        )
        .await,
    );
    let describe = params!["DBInstanceIdentifier" => INSTANCE];
    let gone = poll_for(TEARDOWN_DEADLINE, "the deleted instance to be not found", || {
        call(&router, "DescribeDBInstances", &describe)
    })
    .await;
    expect_error(CASE, gone, 404, "DBInstanceNotFound");

    // And the group the instance held is released by that removal: the delete a client retries
    // while it is refused for the group being in use is accepted, and every refusal it got in
    // between is that one state fault and nothing else.
    let deadline = Instant::now() + TEARDOWN_DEADLINE;
    loop {
        let (status, body) = call(
            &router,
            "DeleteDBSubnetGroup",
            &params!["DBSubnetGroupName" => GROUP],
        )
        .await;
        if status == 200 {
            break;
        }
        expect_error(CASE, (status, body), 400, "InvalidDBSubnetGroupStateFault");
        assert!(
            Instant::now() < deadline,
            "case {CASE:?}: the group must be released once the instance that held it is gone"
        );
        tokio::time::sleep(READ_INTERVAL).await;
    }
    expect_error(
        CASE,
        call(
            &router,
            "DescribeDBSubnetGroups",
            &params!["DBSubnetGroupName" => GROUP],
        )
        .await,
        404,
        "DBSubnetGroupNotFoundFault",
    );
}

/// Assert the one state a read of the instance must report while its window is shut: the live
/// size untouched, the staged size published as pending, and the instance still in service.
fn assert_held(case: &str, instance: &str, read: usize) {
    let status = optional_text(instance, "DBInstanceStatus");
    assert_eq!(
        status.as_deref(),
        Some("available"),
        "case {case:?}: a deferred modification takes the instance out of service for nothing, \
         so it stays available, got {status:?} on read {read}"
    );
    let live = optional_text(instance, "AllocatedStorage");
    assert_eq!(
        live.as_deref(),
        Some(RUNNING_STORAGE),
        "case {case:?}: expected the live AllocatedStorage to stay {RUNNING_STORAGE:?} outside \
         the window, got {live:?} on read {read}"
    );
    let staged = pending(instance).unwrap_or_else(|| {
        panic!(
            "case {case:?}: the deferred change must stay in PendingModifiedValues, got \
             {instance} on read {read}"
        )
    });
    let waiting = optional_text(&staged, "AllocatedStorage");
    assert_eq!(
        waiting.as_deref(),
        Some(STAGED_STORAGE),
        "case {case:?}: expected AllocatedStorage {STAGED_STORAGE:?} published as pending, got \
         {waiting:?} on read {read}"
    );
}

/// Make `read` again and again until it answers something other than a 200, and answer that
/// response — the shape of the loop a client teardown writes, which only a removal this
/// service's clock owes can end.
async fn poll_for<Read, Fut>(within: Duration, what: &str, read: Read) -> (u16, String)
where
    Read: Fn() -> Fut,
    Fut: std::future::Future<Output = (u16, String)>,
{
    let deadline = Instant::now() + within;
    loop {
        let (status, body) = read().await;
        if status != 200 {
            return (status, body);
        }
        assert!(
            Instant::now() < deadline,
            "case {CASE:?}: expected {what}, last answer HTTP {status}: {body}"
        );
        tokio::time::sleep(READ_INTERVAL).await;
    }
}
