// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a DISTRIBUTED `Map` state's Map Run does to the children it
//! still has IN FLIGHT when its failure budget is breached, driven over this service's own
//! wire protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! ONE rule: **a Map Run whose counted failures go past the failure budget it is running
//! under has FAILED — so it starts no further child and stops waiting for an answer that is
//! not coming, while the children it had already started go on to their own outcome, and
//! the execution around it reaches a terminal status of its own.** A run inside its budget
//! goes on working its items, whichever of them have answered so far.
//!
//! The rows differ along what the rule generalises over: how many items the state fans out
//! over, how many of them it admits at once, which threshold the budget is stated in
//! (`ToleratedFailureCount`, `ToleratedFailurePercentage`) and what that threshold admits —
//! so a run whose budget the same failure does NOT breach is the control case.
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (a token
//! being handed out, an execution leaving `RUNNING`) under a generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `string`) is the one
//! `state_machine_lifecycle` builds and the activity helpers are `activity_tasks`';
//! `tests/all/main.rs` picks this file up, so each is reached through `crate::<module>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{create_activity, poll};
use crate::state_machine_lifecycle::{create_machine, describe_execution, start_execution, string, Emulator};

/// How often a condition is looked at again, and how long it is waited for at all. The
/// wait is for the CONDITION, so the deadline is generous and a host that gets there
/// quickly spends none of it.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(120);

/// The name the worker below polls under, which the service only logs.
const WORKER: &str = "budget-worker";

/// The error a Map Run past its tolerated-failure threshold fails with, and the fixed
/// sentence the service states for it.
const THRESHOLD_ERROR: &str = "States.ExceedToleratedFailureThreshold";

/// One row: how many items the run fans out over, how many it admits at once, the
/// threshold its budget is stated in and what the run then reaches.
struct Row {
    case: &'static str,
    items: i64,
    concurrency: i64,
    /// The `Map` state's own threshold members, as the definition declares them.
    threshold: Value,
    /// Whether the one reported failure takes the run past its budget.
    breaches: bool,
}

/// A state machine whose one state is a DISTRIBUTED `Map` over the items its input
/// carries, admitting `concurrency` of them at a time and carrying `threshold`, each
/// item's own child workflow execution waiting at a `Task` state on `activity_arn`.
fn definition(activity_arn: &str, concurrency: i64, threshold: &Value) -> String {
    let mut state = json!({
        "Type": "Map",
        "ItemsPath": "$.items",
        "MaxConcurrency": concurrency,
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": "Ship",
            "States": {
                "Ship": { "Type": "Task", "Resource": activity_arn, "End": true },
            },
        },
        "End": true,
    });
    let members = state.as_object_mut().expect("the state is an object");
    for (member, value) in threshold.as_object().expect("the threshold is an object") {
        members.insert(member.clone(), value.clone());
    }
    json!({ "StartAt": "Fan", "States": { "Fan": state } }).to_string()
}

/// The execution input of a run over `items` items.
fn input(items: i64) -> String {
    let items: Vec<Value> = (0..items).map(|id| json!({ "id": id })).collect();
    json!({ "items": items }).to_string()
}

/// The ARN of the one Map Run `execution_arn` started.
async fn map_run_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let listed = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
        .await;
    let runs = listed
        .get("mapRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"));
    assert_eq!(
        runs.len(),
        1,
        "case {case:?}: expected the one Map Run the state started, got {runs:?}"
    );
    string(&runs[0], "mapRunArn")
}

