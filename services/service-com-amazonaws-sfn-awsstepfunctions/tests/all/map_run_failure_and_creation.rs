// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the LIFECYCLE of a Map Run: when a Distributed `Map` state
//! starts one at all, and what a run that FAILED does with the children it had already
//! started. Driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rules under test:
//!
//! 1. the members that say WHICH items a run is over are read before the run exists, so a
//!    state whose own members could not be read fails the execution having started NO Map
//!    Run: `ListMapRuns` reports none, because there is none to report;
//! 2. a Map Run that FAILED starts no further child and stops waiting for an answer that
//!    is not coming, but the children it had already started are allowed to reach their
//!    own outcome: `DescribeMapRun` counts a child that completed after the failure under
//!    the status it reached, not as one the failure caught.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this
//! file up, so each is reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    RUNTIME_ERROR, TOLERATED_FAILURE_ERROR,
};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// How often a poll looks again, and how long it waits at all.
///
/// The wait is for the CONDITION — the run having no item still in flight — so the
/// deadline is generous and a host that gets there quickly spends none of it.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(60);

/// The Map Runs `ListMapRuns` reports for one execution.
async fn map_runs(emulator: &Emulator, execution_arn: &str) -> Vec<Value> {
    let answered = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
        .await;
    answered
        .get("mapRuns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 1. A state whose own members could not be read starts no Map Run
// ---------------------------------------------------------------------------

/// A Distributed `Map` state whose `ItemReader` members resolve to something the member
/// cannot be read as fails the execution with `States.Runtime` and starts no Map Run.
///
/// The rows differ along the member the definition wrote the reference path in and along
/// the value the path resolves to (text where a count is held, and a value of another
/// type), because the rule is about the state's own members being read before the run
/// exists rather than about one member.
#[tokio::test]
async fn a_state_whose_members_cannot_be_read_starts_no_map_run() {
    let emulator = Emulator::new();

    // (case, the `ReaderConfig` the state declares, the input)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "MaxItemsPath resolving to a string",
            json!({ "InputType": "JSON", "MaxItemsPath": "$.limit" }),
            r#"{"limit":"ten"}"#,
        ),
        (
            "MaxItemsPath resolving to an object",
            json!({ "InputType": "JSON", "MaxItemsPath": "$.limit" }),
            r#"{"limit":{"most":10}}"#,
        ),
    ];

    for (index, (case, reader_config, input)) in rows.into_iter().enumerate() {
        let name = format!("unreadable-reader-{index}");
        let definition = json!({
            "StartAt": "Fan",
            "States": {
                "Fan": {
                    "Type": "Map",
                    "ItemProcessor": {
                        "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "EXPRESS" },
                        "StartAt": "Done",
                        "States": { "Done": { "Type": "Pass", "End": true } },
                    },
                    "ItemReader": {
                        "Resource": "arn:aws:states:::s3:getObject",
                        "ReaderConfig": reader_config,
                        "Parameters": { "Bucket": "items", "Key": "items.json" },
                    },
                    "End": true,
                },
            },
        });
        let machine = create_machine(&emulator, &name, &definition.to_string()).await;
        let execution = start_execution(&emulator, &machine, "only", input).await;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RUNTIME_ERROR)),
            "case {case:?}: expected the state's own member to fail the execution, got \
             {described:?}"
        );
        let runs = map_runs(&emulator, &execution).await;
        assert!(
            runs.is_empty(),
            "case {case:?}: expected no Map Run for a state that never read its items, got \
             {runs:?}"
        );
    }
}

/// And a state whose members DO resolve starts its run, which is what tells the rule
/// above from a Map state that starts none at all.
#[tokio::test]
async fn a_state_whose_members_resolve_starts_its_map_run() {
    let emulator = Emulator::new();
    let case = "a MaxItemsPath resolving to a count";
    let definition = json!({
        "StartAt": "Fan",
        "States": {
            "Fan": {
                "Type": "Map",
                "ItemsPath": "$.items",
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "EXPRESS" },
                    "StartAt": "Done",
                    "States": { "Done": { "Type": "Pass", "End": true } },
                },
                "End": true,
            },
        },
    });
    let machine = create_machine(&emulator, "readable-reader", &definition.to_string()).await;
    let execution = start_execution(&emulator, &machine, "only", r#"{"items":[1,2]}"#).await;
    settled_execution(&emulator, case, &execution).await;
    let runs = map_runs(&emulator, &execution).await;
    assert_eq!(
        runs.len(),
        1,
        "case {case:?}: expected the one Map Run the state started, got {runs:?}"
    );
}

// ---------------------------------------------------------------------------
// 2. A failed Map Run lets the children it started finish
// ---------------------------------------------------------------------------

