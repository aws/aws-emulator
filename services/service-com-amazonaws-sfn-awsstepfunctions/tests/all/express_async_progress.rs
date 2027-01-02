// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for an ASYNCHRONOUSLY started EXPRESS execution, driven over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: `StartExecution` on an EXPRESS state machine answers
//! `{executionArn, startDate}` and the run CONTINUES after it, so a run that polls for a
//! change in a `Choice`/`Wait` loop sees a change made after the call returned and goes on
//! to the states that follow the loop.
//!
//! The harness (`Emulator`, `create_machine`, `string`) is the one
//! `state_machine_lifecycle` builds; `tests/all/main.rs` picks this file up, so each is
//! reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator, ROLE_ARN,
};

/// How often a poll looks again, and how long it waits at all.
///
/// The wait is for the CONDITION — an execution of the target existing — so the deadline
/// is generous and a host that gets there quickly spends none of it.
const POLL: Duration = Duration::from_millis(50);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(60);

/// The executions `ListExecutions` reports for one state machine.
async fn executions(emulator: &Emulator, machine_arn: &str) -> Vec<Value> {
    let answered = emulator
        .ok("ListExecutions", &json!({ "stateMachineArn": machine_arn }))
        .await;
    answered
        .get("executions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Create an EXPRESS state machine and answer its ARN.
async fn create_express_machine(emulator: &Emulator, name: &str, definition: &str) -> String {
    let created = emulator
        .ok(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition,
                "roleArn": ROLE_ARN,
                "type": "EXPRESS",
            }),
        )
        .await;
    string(&created, "stateMachineArn")
}

/// An asynchronously started EXPRESS run goes on running after `StartExecution` answered:
/// it polls a tag set in a `Choice`/`Wait` loop, sees the tag written after the call
/// returned, and then starts the target machine.
#[tokio::test]
async fn an_express_run_continues_after_the_start_returns() {
    let emulator = Emulator::new();
    let case = "an EXPRESS run polling for a tag";
    let target = create_machine(
        &emulator,
        "express-target",
        r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#,
    )
    .await;
    let poller_definition = json!({
        "StartAt": "Read",
        "States": {
            "Read": {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sfn:listTagsForResource",
                "Parameters": { "ResourceArn": target },
                "ResultPath": "$.read",
                "Next": "Released?",
            },
            "Released?": {
                "Type": "Choice",
                "Choices": [
                    { "Variable": "$.read.Tags[0].Key", "IsPresent": true, "Next": "Launch" }
                ],
                "Default": "Hold",
            },
            "Hold": { "Type": "Wait", "Seconds": 1, "Next": "Read" },
            "Launch": {
                "Type": "Task",
                "Resource": "arn:aws:states:::states:startExecution",
                "Parameters": { "StateMachineArn": target, "Input": {} },
                "End": true,
            },
        },
    });
    let poller =
        create_express_machine(&emulator, "express-poller", &poller_definition.to_string()).await;
    let started = emulator
        .ok(
            "StartExecution",
            &json!({ "stateMachineArn": poller, "name": "only", "input": "{}" }),
        )
        .await;
    assert!(
        !string(&started, "executionArn").is_empty() && started.get("startDate").is_some(),
        "case {case:?}: expected the start to answer the run's ARN and start date, got \
         {started:?}"
    );
    // Nothing of the target has been started yet: the run is still in its loop.
    let before = executions(&emulator, &target).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected no execution of the target before the tag, got {before:?}"
    );
    // The change the run is polling for, made AFTER the start returned.
    emulator
        .ok(
            "TagResource",
            &json!({
                "resourceArn": target,
                "tags": [{ "key": "release", "value": "now" }],
            }),
        )
        .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let running = executions(&emulator, &target).await;
        if !running.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the EXPRESS run to start the target once the tag was \
             written, got {running:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// And what such a loop READS is the invoked operation's answer in the integration's own
/// convention at EVERY level: the members of the structures a list carries are spelled
/// that way too, which is what a `Choice` rule, a `ResultSelector` or a later state's path
/// addresses them by.
///
/// The rows differ along the read (a resource's tags and a state machine's executions),
/// each an operation of this service whose output nests only structures, lists and
/// scalars.
#[tokio::test]
async fn a_read_reports_its_answer_in_the_integrations_convention_throughout() {
    let emulator = Emulator::new();
    let target = create_machine(
        &emulator,
        "respelled-target",
        r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#,
    )
    .await;
    emulator
        .ok(
            "TagResource",
            &json!({
                "resourceArn": target,
                "tags": [{ "key": "release", "value": "now" }],
            }),
        )
        .await;
    emulator
        .ok(
            "StartExecution",
            &json!({ "stateMachineArn": target, "name": "first", "input": "{}" }),
        )
        .await;

    // (case, the action the task calls, its parameters, the path into the result, the
    // value that path must select)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a resource's tags",
            "arn:aws:states:::aws-sdk:sfn:listTagsForResource",
            json!({ "ResourceArn": target }),
            "Tags",
            "release".to_string(),
        ),
        (
            "a state machine's executions",
            "arn:aws:states:::aws-sdk:sfn:listExecutions",
            json!({ "StateMachineArn": target }),
            "Executions",
            target.clone(),
        ),
    ];

    for (index, (case, resource, parameters, member, expected)) in rows.into_iter().enumerate() {
        let definition = json!({
            "StartAt": "Read",
            "States": {
                "Read": {
                    "Type": "Task",
                    "Resource": resource,
                    "Parameters": parameters,
                    // The element member the integration's convention spells: the KEY of
                    // the first tag, and the state machine of the first execution.
                    "ResultSelector": match member {
                        "Tags" => json!({ "picked.$": "$.Tags[0].Key" }),
                        _ => json!({ "picked.$": "$.Executions[0].StateMachineArn" }),
                    },
                    "End": true,
                },
            },
        });
        let reader = create_machine(
            &emulator,
            &format!("respelled-reader-{index}"),
            &definition.to_string(),
        )
        .await;
        let execution = start_execution(&emulator, &reader, "only", "{}").await;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the read to succeed, got {described:?}"
        );
        let output: Value = serde_json::from_str(&string(&described, "output"))
            .expect("the output is JSON");
        assert_eq!(
            output.get("picked").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the element's member to be spelled as the integration \
             spells it, got {output:?}"
        );
    }
}
