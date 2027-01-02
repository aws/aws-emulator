// SPDX-License-Identifier: CC0-1.0

//! The calculation data plane walked exactly as a client walks it — a Spark workgroup, a
//! session started over the wire and polled to the state it accepts a calculation in, a cell
//! submitted into it, and the listing of that session's calculations read back — driven over
//! the same router the emulator boots.
//!
//! THE RULES UNDER TEST:
//!
//! * `CalculationExecutionState` documents RUNNING as the state a calculation "is running" in
//!   and COMPLETED, FAILED and CANCELED as the states it is "no longer running" in, so a
//!   calculation submitted into a session that accepts one LEAVES the running state: every read
//!   of it — `GetCalculationExecutionStatus` and the `CalculationSummary.Status` a listing
//!   serves alike — then reports that terminal state with the `CompletionDateTime` that says
//!   when it "completed processing", at or after the `SubmissionDateTime` that says when it
//!   "was submitted for processing"; and because both instants are recorded on the calculation
//!   rather than derived per read, neither moves once the calculation has settled.
//! * A session's calculations are reported "in descending order. Newer calculations are listed
//!   first", so a calculation submitted into a session that has already run one is listed ahead
//!   of it, and the earlier entry — having stopped processing before the newer one was
//!   submitted — reports a completion instant at or before the newer entry's submission
//!   instant.
//! * `ListCalculationExecutions$MaxResults` targets a shape with a `@range` of 1..100
//!   (`smithy_query(query="shape",shape="MaxCalculationsCount")`), so a page size outside that
//!   range is refused in AWS's validation wording naming the bound it broke, while every size
//!   inside it is answered with a page of at most that many summaries followed by a
//!   continuation token exactly while calculations remain behind the page.
//!
//! Each rule is asserted over a TABLE rather than one request: the rows differ along the CODE
//! BLOCK a submission carried (a print of a product, of a power, of a computed sum over several
//! lines, of text outside ASCII) and, for the page bound, along the page size asked for — each
//! published bound of the modelled range, one past it on either side, and no size at all.
//!
//! Nothing here waits on a span of the host's own speed: every transition is waited on by
//! POLLING the service for the state itself, under a deadline far above the span it is due
//! after, and no assertion is made about how long anything took.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    CALCULATION_STATE_CANCELED, CALCULATION_STATE_COMPLETED, CALCULATION_STATE_CREATED,
    CALCULATION_STATE_FAILED, ERROR_CODE_INVALID_INPUT, PYSPARK_ENGINE_VERSION, SESSION_STATE_IDLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, engine_and_router};

/// The Spark enabled workgroup the session below runs in.
const WORK_GROUP: &str = "spark-settling-calculations";

/// The execution role a Spark workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where that workgroup writes, which is the working directory a session of it runs under: a
/// prefix of a bucket this crate's harness holds.
const OUTPUT_LOCATION: &str = "s3://athena-results/settling-calculations/";

/// The states a calculation is "no longer running" in, from the documentation of
/// `CalculationExecutionState` (`smithy_query(query="shape",shape="CalculationStatus")`).
const TERMINAL_STATES: &[&str] = &[
    CALCULATION_STATE_COMPLETED,
    CALCULATION_STATE_FAILED,
    CALCULATION_STATE_CANCELED,
];

/// The published bounds of `MaxCalculationsCount`
/// (`smithy_query(query="shape",shape="MaxCalculationsCount")`, range 1..100), the shape
/// `ListCalculationExecutions$MaxResults` targets. Written out here rather than read off the
/// implementation, so a clause naming another number fails the row.
const MIN_MAX_RESULTS: i64 = 1;
/// See [`MIN_MAX_RESULTS`].
const MAX_MAX_RESULTS: i64 = 100;

/// How long a poll for a transition the clock owes keeps looking, and how long it waits between
/// looks. The deadline is far above the spans those transitions are due after, so what is
/// waited on is the CONDITION rather than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// AWS's validation envelope over one clause about `member` and the numeric `requirement` it
/// broke.
fn value_clause(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have value {requirement}"
    )
}

