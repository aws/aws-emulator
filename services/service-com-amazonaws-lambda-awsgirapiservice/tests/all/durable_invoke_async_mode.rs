// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for which invocation entry point a DURABLE function is invoked through:
//! `InvokeAsync` (`POST /2014-11-13/functions/{FunctionName}/invoke-async`) and `Invoke`
//! (`POST /2015-03-31/functions/{FunctionName}/invocations`) over real HTTP requests through
//! the router.
//!
//! The RULE asserted over the table below: `InvokeAsync` is the `@deprecated` entry point whose
//! own documentation says "for asynchronous function invocation, use `Invoke`", and it carries
//! nothing a durable invocation is made with — no `InvocationType`, no `DurableExecutionName`
//! naming the execution it would start, and no header for the `DurableExecutionArn` the start
//! answers. So a durable function is not invoked that way at all: the request is refused with the
//! modelled `InvalidRequestContentException` carrying AWS's own sentence for that refusal, and it
//! queues no event and starts no execution. Every function that is not durable takes the
//! deprecated entry point exactly as it always did.
//!
//! The rows differ along what the rule generalises over: whether the addressed function is
//! durable, how its name is spelled on the path (a bare name and the unqualified ARN), and what
//! the request body carries.

use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, make_activation_due, package_bytes, router_on, send, zip_file, Answer, ACCOUNT,
    REGION, ROLE,
};

/// Where `InvokeAsync` is bound.
const INVOKE_ASYNC_URI: &str = "/2014-11-13/functions";

/// Where `Invoke` is bound.
const INVOKE_URI: &str = "/2015-03-31/functions";

/// The request header `Invoke$InvocationType` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";
/// See [`INVOCATION_TYPE_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The status the modelled `InvalidRequestContentException` is bound to (HTTP 400).
const REFUSED_STATUS: u16 = 400;
/// Its wire error code.
const INVALID_REQUEST_CONTENT: &str = "InvalidRequestContentException";
/// The whole sentence AWS refuses a durable function's `InvokeAsync` with: fixed text, naming
/// the entry point and the kind of function it cannot invoke and nothing of the request.
const REFUSAL_MESSAGE: &str = "You cannot invoke a durable function using InvokeAsync.";

/// The status `InvokeAsync` answers an accepted event ("a success response (202 Accepted)
/// indicates that the request is queued for invocation").
const QUEUED: u16 = 202;

