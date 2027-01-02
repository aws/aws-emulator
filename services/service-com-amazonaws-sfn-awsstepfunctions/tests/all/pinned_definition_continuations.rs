// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH definition a running execution is interpreted on, driven
//! over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: a call or the clock that CONTINUES an execution interprets the
//! configuration that execution was STARTED on — "currently running executions" keep "the
//! previous definition and roleArn" — whatever the state machine, or the version it was
//! published from, holds by now. So the states a worker's reply runs on, and the states a
//! redriven attempt runs on, are the ones the attempt began with.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the activity helpers are
//! `activity_tasks`'; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use crate::activity_tasks::{claimed, create_activity};
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// A definition whose activity `Task` is followed by a `Pass` that stamps `marker` on the
/// result: which marker an execution's output carries is which definition it ran.
fn marked_definition(activity_arn: &str, marker: &str) -> String {
    json!({
        "StartAt": "Work",
        "States": {
            "Work": {
                "Type": "Task",
                "Resource": activity_arn,
                "ResultPath": "$.work",
                "Next": "Stamp",
            },
            "Stamp": {
                "Type": "Pass",
                "Parameters": { "work.$": "$.work", "definition": marker },
                "End": true,
            },
        },
    })
    .to_string()
}

/// The `definition` member of an execution's output document.
fn marker_of(output: &str) -> String {
    let parsed: Value = serde_json::from_str(output).expect("the output is JSON");
    parsed
        .get("definition")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A worker's reply reaching an execution whose state machine has been UPDATED since it
/// started runs the states the execution began with, not the ones the update wrote.
///
/// The rows differ along how the definition the execution started on was moved away
/// under it: an `UpdateStateMachine` of the state machine the execution names, and the
/// DELETION of the version it was started through while the state machine itself has
/// moved on.
#[tokio::test]
async fn a_reply_continues_the_definition_the_execution_started_on() {
    let emulator = Emulator::new();

    // (case, whether the execution is started through a published version)
    let rows: &[(&str, bool)] = &[
        ("the state machine is updated under a running execution", false),
        ("the version a running execution was started on is deleted", true),
    ];

    for (index, (case, through_version)) in rows.iter().enumerate() {
        let name = format!("pinned-definition-{index}");
        let activity = create_activity(&emulator, &name).await;
        let machine = create_machine(
            &emulator,
            &name,
            &marked_definition(&activity, "original"),
        )
        .await;
        // The reference the execution is STARTED through, and the snapshot it runs.
        let started_through = match through_version {
            true => {
                let published = emulator
                    .ok(
                        "PublishStateMachineVersion",
                        &json!({ "stateMachineArn": machine }),
                    )
                    .await;
                string(&published, "stateMachineVersionArn")
            }
            false => machine.clone(),
        };
        let execution = start_execution(&emulator, &started_through, "only", "{}").await;
        let (token, _) = claimed(&emulator, case, &activity, None).await;
        // The definition moves while the execution is waiting at its task.
        emulator
            .ok(
                "UpdateStateMachine",
                &json!({
                    "stateMachineArn": machine,
                    "definition": marked_definition(&activity, "updated"),
                }),
            )
            .await;
        if *through_version {
            emulator
                .ok(
                    "DeleteStateMachineVersion",
                    &json!({ "stateMachineVersionArn": started_through }),
                )
                .await;
        }
        emulator
            .ok(
                "SendTaskSuccess",
                &json!({ "taskToken": token, "output": r#"{"ok":true}"# }),
            )
            .await;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the reply to carry the execution on, got {described:?}"
        );
        let output = string(&described, "output");
        assert_eq!(
            marker_of(&output),
            "original",
            "case {case:?}: expected the execution to finish on the definition it started \
             on, got {output:?}"
        );
    }
}

/// And a REDRIVE re-runs the unsuccessful step of the definition the execution started
/// on: "redriven executions use the same state machine definition as the original
/// execution attempt", so the states after that step are the original's too.
#[tokio::test]
async fn a_redrive_reruns_the_definition_the_execution_started_on() {
    let emulator = Emulator::new();
    let case = "a redrive after the definition was updated";
    let activity = create_activity(&emulator, "redriven-definition").await;
    let machine = create_machine(
        &emulator,
        "redriven-definition",
        &marked_definition(&activity, "original"),
    )
    .await;
    let execution = start_execution(&emulator, &machine, "only", "{}").await;
    // The first attempt FAILS at its task, which is the step a redrive continues from.
    let (token, _) = claimed(&emulator, case, &activity, None).await;
    emulator
        .ok(
            "SendTaskFailure",
            &json!({ "taskToken": token, "error": "WorkerSaidNo", "cause": "first attempt" }),
        )
        .await;
    let failed = settled_execution(&emulator, case, &execution).await;
    assert_eq!(
        failed.get("status").and_then(Value::as_str),
        Some("FAILED"),
        "case {case:?}: expected the first attempt to fail, got {failed:?}"
    );
    emulator
        .ok(
            "UpdateStateMachine",
            &json!({
                "stateMachineArn": machine,
                "definition": marked_definition(&activity, "updated"),
            }),
        )
        .await;
    emulator
        .ok("RedriveExecution", &json!({ "executionArn": execution }))
        .await;
    // The redriven attempt runs that step again: the worker answers it, and the states
    // after it are the ones the execution started with.
    let (token, _) = claimed(&emulator, case, &activity, None).await;
    emulator
        .ok(
            "SendTaskSuccess",
            &json!({ "taskToken": token, "output": r#"{"ok":true}"# }),
        )
        .await;
    let described = settled_execution(&emulator, case, &execution).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the redriven attempt to succeed, got {described:?}"
    );
    let output = string(&described, "output");
    assert_eq!(
        marker_of(&output),
        "original",
        "case {case:?}: expected the redrive to rerun the original definition, got {output:?}"
    );
}
