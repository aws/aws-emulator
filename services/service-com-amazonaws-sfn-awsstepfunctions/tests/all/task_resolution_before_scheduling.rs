// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `Task` state RESOLVES before it hands any work over,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rules under test:
//!
//! 1. the role a state's `Credentials` names is resolved BEFORE the state's work is
//!    scheduled, and a value that does not name an IAM role the assume could take on
//!    fails the execution with `States.Runtime` there: the history holds the state's
//!    entry and the execution's failure and NO lifecycle event of work that was never
//!    handed over, whichever family of events that work would have been recorded under;
//! 2. a window a `*Path` member RESOLVES is held to the range the service states for a
//!    resolved figure, whose lowest figure is ZERO: such a window is scheduled normally
//!    and bounds the work from the instant a worker takes it, while a figure BELOW the
//!    range fails the state before anything is scheduled.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `settled_execution`, `string`) is the one `state_machine_lifecycle` builds, the
//! history reader is `execution_history`'s and the activity helpers are
//! `activity_tasks`'; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    MAX_WINDOW_SECONDS, RUNTIME_ERROR, TIMEOUT_ERROR,
};

use crate::activity_tasks::{activity_definition, claimed, create_activity, poll, queued_tasks};
use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
    ACCOUNT, REGION,
};

/// The `type` of each event of a history, in the order the service answered them.
fn types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The ARN of a Lambda function of `name` in `region`, which is the legacy `Resource`
/// form a `Task` state names a function by.
fn function_arn(region: &str, name: &str) -> String {
    format!("arn:aws:lambda:{region}:{ACCOUNT}:function:{name}")
}

// ---------------------------------------------------------------------------
// 1. The `Credentials` a state's work is made under are resolved first
// ---------------------------------------------------------------------------

