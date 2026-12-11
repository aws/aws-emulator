// SPDX-License-Identifier: CC0-1.0

//! The drives these suites move an association's clock-owed instants with, and how far CLEAR
//! of the instant a reading flips at they put them.
//!
//! RULE: a status this service reports for an association is decided by comparing a STORED
//! instant with the wall clock, so a case that asserts such a status drives that stored
//! instant clear of the instant the comparison flips at — by a span longer than any delay the
//! host can put between the drive and the read and longer than any step the host's clock can
//! take while the case runs (a `SystemTime` is not monotonic) — in whichever direction the
//! case needs, and never waits for the span to pass. A reading left beside that instant is
//! decided by the host rather than by the store: the same case answers one way on one run and
//! the other way on the next with nothing about the emulator changed.
//!
//! Each row below is one drive the suites of this crate share
//! (`crate::state_manager_associations`), read BOTH ways: the margin it leaves in the store,
//! and what the reading it decides answers through the front door a client uses
//! (`DescribeInstanceAssociationsStatus`, the report whose entry carries the run's status).
//!
//! Nothing here sleeps and nothing asserts how long anything took: every instant is written
//! through the store, which is the one place the service reads it from.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    associations, ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{
    call_in_region, created, described, finish_latest_run_of, hold_run_before_its_end,
    hold_runs_before_their_end, service, settle_created_associations, AGENT,
    CLEAR_OF_THE_BOUNDARY, NODE, REGION,
};

/// Which way a drive moves the instant a run's completion is owed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// Past it, so the clock owes the completion and the run reports what it finished with.
    PastItsEnd,
    /// Before it, so the run is still being worked through.
    BeforeItsEnd,
}

/// One drive, and what it decides.
struct Row {
    case: &'static str,
    /// The drive, taking the engine and the association whose run it moves (a drive that moves
    /// the whole store ignores the id).
    drive: fn(&Arc<engine::InMemoryEngine>, &str),
    direction: Direction,
    /// The `Status` the report then carries for the association.
    status: &'static str,
}

/// One row per drive these suites publish, spanning both directions the stored instant can be
/// moved in and both scopes a drive has (one association, or the whole store).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the run of one association moved past its end",
            drive: finish_latest_run_of,
            direction: Direction::PastItsEnd,
            status: "Success",
        },
        Row {
            case: "the spans every create owed brought to their end",
            drive: |engine, _| settle_created_associations(engine),
            direction: Direction::PastItsEnd,
            status: "Success",
        },
        Row {
            case: "the run of one association held before its end",
            drive: hold_run_before_its_end,
            direction: Direction::BeforeItsEnd,
            status: "Pending",
        },
        Row {
            case: "every association's run held before its end",
            drive: |engine, _| hold_runs_before_their_end(engine),
            direction: Direction::BeforeItsEnd,
            status: "Pending",
        },
    ]
}

/// Every drive puts the instant the run's completion is owed at CLEAR of now — past it by the
/// shared span where the case is about a finished run and before it by the same span where the
/// case is about one still being worked through — and the status the report carries is the one
/// that side of the instant stands for.
#[tokio::test]
async fn every_drive_puts_the_run_clear_of_the_instant_its_status_flips_at() {
    // The room an assertion about the margin leaves itself: half the span every drive is
    // measured by, so the assertion is never the thing the host's speed decides.
    let room = CLEAR_OF_THE_BOUNDARY / 2;
    for row in rows() {
        let (router, engine, association_id) = with_one_association().await;
        (row.drive)(&engine, &association_id);

        let run = stored_run(&engine, &association_id);
        let now = SystemTime::now();
        let owed_at = run.finished_at();
        let stands = seconds_from_now(owed_at, now);
        match row.direction {
            Direction::PastItsEnd => assert!(
                owed_at + room <= now,
                "case {:?}: expected the run's completion to have been owed at least {}s ago, \
                 it stands {stands}s from now",
                row.case,
                room.as_secs()
            ),
            Direction::BeforeItsEnd => assert!(
                owed_at >= now + room,
                "case {:?}: expected the run's completion to be owed no sooner than {}s from \
                 now, it stands {stands}s from now",
                row.case,
                room.as_secs()
            ),
        }
        assert_eq!(
            run.has_finished(now),
            row.direction == Direction::PastItsEnd,
            "case {:?}: expected the stored run to read as finished: {}, got {run:?}",
            row.case,
            row.direction == Direction::PastItsEnd
        );

        let reported = reported_status(&router, row.case, &association_id).await;
        assert_eq!(
            reported, row.status,
            "case {:?}: expected the report to carry Status {}, got {reported}",
            row.case, row.status
        );
    }
}

/// The drives decide the reading in BOTH directions on ONE association: a run held before its
/// end reports as unfinished however long the case then takes, the same run moved past its end
/// reports as finished, and two reports taken either side of nothing report the same thing.
#[tokio::test]
async fn a_drive_decides_the_reading_whichever_way_it_moves_the_instant() {
    let (router, engine, association_id) = with_one_association().await;

    // One association, driven each way in turn: the reading follows the stored instant rather
    // than the order the calls happen to be made in.
    for (case, drive, status) in [
        (
            "held before its end",
            hold_run_before_its_end as fn(&Arc<engine::InMemoryEngine>, &str),
            "Pending",
        ),
        ("then moved past its end", finish_latest_run_of, "Success"),
        ("and held before it again", hold_run_before_its_end, "Pending"),
    ] {
        drive(&engine, &association_id);
        let first = reported_status(&router, case, &association_id).await;
        let second = reported_status(&router, case, &association_id).await;
        assert_eq!(
            first, status,
            "case {case:?}: expected Status {status}, got {first}"
        );
        assert_eq!(
            second, first,
            "case {case:?}: two reports of one node report the same status, got {second} after \
             {first}"
        );
    }
}

