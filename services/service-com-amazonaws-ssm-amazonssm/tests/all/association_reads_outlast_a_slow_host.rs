// SPDX-License-Identifier: CC0-1.0

//! What a read of a SETTLED association reports when a LATER caller reads it again, however long
//! that caller took to arrive.
//!
//! RULE: every member a read of an association reports is derived from the instants the STORE
//! holds and the spans this service measures from them, so once the spans a create owed are over
//! the association has settled: a read taken any distance after another reports the same
//! progress, the same detail, the same count of targets by status and the same instants — each of
//! them the stored one rendered, never one stamped when the read happened.
//!
//! Why it matters: the progress an association reports is decided by comparing a stored instant
//! with the clock ([`crate::state_manager_associations::CLEAR_OF_THE_BOUNDARY`] says how those
//! comparisons are arranged), so a case that reads INSIDE a span the clock is still working
//! through is decided by how long the host took to get from the write to the read: it answers one
//! way on an idle host and the other on a loaded one, which is a case that passes and then fails
//! with nothing about the emulator changed. A case whose fixtures are brought past those spans
//! first ([`settle_created_associations`]) is decided by the store instead — and THIS suite is
//! what pins that, because nothing else asserts that the reading survives the delay itself.
//!
//! The rows are the axis the rule generalises over: how long the host took between the two reads,
//! from no delay at all to one far beyond every span this service measures an association's
//! progress by. Each row stands that delay in through the store
//! ([`crate::state_manager_associations::as_if_the_host_took`]), the one place those instants are
//! read from, so nothing here sleeps, waits on the wall clock or asserts how long anything took.
//!
//! Every case goes through the front door a client uses, over the dispatch
//! [`crate::state_manager_associations`] publishes, so this suite shares one calling convention
//! and one reading of the store with the create, update and listing suites.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::associations;
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{
    as_if_the_host_took, call, created, described, service, settle_created_associations, AGENT,
    CLEAR_OF_THE_BOUNDARY, NODE, OTHER_NODE,
};

/// The members a read of an association reports as INSTANTS, each the rendering of an instant the
/// store holds rather than one stamped when the read happened: the association's own creation and
/// last update (`AssociationDescription$Date`, `$LastUpdateAssociationDate`) and the dates of the
/// run it last finished (`$LastExecutionDate`, `$LastSuccessfulExecutionDate`).
const INSTANT_MEMBERS: [&str; 4] = [
    "Date",
    "LastUpdateAssociationDate",
    "LastExecutionDate",
    "LastSuccessfulExecutionDate",
];

/// How close two renderings have to be to name the same instant.
///
/// This protocol puts a timestamp on the wire as epoch seconds with a fraction, and the finest
/// fraction this service reports one at is the millisecond
/// (`service_com_amazonaws_ssm_amazonssm::state::NANOS_PER_MILLISECOND`), so two readings name the
/// same instant when they are less than half of one apart — which is also what keeps the
/// comparison below off the last bits of a binary fraction.
const HALF_A_MILLISECOND: f64 = 0.000_5;

/// How long each row stands for the host taking between the first read and the second.
///
/// From no delay at all to one far beyond every span this service measures an association's
/// progress by — the span a create's version is put in place over
/// ([`associations::ASSOCIATION_CREATION_DELAY`]), the span a run takes
/// ([`associations::ASSOCIATION_EXECUTION_DELAY`]) and the span State Manager is owed a
/// re-application in ([`associations::ASSOCIATION_DISPATCH_DELAY`]), all of them seconds — and up
/// to half the margin the settle drive leaves ([`CLEAR_OF_THE_BOUNDARY`]), which is the delay
/// those drives are built to absorb. Every delay is a whole number of milliseconds, which is the
/// resolution the instants are reported at.
fn delays() -> Vec<(&'static str, Duration)> {
    let longest_span = associations::ASSOCIATION_CREATION_DELAY
        .max(associations::ASSOCIATION_EXECUTION_DELAY)
        .max(associations::ASSOCIATION_DISPATCH_DELAY);
    vec![
        ("no delay at all", Duration::ZERO),
        ("a millisecond", Duration::from_millis(1)),
        ("a tenth of a second", Duration::from_millis(100)),
        ("a second", Duration::from_secs(1)),
        (
            "the span a create's version is put in place over",
            associations::ASSOCIATION_CREATION_DELAY,
        ),
        ("the span a run takes", associations::ASSOCIATION_EXECUTION_DELAY),
        ("ten times the longest span", 10 * longest_span),
        ("half the margin the drives leave", CLEAR_OF_THE_BOUNDARY / 2),
    ]
}

