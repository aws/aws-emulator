// SPDX-License-Identifier: CC0-1.0

//! The two NUMBERS a session action's record carries, and the width the instants a worker
//! reports for one are published at.
//!
//! The rules under test:
//!
//! * a session action's record carries a completion percentage and a process exit code from
//!   the moment the scheduler creates the action — nothing has run, so none of it is
//!   complete and no process has exited any other way — so every read reports both, with the
//!   value the record holds: the worker's where it reported one, and the zero the action was
//!   created with where it reported none. Zero is a value (0% progress, exit code 0 = the
//!   process succeeded), never an absent member, on the single read
//!   (`GetSessionActionResponse.progressPercent` / `.processExitCode`) and on the percentage
//!   the listing's summary carries (`SessionActionSummary.progressPercent` —
//!   `smithy_query(query="shape", shape="SessionActionSummary")` declares no exit code on
//!   it);
//! * the instants that date an action's RUN — when the worker reported it started and ended,
//!   and the instant its own report is dated by — are published as an RFC 3339 date-time at a
//!   FIXED millisecond width: three fractional digits, written even when they are `.000`, and
//!   a finer instant truncated to its milliseconds
//!   (`src/service/reported_instant_widths.rs` states that width for the whole service and
//!   this suite holds the session-action path to it; `crate::date_time_wire_form` owns the
//!   date-time FORM and the width every other instant of this service is published at).
//!
//! The harness (`Fixture`, `template`) is the `get_session_action` suite's, so every call
//! goes through routing, deserialization, constraint validation, the handler and
//! serialization, and the action each report is about is one the scheduler really handed a
//! worker.

use serde_json::{json, Map, Value};

use crate::date_time_wire_form::fractional_digits;
use crate::farm_queue_job::string_at;
use crate::get_session_action::{template, Fixture};

/// An instant a worker reports, in the modeled `date-time` wire form, on a whole second.
const REPORTED_AT: &str = "2026-12-01T10:00:00Z";

/// A later instant, for the member a completion report says the action ended at.
const REPORTED_LATER: &str = "2026-12-01T10:00:05Z";

/// One worker report against `action_id`, whatever `UpdateWorkerSchedule` answers.
async fn report(fixture: &Fixture, action_id: &str, entry: Value) -> (u16, Value) {
    let mut reported = Map::new();
    reported.insert(action_id.to_string(), entry);
    fixture.schedule_call(reported).await
}

/// The task-run action the scheduler handed this fixture's worker, with the job it belongs
/// to.
async fn handed_task_run(fixture: &Fixture, case: &str, job: &str) -> (String, String) {
    let job_id = fixture
        .job(json!({
            "template": template(job, 1),
            "templateType": "JSON",
            "priority": 50,
        }))
        .await;
    let handed = fixture.handed_until(case).await;
    let action_id = handed
        .iter()
        .find(|handed| handed.kind() == "taskRun")
        .map(|handed| handed.session_action_id.clone())
        .unwrap_or_else(|| panic!("case {case:?}: expected a task-run action in {handed:?}"));
    (job_id, action_id)
}

/// The completion percentage and the exit code a read reports, as the JSON values they are.
fn numbers(action: &Value) -> (Option<Value>, Option<Value>) {
    (
        action.get("progressPercent").cloned(),
        action.get("processExitCode").cloned(),
    )
}

#[tokio::test]
async fn a_session_action_reports_the_numbers_its_record_holds() {
    // The rows differ along what the rule generalises over: whether the worker has reported
    // at all, whether its report completes the action, and which value each number carries —
    // zero, a value in between, and each published bound of the modelled range
    // (`smithy_query(query="shape", shape="SessionActionProgressPercent,ProcessExitCode")`:
    // the percentage is @range 0..100, the exit code @range -2147483648..2147483647).
    //
    // (case, the entry the worker reported, expected percentage, expected exit code)
    let rows: Vec<(&str, Option<Value>, f64, i64)> = vec![
        ("an action nothing has reported on", None, 0.0, 0),
        (
            "progress reported as zero percent",
            Some(json!({"updatedAt": REPORTED_AT, "progressPercent": 0})),
            0.0,
            0,
        ),
        (
            "progress part of the way through",
            Some(json!({"updatedAt": REPORTED_AT, "progressPercent": 37.5})),
            37.5,
            0,
        ),
        (
            "a run whose process exited zero",
            Some(json!({
                "completedStatus": "SUCCEEDED",
                "processExitCode": 0,
                "progressPercent": 0,
                "startedAt": REPORTED_AT,
                "endedAt": REPORTED_LATER,
            })),
            0.0,
            0,
        ),
        (
            "a run that failed part way through",
            Some(json!({
                "completedStatus": "FAILED",
                "processExitCode": 137,
                "progressPercent": 40.5,
            })),
            40.5,
            137,
        ),
        (
            "a run whose process exited on a negative code",
            Some(json!({"completedStatus": "FAILED", "processExitCode": -1})),
            0.0,
            -1,
        ),
        (
            "the upper bound of each range",
            Some(json!({
                "completedStatus": "SUCCEEDED",
                "processExitCode": 2_147_483_647_i64,
                "progressPercent": 100,
            })),
            100.0,
            2_147_483_647,
        ),
        (
            "the lower bound of the exit-code range",
            Some(json!({
                "completedStatus": "FAILED",
                "processExitCode": -2_147_483_648_i64,
                "progressPercent": 0,
            })),
            0.0,
            -2_147_483_648,
        ),
    ];

    for (case, entry, percent, exit_code) in rows {
        let fixture = Fixture::new("action-numbers").await;
        let (job_id, action_id) = handed_task_run(&fixture, case, "Numbers").await;
        if let Some(entry) = entry {
            let (status, body) = report(&fixture, &action_id, entry).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the report to be accepted, got {status} with {body}"
            );
        }

        let read = fixture.read_action_ok(case, &job_id, &action_id).await;
        assert_eq!(
            numbers(&read),
            (Some(json!(percent)), Some(json!(exit_code))),
            "case {case:?}: expected the read to report the percentage and the exit code the \
             record holds, got {read}"
        );

        // The listing reports the same percentage for the same action: one stored record, two
        // readers.
        let listed = fixture.listed_actions(case, &job_id).await;
        let summary = listed
            .iter()
            .find(|summary| string_at(summary, "sessionActionId") == action_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {action_id} in {listed:?}"));
        assert_eq!(
            summary.get("progressPercent").cloned(),
            Some(json!(percent)),
            "case {case:?}: expected the summary to carry the same percentage as the read, got \
             {summary}"
        );
    }
}