/// A `Task` state whose `Credentials.RoleArn` names no IAM role fails the execution
/// before the state schedules anything: the history is the state's entry and the
/// execution's failure, with no event of the work itself.
///
/// The rows differ along the VALUE the member resolves to (text that is no ARN at all,
/// an ARN of another resource type, an ARN shorter than the member's own bound, and a
/// role ARN produced by a reference path) and along the FAMILY of events the state's work
/// would have been recorded under (the `Task*` family of a service integration and the
/// `LambdaFunction*` family of a function named directly), because the rule is about the
/// resolution happening before the work rather than about one kind of work.
#[tokio::test]
async fn credentials_that_name_no_role_fail_the_state_before_it_schedules_anything() {
    let emulator = Emulator::new();

    // (case, the `Resource`, the `Credentials` object, the input)
    let rows: Vec<(&str, String, Value, &str)> = vec![
        (
            "text that is no ARN at all, on an SDK integration",
            "arn:aws:states:::aws-sdk:sfn:listStateMachines".to_string(),
            json!({ "RoleArn": "not-a-role" }),
            "{}",
        ),
        (
            "text that is no ARN at all, on a function named directly",
            function_arn(REGION, "credentials-target"),
            json!({ "RoleArn": "not-a-role" }),
            "{}",
        ),
        (
            "an ARN of another resource type",
            "arn:aws:states:::aws-sdk:sfn:listStateMachines".to_string(),
            json!({ "RoleArn": format!("arn:aws:iam::{ACCOUNT}:user/not-a-role") }),
            "{}",
        ),
        (
            "an ARN shorter than the member's own bound",
            "arn:aws:states:::aws-sdk:sfn:listStateMachines".to_string(),
            json!({ "RoleArn": "arn:aws:iam::0:r" }),
            "{}",
        ),
        (
            "a value a reference path resolved to no role",
            "arn:aws:states:::aws-sdk:sfn:listStateMachines".to_string(),
            json!({ "RoleArn.$": "$.role" }),
            r#"{"role":"the-operator"}"#,
        ),
    ];

    for (index, (case, resource, credentials, input)) in rows.into_iter().enumerate() {
        let name = format!("credentials-{index}");
        let definition = json!({
            "StartAt": "Work",
            "States": {
                "Work": {
                    "Type": "Task",
                    "Resource": resource,
                    "Credentials": credentials,
                    "Parameters": {},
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
            "case {case:?}: expected the execution to fail with {RUNTIME_ERROR}, got {described:?}"
        );
        let recorded = types(&history(&emulator, &execution, json!({})).await);
        assert_eq!(
            recorded,
            vec![
                "ExecutionStarted".to_string(),
                "TaskStateEntered".to_string(),
                "ExecutionFailed".to_string(),
            ],
            "case {case:?}: expected no event of work the state never handed over, got {recorded:?}"
        );
        let cause = string(&described, "cause");
        assert!(
            cause.contains("could not be used to start the Task")
                && cause.contains("is not a valid IAM role"),
            "case {case:?}: expected the cause to name the Credentials and the role's own rule, \
             got {cause:?}"
        );
    }
}

/// And a `Credentials.RoleArn` that DOES name a role gets PAST the resolution: the state
/// hands its work over, which the event reporting the work as scheduled records — whatever
/// that work then came back with. It is what tells the refusals above from a state that
/// merely names a role of its own.
#[tokio::test]
async fn credentials_that_name_a_role_let_the_state_schedule_its_work() {
    let emulator = Emulator::new();
    let role = format!("arn:aws:iam::{ACCOUNT}:role/TaskRole");
    let definition = json!({
        "StartAt": "Work",
        "States": {
            "Work": {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sfn:listStateMachines",
                "Credentials": { "RoleArn": role },
                "Parameters": {},
                "End": true,
            },
        },
    });
    let machine = create_machine(&emulator, "credentials-role", &definition.to_string()).await;
    let execution = start_execution(&emulator, &machine, "only", "{}").await;
    let case = "a role the member names";
    settled_execution(&emulator, case, &execution).await;
    let recorded = types(&history(&emulator, &execution, json!({})).await);
    assert!(
        recorded.contains(&"TaskScheduled".to_string()),
        "case {case:?}: expected the state to hand its work over, got {recorded:?}"
    );
}

// ---------------------------------------------------------------------------
// 2. A window a `*Path` resolves is bounded below by zero
// ---------------------------------------------------------------------------

/// A `TimeoutSecondsPath` that resolves to ZERO is a window the task is SCHEDULED under:
/// a worker polling the activity is handed the task, the scheduling event carries the
/// figure the path resolved, and the bound then closes the task from the instant the
/// worker took it — so the execution ends `States.Timeout` rather than being refused.
#[tokio::test]
async fn a_resolved_window_of_no_seconds_is_scheduled_and_closes_at_the_claim() {
    let emulator = Emulator::new();
    let activity = create_activity(&emulator, "zero-window").await;
    let machine = create_machine(
        &emulator,
        "zero-window",
        &activity_definition(&activity, json!({ "TimeoutSecondsPath": "$.limit" })),
    )
    .await;
    let execution = start_execution(&emulator, &machine, "only", r#"{"limit":0}"#).await;
    // The task was queued under the activity, which is what a worker is handed.
    let (held, claimable) = queued_tasks(&emulator, &activity);
    assert_eq!(
        (held, claimable),
        (1, 1),
        "expected the zero-second window to schedule one claimable task, got {held} held and \
         {claimable} claimable"
    );
    let (token, _) = claimed(&emulator, "a resolved window of no seconds", &activity, None).await;
    assert!(
        !token.is_empty(),
        "expected the task of a zero-second window to be handed out"
    );
    let described = settled_execution(
        &emulator,
        "a resolved window of no seconds",
        &execution,
    )
    .await;
    assert_eq!(
        (
            described.get("status").and_then(Value::as_str),
            described.get("error").and_then(Value::as_str),
        ),
        (Some("FAILED"), Some(TIMEOUT_ERROR)),
        "expected the claim to close a zero-second window, got {described:?}"
    );
    let recorded = types(&history(&emulator, &execution, json!({})).await);
    let activity_events: Vec<&String> = recorded
        .iter()
        .filter(|kind| kind.starts_with("Activity"))
        .collect();
    assert_eq!(
        activity_events,
        vec!["ActivityScheduled", "ActivityStarted", "ActivityTimedOut"],
        "expected the task to be scheduled, started and timed out, got {recorded:?}"
    );
    let scheduled = history(&emulator, &execution, json!({}))
        .await
        .into_iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("ActivityScheduled"))
        .expect("the history holds the scheduling event");
    assert_eq!(
        scheduled
            .get("activityScheduledEventDetails")
            .and_then(|details| details.get("timeoutInSeconds"))
            .and_then(Value::as_i64),
        Some(0),
        "expected the scheduling event to carry the window the path resolved, got {scheduled:?}"
    );
}

/// The bounds of that range, read through a path as the state runs: every figure the
/// range admits schedules the task, and every figure outside it fails the state before
/// anything is scheduled.
///
/// The catalog is the range the service states for a resolved window — `0` to
/// `MAX_WINDOW_SECONDS`, the figures its own out-of-range diagnosis quotes — tested on
/// each published bound and one past each of them.
#[tokio::test]
async fn each_published_bound_of_a_resolved_window_decides_whether_the_task_is_scheduled() {
    let emulator = Emulator::new();

    // (case, the figure the path resolves to, whether the task is scheduled)
    let rows: &[(&str, i64, bool)] = &[
        ("one below the range", -1, false),
        ("the lowest figure the range publishes", 0, true),
        ("one above the lowest", 1, true),
        ("the highest figure the range publishes", MAX_WINDOW_SECONDS as i64, true),
        ("one above the range", MAX_WINDOW_SECONDS as i64 + 1, false),
    ];

    for (index, (case, limit, scheduled)) in rows.iter().enumerate() {
        let name = format!("window-bound-{index}");
        let activity = create_activity(&emulator, &name).await;
        let machine = create_machine(
            &emulator,
            &name,
            &activity_definition(&activity, json!({ "TimeoutSecondsPath": "$.limit" })),
        )
        .await;
        let execution = start_execution(
            &emulator,
            &machine,
            "only",
            &json!({ "limit": limit }).to_string(),
        )
        .await;
        let (held, _) = queued_tasks(&emulator, &activity);
        assert_eq!(
            held,
            usize::from(*scheduled),
            "case {case:?}: expected {} task(s) under the activity for a resolved window of \
             {limit}, got {held}",
            usize::from(*scheduled)
        );
        if *scheduled {
            // The task is there to be handed out; whether its bound then closes it is the
            // test above.
            let answer = poll(&emulator, &activity, None).await;
            assert!(
                answer.get("taskToken").and_then(Value::as_str).is_some(),
                "case {case:?}: expected the scheduled task to be handed out, got {answer:?}"
            );
            continue;
        }
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RUNTIME_ERROR)),
            "case {case:?}: expected a figure outside the range to fail the state, got \
             {described:?}"
        );
        let cause = string(&described, "cause");
        assert!(
            cause.contains("TimeoutSecondsPath") && cause.contains(&limit.to_string()),
            "case {case:?}: expected the cause to name the member and the figure {limit}, got \
             {cause:?}"
        );
    }
}