/// The `taskToken` of one task of `activity_arn`, polled for again until a worker is handed
/// one or [`DEADLINE`] passes.
async fn handed_a_task(emulator: &Emulator, case: &str, activity_arn: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = poll(emulator, activity_arn, Some(WORKER)).await;
        if let Some(token) = answer.get("taskToken").and_then(Value::as_str) {
            return token.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a task to be handed out, got {answer:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The record of `execution_arn` once it has left `RUNNING`, looked for again until it has
/// or [`DEADLINE`] passes.
async fn settled(emulator: &Emulator, case: &str, execution_arn: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_execution(emulator, execution_arn).await;
        if string(&described, "status") != "RUNNING" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to reach a terminal status, got {described:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The counts `described` reports under `tally` (`itemCounts` or `executionCounts`), as
/// `(total, pending, running, succeeded, failed, aborted)`.
fn counts(case: &str, described: &Value, tally: &str) -> (i64, i64, i64, i64, i64, i64) {
    let read = |member: &str| {
        described
            .pointer(&format!("/{tally}/{member}"))
            .and_then(Value::as_i64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a {tally}.{member} in {described:?}")
            })
    };
    (
        read("total"),
        read("pending"),
        read("running"),
        read("succeeded"),
        read("failed"),
        read("aborted"),
    )
}

/// The statuses of the child workflow executions of `map_run_arn`, sorted so a row can
/// assert the set of outcomes whatever order they reached them in.
async fn child_statuses(emulator: &Emulator, case: &str, map_run_arn: &str) -> Vec<String> {
    let listed = emulator
        .ok("ListExecutions", &json!({ "mapRunArn": map_run_arn }))
        .await;
    let executions = listed
        .get("executions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an executions list in {listed:?}"));
    let mut statuses: Vec<String> = executions
        .iter()
        .map(|execution| string(execution, "status"))
        .collect();
    statuses.sort();
    statuses
}

/// A Map Run whose budget one reported failure breaches aborts the children it was still
/// working on and settles the execution around it; one whose budget that same failure
/// leaves intact goes on working them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_breached_failure_budget_aborts_the_children_still_in_flight() {
    let rows = [
        Row {
            case: "two items in flight, no failure tolerated",
            items: 2,
            concurrency: 2,
            threshold: json!({ "ToleratedFailureCount": 0 }),
            breaches: true,
        },
        Row {
            case: "three items, two in flight, no share of them tolerated",
            items: 3,
            concurrency: 2,
            threshold: json!({ "ToleratedFailurePercentage": 0 }),
            breaches: true,
        },
        Row {
            case: "three items in flight, a third of them tolerated",
            items: 3,
            concurrency: 3,
            // One of three items is 33%, which is inside this share.
            threshold: json!({ "ToleratedFailurePercentage": 40 }),
            breaches: false,
        },
        Row {
            case: "two items in flight, one failure tolerated",
            items: 2,
            concurrency: 2,
            threshold: json!({ "ToleratedFailureCount": 1 }),
            breaches: false,
        },
    ];

    let emulator = Emulator::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let activity = create_activity(&emulator, &format!("budget-{index}")).await;
        let machine = create_machine(
            &emulator,
            &format!("budget-{index}"),
            &definition(&activity, row.concurrency, &row.threshold),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", &input(row.items)).await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // Every child the run admits at once waits at a task of its own; ONE worker reports
        // its task failed, and the others are never answered.
        let in_flight = row.concurrency.min(row.items);
        let mut tokens = Vec::new();
        for _ in 0..in_flight {
            tokens.push(handed_a_task(&emulator, case, &activity).await);
        }
        emulator
            .ok(
                "SendTaskFailure",
                &json!({
                    "taskToken": &tokens[0],
                    "error": "WorkerBroke",
                    "cause": "the worker reported this item failed",
                }),
            )
            .await;

        if !row.breaches {
            // The run is inside its budget, so it is still working on the items whose
            // children nobody has answered: the execution around it has no outcome.
            let described = describe_execution(&emulator, &execution).await;
            assert_eq!(
                string(&described, "status"),
                "RUNNING",
                "case {case:?}: expected the run to go on working its items, got {described:?}"
            );
            continue;
        }

        // The budget is breached, so the run is over: the execution reaches its own
        // terminal status under the threshold error rather than waiting for the children
        // still in flight.
        let described = settled(&emulator, case, &execution).await;
        assert_eq!(
            (
                string(&described, "status"),
                described.get("error").and_then(Value::as_str),
            ),
            ("FAILED".to_string(), Some(THRESHOLD_ERROR)),
            "case {case:?}: expected the breached run to fail the execution, got {described:?}"
        );
        // And the children it was still working on were ABORTED, while the one whose worker
        // answered keeps the failure it reported.
        let statuses = child_statuses(&emulator, case, &map_run).await;
        let mut expected = vec!["ABORTED".to_string(); usize::try_from(in_flight - 1).expect("a small count")];
        expected.push("FAILED".to_string());
        expected.sort();
        assert_eq!(
            statuses, expected,
            "case {case:?}: expected the children in flight aborted beside the reported \
             failure, got {statuses:?}"
        );
        let run = emulator
            .ok("DescribeMapRun", &json!({ "mapRunArn": &map_run }))
            .await;
        assert_eq!(
            run.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: expected the Map Run itself to be FAILED, got {run:?}"
        );
        // And every item of the run is counted exactly once, under what it reached: the
        // one whose worker answered FAILED, the ones the failure caught in flight ABORTED,
        // and the ones the run never started PENDING.
        for tally in ["itemCounts", "executionCounts"] {
            assert_eq!(
                counts(case, &run, tally),
                (row.items, row.items - in_flight, 0, 0, 1, in_flight - 1),
                "case {case:?} / {tally}: expected one failure, the rest of the items in \
                 flight aborted and the ones it never started pending, got {run:?}"
            );
        }
    }
}

/// RULE, continued: the run is over at the failure that breached its budget, so the
/// execution around it does not stay `RUNNING` for the work its other items would have
/// done — but the children it had already STARTED are not stopped with it: they are work
/// under way rather than work the run still has to hand out, so each reaches its own
/// outcome and only the items the run never started are never started.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_breached_budget_does_not_wait_out_the_work_of_the_items_still_running() {
    // The seconds the items that do NOT fail wait for: long enough that an execution
    // waiting them out could not be told from one that never settles.
    const HELD_SECONDS: i64 = 30;

    // (case, items, the threshold the state declares, how many items run at once, whether
    // the execution reaches its outcome at the breach — a run that had every item started
    // is waiting for nothing it may still hand out, while one still HOLDING items back
    // reaches its outcome once the child it had started has finished)
    let rows: [(&str, i64, Value, i64, bool); 3] = [
        (
            "three items, one failing, no failure tolerated",
            3,
            json!({ "ToleratedFailureCount": 0 }),
            3,
            true,
        ),
        (
            "five items, one failing, no share of them tolerated",
            5,
            json!({ "ToleratedFailurePercentage": 0 }),
            5,
            true,
        ),
        (
            // The run breached its budget with items it had not started yet, and with a
            // child of its own still working: those items are never started, while that
            // child goes on to its own outcome — which the run's own end waits for.
            "four items two at a time, the first failing",
            4,
            json!({ "ToleratedFailureCount": 0 }),
            2,
            false,
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, items, threshold, concurrency, at_the_breach)) in rows.iter().enumerate() {
        // The first item's child fails at once; every other item's child waits, so the run
        // is working on them when that failure is counted.
        let mut state = json!({
            "Type": "Map",
            "ItemsPath": "$.items",
            "MaxConcurrency": concurrency,
            "ItemProcessor": {
                "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
                "StartAt": "Sort",
                "States": {
                    "Sort": {
                        "Type": "Choice",
                        "Choices": [{ "Variable": "$.id", "NumericEquals": 0, "Next": "Break" }],
                        "Default": "Hold",
                    },
                    "Break": { "Type": "Fail", "Error": "ItemBroke" },
                    "Hold": { "Type": "Wait", "Seconds": HELD_SECONDS, "Next": "Done" },
                    "Done": { "Type": "Pass", "End": true },
                },
            },
            "End": true,
        });
        let members = state.as_object_mut().expect("the state is an object");
        for (member, value) in threshold.as_object().expect("the threshold is an object") {
            members.insert(member.clone(), value.clone());
        }
        let definition = json!({ "StartAt": "Fan", "States": { "Fan": state } }).to_string();
        let machine = create_machine(&emulator, &format!("held-{index}"), &definition).await;
        let execution = start_execution(&emulator, &machine, "only", &input(*items)).await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        let described = settled(&emulator, case, &execution).await;
        assert_eq!(
            (
                string(&described, "status"),
                described.get("error").and_then(Value::as_str),
            ),
            ("FAILED".to_string(), Some(THRESHOLD_ERROR)),
            "case {case:?}: expected the breached run to fail the execution, got {described:?}"
        );
        // The span the execution REPORTS: a run that was waiting for nothing it may still
        // hand out ended at the failure that breached the budget, while one still holding
        // items back ended once the child it had already started had finished — the failure
        // did not stop that child. (The reported dates are what the run computed, not how
        // fast this host ran it.)
        let span = instant(&described, "stopDate") - instant(&described, "startDate");
        match at_the_breach {
            true => assert!(
                span < HELD_SECONDS as f64,
                "case {case:?}: expected the execution to end at the breach rather than after \
                 the {HELD_SECONDS}s its other items would have waited, got {described:?} \
                 (span {span})"
            ),
            false => assert!(
                span >= HELD_SECONDS as f64,
                "case {case:?}: expected the execution to end once the child the run had \
                 started had finished its {HELD_SECONDS}s, got {described:?} (span {span})"
            ),
        }
        // And the children it had already started were not stopped by the run's failure:
        // none of them is ABORTED, whether it is still working or has since finished — the
        // items the run never started have no child at all.
        let statuses = child_statuses(&emulator, case, &map_run).await;
        let started = *concurrency.min(items);
        assert_eq!(
            statuses.len(),
            usize::try_from(started).expect("a small count"),
            "case {case:?}: expected one child per item the run started, got {statuses:?}"
        );
        assert_eq!(
            statuses
                .iter()
                .filter(|status| *status == "FAILED")
                .count(),
            1,
            "case {case:?}: expected the one item that failed, got {statuses:?}"
        );
        assert!(
            !statuses.iter().any(|status| status == "ABORTED"),
            "case {case:?}: expected no child of the run to be aborted by its failure, got \
             {statuses:?}"
        );
        // And every item the run counted is counted under what it reached: the one that
        // failed, and NONE aborted — the children it had already started are not ones the
        // failure caught.
        let run = emulator
            .ok("DescribeMapRun", &json!({ "mapRunArn": &map_run }))
            .await;
        for tally in ["itemCounts", "executionCounts"] {
            let (total, _, _, _, failed, aborted) = counts(case, &run, tally);
            assert_eq!(
                (total, failed, aborted),
                (*items, 1, 0),
                "case {case:?} / {tally}: expected one failure and nothing aborted, got {run:?}"
            );
        }
    }
}

/// The epoch seconds `described` reports in its `member` timestamp.
fn instant(described: &Value, member: &str) -> f64 {
    described
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("expected a {member} in {described:?}"))
}

