// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rest of the DURABLE RUNTIME SURFACE a durable handler is written
//! against: what the invoke EVENT carries, and the operations the durable CONTEXT exposes
//! beyond the wait, the step and the chained invocation.
//!
//! The rules asserted here, each over a table spanning its class:
//!
//! 1. **The event a durable invocation hands its handler carries `InitialExecutionState`
//!    beside `DurableExecutionArn` and `CheckpointToken`** — the operations the execution has
//!    already taken, as every other reader of them reports one (`Operations` with the execution's
//!    own operation in it) — so a handler written against the published programming model reads
//!    it rather than failing with `KeyError`.
//! 2. **The durable context exposes `create_callback` and `run_in_child_context`**: the first
//!    MINTS a callback and hands back the id the handler carries to the external work, without
//!    waiting for it; the second runs a callable inside a CHILD CONTEXT, recorded as the context
//!    that started and then the one that returned or raised, with every operation the callable
//!    takes recorded as running INSIDE it (`OperationUpdate$ParentId`).
//! 3. **A durable handler's own call to `CheckpointDurableExecution`, with the token Lambda
//!    handed it in that event, is SERVED**: that token identifies the current checkpoint state of
//!    the one execution the run is of, so the run's own call about its own execution is
//!    authorized by it rather than refused.
//!
//! The rows differ along what the rules generalise over: WHICH part of the runtime surface the
//! handler uses (the event's initial state, a callback it mints and then waits on, a child
//! context that returns, a child context that raises, the checkpoint API driven from inside the
//! function), and what each records on the execution. Every row asserts both halves: what the
//! invocation answered, and what a read of the execution and of its history reports.

use std::io::Write as _;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The `ExecutionStatus` a run that returned leaves the execution in
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";

/// The module every package below holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` every function here runs under, in seconds: far longer
/// than anything a row waits for, so no row's execution times out, and inside the span one
/// invocation of a function may run — a version whose execution may outlast that span takes
/// asynchronous invocations only, and every row here invokes synchronously.
const EXECUTION_TIMEOUT: u64 = 900;

/// The function `Timeout`, in seconds: generous against every row's own work, so no run is cut
/// off by it.
const FUNCTION_TIMEOUT: u64 = 60;

/// The callback window the row that mints one configures, in seconds: the shortest whole
/// second, because the row proves the window CLOSES and nothing else turns on its length
/// (`CallbackOptions$TimeoutSeconds` is a whole number of seconds).
const CALLBACK_TIMEOUT_SECONDS: u64 = 1;

/// A .zip deployment package holding `source` as the handler's module.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A durable function running `source`, brought to the state an invocation needs.
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package(source)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `GetDurableExecution` on `arn`. The label is not greedy, so the ARN's slashes are
/// percent-encoded in the path exactly as an SDK encodes them.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// `GetDurableExecutionHistory` on `arn`.
async fn history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// The events a history answer reports.
fn events(answer: &Answer) -> Vec<Value> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// A handler that reports what the event's own `InitialExecutionState` carries: the operations
/// the execution had already taken when this run was handed the event, which for a freshly
/// started execution is the EXECUTION itself.
const INITIAL_STATE_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    state = event["InitialExecutionState"]
    operations = state["Operations"]
    return {
        "types": [operation["Type"] for operation in operations],
        "statuses": [operation["Status"] for operation in operations],
        "ids_are_text": [isinstance(operation["Id"], str) for operation in operations],
        "inputs": [
            operation.get("ExecutionDetails", {}).get("InputPayload") for operation in operations
        ],
        "next_marker": state.get("NextMarker"),
    }
"#;

/// A handler that MINTS a callback without waiting on it, carries the id it was handed, takes
/// other work of the execution, and only then waits for the callback — whose window closes with
/// nothing signalled, which the handler handles.
const CREATE_CALLBACK_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution
from aws_durable_execution_sdk_python.config import CallbackConfig
from aws_durable_execution_sdk_python.exceptions import CallbackTimeoutError


@durable_execution
def lambda_handler(event, context):
    callback = context.create_callback(
        config=CallbackConfig(
            timeout=Duration.from_seconds(event["timeout_seconds"]),
            name="external-work",
        )
    )
    carried = {
        "id_is_text": isinstance(callback.callback_id, str) and len(callback.callback_id) > 0,
        "id_matches_handle": callback.callback_id == callback.id,
    }
    try:
        callback.result()
        carried["waited"] = "signalled"
    except CallbackTimeoutError:
        carried["waited"] = "timed out"
    return carried
"#;

