// SPDX-License-Identifier: CC0-1.0

//! What a STEP's result looks like in a durable execution's history.
//!
//! THE RULE: a step's checkpointed value is carried in the durable-execution SDK's TYPED value
//! when the value is COMPOSITE — a node `{"t": <tag naming the value's type>, "v": <value>}`,
//! whose value is the member-name-to-typed-value object of a map or the list of typed elements
//! of a sequence, with every value inside it carried the same way — so a client reading a step
//! checkpoint recovers the type of each member instead of guessing it from the JSON the
//! container flattened to. A SCALAR step result is carried as the plain JSON it is, whose own
//! form already states the type it has. The EXECUTION's own result is never typed: it is the
//! JSON the handler returned, so one history carries the handler's answer plainly beside its
//! step's typed checkpoint.
//!
//! The rows differ along what the rule generalises over: the KIND of value the step returns —
//! a map of a whole number and text, the same map with text where that one has a number, a map
//! nesting a map and a sequence, a map of a fractional number, a truth value and nothing, a
//! sequence of mixed scalars, and then the scalars themselves (text, a whole number, a number
//! with a fraction, a truth value and nothing at all). Two rows differ only in the TYPES inside
//! one map, which is what the tag tells apart.
//!
//! Every row RUNS the handler: the payload under test is the one the runtime's own durable SDK
//! checkpointed while the step ran, read back over the wire through
//! `GetDurableExecutionHistory`, and each row asserts the recorded payload itself, that
//! UNWRAPPING it the way a client dispatching on the tag does gives back the value the step
//! returned, and that the SAME history's `ExecutionSucceeded` result is the plain JSON the
//! handler answered.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_completion::{
    created_key, read_history, result_payload, router_with_key_service, wait_until_active,
    DURABLE_EXECUTION_ARN_HEADER,
};
use crate::function_lifecycle::{create_function, send, Answer, ROLE};
use crate::synchronous_invoke_run::package;

/// The `EventType` a step that succeeded is recorded under (`smithy_query(query="shape",
/// shape="EventType")`).
const STEP_SUCCEEDED: &str = "StepSucceeded";

/// The request header `Invoke$DurableExecutionName` is bound to.
const EXECUTION_NAME_HEADER: &str = "x-amz-durable-execution-name";

/// The runtime the handler below runs on: a managed Python runtime, which is what supplies the
/// durable-execution programming model on a handler's import path.
const DURABLE_RUNTIME: &str = "python3.13";

/// The member of a typed value naming the TYPE the value has.
const TAG: &str = "t";

/// The member of a typed value carrying the value itself.
const VALUE: &str = "v";

/// A handler whose one step returns whatever the event carries, so the result checkpointed for
/// the step is a value this suite chose and the handler's own answer proves the step produced
/// it.
const ECHO_STEP_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step
def echo(context, value):
    return value


@durable_execution
def lambda_handler(event, context):
    return {"got": context.step(echo(event["value"]))}
"#;

/// One row: the value the step returns, and the payload its checkpoint must carry for it.
struct Returned {
    /// What makes this row its own case.
    case: &'static str,
    /// The value the step returns.
    value: Value,
    /// The JSON the step's recorded result payload must parse to: the typed value for a
    /// composite, the value itself for a scalar.
    recorded: Value,
}

