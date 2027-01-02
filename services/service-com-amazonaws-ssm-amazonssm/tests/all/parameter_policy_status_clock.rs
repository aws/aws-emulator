// SPDX-License-Identifier: CC0-1.0

//! The `PolicyStatus` every read of a parameter reports for a stored policy, against the
//! CLOCK: "Pending (the policy hasn't been enforced or applied yet)", "Finished (the policy
//! was applied)"
//! (`smithy_query(query="doc",shape="ParameterInlinePolicy",member="PolicyStatus")`).
//!
//! The rule under test, one level more general than any single policy document: the status a
//! read reports for a policy says whether this store has already carried that policy's ACTION
//! out — pending while the action is still owed, finished once it has run. An expiration acts
//! at the `Timestamp` it states, by deleting the parameter; a no-change notification acts at
//! the write plus the period of unchanged life it states, by announcing itself; a notification
//! about an expiration acts by announcing itself too, and since the lead it states is a span of
//! hours or days that nothing observing an emulator can wait out, this store makes that
//! announcement within a short span of the write — so once that span has passed the policy HAS
//! been applied and every read says so, while the expiration it warns about, whose own instant
//! is still ahead, stays pending. Each policy of a document is resolved on its own action, so
//! several policies on one parameter can be read in different statuses.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: the policy
//! type, the UNIT and the COUNT a span is stated in, the form the count is stated in (JSON
//! text and JSON number), how many policies one document carries, and WHERE the clock stands
//! relative to the instant the policy's action runs at — an expiration far ahead of it, leads
//! read an hour, half a day and two days after the write, a lead whose own instant has already
//! passed, a write this store holds as still AHEAD of the read so that no announcement has been
//! made yet, and a no-change period still running beside one that has elapsed. The same rule is
//! driven over a wider set of instants, with an explicit clock, by the unit table in
//! `src/state/parameter_policies.rs`.
//!
//! Every call goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol") — and both reads that report a
//! version's policies are asserted on, so a listing and a history cannot disagree.
//!
//! The ONE thing reached through the engine is the CLOCK: the instant the write that stored
//! the document was made at is moved BACK through the store, the way this crate's other
//! clock-owed suites move an owed instant ([`crate::maintenance_window_schedule_runs`]),
//! rather than waiting for a span to pass on the host's own clock.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router_with_engine, REGION};

/// "Pending (the policy hasn't been enforced or applied yet)".
const PENDING: &str = "Pending";

/// "Finished (the policy was applied)".
const FINISHED: &str = "Finished";

/// One hour, as the rows state a span of the clock.
const HOUR: Duration = Duration::from_secs(60 * 60);

/// One day.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// An instant `ahead` of now, in the ISO-8601 Extended form a policy's `Timestamp` attribute
/// states ("Timestamp": the expiration date and time the caller asked for).
fn stated_instant(ahead: Duration) -> String {
    let at = SystemTime::now() + ahead;
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs();
    ::chrono::DateTime::from_timestamp(i64::try_from(seconds).expect("a representable instant"), 0)
        .expect("a representable instant")
        .to_rfc3339_opts(::chrono::SecondsFormat::Millis, true)
}

/// Store `document` as the `Policies` of a new advanced parameter named `name`.
///
/// "Standard parameters … can't be configured to use parameter policies"
/// (`smithy_query(query="doc",shape="PutParameterRequest",member="Tier")`), so every row's put
/// is an advanced one.
async fn put_with_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    document: &Value,
) {
    let (status, response) = call(
        router,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": "policy-status",
            "Type": "String",
            "Tier": "Advanced",
            "Policies": document.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter with {document} must succeed, got {status} {response}"
    );
}