/// A handler that runs a unit of work inside a CHILD CONTEXT, through the context that child is
/// handed.
const CHILD_CONTEXT_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step
def charge(context, amount):
    return {"charged": amount}


@durable_execution
def lambda_handler(event, context):
    def settle(child):
        return child.step(charge(event["amount"]))

    return {"child": context.run_in_child_context(settle, name="billing")}
"#;

/// A handler whose child context RAISES, which the handler catches: the context is recorded as
/// the one that failed, carrying the error it raised.
const FAILING_CHILD_CONTEXT_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    def settle(child):
        raise ValueError(event["detail"])

    try:
        context.run_in_child_context(settle, name="billing")
    except ValueError as error:
        return {"caught": str(error)}
    return {"caught": None}
"#;

/// A handler that drives the CHECKPOINT API itself, with the execution and the token its event
/// handed it — the call the durable-execution SDK makes on a handler's behalf — and reports what
/// the service answered a checkpoint carrying a value past one member's own maximum.
const CHECKPOINT_HANDLER: &str = r#"
import boto3
from botocore.exceptions import ClientError

from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    client = boto3.client("lambda")
    answered = client.checkpoint_durable_execution(
        DurableExecutionArn=event["DurableExecutionArn"],
        CheckpointToken=event["CheckpointToken"],
        Updates=[{"Id": "outside-1", "Type": "STEP", "Action": "START"}],
    )
    refused = None
    try:
        client.checkpoint_durable_execution(
            DurableExecutionArn=event["DurableExecutionArn"],
            CheckpointToken=answered["CheckpointToken"],
            Updates=[
                {
                    "Id": "outside-2",
                    "ParentId": "p" * event["parent_id_width"],
                    "Type": "STEP",
                    "Action": "START",
                }
            ],
        )
    except ClientError as error:
        refused = error.response["Error"]["Code"]
    return {
        "accepted": True,
        "token_rotated": answered["CheckpointToken"] != event["CheckpointToken"],
        "state_reported": "NewExecutionState" in answered,
        "over_wide_parent_id": refused,
    }
"#;

/// One row: the handler, the event it is invoked with, what it must answer and the history its
/// run must leave.
struct SurfaceCase {
    case: &'static str,
    source: &'static str,
    event: fn() -> Value,
    expected: fn() -> Value,
    /// The `EventType` of every event the execution's history must carry, in order — the
    /// `InvocationCompleted` of the invocation that ran the execution to its terminal status
    /// included, because a durable execution outlives the invocations that run it
    /// (`crate::durable_suspended_invocation_completed_event` pins that rule).
    recorded: Vec<&'static str>,
    /// Whether the operations the handler took run INSIDE a child context, which is what their
    /// events' `ParentId` must name.
    nested: bool,
}

/// The rows: one per part of the runtime surface the rules above cover.
fn surface_cases() -> Vec<SurfaceCase> {
    vec![
        SurfaceCase {
            case: "a handler reading the event's own InitialExecutionState",
            source: INITIAL_STATE_HANDLER,
            event: || json!({ "from": "the caller" }),
            expected: || {
                json!({
                    "types": ["EXECUTION"],
                    "statuses": ["STARTED"],
                    "ids_are_text": [true],
                    "inputs": [json!({ "from": "the caller" }).to_string()],
                    "next_marker": Value::Null,
                })
            },
            recorded: vec!["ExecutionStarted", "InvocationCompleted", "ExecutionSucceeded"],
            nested: false,
        },
        SurfaceCase {
            case: "a handler minting a callback and waiting on it afterwards",
            source: CREATE_CALLBACK_HANDLER,
            event: || json!({ "timeout_seconds": CALLBACK_TIMEOUT_SECONDS }),
            expected: || {
                json!({
                    "id_is_text": true,
                    "id_matches_handle": true,
                    "waited": "timed out",
                })
            },
            recorded: vec![
                "ExecutionStarted",
                "CallbackStarted",
                // The invocation that SUSPENDED on the callback ended there, and the one that
                // ran on once its window had closed ended with the execution.
                "InvocationCompleted",
                "CallbackTimedOut",
                "InvocationCompleted",
                "ExecutionSucceeded",
            ],
            nested: false,
        },
        SurfaceCase {
            case: "a handler running a step inside a child context",
            source: CHILD_CONTEXT_HANDLER,
            event: || json!({ "amount": 7 }),
            expected: || json!({ "child": { "charged": 7 } }),
            recorded: vec![
                "ExecutionStarted",
                "ContextStarted",
                "StepStarted",
                "StepSucceeded",
                "ContextSucceeded",
                "InvocationCompleted",
                "ExecutionSucceeded",
            ],
            nested: true,
        },
        SurfaceCase {
            case: "a handler whose child context raises",
            source: FAILING_CHILD_CONTEXT_HANDLER,
            event: || json!({ "detail": "the card was declined" }),
            expected: || json!({ "caught": "the card was declined" }),
            recorded: vec![
                "ExecutionStarted",
                "ContextStarted",
                "ContextFailed",
                "InvocationCompleted",
                "ExecutionSucceeded",
            ],
            nested: false,
        },
        SurfaceCase {
            case: "a handler checkpointing its own execution with the token it was handed",
            source: CHECKPOINT_HANDLER,
            event: || json!({ "parent_id_width": 65 }),
            expected: || {
                json!({
                    "accepted": true,
                    "token_rotated": true,
                    "state_reported": true,
                    // The service's own refusal of a value past a member's declared maximum
                    // reaches the handler's call exactly as it reaches a client's.
                    "over_wide_parent_id": "ValidationException",
                })
            },
            recorded: vec![
                "ExecutionStarted",
                "StepStarted",
                "InvocationCompleted",
                "ExecutionSucceeded",
            ],
            nested: false,
        },
    ]
}

