// SPDX-License-Identifier: CC0-1.0

//! An end-to-end test of what the execution history records for an INVOCATION that suspends on a
//! callback of its durable execution, over real HTTP requests through the router: `Invoke`,
//! `PauseDurableExecution`, `SendDurableExecutionCallbackSuccess`, `ResumeDurableExecution`,
//! `GetDurableExecution` and `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **a durable execution outlives the invocations that
//! run it — an invocation that ENDS is recorded in the execution's history as the
//! `InvocationCompleted` event the model's `EventType` declares, carrying the invocation's own
//! request id and the span it ran for (`smithy_query(query="shape",
//! shape="InvocationCompletedDetails")`: `RequestId`, `StartTimestamp`, `EndTimestamp`). An
//! invocation ends where its handler suspends waiting for something outside the execution, and
//! again where an invocation runs the execution to its terminal status, so one end is recorded
//! per invocation. A client signalling the callback while the execution is PAUSED records what
//! it signalled and runs no code, so no further invocation is recorded until the resume lets the
//! execution on.**
//!
//! The rows differ along what the rule generalises over: what the suspended invocation is waiting
//! for — a callback a client completes with a result and one it completes with none — and whether
//! the execution is paused while that signal arrives.
//!
//! Nothing here asserts on the wall clock and nothing sleeps for a fixed span: every move the
//! CLOCK owes is waited for by looking again until it has been made, under a generous deadline.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the durable-execution operations are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where the callback operations are bound.
const CALLBACKS_URI: &str = "/2025-12-01/durable-execution-callbacks";

/// The request header `Invoke$DurableExecutionName` is bound to, the header the invocation type
/// travels in, and the response header `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The `ExecutionStatus` values this suite asserts on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const RUNNING: &str = "RUNNING";
/// See [`RUNNING`].
const PAUSED: &str = "PAUSED";
/// See [`RUNNING`].
const SUCCEEDED: &str = "SUCCEEDED";

/// The `EventType` values this suite asserts on
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_CALLBACK_STARTED: &str = "CallbackStarted";
/// See [`EVENT_CALLBACK_STARTED`].
const EVENT_CALLBACK_SUCCEEDED: &str = "CallbackSucceeded";
/// See [`EVENT_CALLBACK_STARTED`].
const EVENT_INVOCATION_COMPLETED: &str = "InvocationCompleted";
/// See [`EVENT_CALLBACK_STARTED`].
const EVENT_EXECUTION_SUCCEEDED: &str = "ExecutionSucceeded";
/// See [`EVENT_CALLBACK_STARTED`].
const EVENT_EXECUTION_RESUMED: &str = "ExecutionResumed";
/// See [`EVENT_CALLBACK_STARTED`].
const EVENT_CONTEXT_SUCCEEDED: &str = "ContextSucceeded";

/// The module the package holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` the function runs under, in seconds: far longer than
/// anything here, so no row is ended by it.
const EXECUTION_TIMEOUT: u64 = 900;

/// How long a poll may look for a move the clock owes before the test gives up: generous against
/// the spans those moves are owed after, so a loaded host still reaches them. Nothing is asserted
/// about how long any of them really took.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The handler: it waits for something OUTSIDE the execution, and answers what arrived.
const WAITS_FOR_A_CALLBACK: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


def hand_the_id_out(callback_id, context=None):
    """The handler's own way of sending the minted id to the external system."""
    return None


@durable_execution
def lambda_handler(event, context):
    sent = context.wait_for_callback(hand_the_id_out, name="await-the-charge")
    return {"got": sent}
"#;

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

/// A `DurableExecutionArn` in a path label that is not greedy: its slashes are percent-encoded
/// exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// `GetDurableExecution` on `arn`.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// One lifecycle move, asked of the execution `arn` addresses.
async fn lifecycle_call(router: &MultiServiceRouter, arn: &str, operation: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/{operation}", in_path(arn)),
        &json!({}),
    )
    .await
}