/// Create the Spark enabled workgroup the session below is started in.
async fn given_spark_work_group(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": WORK_GROUP,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION }
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the Spark workgroup {WORK_GROUP} must be created, got {status} with {created:?}"
    );
}

/// Start one session over the wire and poll it to the state it accepts a calculation in,
/// handing back its `SessionId`.
async fn given_idle_session(router: &MultiServiceRouter) -> String {
    let (status, started) = call(
        router,
        "StartSession",
        &json!({
            "WorkGroup": WORK_GROUP,
            "EngineConfiguration": {
                "CoordinatorDpuSize": 1,
                "MaxConcurrentDpus": 2,
                "DefaultExecutorDpuSize": 1
            },
            "SessionIdleTimeoutInMinutes": 10
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: StartSession must be accepted, got {status} with {started:?}"
    );
    let session_id = started["SessionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup: StartSession must answer with a SessionId, got {started:?}")
        })
        .to_string();
    for _ in 0..POLL_LOOKS {
        let (status, read) = call(
            router,
            "GetSessionStatus",
            &json!({ "SessionId": session_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: GetSessionStatus must answer 200 while polling, got {status} with {read:?}"
        );
        if read["Status"]["State"].as_str() == Some(SESSION_STATE_IDLE) {
            return session_id;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("setup: the session {session_id} never reached {SESSION_STATE_IDLE}");
}

/// Submit `code_block` into `session_id` and hand back the `CalculationExecutionId` it minted.
async fn submit(
    router: &MultiServiceRouter,
    case: &str,
    session_id: &str,
    code_block: &str,
) -> String {
    let (status, answer) = call(
        router,
        "StartCalculationExecution",
        &json!({ "SessionId": session_id, "CodeBlock": code_block }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the submission must be accepted, got {status} with {answer:?}"
    );
    assert_eq!(
        answer["State"].as_str(),
        Some(CALCULATION_STATE_CREATED),
        "case {case:?}: expected the state {CALCULATION_STATE_CREATED:?} the calculation was \
         created in, got {answer:?}"
    );
    answer["CalculationExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a submission must answer with an id, got {answer:?}"))
        .to_string()
}

/// The `CalculationStatus` `GetCalculationExecutionStatus` reports for `id`.
async fn status_of(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetCalculationExecutionStatus",
        &json!({ "CalculationExecutionId": id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCalculationExecutionStatus({id}) must answer 200, got {status} with \
         {body:?}"
    );
    body["Status"].clone()
}

/// Poll the calculation `id` until it is no longer running, and answer the status that reported
/// it.
///
/// The CONDITION is what is waited on: every look asks the service what state the calculation is
/// in, under a deadline far above the span the transition is due after.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..POLL_LOOKS {
        last = status_of(router, case, id).await;
        if last["State"]
            .as_str()
            .is_some_and(|state| TERMINAL_STATES.contains(&state))
        {
            return last;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the calculation {id} never stopped running, last status {last:?}");
}

/// The instant a status reports under `member`, which every settled calculation carries.
fn instant(case: &str, status: &Value, member: &str) -> f64 {
    status[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected the instant under {member}, got {status:?}")
    })
}

/// The summaries a listing answered with: the member is optional in the model, so a listing
/// carrying none is the empty page it is.
fn summaries(listed: &Value) -> Vec<Value> {
    listed["Calculations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The calculation ids a listing reported, in the order it reported them.
fn calculation_ids(listed: &Value) -> Vec<String> {
    summaries(listed)
        .iter()
        .map(|entry| {
            entry["CalculationExecutionId"]
                .as_str()
                .unwrap_or_else(|| panic!("every entry names its calculation, got {entry:?}"))
                .to_string()
        })
        .collect()
}

/// One listing of `request` that must be answered.
async fn list(router: &MultiServiceRouter, case: &str, request: &Value) -> Value {
    let (status, listed) = call(router, "ListCalculationExecutions", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCalculationExecutions({request}) must answer 200, got {status} with \
         {listed:?}"
    );
    listed
}

/// RULE 1: a calculation submitted into a session that accepts one stops running, reporting the
/// terminal state its code block came to with the instant it completed processing at or after
/// the instant it was submitted at — and neither instant moves once it has settled, on either
/// read path.
///
/// RULE 2: a later submission is listed AHEAD of an earlier one, whose completion instant is at
/// or before the later one's submission instant.
#[tokio::test]
async fn a_submitted_calculation_settles_and_every_read_reports_the_same_instants() {
    let (_engine, router) = engine_and_router();
    given_spark_work_group(&router).await;
    let session = given_idle_session(&router).await;

    // The rows differ along the CELL submitted: a print of a product, of a power, of a sum
    // computed over several lines, and of text outside ASCII. Each runs to its end, so each
    // settles in the state a calculation that "completed without error" is in.
    let rows: Vec<(&str, &str)> = vec![
        ("a print of a product", "print(8 * 8)"),
        ("a print of a power", "print(2 ** 10)"),
        (
            "a sum computed over several lines",
            "total = 0\nfor n in range(1, 21):\n    total += n\nprint(total)",
        ),
        ("a print of text outside ASCII", "print('Grüße ✓')"),
    ];

    // (case, id, the submission instant, the completion instant), in submission order.
    let mut settled_rows: Vec<(&str, String, f64, f64)> = Vec::new();
    for (case, code_block) in &rows {
        let id = submit(&router, case, &session, code_block).await;
        let status = settled(&router, case, &id).await;
        assert_eq!(
            status["State"].as_str(),
            Some(CALCULATION_STATE_COMPLETED),
            "case {case:?}: a cell that runs to its end settles \
             {CALCULATION_STATE_COMPLETED:?}, got {status:?}"
        );
        let submitted_at = instant(case, &status, "SubmissionDateTime");
        let completed_at = instant(case, &status, "CompletionDateTime");
        assert!(
            completed_at >= submitted_at,
            "case {case:?}: expected a completion instant at or after the submission instant \
             {submitted_at}, got {completed_at}"
        );

        // Neither instant is derived per read: a second read of the settled calculation reports
        // the values the run recorded, and so does the listing's own summary of it.
        let again = status_of(&router, case, &id).await;
        assert_eq!(
            (
                again["State"].as_str(),
                again["SubmissionDateTime"].as_f64(),
                again["CompletionDateTime"].as_f64()
            ),
            (
                Some(CALCULATION_STATE_COMPLETED),
                Some(submitted_at),
                Some(completed_at)
            ),
            "case {case:?}: a settled calculation reports the same status on every read, got \
             {again:?}"
        );

        if let Some((earlier, earlier_id, _, earlier_completed)) = settled_rows.last() {
            assert!(
                *earlier_completed <= submitted_at,
                "case {case:?}: the earlier calculation {earlier_id} ({earlier:?}) stopped \
                 processing at {earlier_completed}, which must be at or before this \
                 submission's instant {submitted_at}"
            );
        }
        settled_rows.push((case, id, submitted_at, completed_at));
    }

    // Newer calculations are listed first, so the session's listing is the submissions reversed,
    // and each summary carries the status a status read reports.
    let listed = list(
        &router,
        "every settled calculation",
        &json!({ "SessionId": session, "MaxResults": MAX_MAX_RESULTS }),
    )
    .await;
    let expected: Vec<String> = settled_rows
        .iter()
        .rev()
        .map(|(_, id, _, _)| id.clone())
        .collect();
    assert_eq!(
        calculation_ids(&listed),
        expected,
        "case \"every settled calculation\": expected the calculations newest first: \
         {expected:?}, got {listed:?}"
    );
    assert!(
        listed["NextToken"].is_null(),
        "case \"every settled calculation\": one page holding them all hands back no token, got \
         {listed:?}"
    );
    for (entry, (case, id, submitted_at, completed_at)) in
        summaries(&listed).iter().zip(settled_rows.iter().rev())
    {
        assert_eq!(
            (
                entry["CalculationExecutionId"].as_str(),
                entry["Status"]["State"].as_str(),
                entry["Status"]["SubmissionDateTime"].as_f64(),
                entry["Status"]["CompletionDateTime"].as_f64()
            ),
            (
                Some(id.as_str()),
                Some(CALCULATION_STATE_COMPLETED),
                Some(*submitted_at),
                Some(*completed_at)
            ),
            "case {case:?}: the summary must report what a status read does, got {entry:?}"
        );
    }
}

/// RULE 3: every page size inside the modelled range is answered with a page of at most that
/// many summaries, newest first, followed by a token exactly while calculations remain behind
/// it; a size outside the range is refused in AWS's validation wording naming the bound it
/// broke, and nothing of the session is reported.
#[tokio::test]
async fn a_listings_page_size_is_held_to_the_modelled_range() {
    let (_engine, router) = engine_and_router();
    given_spark_work_group(&router).await;
    let session = given_idle_session(&router).await;

    let older = submit(&router, "the earlier cell", &session, "print(3 ** 5)").await;
    settled(&router, "the earlier cell", &older).await;
    let newer = submit(&router, "the later cell", &session, "print(6 * 7)").await;
    settled(&router, "the later cell", &newer).await;
    let newest_first = vec![newer.clone(), older.clone()];

    // (case, the page size asked for, the ids that page reports, whether a token follows it) —
    // each published bound of the range, the sizes between them, and no size at all.
    let pages: Vec<(&str, Option<i64>, Vec<String>, bool)> = vec![
        (
            "the smallest page the range admits",
            Some(MIN_MAX_RESULTS),
            vec![newer.clone()],
            true,
        ),
        (
            "a page that holds the session's calculations exactly",
            Some(2),
            newest_first.clone(),
            false,
        ),
        (
            "the largest page the range admits",
            Some(MAX_MAX_RESULTS),
            newest_first.clone(),
            false,
        ),
        (
            "a request naming no page size",
            None,
            newest_first.clone(),
            false,
        ),
    ];

    for (case, size, expected, token_follows) in &pages {
        let mut request = json!({ "SessionId": session });
        if let Some(size) = size {
            request["MaxResults"] = json!(size);
        }
        let listed = list(&router, case, &request).await;
        assert_eq!(
            &calculation_ids(&listed),
            expected,
            "case {case:?}: expected the page {expected:?}, got {listed:?}"
        );
        assert_eq!(
            listed["NextToken"].as_str().is_some(),
            *token_follows,
            "case {case:?}: expected a NextToken to be present={token_follows}, got {listed:?}"
        );
        // A page that leaves calculations behind it hands back a token that reports them.
        if let Some(token) = listed["NextToken"].as_str() {
            let behind = list(
                &router,
                case,
                &json!({ "SessionId": session, "MaxResults": size, "NextToken": token }),
            )
            .await;
            assert_eq!(
                calculation_ids(&behind),
                vec![older.clone()],
                "case {case:?}: expected the calculations behind the page, got {behind:?}"
            );
        }
    }

    // (case, the page size asked for, the bound it broke) — one past each published bound, and
    // sizes far outside the range on either side.
    let refused: Vec<(&str, i64, String)> = vec![
        (
            "one below the smallest page the range admits",
            MIN_MAX_RESULTS - 1,
            format!("greater than or equal to {MIN_MAX_RESULTS}"),
        ),
        (
            "far below that bound",
            -17,
            format!("greater than or equal to {MIN_MAX_RESULTS}"),
        ),
        (
            "one past the largest page the range admits",
            MAX_MAX_RESULTS + 1,
            format!("less than or equal to {MAX_MAX_RESULTS}"),
        ),
        (
            "far past that bound",
            100_000,
            format!("less than or equal to {MAX_MAX_RESULTS}"),
        ),
    ];

    for (case, size, requirement) in &refused {
        let (status, body) = call(
            &router,
            "ListCalculationExecutions",
            &json!({ "SessionId": session, "MaxResults": size }),
        )
        .await;
        assert_refusal(
            case,
            status,
            &body,
            ERROR_CODE_INVALID_INPUT,
            &value_clause("maxResults", requirement),
        );
        assert!(
            body["Calculations"].is_null(),
            "case {case:?}: a refused listing reports none of the session's calculations, got \
             {body:?}"
        );
    }
}