#[tokio::test]
async fn a_value_outside_a_number_s_range_is_refused_and_changes_nothing() {
    // One past each published bound of the two ranges above, and the zero-width case the rule
    // is about left exactly as the scheduler created it. The refusal's own wording belongs to
    // the boundary validator (`crate::request_refusal_stages`), so only the status is pinned
    // here.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a percentage past the upper bound",
            json!({"updatedAt": REPORTED_AT, "progressPercent": 101}),
        ),
        (
            "a percentage below the lower bound",
            json!({"updatedAt": REPORTED_AT, "progressPercent": -1}),
        ),
        (
            "an exit code past the upper bound",
            json!({"completedStatus": "FAILED", "processExitCode": 2_147_483_648_i64}),
        ),
        (
            "an exit code below the lower bound",
            json!({"completedStatus": "FAILED", "processExitCode": -2_147_483_649_i64}),
        ),
    ];

    for (case, entry) in rows {
        let fixture = Fixture::new("action-number-bounds").await;
        let (job_id, action_id) = handed_task_run(&fixture, case, "Bounds").await;
        let (status, body) = report(&fixture, &action_id, entry).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the report to be refused, got {status} with {body}"
        );

        let read = fixture.read_action_ok(case, &job_id, &action_id).await;
        assert_eq!(
            (string_at(&read, "status"), numbers(&read)),
            (
                "ASSIGNED".to_string(),
                (Some(json!(0.0)), Some(json!(0)))
            ),
            "case {case:?}: expected the refused report to leave the action as the scheduler \
             created it, got {read}"
        );
    }
}

#[tokio::test]
async fn the_instants_of_a_reported_action_carry_three_fractional_digits() {
    // The rows differ along the width the worker reported its instants at, which is what the
    // rule generalises over: whole seconds, an instant finer than a millisecond (published
    // truncated to its milliseconds), a millisecond group whose digits end in zeros (which a
    // trimming renderer would shorten), and a single millisecond. Every one of them is
    // published with all three digits.
    //
    // (case, startedAt reported, endedAt reported, startedAt published, endedAt published)
    let rows: [(&str, &str, &str, &str, &str); 4] = [
        (
            "whole seconds",
            REPORTED_AT,
            REPORTED_LATER,
            "2026-12-01T10:00:00.000Z",
            "2026-12-01T10:00:05.000Z",
        ),
        (
            "finer than a millisecond",
            "2026-12-01T10:00:00.123456Z",
            "2026-12-01T10:00:05.987654Z",
            "2026-12-01T10:00:00.123Z",
            "2026-12-01T10:00:05.987Z",
        ),
        (
            "a millisecond group ending in zeros",
            "2026-12-01T10:00:00.500Z",
            "2026-12-01T10:00:05.120Z",
            "2026-12-01T10:00:00.500Z",
            "2026-12-01T10:00:05.120Z",
        ),
        (
            "a single millisecond",
            "2026-12-01T10:00:00.001Z",
            "2026-12-01T10:00:05.010Z",
            "2026-12-01T10:00:00.001Z",
            "2026-12-01T10:00:05.010Z",
        ),
    ];

    for (case, started, ended, published_start, published_end) in rows {
        let fixture = Fixture::new("action-instants").await;
        let (job_id, action_id) = handed_task_run(&fixture, case, "Instants").await;
        let (status, body) = report(
            &fixture,
            &action_id,
            json!({
                "completedStatus": "SUCCEEDED",
                "processExitCode": 0,
                "startedAt": started,
                "endedAt": ended,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the report to be accepted, got {status} with {body}"
        );

        let read = fixture.read_action_ok(case, &job_id, &action_id).await;
        assert_eq!(
            (
                read.get("startedAt").and_then(Value::as_str),
                read.get("endedAt").and_then(Value::as_str),
            ),
            (Some(published_start), Some(published_end)),
            "case {case:?}: expected the action's instants at millisecond resolution, got {read}"
        );
        // The instant the worker's own report is dated by is published at the same fixed
        // width, whatever sub-second part the clock that stamped it gave it: three digits,
        // `.000` included for a reading that fell on the second.
        let worker_updated_at = string_at(&read, "workerUpdatedAt");
        assert_eq!(
            fractional_digits(&worker_updated_at),
            Some(3),
            "case {case:?}: expected workerUpdatedAt to carry a three-digit fractional second, \
             got {worker_updated_at:?}"
        );

        // The listing publishes the same three instants the same way.
        let listed = fixture.listed_actions(case, &job_id).await;
        let summary = listed
            .iter()
            .find(|summary| string_at(summary, "sessionActionId") == action_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {action_id} in {listed:?}"));
        for member in ["startedAt", "endedAt", "workerUpdatedAt"] {
            assert_eq!(
                summary.get(member),
                read.get(member),
                "case {case:?}: expected the summary's {member} to agree with the read, got \
                 {summary}"
            );
        }
    }
}
