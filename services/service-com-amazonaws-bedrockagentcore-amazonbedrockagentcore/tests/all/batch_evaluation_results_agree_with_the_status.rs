// SPDX-License-Identifier: CC0-1.0

//! What ONE report of a batch evaluation job says about itself, from acceptance to settling.
//!
//! The rule under test: **`evaluationResults` is consistent with the `status` it is served
//! beside — the per-evaluator statistics report the sessions the counters count as COMPLETED, so
//! a job whose counters count no completed session carries no `evaluatorSummaries`, and a job
//! that reports a terminal status counts every session its source held as completed and
//! summarises what each of its evaluators rated.** A job's run is carried out inside the call
//! that accepted it, so its scores exist long before the clock has carried the job through the
//! statuses that report them; a report that served those scores beside `PENDING` and a zero
//! completed count would tell a client both that the sessions were scored and that none of them
//! was ever evaluated.
//!
//! The invariant is asserted on EVERY reading a client takes over the job's whole life — from the
//! report the start answers with to the terminal one — rather than on one status this host
//! happens to catch, so no row depends on how fast the job moves. Beside it each row asserts what
//! the lifecycle owes: the job leaves `PENDING`, and a job a stop ended settles `STOPPED` with
//! the sessions it did not get through counted as ignored.
//!
//! The rows differ along what the rule generalises over: how many sessions the source holds (none,
//! one, several), how many evaluators the start asks for (one, two), and whether the job settles
//! on its own or is stopped on its way.
//!
//! Two crates have to agree for a row to hold — CloudWatch Logs holds the agent spans and the
//! AgentCore data plane owns the job that reads and rates them — and both are mounted on one
//! engine by the harness this suite imports.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, with a generous deadline:
//! a row asserts that the move HAPPENS, not how fast this host runs.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::batch_evaluation_score_series_projections::{
    agentcore, build_router, given_source_group, span, text,
};

/// The agent whose sessions every row evaluates.
const AGENT: &str = "inventory-agent";

/// An agent whose sessions NO row evaluates: its spans are what a source group holds for a job
/// that has no session of its own to evaluate.
const OTHER_AGENT: &str = "another-agent";

/// The statuses a batch evaluation job has finished in (source: `smithy_query(query="shape",
/// shape="BatchEvaluationStatus")`, values PENDING | IN_PROGRESS | COMPLETED |
/// COMPLETED_WITH_ERRORS | FAILED | STOPPING | STOPPED | DELETING).
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// How long a clock-owed move is waited for before a row gives up, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(25);

/// One counter of a reading's `evaluationResults`, or `-1` when the member is not served at all
/// (which no report of this plane leaves out, and a row says so by the value it got).
fn counter(read: &Value, name: &str) -> i64 {
    read["evaluationResults"][name].as_i64().unwrap_or(-1)
}