/// The item counts `DescribeMapRun` answers once nothing of the run is in flight.
async fn item_counts(emulator: &Emulator, case: &str, map_run_arn: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeMapRun", &json!({ "mapRunArn": map_run_arn }))
            .await;
        let counts = described
            .get("itemCounts")
            .cloned()
            .unwrap_or(Value::Null);
        let settled = counts
            .get("running")
            .and_then(Value::as_i64)
            .is_some_and(|running| running == 0)
            && counts
                .get("pending")
                .and_then(Value::as_i64)
                .is_some_and(|pending| pending == 0);
        if settled {
            return counts;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the run's items to settle, got {described:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// A Distributed Map Run whose tolerated-failure threshold is exceeded FAILS, and the
/// children it had already started go on to their own outcome: the run counts them under
/// the status they reached and aborts none of them.
///
/// The rows differ along WHERE the failing item sits in the array (first, middle and
/// last), because the rule is about children already started rather than about the order
/// the failure arrives in.
#[tokio::test]
async fn a_failed_map_run_lets_the_children_it_started_finish() {
    let emulator = Emulator::new();

    // (case, the index of the item that fails)
    let rows: &[(&str, usize)] = &[
        ("the first item fails", 0),
        ("the middle item fails", 1),
        ("the last item fails", 2),
    ];

    for (index, (case, failing)) in rows.iter().enumerate() {
        let name = format!("failed-run-children-{index}");
        let items: Vec<Value> = (0..3)
            .map(|item| json!({ "fail": item == *failing }))
            .collect();
        let definition = json!({
            "StartAt": "Fan",
            "States": {
                "Fan": {
                    "Type": "Map",
                    "ItemsPath": "$.items",
                    "ItemProcessor": {
                        "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "EXPRESS" },
                        "StartAt": "Check",
                        "States": {
                            "Check": {
                                "Type": "Choice",
                                "Choices": [
                                    { "Variable": "$.fail", "BooleanEquals": true, "Next": "Boom" }
                                ],
                                "Default": "Hold",
                            },
                            "Boom": {
                                "Type": "Fail",
                                "Error": "ItemBroke",
                                "Cause": "on purpose",
                            },
                            // Long enough that the item is still RUNNING when its
                            // sibling's failure fails the run.
                            "Hold": { "Type": "Wait", "Seconds": 5, "Next": "Done" },
                            "Done": { "Type": "Pass", "End": true },
                        },
                    },
                    "End": true,
                },
            },
        });
        let machine = create_machine(&emulator, &name, &definition.to_string()).await;
        let execution = start_execution(
            &emulator,
            &machine,
            "only",
            &json!({ "items": items }).to_string(),
        )
        .await;
        let runs = map_runs(&emulator, &execution).await;
        let map_run_arn = runs
            .first()
            .map(|run| string(run, "mapRunArn"))
            .unwrap_or_else(|| panic!("case {case:?}: expected the state's Map Run, got {runs:?}"));
        let counts = item_counts(&emulator, case, &map_run_arn).await;
        assert_eq!(
            (
                counts.get("total").and_then(Value::as_i64),
                counts.get("succeeded").and_then(Value::as_i64),
                counts.get("failed").and_then(Value::as_i64),
                counts.get("aborted").and_then(Value::as_i64),
            ),
            (Some(3), Some(2), Some(1), Some(0)),
            "case {case:?}: expected the children already started to finish, got {counts:?}"
        );
        // And the run itself is TERMINAL with every one of those items counted: the failure
        // decided the run, and the children it had started carried it to that reading.
        let run = emulator
            .ok("DescribeMapRun", &json!({ "mapRunArn": &map_run_arn }))
            .await;
        assert_eq!(
            run.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: expected the breached run to report FAILED, got {run:?}"
        );
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(TOLERATED_FAILURE_ERROR)),
            "case {case:?}: expected the breached threshold to fail the execution, got \
             {described:?}"
        );
        // And a REDRIVE re-runs the item that failed, leaving the ones that succeeded
        // alone: the run reaches a terminal status again with every item counted.
        emulator
            .ok("RedriveExecution", &json!({ "executionArn": execution }))
            .await;
        let redriven = item_counts(&emulator, case, &map_run_arn).await;
        assert_eq!(
            redriven.get("total").and_then(Value::as_i64),
            Some(3),
            "case {case:?}: expected the redriven run to count every item, got {redriven:?}"
        );
        let after = emulator
            .ok("DescribeMapRun", &json!({ "mapRunArn": &map_run_arn }))
            .await;
        assert!(
            matches!(
                after.get("status").and_then(Value::as_str),
                Some("SUCCEEDED" | "FAILED")
            ),
            "case {case:?}: expected the redriven run to reach a terminal status, got {after:?}"
        );
        let settled = settled_execution(&emulator, case, &execution).await;
        assert!(
            settled.get("status").and_then(Value::as_str) != Some("RUNNING"),
            "case {case:?}: expected the redriven attempt to reach an outcome, got {settled:?}"
        );
    }
}