/// One association a case reads, and the progress it must report at EVERY instant once the spans
/// its create owed are over.
struct Fixture {
    case: &'static str,
    request: Value,
    /// Whether the node this create named reports a failure for the association before the reads
    /// — which is that association's own status from then on, whatever a run of it came to
    /// (`UpdateAssociationStatus`).
    reported_failed: bool,
    /// `AssociationOverview$Status`.
    status: Value,
    /// `AssociationOverview$DetailedStatus`, or null where the association has none to report.
    detailed_status: Value,
    /// `AssociationOverview$AssociationStatusAggregatedCount`, or null where nothing has reported
    /// one.
    count: Value,
    /// Whether the association reports the instants of a run that has finished.
    reports_execution_dates: bool,
}

/// One fixture per settled reading an association's overview can stand on: the result of a run
/// that has finished, the status of an association State Manager owes no run at all, and the
/// status a node reported. Every one of those holds at every instant, so what a row below moves
/// is the delay between the reads and nothing else.
fn fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            case: "an association whose run has finished over no node",
            request: json!({"Name": AGENT}),
            reported_failed: false,
            status: json!("Success"),
            detailed_status: json!("Success"),
            // A run that reached no node is counted over none of them, which is a count of
            // nothing rather than no count at all.
            count: json!({}),
            reports_execution_dates: true,
        },
        Fixture {
            // "You can add the ApplyOnlyAtCronInterval parameter to run the association during
            // the next schedule run" (`CreateAssociationRequest$ApplyOnlyAtCronInterval`), so
            // nothing has executed this association and nothing will outside its schedule: it
            // holds no run to age and reports no execution.
            case: "an association State Manager owes no run",
            request: json!({
                "Name": AGENT,
                "InstanceId": NODE,
                "ScheduleExpression": "cron(0 2 ? * SUN *)",
                "ApplyOnlyAtCronInterval": true,
            }),
            reported_failed: false,
            status: json!("Pending"),
            detailed_status: Value::Null,
            count: Value::Null,
            reports_execution_dates: false,
        },
        Fixture {
            case: "an association its node reported a failure for",
            request: json!({"Name": AGENT, "InstanceId": OTHER_NODE}),
            reported_failed: true,
            status: json!("Failed"),
            detailed_status: json!("Failed"),
            count: json!({"Failed": 1}),
            reports_execution_dates: true,
        },
    ]
}

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// The whole `ListAssociations` response of a listing of the Region's associations.
async fn listing(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, parsed) = call(router, "ListAssociations", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListAssociations, got {status} with {parsed:?}"
    );
    parsed
}