/// RULE, continued: the budget a run is weighed against is the one its own record carries
/// NOW — "updates an in-progress Map Run's configuration to include changes to [...] Map
/// Run failure" — so a threshold a caller LOWERS past the failures already counted breaches
/// the budget just as a further failure would, and the children the run was working on are
/// aborted with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_threshold_lowered_past_the_counted_failures_ends_the_run() {
    let emulator = Emulator::new();
    let case = "a tolerance lowered under the failure already counted";
    let activity = create_activity(&emulator, "lowered").await;
    let machine = create_machine(
        &emulator,
        "lowered",
        // Three items, all admitted at once, with a tolerance that admits the first
        // failure.
        &definition(&activity, 3, &json!({ "ToleratedFailureCount": 2 })),
    )
    .await;
    let execution = start_execution(&emulator, &machine, "only", &input(3)).await;
    let map_run = map_run_of(&emulator, case, &execution).await;

    let mut tokens = Vec::new();
    for _ in 0..3 {
        tokens.push(handed_a_task(&emulator, case, &activity).await);
    }
    emulator
        .ok(
            "SendTaskFailure",
            &json!({
                "taskToken": &tokens[0],
                "error": "WorkerBroke",
                "cause": "the worker reported this item failed",
            }),
        )
        .await;
    // The failure is inside the budget the run is working under, so it goes on working its
    // other items.
    let running = describe_execution(&emulator, &execution).await;
    assert_eq!(
        string(&running, "status"),
        "RUNNING",
        "case {case:?}: expected the tolerated failure to leave the run working, got {running:?}"
    );

    // The caller lowers the threshold under what the run has already counted.
    emulator
        .ok(
            "UpdateMapRun",
            &json!({ "mapRunArn": &map_run, "toleratedFailureCount": 0 }),
        )
        .await;

    let described = settled(&emulator, case, &execution).await;
    assert_eq!(
        (
            string(&described, "status"),
            described.get("error").and_then(Value::as_str),
        ),
        ("FAILED".to_string(), Some(THRESHOLD_ERROR)),
        "case {case:?}: expected the lowered threshold to end the run, got {described:?}"
    );
    let statuses = child_statuses(&emulator, case, &map_run).await;
    assert_eq!(
        statuses,
        vec![
            "ABORTED".to_string(),
            "ABORTED".to_string(),
            "FAILED".to_string()
        ],
        "case {case:?}: expected the children still waiting to be aborted, got {statuses:?}"
    );
}