/// RULE: a composite step result is checkpointed as the durable SDK's typed value, typed all
/// the way down; a scalar step result is checkpointed as its plain JSON; the execution's own
/// result stays the plain JSON the handler returned.
#[tokio::test]
async fn a_composite_step_result_is_checkpointed_as_a_typed_value() {
    let rows = [
        Returned {
            case: "a map of a whole number and text",
            value: json!({ "charged": 7, "note": "ok" }),
            recorded: json!({
                "t": "m",
                "v": { "charged": { "t": "i", "v": 7 }, "note": { "t": "s", "v": "ok" } },
            }),
        },
        Returned {
            case: "a map whose values are text where the row above has numbers",
            value: json!({ "charged": "7", "note": "ok" }),
            recorded: json!({
                "t": "m",
                "v": { "charged": { "t": "s", "v": "7" }, "note": { "t": "s", "v": "ok" } },
            }),
        },
        Returned {
            case: "a map nesting a map and a sequence",
            value: json!({ "outer": { "inner": [1, 2] } }),
            recorded: json!({
                "t": "m",
                "v": {
                    "outer": {
                        "t": "m",
                        "v": {
                            "inner": {
                                "t": "l",
                                "v": [{ "t": "i", "v": 1 }, { "t": "i", "v": 2 }],
                            },
                        },
                    },
                },
            }),
        },
        Returned {
            case: "a map of a fractional number, a truth value and nothing",
            value: json!({ "ratio": 1.5, "ok": true, "missing": Value::Null }),
            recorded: json!({
                "t": "m",
                "v": {
                    "ratio": { "t": "d", "v": 1.5 },
                    "ok": { "t": "b", "v": true },
                    "missing": { "t": "n", "v": Value::Null },
                },
            }),
        },
        Returned {
            case: "a sequence of mixed scalars",
            value: json!([1, "two", false]),
            recorded: json!({
                "t": "l",
                "v": [
                    { "t": "i", "v": 1 },
                    { "t": "s", "v": "two" },
                    { "t": "b", "v": false },
                ],
            }),
        },
        Returned {
            case: "text",
            value: json!("hello"),
            recorded: json!("hello"),
        },
        Returned {
            case: "a whole number",
            value: json!(7),
            recorded: json!(7),
        },
        Returned {
            case: "a number with a fraction",
            value: json!(1.5),
            recorded: json!(1.5),
        },
        Returned {
            case: "a boolean",
            value: json!(true),
            recorded: json!(true),
        },
        Returned {
            case: "nothing at all",
            value: Value::Null,
            recorded: Value::Null,
        },
    ];

    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_key_service(&engine);
    let key_arn = created_key(&router).await;
    let name = "durable-step-result";
    create_echo_function(&router, name, &key_arn).await;
    wait_until_active(&engine, &router, "the step-result function", name, "$LATEST").await;

    for (index, row) in rows.iter().enumerate() {
        let execution = format!("exec-step-result-{index}");
        let invoked = invoke_durable_with(&router, name, &execution, &row.value).await;
        assert_eq!(
            invoked.status,
            200,
            "case {:?}: expected 200 from Invoke, got {} {}",
            row.case,
            invoked.status,
            String::from_utf8_lossy(&invoked.body)
        );
        assert_eq!(
            invoked.json(),
            json!({ "got": row.value }),
            "case {:?}: expected the handler to answer the value its step returned, got {}",
            row.case,
            String::from_utf8_lossy(&invoked.body)
        );
        let arn = invoked
            .header(DURABLE_EXECUTION_ARN_HEADER)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the invocation of a durable function must answer an execution \
                     ARN",
                    row.case
                )
            });

        let history = read_history(&router, &arn, "?IncludeExecutionData=true").await;
        assert_eq!(
            history.status,
            200,
            "case {:?}: expected 200 from GetDurableExecutionHistory, got {} {}",
            row.case,
            history.status,
            String::from_utf8_lossy(&history.body)
        );
        let reported = history.json();
        let payload = step_result_payload(&reported).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a {STEP_SUCCEEDED} event carrying its result, got \
                 {reported}",
                row.case
            )
        });
        let decoded: Value = serde_json::from_str(&payload).unwrap_or_else(|error| {
            panic!(
                "case {:?}: expected the payload to be JSON, got {payload:?} ({error})",
                row.case
            )
        });
        assert_eq!(
            decoded, row.recorded,
            "case {:?}: expected the step's recorded result to be {:?}, got {decoded:?} from \
             {payload:?}",
            row.case, row.recorded
        );
        // The round trip a client makes: dispatching on the tag gives back exactly the value
        // the step returned, whichever kind of value that is.
        let unwrapped = untyped(&decoded, row.case);
        assert_eq!(
            unwrapped, row.value,
            "case {:?}: expected unwrapping {decoded:?} to give the step's own value {:?}, got \
             {unwrapped:?}",
            row.case, row.value
        );
        // The SAME history's execution result: the handler's own JSON, carried plainly, so one
        // history's two results are the step's typed checkpoint beside the execution's value.
        let execution_result = result_payload(&reported).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the execution's own result in the history, got {reported}",
                row.case
            )
        });
        assert_eq!(
            execution_result,
            json!({ "got": row.value }),
            "case {:?}: expected the execution's recorded result to be the handler's own JSON, \
             got {execution_result:?}",
            row.case
        );
    }
}