/// Move the instant every version of `name` was written at, through the store.
///
/// This is the controllable clock the rows drive the policy statuses with: a policy's action
/// falls due either at the instant the policy states or a short span after this very write, so
/// moving this instant is how a case reads a stored policy long after its write — or before the
/// announcement span has begun at all — without waiting on the host's own clock.
fn move_write(engine: &Arc<engine::InMemoryEngine>, case: &str, name: &str, write: &Write) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    let record = store
        .parameter_mut(REGION, name)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the parameter {name}"));
    for version in &mut record.versions {
        let moved = match write {
            Write::Ago(span) => version.last_modified_date.checked_sub(*span),
            Write::Ahead(span) => version.last_modified_date.checked_add(*span),
        };
        version.last_modified_date = moved.unwrap_or(version.last_modified_date);
    }
}

/// The `(PolicyType, PolicyStatus)` of every policy one read reports for `name`, in the order
/// the stored document states them.
fn reported_policies(case: &str, operation: &str, entry: &Value) -> Vec<(String, String)> {
    entry["Policies"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {operation} reports a Policies list, got {entry}")
        })
        .iter()
        .map(|policy| {
            (
                policy["PolicyType"].as_str().unwrap_or_default().to_string(),
                policy["PolicyStatus"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The policies `DescribeParameters` reports for the one parameter `name`.
async fn described_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String)> {
    let (status, listed) = call(
        router,
        "DescribeParameters",
        &json!({ "ParameterFilters": [{ "Key": "Name", "Values": [name] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeParameters must be served, got {status} {listed}"
    );
    let entries = listed["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the describe reports the one parameter, got {listed}"
    );
    reported_policies(case, "DescribeParameters", &entries[0])
}

/// The policies `GetParameterHistory` reports for the one version of `name`.
async fn history_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String)> {
    let (status, history) = call(router, "GetParameterHistory", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetParameterHistory must be served, got {status} {history}"
    );
    let entries = history["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the history reports the one version, got {history}"
    );
    reported_policies(case, "GetParameterHistory", &entries[0])
}

/// Where the store holds the write that stored a row's document, relative to the read that
/// follows it: `Ago` is the usual case — the read comes that long after the write — while
/// `Ahead` puts the write in front of the read, which is how a row reads a policy before the
/// span this store announces a notification within has begun at all, with nothing waited out on
/// the host's clock.
enum Write {
    Ago(Duration),
    Ahead(Duration),
}

/// One row: the document a put stored, where the write is moved to, and the
/// `(PolicyType, PolicyStatus)` every read must report, in document order.
struct Row {
    case: &'static str,
    name: &'static str,
    document: Value,
    write: Write,
    expected: Vec<(&'static str, &'static str)>,
}

/// RULE: the `PolicyStatus` a read reports follows whether this store has carried the policy's
/// ACTION out by the instant of the read — pending while that action is still owed, finished
/// once it has run. An expiration's action is the deletion at the `Timestamp` it states and a
/// no-change notification's the announcement at the end of the period it states, so both keep
/// the span the caller asked for; the action of a notification ABOUT an expiration is its
/// announcement, made within the short span this store compresses a lead of hours or days into,
/// so once that span has passed the notification reads as applied while the expiration it warns
/// about is still pending.
#[tokio::test]
async fn a_policy_reports_applied_once_its_action_has_been_performed() {
    let (router, engine) = router_with_engine();

    let rows: Vec<Row> = vec![
        Row {
            // An expiration alone: its action is the deletion at the instant it states, which
            // is not compressed, so it is still owed a day after the write.
            case: "an expiration a hundred days out, read a day after the write",
            name: "/PolicyStatus/expiration-alone",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(100 * DAY) } },
            ]),
            write: Write::Ago(DAY),
            expected: vec![("Expiration", PENDING)],
        },
        Row {
            // The row the issue was filed about: the notification has been announced — this
            // store makes that announcement within a short span of the write — so it has been
            // applied, while the expiration it warns about is a hundred days out and pending.
            case: "a lead of one day before an expiration a hundred days out, an hour on",
            name: "/PolicyStatus/far-an-hour-on",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(100 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
            ]),
            write: Write::Ago(HOUR),
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            // The same document read half a day on, so the read stands well past the
            // announcement and well short of the instant the lead states.
            case: "a lead of one day before an expiration a hundred days out, half a day on",
            name: "/PolicyStatus/far-half-a-day-on",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(100 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
            ]),
            write: Write::Ago(12 * HOUR),
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            // The lead stated in HOURS and as a JSON number, read two days after the write:
            // the announcement is long made, the expiration eight days off.
            case: "a lead of six hours before an expiration ten days out, read two days on",
            name: "/PolicyStatus/hours-two-days-on",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(10 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": 6, "Unit": "Hours" } },
            ]),
            write: Write::Ago(2 * DAY),
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            // A lead LONGER than what is left of the parameter's life: the instant it states
            // is already past, so that notification was applied while the expiration it warns
            // about is still ahead.
            case: "a lead whose own instant has passed while the expiration is still ahead",
            name: "/PolicyStatus/lead-already-passed",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(HOUR) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
            ]),
            write: Write::Ago(Duration::ZERO),
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            // The write held AHEAD of the read: the span the announcement is made within has
            // not begun, so neither notification has acted and all three policies read as
            // pending — the state a caller sees straight after a put.
            case: "two leads before one expiration, neither announced yet",
            name: "/PolicyStatus/two-leads-unannounced",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(10 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "2", "Unit": "Days" } },
            ]),
            write: Write::Ahead(HOUR),
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", PENDING),
                ("ExpirationNotification", PENDING),
            ],
        },
        Row {
            // Two notifications about ONE expiration, read half a day after the write: the
            // day's lead was announced within the short span after it, and the twenty days'
            // lead states an instant already behind the write, so both have been applied
            // while the expiration is ten days off.
            case: "two leads before one expiration, both announced",
            name: "/PolicyStatus/two-leads",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(10 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "20", "Unit": "Days" } },
            ]),
            write: Write::Ago(12 * HOUR),
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", FINISHED),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            // The period a no-change notification states is the span of unchanged life the
            // caller asked to be told about, so it keeps its value: an hour into a two-day
            // period the policy has not been enforced yet.
            case: "a no-change period of two days, read an hour after the write",
            name: "/PolicyStatus/no-change-ahead",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": "2", "Unit": "Days" } },
            ]),
            write: Write::Ago(HOUR),
            expected: vec![("NoChangeNotification", PENDING)],
        },
        Row {
            // The same period read past the instant it states: the announcement, which is the
            // whole of this policy's action, has been made by then.
            case: "a no-change period of two days, read three days after the write",
            name: "/PolicyStatus/no-change-elapsed",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": "2", "Unit": "Days" } },
            ]),
            write: Write::Ago(3 * DAY),
            expected: vec![("NoChangeNotification", FINISHED)],
        },
        Row {
            case: "a no-change period of six hours, read twelve hours after the write",
            name: "/PolicyStatus/no-change-hours",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": 6, "Unit": "Hours" } },
            ]),
            write: Write::Ago(12 * HOUR),
            expected: vec![("NoChangeNotification", FINISHED)],
        },
        Row {
            case: "a no-change period of six hours, read an hour after the write",
            name: "/PolicyStatus/no-change-hours-ahead",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": 6, "Unit": "Hours" } },
            ]),
            write: Write::Ago(HOUR),
            expected: vec![("NoChangeNotification", PENDING)],
        },
    ];

    for row in &rows {
        let case = row.case;
        put_with_policies(&router, case, row.name, &row.document).await;
        move_write(&engine, case, row.name, &row.write);

        let wanted: Vec<(String, String)> = row
            .expected
            .iter()
            .map(|(policy_type, status)| ((*policy_type).to_string(), (*status).to_string()))
            .collect();

        let described = described_policies(&router, case, row.name).await;
        assert_eq!(
            described, wanted,
            "case {case:?}: DescribeParameters must report {wanted:?}, got {described:?}"
        );
        let history = history_policies(&router, case, row.name).await;
        assert_eq!(
            history, wanted,
            "case {case:?}: GetParameterHistory must report {wanted:?}, got {history:?}"
        );
    }
}
