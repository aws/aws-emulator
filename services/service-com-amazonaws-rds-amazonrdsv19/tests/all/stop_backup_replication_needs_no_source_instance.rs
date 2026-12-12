// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH replication a `StopDBInstanceAutomatedBackupsReplication`
//! request names, and for how little of the source its `SourceDBInstanceArn` points at it
//! reads: the Region segment of that ARN is half of what identifies the replication, and the
//! Region the call was made to needs no DB instance of its own.
//!
//! The rule under test: the replication a stop names is the one this Region holds FROM the
//! Region and identifier the ARN carries, so a destination Region holding no DB instance at
//! all still serves the stop of a replication from a source three Regions away, while an ARN
//! carrying no Region segment names no Region other than the one the request was signed for —
//! so from the destination it names a source IN the destination, of which that Region
//! replicates nothing, and the stop is refused the state fault rather than served. That no
//! source DB instance is resolved first is pinned by the sibling suite
//! `stop_backup_replication_resolves_its_source_instance`.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on — each call signed for the
//! Region it belongs to, which is what makes a source Region and a destination Region two
//! Regions of one emulator — and the assertions read the XML the emulator answers with.
//!
//! Nothing here waits out a span: every state a transition this service owes leads to is
//! reached by polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARN forms below are built with.
const ACCOUNT: &str = "000000000000";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, as the model publishes it — what
/// a stop naming no replication into the Region of the call answers.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The status a replicated automated backup reports once it has its first snapshot.
const ACTIVE: &str = "active";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// Start a replication of `source_arn`'s backups into `destination` and poll them to `active`,
/// so the stop under test acts on a replication fully in force.
async fn replication_in_force(
    router: &MultiServiceRouter,
    case: &str,
    destination: &str,
    source_arn: &str,
    resource_id: &str,
) {
    expect_ok(
        case,
        start_replication(router, destination, source_arn, &[]).await,
    );
    poll_until(
        case,
        "the replicated backups reaching active",
        || describe_backups_of(router, destination, resource_id),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some(ACTIVE),
    )
    .await;
}

/// RULE: the replication a stop names is this Region's, from the Region the ARN itself names.
/// The rows differ in where the source lives relative to the call: a destination Region
/// holding no DB instance at all still serves the stop of a replication from a source three
/// Regions away — while a Region-less ARN carried by a call to a Region the source is NOT in
/// names a source in the Region of the call, of which that Region replicates nothing, and is
/// refused HTTP 400 `InvalidDBInstanceState` over the ARN the request carried.
#[tokio::test]
async fn a_stop_names_the_replication_from_the_region_its_arn_names() {
    let router = emulator();

    // (case, the source's Region, the identifier, the destination the backups are replicated
    //  into, the engine)
    let rows: [(&str, &str, &str, &str, &str); 3] = [
        (
            "a source one Region west of the call",
            "us-west-2",
            "emu-stop-where-west",
            "us-east-1",
            "postgres",
        ),
        (
            "a source on the other side of the world from the call",
            "ap-southeast-2",
            "emu-stop-where-far",
            "eu-west-3",
            "mysql",
        ),
        (
            "a source in a Region the call also reads its own instances in",
            "eu-central-1",
            "emu-stop-where-eu",
            "ca-central-1",
            "mariadb",
        ),
    ];

    for (case, source_region, identifier, destination, engine) in rows {
        let (resource_id, source_arn) =
            available_instance(&router, case, source_region, identifier, engine, 2).await;
        replication_in_force(&router, case, destination, &source_arn, &resource_id).await;

        // A Region-less ARN names a source in the Region of the call: the replication this
        // Region holds is from another Region's instance, so such an ARN names none of it —
        // asserted while the replication IS in force, so the refusal is about what the ARN
        // names and not about a replication already stopped.
        let region_less = format!("arn:aws:rds::{ACCOUNT}:db:{identifier}");
        let expected =
            format!("DB Instance {region_less} is not replicating to the current region.");
        let refused = expect_error(
            case,
            stop_replication(&router, destination, &region_less).await,
            400,
            INVALID_STATE,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected,
            "case {case:?}: expected {expected:?}, got {refused}"
        );

        // The destination Region holds no DB instance of its own, and the stop is served from
        // it: what it names is the replication from the source the ARN's own Region carries.
        let stopped = expect_ok(case, stop_replication(&router, destination, &source_arn).await);
        assert_eq!(
            text(&the_backup(case, &stopped), "Status"),
            RETAINED,
            "case {case:?}: the destination Region needs no DB instance of its own to serve \
             the stop, got {stopped}"
        );
        let reported = expect_ok(
            case,
            describe_backups_of(&router, destination, &resource_id).await,
        );
        assert_eq!(
            text(&the_backup(case, &reported), "Status"),
            RETAINED,
            "case {case:?}: that Region keeps reporting the retained backups, got {reported}"
        );
    }
}