#[tokio::test]
async fn a_handler_written_against_the_whole_runtime_surface_runs_and_records_what_it_did() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in surface_cases().iter().enumerate() {
        let function = format!("durable-surface-{index}");
        create_durable_function(&router, &engine, &function, row.source).await;
        let execution = format!("surface-{index}");
        let invoked = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&(row.event)()).expect("the event serializes"),
            &[(NAME_HEADER, execution.clone())],
        )
        .await;
        assert_eq!(
            (invoked.status, invoked.header("x-amz-function-error")),
            (200, None),
            "case {:?}: the handler must run and return, got {} {}",
            row.case,
            invoked.status,
            String::from_utf8_lossy(&invoked.body)
        );
        assert_eq!(
            invoked.json(),
            (row.expected)(),
            "case {:?}: expected the handler's own value as the answer, got {}",
            row.case,
            String::from_utf8_lossy(&invoked.body)
        );
        let arn = invoked.header(ARN_HEADER).unwrap_or_else(|| {
            panic!(
                "case {:?}: the invocation of a durable function answers its execution's ARN",
                row.case
            )
        });

        // The execution the invocation started reached the status a run that returned leaves
        // it in.
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            (read.status, read.json()["Status"].as_str()),
            (200, Some(SUCCEEDED)),
            "case {:?}: expected the execution to have reached {SUCCEEDED}, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        // …and its history carries exactly what the run DID, one event per thing it did.
        let recorded = events(&history(&router, &arn).await);
        let types: Vec<&str> = recorded
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            types, row.recorded,
            "case {:?}: expected the events the run recorded, got {recorded:?}",
            row.case
        );

        // An operation a CHILD CONTEXT took names that context as its parent, which is what a
        // reader of the history reconstructs the nesting from.
        if row.nested {
            let context_id = recorded
                .iter()
                .find(|event| event["EventType"].as_str() == Some("ContextStarted"))
                .and_then(|event| event["Id"].as_str())
                .unwrap_or_default()
                .to_string();
            assert!(
                !context_id.is_empty(),
                "case {:?}: the child context carries its own operation id, got {recorded:?}",
                row.case
            );
            let parents: Vec<Option<&str>> = recorded
                .iter()
                .filter(|event| {
                    event["EventType"]
                        .as_str()
                        .is_some_and(|kind| kind.starts_with("Step"))
                })
                .map(|event| event["ParentId"].as_str())
                .collect();
            assert!(
                !parents.is_empty()
                    && parents
                        .iter()
                        .all(|parent| *parent == Some(context_id.as_str())),
                "case {:?}: every operation of the child context names it as its parent, got \
                 {parents:?} for {context_id:?}",
                row.case
            );
        }

        // The error a child context FAILED with is the one its work raised, which is what the
        // context's own event reports.
        if row.case.contains("raises") {
            let failed = recorded
                .iter()
                .find(|event| event["EventType"].as_str() == Some("ContextFailed"))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                (
                    failed
                        .pointer("/ContextFailedDetails/Error/Payload/ErrorType")
                        .and_then(Value::as_str),
                    failed
                        .pointer("/ContextFailedDetails/Error/Payload/ErrorMessage")
                        .and_then(Value::as_str),
                ),
                (Some("ValueError"), Some("the card was declined")),
                "case {:?}: expected the error the child context's work raised, got {failed}",
                row.case
            );
        }
    }
}