/// How many per-evaluator summaries a reading carries: `0` for a report that leaves the member
/// out, which is how a job with nothing to summarise reports it.
fn summaries(read: &Value) -> Vec<Value> {
    read["evaluationResults"]["evaluatorSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Assert the rule on ONE reading of a job, whatever status it caught it in.
fn assert_report_agrees_with_itself(case: &str, read: &Value) {
    let completed = counter(read, "numberOfSessionsCompleted");
    let in_progress = counter(read, "numberOfSessionsInProgress");
    let failed = counter(read, "numberOfSessionsFailed");
    let ignored = counter(read, "numberOfSessionsIgnored");
    let total = counter(read, "totalNumberOfSessions");
    let status = text(read, "status");
    assert!(
        completed >= 0 && in_progress >= 0 && failed >= 0 && ignored >= 0 && total >= 0,
        "case {case:?}: expected every session counter to be served, got {read}"
    );
    assert!(
        completed + in_progress + failed + ignored <= total,
        "case {case:?}: expected the counted sessions not to exceed the job's total, got {read}"
    );
    let summarised = summaries(read);
    assert_eq!(
        !summarised.is_empty(),
        completed > 0,
        "case {case:?}: expected per-evaluator statistics exactly where the counters count a \
         completed session (status {status:?}), got {read}"
    );
    for summary in &summarised {
        let evaluated = summary["totalEvaluated"].as_i64().unwrap_or(-1);
        assert!(
            evaluated > 0 && evaluated <= completed,
            "case {case:?}: expected a summary to have evaluated between one and the \
             {completed} completed session(s), got {summary}"
        );
    }
    // `updatedAt` states when the job last changed, so every report carries one.
    assert!(
        read.get("updatedAt").is_some(),
        "case {case:?}: expected the reported job to carry updatedAt, got {read}"
    );
}

/// Start one job over `log_group` with `evaluators`, answered with its id and the report the
/// start itself made.
async fn start(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    log_group: &str,
    evaluators: &[&str],
) -> String {
    let (status, started) = agentcore(
        router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&json!({
            "batchEvaluationName": name,
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": [log_group],
            }},
            "evaluators": evaluators
                .iter()
                .map(|evaluator_id| json!({"evaluatorId": evaluator_id}))
                .collect::<Vec<Value>>(),
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
    );
    assert_eq!(
        text(&started, "status"),
        "PENDING",
        "case {case:?}: expected the accepted job to be reported PENDING, got {started}"
    );
    text(&started, "batchEvaluationId").to_string()
}

/// Read the job until `until` holds of the status it reports, asserting the rule on EVERY reading
/// on the way, and answer the reading that satisfied it.
async fn read_until(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    what: &str,
    until: impl Fn(&str) -> bool,
) -> Value {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, read) = agentcore(
            router,
            "GET",
            &format!("/evaluations/batch-evaluate/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetBatchEvaluation, got {status} with {read}"
        );
        assert_report_agrees_with_itself(case, &read);
        if until(text(&read, "status")) {
            return read;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the job to reach {what}, got {read}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The spans of `sessions`, one invoke and one tool call each, as an agent's traces would be.
///
/// A row whose job evaluates NO session gets a group holding another agent's session instead of
/// an empty one: a source group a job reads is a group that exists and holds records, and what
/// makes such a job's sessions none is that none of those records belongs to the service its data
/// source names.
fn traces(sessions: &[&str]) -> Vec<String> {
    if sessions.is_empty() {
        return vec![span(OTHER_AGENT, "sess-another-agents", "invoke_agent", None)];
    }
    sessions
        .iter()
        .flat_map(|session_id| {
            [
                span(AGENT, session_id, "invoke_agent", None),
                span(AGENT, session_id, "execute_tool", Some("search_stock")),
            ]
        })
        .collect()
}

/// RULE: every report of a job agrees with itself on its way from acceptance to a terminal
/// status, and the terminal one counts every session the source held and summarises each
/// evaluator.
#[tokio::test]
async fn every_report_of_a_job_agrees_with_the_status_it_is_served_beside() {
    // (case, the sessions the source group holds, the evaluators the start asks for)
    let rows: [(&str, &[&str], &[&str]); 4] = [
        (
            "a source holding only another agent's session",
            &[],
            &["Builtin.Helpfulness"],
        ),
        ("one session, one evaluator", &["sess-one"], &["Builtin.Helpfulness"]),
        (
            "three sessions, one evaluator",
            &["sess-a", "sess-b", "sess-c"],
            &["Builtin.Helpfulness"],
        ),
        (
            "two sessions, two evaluators",
            &["sess-x", "sess-y"],
            &["Builtin.Helpfulness", "Builtin.GoalSuccessRate"],
        ),
    ];

    for (index, (case, sessions, evaluators)) in rows.into_iter().enumerate() {
        let router = build_router();
        let log_group = format!("/acme/agreeing/{index}");
        given_source_group(&router, case, &log_group, &traces(sessions)).await;
        let id = start(&router, case, "agreeing", &log_group, evaluators).await;

        let settled = read_until(&router, case, &id, "a terminal status", |status| {
            TERMINAL_STATUSES.contains(&status)
        })
        .await;

        let held = i64::try_from(sessions.len()).expect("a session count");
        assert_eq!(
            (
                counter(&settled, "totalNumberOfSessions"),
                counter(&settled, "numberOfSessionsCompleted"),
                counter(&settled, "numberOfSessionsFailed"),
            ),
            (held, held, 0),
            "case {case:?}: expected the settled job to count every session its source held as \
             completed, got {settled}"
        );
        let summarised = summaries(&settled);
        let expected_summaries = if sessions.is_empty() {
            0
        } else {
            evaluators.len()
        };
        assert_eq!(
            summarised.len(),
            expected_summaries,
            "case {case:?}: expected one summary per evaluator of a job that rated a session, got \
             {settled}"
        );
        for evaluator_id in evaluators.iter().take(expected_summaries) {
            let summary = summarised
                .iter()
                .find(|summary| text(summary, "evaluatorId") == *evaluator_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a summary for {evaluator_id}, got {settled}")
                });
            assert_eq!(
                summary["totalEvaluated"].as_i64(),
                Some(held),
                "case {case:?}: expected {evaluator_id} to have rated every session, got {summary}"
            );
        }
    }
}

/// RULE, the stop half: a stop accepted on a job that still has work to end carries it to the
/// terminal `STOPPED`, whose report counts the sessions it did not get through as ignored — and
/// every reading on the way agrees with itself just the same.
#[tokio::test]
async fn a_stopped_job_settles_stopped_with_its_sessions_ignored() {
    // (case, the sessions the source group holds)
    let rows: [(&str, &[&str]); 2] = [
        ("a stop of a job with no session of its own", &[]),
        ("a stop of a job whose source holds sessions", &["sess-stop-a", "sess-stop-b"]),
    ];

    for (index, (case, sessions)) in rows.into_iter().enumerate() {
        let router = build_router();
        let log_group = format!("/acme/stopping/{index}");
        given_source_group(&router, case, &log_group, &traces(sessions)).await;
        let id = start(
            &router,
            case,
            "stopping",
            &log_group,
            &["Builtin.Helpfulness"],
        )
        .await;

        let (status, stopped) = agentcore(
            &router,
            "POST",
            &format!("/evaluations/batch-evaluate/{id}/stop"),
            None,
        )
        .await;
        assert_eq!(
            (status, text(&stopped, "status")),
            (202, "STOPPING"),
            "case {case:?}: expected the accepted stop to report STOPPING, got {status} with \
             {stopped}"
        );

        let settled = read_until(&router, case, &id, "STOPPED", |status| status == "STOPPED").await;
        let held = i64::try_from(sessions.len()).expect("a session count");
        assert_eq!(
            (
                counter(&settled, "totalNumberOfSessions"),
                counter(&settled, "numberOfSessionsIgnored"),
                counter(&settled, "numberOfSessionsCompleted"),
            ),
            (held, held, 0),
            "case {case:?}: expected a stopped job to count the sessions it did not evaluate as \
             ignored, got {settled}"
        );
        assert!(
            summaries(&settled).is_empty(),
            "case {case:?}: expected no per-evaluator statistics beside counters that count no \
             completed session, got {settled}"
        );
    }
}