/// The value a recorded step payload carries, as a client that dispatches on the type tag reads
/// it: a typed node is unwrapped, with a map's members and a sequence's elements unwrapped in
/// turn, and a plain value is the value itself.
fn untyped(node: &Value, case: &str) -> Value {
    let Some(tagged) = node.as_object().filter(|object| object.contains_key(TAG)) else {
        return node.clone();
    };
    let tag = tagged
        .get(TAG)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a type tag names a type, got {node}"));
    let held = tagged
        .get(VALUE)
        .unwrap_or_else(|| panic!("case {case:?}: a typed value carries its value, got {node}"));
    match tag {
        "m" => {
            let members = held.as_object().unwrap_or_else(|| {
                panic!("case {case:?}: a typed map carries its members, got {node}")
            });
            let mut unwrapped = Map::new();
            for (member, value) in members {
                unwrapped.insert(member.clone(), untyped(value, case));
            }
            Value::Object(unwrapped)
        }
        "l" => {
            let elements = held.as_array().unwrap_or_else(|| {
                panic!("case {case:?}: a typed sequence carries its elements, got {node}")
            });
            Value::Array(elements.iter().map(|value| untyped(value, case)).collect())
        }
        _ => held.clone(),
    }
}

/// The `Result.Payload` of the first `StepSucceeded` event a history reports, or `None` when
/// it reports none.
fn step_result_payload(history: &Value) -> Option<String> {
    history
        .get("Events")?
        .as_array()?
        .iter()
        .find(|event| event.get("EventType").and_then(Value::as_str) == Some(STEP_SUCCEEDED))?
        .pointer("/StepSucceededDetails/Result/Payload")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `Invoke` on the function, SYNCHRONOUSLY, carrying `value` as the event's own value and
/// naming the durable execution it starts.
///
/// The shared durable-invocation helper of this target sends the event its own suite owns, so
/// a suite that chooses the event sends the call itself — the same request either way.
async fn invoke_durable_with(
    router: &MultiServiceRouter,
    name: &str,
    execution: &str,
    value: &Value,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        "application/json",
        serde_json::to_vec(&json!({ "value": value })).expect("the event serializes"),
        &[
            ("x-amz-invocation-type", "RequestResponse".to_string()),
            (EXECUTION_NAME_HEADER, execution.to_string()),
        ],
    )
    .await
}

/// A durable function on `name` running [`ECHO_STEP_HANDLER`], its payload data encrypted
/// under `key_arn`.
async fn create_echo_function(router: &MultiServiceRouter, name: &str, key_arn: &str) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": DURABLE_RUNTIME,
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 30,
            "DurableConfig": { "KMSKeyArn": key_arn, "ExecutionTimeout": 900 },
            "Code": { "ZipFile": base64_of(&package(ECHO_STEP_HANDLER)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup {name:?}: expected 201 from CreateFunction, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
}

/// The deployment archive as `Code$ZipFile` carries it.
fn base64_of(bytes: &[u8]) -> Value {
    use base64::Engine as _;
    json!(base64::engine::general_purpose::STANDARD.encode(bytes))
}
