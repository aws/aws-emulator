// SPDX-License-Identifier: CC0-1.0

//! An end-to-end test of the REPLAY a further invocation of a durable function makes, over real
//! HTTP requests through the router: `Invoke`, `GetDurableExecution` and
//! `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **a durable execution outlives the invocations that
//! run it, so an invocation is handed the state it BEGINS FROM — `InitialExecutionState`, the
//! same `Operations` every read of the execution's state reports
//! (`smithy_query(query="operation", operation="GetDurableExecutionState")`) — and every
//! operation in it that has reached a terminal status is answered from that record rather than
//! taken a second time: a step returns the result it was checkpointed with and its work does not
//! run, and a wait that already elapsed does not wait again. The execution carries on at the
//! first operation the state does not hold, and the operations it takes there are the only ones
//! its history grows by.**
//!
//! The rows differ along what the rule generalises over: which operations the state the run
//! begins from already holds (none, the first step, both steps) and therefore where the handler
//! carries on — and what each step's RESULT is, because the result a replayed step answers is the
//! one the record carries and not the one its work would produce now.
//!
//! The state is handed over the way the service hands it to a continuation: on the event, under
//! the member a run reads it from (`crate::state::durable_run::durable_handler_event` keeps a
//! member the caller's own payload already states, so a caller can hand a run the state it begins
//! from). Each step's WORK reports itself by appending to a table in Amazon DynamoDB on the same
//! engine, so "the work did not run" is read out of the service that owns that state rather than
//! from the handler's own word for it.
//!
//! Nothing here sleeps and nothing asserts on the wall clock: every execution is read again until
//! it reports a terminal status, under a generous deadline.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, send, zip_file, Answer, ROLE,
};
// The DynamoDB wire of this test target: the one call helper and the one table fixture every
// suite that reads a handler's own DynamoDB write back uses, with the key attribute those
// tables are keyed by.
use crate::kinesis_event_source_handler_writes_dynamodb::{dynamodb, given_table, KEY_ATTRIBUTE};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the durable-execution operations are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The `ExecutionStatus` a run that returned leaves the execution in.
const SUCCEEDED: &str = "SUCCEEDED";

/// The `EventType` values this suite counts
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_STEP_STARTED: &str = "StepStarted";
/// See [`EVENT_STEP_STARTED`].
const EVENT_STEP_SUCCEEDED: &str = "StepSucceeded";

/// The module the package holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long a poll may look for a terminal status before the test gives up: generous, because it
/// bounds nothing this suite asserts.
const POLL_DEADLINE: Duration = Duration::from_secs(90);
/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The table each step's work appends itself to, and the attribute it counts in.
const TABLE: &str = "durable-replay-work";
/// See [`TABLE`].
const RUNS_ATTRIBUTE: &str = "Runs";

/// Lambda and Amazon DynamoDB over ONE shared engine, as `core/router/src/lib.rs` mounts them:
/// each step's own SDK call is dispatched back into this router, so the counter a row reads is
/// the counter its step wrote.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(engine)),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(engine)),
    );
    router
}

/// The handler: two steps and a wait between them, each step counting its own RUN in DynamoDB.
const TWO_STEPS_AND_A_WAIT: &str = r#"
import boto3

from aws_durable_execution_sdk_python import Duration, durable_execution, durable_step

COUNTERS = boto3.client("dynamodb")


@durable_step
def work(context, table, key, runs_attribute, step_id):
    """Count this run of the step's work, and answer what it produced NOW."""
    counted = COUNTERS.update_item(
        TableName=table,
        Key={key: {"S": step_id}},
        UpdateExpression="ADD %s :one" % (runs_attribute,),
        ExpressionAttributeValues={":one": {"N": "1"}},
        ReturnValues="UPDATED_NEW",
    )
    return {"ran": step_id, "runs": int(counted["Attributes"][runs_attribute]["N"])}


@durable_execution
def lambda_handler(event, context):
    first = context.step(
        work(event["table"], event["key"], event["runs_attribute"], event["first"]),
        name="first",
    )
    context.wait(Duration.from_seconds(0), name="between")
    second = context.step(
        work(event["table"], event["key"], event["runs_attribute"], event["second"]),
        name="second",
    )
    return {"first": first, "second": second}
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