/// Create the function `name`, durable or not, and bring it to the state an invocation needs.
async fn create_invokable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    durable: bool,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.13",
        "Handler": "lambda_function.lambda_handler",
        "Timeout": 60,
        "Code": { "ZipFile": zip_file(&package_bytes(512)) },
    });
    if durable {
        body["DurableConfig"] = json!({ "ExecutionTimeout": 3_600 });
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `InvokeAsync` on a function reference, carrying `args` as the whole request body.
async fn invoke_async(router: &MultiServiceRouter, reference: &str, args: &[u8]) -> Answer {
    send(
        router,
        "POST",
        &format!("{INVOKE_ASYNC_URI}/{reference}/invoke-async"),
        "application/json",
        args.to_vec(),
        &[],
    )
    .await
}

/// How many asynchronous invocations the function `name` holds queued — what an accepted event
/// performs, read through the service's own state because Lambda exposes no operation that
/// reports the queue.
fn queued_invocations(engine: &Arc<engine::InMemoryEngine>, name: &str) -> usize {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let store = state.lock();
    store
        .functions
        .get(name)
        .map_or(0, |record| record.async_invocations.len())
}

/// How many durable executions the function `name` holds.
fn durable_executions(engine: &Arc<engine::InMemoryEngine>, name: &str) -> usize {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let store = state.lock();
    store
        .functions
        .get(name)
        .map_or(0, |record| record.durable_executions.len())
}

/// One row: the function the request addresses, how its name is spelled, and what it carries.
struct EntryPointRow {
    case: &'static str,
    /// Whether the addressed function is configured for durable execution.
    durable: bool,
    /// Whether the path spells the function's unqualified ARN rather than its bare name.
    by_arn: bool,
    /// The request body, which is the whole `InvokeArgs` payload.
    args: &'static str,
}

/// The rows: a durable function addressed by name and by ARN, with and without an event body,
/// and a function that is not durable addressed the same ways.
fn entry_point_rows() -> Vec<EntryPointRow> {
    vec![
        EntryPointRow {
            case: "a durable function, by name, with a JSON event",
            durable: true,
            by_arn: false,
            args: r#"{"order":"A-1"}"#,
        },
        EntryPointRow {
            case: "a durable function, by its unqualified ARN, with a JSON event",
            durable: true,
            by_arn: true,
            args: r#"{"order":"A-2"}"#,
        },
        EntryPointRow {
            case: "a durable function, by name, with no event at all",
            durable: true,
            by_arn: false,
            args: "",
        },
        EntryPointRow {
            case: "a function that is not durable, by name, with a JSON event",
            durable: false,
            by_arn: false,
            args: r#"{"order":"B-1"}"#,
        },
        EntryPointRow {
            case: "a function that is not durable, by its unqualified ARN, with no event",
            durable: false,
            by_arn: true,
            args: "",
        },
    ]
}

/// RULE: the deprecated `InvokeAsync` entry point supports no invocation of a durable function —
/// such a request is refused and queues nothing — and queues the event of every other function.
#[tokio::test]
async fn a_durable_function_is_not_invoked_through_invoke_async() {
    for (index, row) in entry_point_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("invoke-async-mode-{index}");
        create_invokable_function(&router, &engine, &function, row.durable).await;
        let reference = if row.by_arn {
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}")
        } else {
            function.clone()
        };

        let answered = invoke_async(&router, &reference, row.args.as_bytes()).await;
        if row.durable {
            assert_eq!(
                answered.status,
                REFUSED_STATUS,
                "case {:?}: expected the invocation to be refused {REFUSED_STATUS}, \
                 got {} {}",
                row.case,
                answered.status,
                String::from_utf8_lossy(&answered.body)
            );
            assert!(
                answered.error_code().contains(INVALID_REQUEST_CONTENT),
                "case {:?}: expected the modelled {INVALID_REQUEST_CONTENT}, got {:?}",
                row.case,
                answered.error_code()
            );
            assert_eq!(
                answered.string("message").or_else(|| answered.string("Message")),
                Some(REFUSAL_MESSAGE.to_string()),
                "case {:?}: expected AWS's own sentence for the refusal, got {}",
                row.case,
                String::from_utf8_lossy(&answered.body)
            );
            // A refused invocation performs NOTHING: no event is queued for the function and no
            // durable execution is registered for a run that never happens.
            assert_eq!(
                (
                    queued_invocations(&engine, &function),
                    durable_executions(&engine, &function),
                ),
                (0, 0),
                "case {:?}: a refused invocation must queue nothing and start nothing",
                row.case
            );
        } else {
            assert_eq!(
                answered.status,
                QUEUED,
                "case {:?}: expected the event to be queued {QUEUED}, got {} {}",
                row.case,
                answered.status,
                String::from_utf8_lossy(&answered.body)
            );
            assert_eq!(
                queued_invocations(&engine, &function),
                1,
                "case {:?}: the accepted event must be queued on the function",
                row.case
            );
        }
    }
}

/// RULE (the other side): the entry point a durable invocation IS made through still starts an
/// execution — `Invoke`, which carries the members such an invocation needs and answers the
/// handle the execution is addressed by.
#[tokio::test]
async fn a_durable_function_is_invoked_through_invoke() {
    let case = "an asynchronous Invoke of a durable function";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "invoke-async-mode-control";
    create_invokable_function(&router, &engine, function, true).await;

    let answered = send(
        &router,
        "POST",
        &format!("{INVOKE_URI}/{function}/invocations"),
        "application/json",
        json!({ "order": "C-1" }).to_string().into_bytes(),
        &[(INVOCATION_TYPE_HEADER, "Event".to_string())],
    )
    .await;
    assert_eq!(
        answered.status,
        QUEUED,
        "case {case:?}: the invocation must be accepted {QUEUED}, got {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    assert!(
        answered
            .header(ARN_HEADER)
            .is_some_and(|arn| arn.contains("/durable-execution/")),
        "case {case:?}: expected the handle of the execution it started, got {:?}",
        answered.header(ARN_HEADER)
    );
    assert_eq!(
        durable_executions(&engine, function),
        1,
        "case {case:?}: the accepted invocation must register its one execution"
    );
    // The event body is the caller's own, which is what the queued event carries.
    assert_eq!(
        queued_invocations(&engine, function),
        1,
        "case {case:?}: the accepted event must be queued on the function"
    );
}