/// The create drive also puts the version in FORCE clear of the span it is reported as being
/// put in place for, so the progress the association reports is the one it has settled on.
#[tokio::test]
async fn the_create_drive_puts_the_version_in_force_clear_of_its_own_span() {
    let (router, engine, association_id) = with_one_association().await;
    settle_created_associations(&engine);

    // The room the assertion leaves itself, as above.
    let room = CLEAR_OF_THE_BOUNDARY / 2;
    let now = SystemTime::now();
    let in_place_at = version_in_force_in_place_at(&engine, &association_id);
    let stands = seconds_from_now(in_place_at, now);
    assert!(
        in_place_at + room <= now,
        "expected the version in force to have been in place at least {}s ago, it stands \
         {stands}s from now",
        room.as_secs()
    );

    let read = described(&router, "the settled create", &json!({"AssociationId": association_id}))
        .await;
    assert_ne!(
        read["Overview"]["DetailedStatus"],
        json!("Creating"),
        "expected the creating detail to be gone once the create's spans are over, got {read:?}"
    );
    assert_eq!(
        read["Overview"]["Status"],
        json!("Success"),
        "expected the progress the association has settled on, got {read:?}"
    );
}

/// A router with this service mounted, one registered node of [`REGION`] and one association
/// of that Region that applies to it — the fixture every case above drives.
///
/// The node is registered through the service's own state, because a node enters the node
/// store only by REGISTERING and no public API of this service registers one; the association
/// is created through the front door, so the run every drive moves is the one the create
/// dispatched.
async fn with_one_association() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = service();
    register_node(&engine);
    let description = created(
        &router,
        "the association every drive is read through",
        &json!({
            "Name": AGENT,
            "Targets": [{"Key": "InstanceIds", "Values": [NODE]}],
        }),
    )
    .await;
    let association_id = description["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports an AssociationId: {description}"))
        .to_string();
    (router, engine, association_id)
}

/// Register [`NODE`] in [`REGION`] the way its own registration would, long enough ago that
/// nothing about the registration is still settling.
fn register_node(engine: &Arc<engine::InMemoryEngine>) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut record = ManagedNodeRecord::registering(NODE, RESOURCE_TYPE_EC2_INSTANCE, at);
    record.properties.ping_status = Some("Online".to_string());
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_managed_node(REGION, record),
        "a seeded node must carry the node id it is stored under"
    );
}

/// The association's latest run, as the store holds it.
fn stored_run(
    engine: &Arc<engine::InMemoryEngine>,
    association_id: &str,
) -> associations::AssociationRunRecord {
    engine
        .state::<ComAmazonawsSsmAmazonssmState>()
        .lock()
        .association(REGION, association_id)
        .and_then(associations::AssociationRecord::last_run)
        .expect("the create dispatched a run and persisted it")
        .clone()
}

/// When the version the association holds last was put in place, as the store holds it.
fn version_in_force_in_place_at(
    engine: &Arc<engine::InMemoryEngine>,
    association_id: &str,
) -> SystemTime {
    let in_place_at = engine
        .state::<ComAmazonawsSsmAmazonssmState>()
        .lock()
        .association(REGION, association_id)
        .and_then(associations::AssociationRecord::latest)
        .map(|version| version.created_at)
        .expect("the create persisted the version it minted");
    in_place_at + associations::ASSOCIATION_CREATION_DELAY
}

/// The `Status` the report of [`NODE`] carries for `association_id`.
async fn reported_status(
    router: &MultiServiceRouter,
    case: &str,
    association_id: &str,
) -> String {
    let (status, parsed) = call_in_region(
        router,
        REGION,
        "DescribeInstanceAssociationsStatus",
        &json!({"InstanceId": NODE}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeInstanceAssociationsStatus, got {status} \
         with {parsed:?}"
    );
    let entry = parsed["InstanceAssociationStatusInfos"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|info: &Value| info["AssociationId"] == json!(association_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the report carries an entry for {association_id}: {parsed:?}")
        });
    entry["Status"]
        .as_str()
        .unwrap_or("<unset>")
        .to_string()
}

/// How far `instant` stands from `now`, as a signed number of seconds — a DIAGNOSTIC for an
/// assertion message, so a failure says where the drive left the instant.
///
/// The spans the drives above write are an hour, so neither conversion saturates in practice;
/// a span too wide for the count is reported as the widest count rather than wrapping, because
/// a message is not a measurement anything asserts on.
fn seconds_from_now(instant: SystemTime, now: SystemTime) -> i64 {
    match instant.duration_since(now) {
        Ok(ahead) => i64::try_from(ahead.as_secs()).unwrap_or(i64::MAX),
        Err(behind) => -i64::try_from(behind.duration().as_secs()).unwrap_or(i64::MAX),
    }
}