/// The `AssociationId`s a listing reported, in the order it reported them.
fn ids(listing: &Value) -> Vec<String> {
    listing["Associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|association| text(association, "AssociationId"))
        .collect()
}

/// The association a listing reported for `id`, or null where it reported none.
fn listed(listing: &Value, id: &str) -> Value {
    listing["Associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|association| association["AssociationId"].as_str() == Some(id))
        .unwrap_or(Value::Null)
}

/// `reading` with the instants taken out, which is everything about it a delay cannot move.
fn without_instants(reading: &Value) -> Value {
    let mut stripped = reading.clone();
    if let Some(members) = stripped.as_object_mut() {
        for member in INSTANT_MEMBERS {
            members.remove(member);
        }
    }
    stripped
}

/// The epoch seconds a reading reports at `member`, or `None` where it reports none.
fn instant(reading: &Value, member: &str) -> Option<f64> {
    reading[member].as_f64()
}

/// Record the failure the node a fixture named reports for its association, which is that
/// association's own status from then on.
async fn report_a_failure(router: &MultiServiceRouter, case: &str, request: &Value) {
    let (status, reported) = call(
        router,
        "UpdateAssociationStatus",
        &json!({
            "Name": request["Name"],
            "InstanceId": request["InstanceId"],
            "AssociationStatus": {
                "Name": "Failed",
                "Message": "aws:updateSsmAgent failed with exit code 1",
                // "The date when the status changed" is the NODE's to state, and nothing here
                // asserts it: what this fixture is read for is the status it leaves behind.
                "Date": 1_700_000_000,
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateAssociationStatus, got {status} with \
         {reported:?}"
    );
}

/// What the two reads of one row report: the listing of the Region, and one describe per fixture
/// in the order the fixtures were created.
struct Readings {
    listing: Value,
    descriptions: Vec<Value>,
}

/// Take both reads of every fixture.
async fn readings(
    router: &MultiServiceRouter,
    case: &str,
    held: &[(Fixture, String)],
) -> Readings {
    let listing = listing(router, case).await;
    let mut descriptions = Vec::new();
    for (fixture, id) in held {
        descriptions.push(described(router, fixture.case, &json!({"AssociationId": id})).await);
    }
    Readings {
        listing,
        descriptions,
    }
}

/// The progress a reading reports is the one the fixture has settled on, whichever read it came
/// from: the status, its detail and the count of targets by status.
fn assert_progress(reading: &Value, case: &str, fixture: &Fixture) {
    assert_eq!(
        reading["Overview"]["Status"], fixture.status,
        "case {case:?}: expected the status {:?}, got {reading:?}",
        fixture.status
    );
    assert_eq!(
        reading["Overview"]["DetailedStatus"], fixture.detailed_status,
        "case {case:?}: expected the detail {:?}, got {reading:?}",
        fixture.detailed_status
    );
    assert_eq!(
        reading["Overview"]["AssociationStatusAggregatedCount"], fixture.count,
        "case {case:?}: expected the count of targets by status {:?}, got {reading:?}",
        fixture.count
    );
}

/// Every instant `after` reports is the one `before` reported, moved back by the delay the row
/// stood in for — which is what makes it the instant the STORE holds rather than one stamped when
/// the read happened — and a reading that reported none still reports none.
fn assert_instants_moved_with_the_store(
    before: &Value,
    after: &Value,
    case: &str,
    delay: Duration,
) {
    for member in INSTANT_MEMBERS {
        match (instant(before, member), instant(after, member)) {
            (None, None) => {}
            (Some(first), Some(second)) => {
                let moved = first - delay.as_secs_f64();
                assert!(
                    (second - moved).abs() < HALF_A_MILLISECOND,
                    "case {case:?}: expected {member} to be the stored instant {moved} the \
                     delay left, got {second}"
                );
            }
            (first, second) => panic!(
                "case {case:?}: expected {member} to be reported by both reads or by neither, \
                 got {first:?} then {second:?}"
            ),
        }
    }
}

/// A read of a settled association reports the same association however long the host took to get
/// to it: the same progress, member for member the same everything else, and the instants the
/// store holds.
#[tokio::test]
async fn a_later_read_reports_the_same_association_however_long_the_host_took() {
    for (delay_case, delay) in delays() {
        let (router, engine) = service();

        // Every fixture, created and then brought past the spans its create owed, so what the
        // reads below are about is the association as it has SETTLED rather than one caught
        // inside a span the clock is still working through.
        let mut held: Vec<(Fixture, String)> = Vec::new();
        for fixture in fixtures() {
            let created = created(&router, fixture.case, &fixture.request).await;
            let id = text(&created, "AssociationId");
            if fixture.reported_failed {
                report_a_failure(&router, fixture.case, &fixture.request).await;
            }
            held.push((fixture, id));
        }
        settle_created_associations(&engine);

        let before = readings(&router, "the first read", &held).await;
        // The delay the row stands for, written through the store: a clock that has moved on by
        // it and a store whose instants have moved back by it are the same thing to every read.
        as_if_the_host_took(&engine, delay);
        let after = readings(&router, "the second read", &held).await;

        assert_eq!(
            ids(&before.listing),
            ids(&after.listing),
            "case {delay_case:?}: expected the listing to report the same associations in the \
             same order, got {:?} then {:?}",
            ids(&before.listing),
            ids(&after.listing)
        );

        for (index, (fixture, id)) in held.iter().enumerate() {
            let case = format!("{} read again after {delay_case}", fixture.case);
            let first = &before.descriptions[index];
            let second = &after.descriptions[index];

            // The progress each read reports is the one this fixture settled on, so the two
            // cannot agree by being equally wrong.
            assert_progress(first, &case, fixture);
            assert_progress(second, &case, fixture);
            for (which, reading) in [("the first read", first), ("the second read", second)] {
                assert_eq!(
                    instant(reading, "LastExecutionDate").is_some(),
                    fixture.reports_execution_dates,
                    "case {case:?}: {which} must report the dates of a finished run: {}, got \
                     {reading:?}",
                    fixture.reports_execution_dates
                );
            }

            assert_eq!(
                without_instants(second),
                without_instants(first),
                "case {case:?}: a later read reports the same association, got {second:?} after \
                 {first:?}"
            );
            assert_instants_moved_with_the_store(first, second, &case, delay);

            // And the listing reads the same association from the same place the describe does,
            // so a delay cannot move the two apart from each other either.
            let listed_first = listed(&before.listing, id);
            let listed_second = listed(&after.listing, id);
            assert_progress(&listed_first, &case, fixture);
            assert_progress(&listed_second, &case, fixture);
            assert_eq!(
                without_instants(&listed_second),
                without_instants(&listed_first),
                "case {case:?}: a later listing reports the same association, got \
                 {listed_second:?} after {listed_first:?}"
            );
            assert_instants_moved_with_the_store(&listed_first, &listed_second, &case, delay);
        }
    }
}