/// A `DurableExecutionArn` in a path label that is not greedy.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// `GetDurableExecution` on `arn`, read again until it reports a terminal status.
async fn polled_to_terminal(router: &MultiServiceRouter, arn: &str, case: &str) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = json_call(
            router,
            "GET",
            &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
            &Value::Null,
        )
        .await;
        let status = read.string("Status").unwrap_or_default();
        if !matches!(status.as_str(), "RUNNING" | "PAUSING" | "PAUSED") {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never left {status:?}: {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// How many events of type `wanted` the history of `arn` carries.
async fn event_count(router: &MultiServiceRouter, arn: &str, wanted: &str) -> usize {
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
    .map(|events| {
        events
            .iter()
            .filter(|event| event["EventType"].as_str() == Some(wanted))
            .count()
    })
    .unwrap_or_default()
}

/// How many times the work of `step_id` really ran, read out of the table it counted itself in.
async fn runs_counted(router: &MultiServiceRouter, case: &str, step_id: &str) -> i64 {
    dynamodb(
        router,
        case,
        "GetItem",
        &json!({
            "TableName": TABLE,
            "Key": { KEY_ATTRIBUTE: { "S": step_id } },
            "ConsistentRead": true,
        }),
    )
    .await
    .pointer(&format!("/Item/{RUNS_ATTRIBUTE}/N"))
    .and_then(Value::as_str)
    .and_then(|counted| counted.parse::<i64>().ok())
    .unwrap_or_default()
}

/// The `Operation` a step that already SUCCEEDED is reported as, under the model's own member
/// names — the shape a run is handed the state it begins from in.
fn succeeded_step(id: &str, result: &Value) -> Value {
    json!({
        "Id": id,
        "Type": "STEP",
        "Status": "SUCCEEDED",
        "StartTimestamp": 1.0,
        "EndTimestamp": 2.0,
        "StepDetails": { "Attempt": 1, "Result": result.to_string() },
    })
}

/// The `Operation` a wait that already elapsed is reported as; see [`succeeded_step`].
fn succeeded_wait(id: &str) -> Value {
    json!({
        "Id": id,
        "Type": "WAIT",
        "Status": "SUCCEEDED",
        "StartTimestamp": 1.0,
        "EndTimestamp": 2.0,
    })
}

/// RULE: an invocation handed the operations its execution has already taken resumes PAST them —
/// a step answers its recorded result without running its work again, a wait that elapsed does not
/// wait again — and carries on at the first operation the state does not hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invocation_replays_the_operations_its_execution_has_taken() {
    // (case, the operations the run is handed, how many times each step's work must have run)
    let rows: Vec<(&str, Vec<Value>, i64, i64)> = vec![
        ("no operation taken yet, so the handler runs both steps", Vec::new(), 1, 1),
        (
            "the first step already taken, so only the second runs",
            vec![succeeded_step("step-1", &json!({ "ran": "replayed", "runs": 7 }))],
            0,
            1,
        ),
        (
            "both steps and the wait already taken, so neither runs",
            vec![
                succeeded_step("step-1", &json!({ "ran": "replayed", "runs": 7 })),
                succeeded_wait("wait-1"),
                succeeded_step("step-2", &json!({ "ran": "replayed-too", "runs": 8 })),
            ],
            0,
            0,
        ),
    ];

    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_table(&router, "the counter table each step's work appends to", TABLE).await;
    let function = "durable-replayed";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 60,
            "DurableConfig": { "ExecutionTimeout": 900 },
            "Code": { "ZipFile": zip_file(&package(TWO_STEPS_AND_A_WAIT)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    for (index, (case, operations, first_runs, second_runs)) in rows.iter().enumerate() {
        let first_step = format!("first-{index}");
        let second_step = format!("second-{index}");
        let event = json!({
            "table": TABLE,
            "key": KEY_ATTRIBUTE,
            "runs_attribute": RUNS_ATTRIBUTE,
            "first": first_step,
            "second": second_step,
            // The state the run BEGINS FROM, as the service hands it to an invocation that
            // continues an execution.
            "InitialExecutionState": { "Operations": operations, "NextMarker": Value::Null },
        });
        let invoked = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&event).expect("the event serializes"),
            &[(NAME_HEADER, format!("replayed-{index}"))],
        )
        .await;
        assert_eq!(
            (invoked.status, invoked.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the handler must run and return, got {} {}",
            invoked.status,
            String::from_utf8_lossy(&invoked.body)
        );
        let arn = invoked
            .header(ARN_HEADER)
            .unwrap_or_else(|| panic!("case {case:?}: the invocation must answer an execution ARN"));
        let settled = polled_to_terminal(&router, &arn, case).await;
        assert_eq!(
            settled.string("Status"),
            Some(SUCCEEDED.to_string()),
            "case {case:?}: expected the handler's own outcome, got {}",
            String::from_utf8_lossy(&settled.body)
        );

        // The WORK of a replayed step did not run again: what the table counted is the service's
        // own state, not the handler's word for it.
        assert_eq!(
            (
                runs_counted(&router, case, &first_step).await,
                runs_counted(&router, case, &second_step).await,
            ),
            (*first_runs, *second_runs),
            "case {case:?}: expected the steps' work to have run {first_runs} and \
             {second_runs} time(s)"
        );
        // …and a replayed step answered the result the RECORD carries rather than the one its
        // work would produce now, so the handler's own value names what the replay handed it.
        let answered = invoked.json();
        let expected_first = match first_runs {
            0 => json!({ "ran": "replayed", "runs": 7 }),
            _ => json!({ "ran": first_step, "runs": 1 }),
        };
        let expected_second = match second_runs {
            0 => json!({ "ran": "replayed-too", "runs": 8 }),
            _ => json!({ "ran": second_step, "runs": 1 }),
        };
        assert_eq!(
            answered,
            json!({ "first": expected_first, "second": expected_second }),
            "case {case:?}: expected the replayed results, got {answered}"
        );
        // The history grew only by the operations this invocation really took: a replayed step
        // is checkpointed by nothing, because nothing of it happened again.
        assert_eq!(
            (
                event_count(&router, &arn, EVENT_STEP_STARTED).await,
                event_count(&router, &arn, EVENT_STEP_SUCCEEDED).await,
            ),
            (
                usize::try_from(first_runs + second_runs).unwrap_or_default(),
                usize::try_from(first_runs + second_runs).unwrap_or_default(),
            ),
            "case {case:?}: expected one checkpoint pair per step really taken"
        );
    }
}