/// Every event the history of `arn` reports, in order.
async fn events(router: &MultiServiceRouter, arn: &str) -> Vec<Value> {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/history", in_path(arn)),
        &Value::Null,
    )
    .await
    .json()
    .get("Events")
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_default()
}

/// The `EventType` of every event, for a failing assertion to report.
fn event_types(recorded: &[Value]) -> Vec<String> {
    recorded
        .iter()
        .filter_map(|event| event["EventType"].as_str().map(str::to_string))
        .collect()
}

/// How many events of type `wanted` the history carries.
fn count_of(recorded: &[Value], wanted: &str) -> usize {
    recorded
        .iter()
        .filter(|event| event["EventType"].as_str() == Some(wanted))
        .count()
}

/// Look at the execution `arn` addresses until `wanted` is the `Status` it reports, and answer
/// that reading.
async fn wait_for_status(
    router: &MultiServiceRouter,
    arn: &str,
    wanted: &str,
    case: &str,
) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = get_execution(router, arn).await;
        if read.string("Status").as_deref() == Some(wanted) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never reported {wanted}: {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the history of `arn` until it carries an event of type `wanted`, and answer the whole
/// history as it read then.
async fn wait_for_event(
    router: &MultiServiceRouter,
    arn: &str,
    wanted: &str,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let recorded = events(router, arn).await;
        if count_of(&recorded, wanted) > 0 {
            return recorded;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the history never carried {wanted}, got {:?}",
            event_types(&recorded)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: what the client signals the callback the suspended invocation waits on with.
struct SuspendedRow {
    case: &'static str,
    /// The body the client sends as the callback's `Result`.
    sent: &'static str,
    /// The value the resumed handler must answer, once it is handed what arrived.
    answered: &'static str,
}

/// The rows: a completion carrying a result, and one carrying none.
fn suspended_rows() -> Vec<SuspendedRow> {
    vec![
        SuspendedRow {
            case: "a callback completed with a result while the execution is paused",
            sent: r#"{"charged": 1250}"#,
            answered: r#"{"got": "{\"charged\": 1250}"}"#,
        },
        SuspendedRow {
            case: "a callback completed with no result at all while the execution is paused",
            sent: "",
            answered: r#"{"got": null}"#,
        },
    ]
}

/// RULE: the invocation that suspends on a callback ends, and the execution's history records its
/// `InvocationCompleted`; a callback completed while the execution is paused runs no code, and
/// only the resume lets a further invocation deliver what arrived.
#[tokio::test]
async fn a_suspended_invocation_is_recorded_as_completed() {
    for (index, row) in suspended_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-suspended-invocation";
        let created = create_function(
            &router,
            &json!({
                "FunctionName": function,
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": HANDLER,
                "Timeout": 60,
                "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
                "Code": { "ZipFile": zip_file(&package(WAITS_FOR_A_CALLBACK)) },
            }),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: CreateFunction must answer 201, got {} {}",
            row.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        make_activation_due(&engine);

        // The execution is started by an invocation NOBODY waits for, which is how a client that
        // drives a callback of one works.
        let started = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({})).expect("the event serializes"),
            &[
                (INVOCATION_TYPE_HEADER, "Event".to_string()),
                (NAME_HEADER, format!("suspended-{index}")),
            ],
        )
        .await;
        assert_eq!(
            started.status,
            202,
            "case {:?}: an asynchronous Invoke must be accepted, got {} {}",
            row.case,
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let arn = started
            .header(ARN_HEADER)
            .expect("the invocation of a durable function answers its execution's ARN");
        wait_for_status(&router, &arn, RUNNING, row.case).await;

        // The handler has minted the callback it waits for, so the invocation running it has
        // suspended…
        let recorded = wait_for_event(&router, &arn, EVENT_CALLBACK_STARTED, row.case).await;
        let callback_id = recorded
            .iter()
            .find(|event| event["EventType"].as_str() == Some(EVENT_CALLBACK_STARTED))
            .and_then(|event| event["CallbackStartedDetails"]["CallbackId"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the started callback must carry the id a client signals it by, \
                     got {recorded:?}",
                    row.case
                )
            });
        // …which the history records as that invocation's own end.
        let suspended = wait_for_event(&router, &arn, EVENT_INVOCATION_COMPLETED, row.case).await;
        let completed = suspended
            .iter()
            .find(|event| event["EventType"].as_str() == Some(EVENT_INVOCATION_COMPLETED))
            .cloned()
            .unwrap_or_default();
        let details = &completed["InvocationCompletedDetails"];
        assert!(
            details["RequestId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {:?}: expected the suspended invocation's own request id, got {completed}",
            row.case
        );
        assert!(
            details["StartTimestamp"].as_f64().is_some()
                && details["EndTimestamp"].as_f64().is_some(),
            "case {:?}: expected the span the invocation ran for, got {completed}",
            row.case
        );
        assert_eq!(
            count_of(&suspended, EVENT_INVOCATION_COMPLETED),
            1,
            "case {:?}: expected exactly one invocation to have ended, got {:?}",
            row.case,
            event_types(&suspended)
        );

        let paused = lifecycle_call(&router, &arn, "pause").await;
        assert_eq!(
            paused.status,
            202,
            "case {:?}: the pause must be accepted, got {} {}",
            row.case,
            paused.status,
            String::from_utf8_lossy(&paused.body)
        );
        wait_for_status(&router, &arn, PAUSED, row.case).await;

        // A client completes the callback while the execution is PAUSED: what it sent is
        // recorded, and no code of the handler runs on it.
        let signalled = send(
            &router,
            "POST",
            &format!("{CALLBACKS_URI}/{callback_id}/succeed"),
            "application/json",
            row.sent.as_bytes().to_vec(),
            &[],
        )
        .await;
        assert_eq!(
            signalled.status,
            200,
            "case {:?}: the signal must be accepted, got {} {}",
            row.case,
            signalled.status,
            String::from_utf8_lossy(&signalled.body)
        );
        let while_paused = wait_for_event(&router, &arn, EVENT_CALLBACK_SUCCEEDED, row.case).await;
        assert_eq!(
            (
                count_of(&while_paused, EVENT_INVOCATION_COMPLETED),
                count_of(&while_paused, EVENT_CONTEXT_SUCCEEDED),
                count_of(&while_paused, EVENT_EXECUTION_SUCCEEDED),
            ),
            (1, 0, 0),
            "case {:?}: no code may run on the callback while the execution is paused, got {:?}",
            row.case,
            event_types(&while_paused)
        );

        // …and the resume is what lets a further invocation deliver the held result.
        let resumed = lifecycle_call(&router, &arn, "resume").await;
        assert_eq!(
            resumed.status,
            202,
            "case {:?}: the resume must be accepted, got {} {}",
            row.case,
            resumed.status,
            String::from_utf8_lossy(&resumed.body)
        );
        let settled = wait_for_status(&router, &arn, SUCCEEDED, row.case).await;
        assert_eq!(
            settled.string("Result").as_deref(),
            Some(row.answered),
            "case {:?}: expected the handler's own value, got {}",
            row.case,
            String::from_utf8_lossy(&settled.body)
        );
        // That further invocation ENDED too, so the history records its end as well — after the
        // resume that let it run, and beside what the execution came to.
        let whole = events(&router, &arn).await;
        let recorded_types = event_types(&whole);
        let after_the_resume: Vec<String> = recorded_types
            .iter()
            .skip_while(|event| *event != EVENT_EXECUTION_RESUMED)
            .cloned()
            .collect();
        assert!(
            after_the_resume
                .iter()
                .any(|event| event == EVENT_INVOCATION_COMPLETED)
                && after_the_resume
                    .iter()
                    .any(|event| event == EVENT_EXECUTION_SUCCEEDED),
            "case {:?}: the held result must be delivered by an invocation after the resume, \
             got {recorded_types:?}",
            row.case
        );
        assert_eq!(
            count_of(&whole, EVENT_INVOCATION_COMPLETED),
            2,
            "case {:?}: expected one end per invocation — the suspended one and the one that \
             finished the execution — got {recorded_types:?}",
            row.case
        );
    }
}
