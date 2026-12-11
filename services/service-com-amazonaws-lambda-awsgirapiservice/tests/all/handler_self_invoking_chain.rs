// SPDX-License-Identifier: CC0-1.0

//! The SELF-INVOKING DESCENT a handler drives by itself, and what Lambda's RECURSIVE-LOOP
//! guardrail makes of it: how deep the chain gets, what the deepest level's own call is answered
//! with, which levels therefore reached the handler, and what the whole descent leaves on the
//! function's own `AWS/Lambda` series.
//!
//! RULE: Lambda counts how many invocations of one function one request chain has produced and,
//! at the published depth of 16, has detected a recursive loop — so a function whose recursive
//! loop detection configuration is `Terminate` (the value a new function reads) has that
//! invocation STOPPED. A synchronous invocation the guardrail stops is the modelled
//! `RecursiveInvocationException` at HTTP 400 with the message "The invocation request exceeded
//! maximum recursion depth.", and that refusal is what the caller reads — including a caller that
//! is itself a handler invoking its own function. The stopped invocation never reaches the
//! handler, so that level runs nothing and writes nothing to the function's log group, and the
//! stop is metered as one `RecursiveInvocationsDropped` datapoint of the function while
//! `Invocations` counts only the levels Lambda admitted. A descent that stays inside that depth
//! is served in full, with no refusal and no drop at all.
//!
//! The chain a request belongs to is the one its own tracing header names — or, for a client that
//! named none, the one Lambda minted for that invocation — and the invocation a handler makes
//! through the AWS SDK its runtime ships carries the invocation's own context
//! (`crate::state::execution::trace_context`). That is what makes a hop a handler produces a hop
//! of the chain its own invocation belongs to, and therefore one the guardrail counts: a client
//! that traces nothing is protected exactly as one that does.
//!
//! What the suites beside this one pin is the guardrail's own counting and metering — the depth it
//! fires at, over each invocation type and each `RecursiveLoop`, and the datapoint it publishes
//! ([`crate::recursive_loop_guardrail`]) — a self-invoking chain of queued events
//! ([`crate::handler_lambda_sdk`]), and the refusal a handler reads for its own call inside a
//! chain primed to the depth ([`crate::zzz_tmp_probe`]). What this one adds is the DESCENT
//! itself, driven only by the handler: how far it gets, the levels a client then finds in the log
//! group, and the two series the descent leaves behind — read through CloudWatch and CloudWatch
//! Logs' own surfaces, mounted beside Lambda on ONE engine.
//!
//! The rows differ along what the rule generalises over: how deep the chain already is when the
//! descent starts (a chain of the descent's own, and one a client already drove most of the way to
//! the published depth), how far the descent is then asked to go (a single level that invokes
//! nothing, a few levels, and far past the depth as the recorded case asks), and whether the
//! client named its chain at all.
//!
//! This test RUNS handlers, and a descent holds one run slot per level it is deep for as long as
//! the level below it is running, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_function_active, call, call_signed_by, router_on, Answer, CLOCK_BUDGET, LOOK_AGAIN,
};

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `GetFunctionRecursionConfig` is bound (`GET
/// /2024-08-31/functions/{FunctionName}/recursion-config`).
const RECURSION_CONFIG_URI: &str = "/2024-08-31/functions";

/// The execution role the function of this suite runs as. No IAM is mounted here, so nothing is
/// known about the role and no write of the run's log is withheld.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime the descent runs, and the handler its package ships at the entry
/// [`crate::synchronous_invoke_run::package`] writes the source as.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `RecursiveLoop` a function reads before anyone sets one, which is the value that has
/// Lambda stop a loop it detects (`PutFunctionRecursionConfig$RecursiveLoop`).
const TERMINATE: &str = "Terminate";

/// The depth AWS publishes for the guardrail: one request chain reaching this many invocations of
/// one function is one Lambda has detected a recursive loop in.
const PUBLISHED_DEPTH: u32 = 16;

/// The request header a tracing header arrives on, as X-Ray spells it — which is how a row names
/// the CHAIN its invocations belong to.
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// The wire code and the sentence an invocation the guardrail stopped is refused with
/// (`smithy_query(query="shape", shape="RecursiveInvocationException")`: a client error at HTTP
/// 400; the sentence is fixed text with no variable part).
const STOPPED_CODE: &str = "RecursiveInvocationException";
/// See [`STOPPED_CODE`].
const STOPPED_MESSAGE: &str = "The invocation request exceeded maximum recursion depth.";

/// The handler of the descent: it marks the chain and level it is running at, invokes its OWN
/// function at the next level and waits for the answer, reporting the deepest level that ran and
/// the refusal its own call was answered with where it was answered one.
///
/// Nothing of the refusal is composed here: the code and the message are read off the error the
/// SDK raised for the answer this emulator gave, so what a row asserts came back over the wire.
/// The marker is printed BEFORE the call the level then makes, so the levels a client finds in the
/// log group are exactly the levels that reached the handler, and it carries the chain's own tag
/// onward with the level so one row's levels are told from another's in the group they share.
const DESCENT_SOURCE: &str = r#"
import json

import boto3


def lambda_handler(event, context):
    level = event["level"]
    stop = event["stop"]
    tag = event["tag"]
    print("chain-%s-level-%d-reached" % (tag, level))
    if level >= stop:
        return {"deepest": level, "code": None, "message": None}
    client = boto3.client("lambda")
    try:
        answered = client.invoke(
            FunctionName=context.function_name,
            InvocationType="RequestResponse",
            Payload=json.dumps({"level": level + 1, "stop": stop, "tag": tag}).encode(),
        )
    except Exception as error:
        reported = (getattr(error, "response", None) or {}).get("Error") or {}
        return {
            "deepest": level,
            "code": reported.get("Code") or type(error).__name__,
            "message": reported.get("Message") or str(error),
        }
    body = answered["Payload"].read().decode()
    if answered.get("FunctionError"):
        return {"deepest": level, "code": "FunctionError", "message": body[:300]}
    return json.loads(body)
"#;

/// The marker [`DESCENT_SOURCE`] writes for the level it is running at, in the chain `tag` names —
/// the same text that handler composes, so a marker a client finds in the log group is a level
/// that really reached the handler. The `-reached` suffix keeps one level's marker from being a
/// prefix of another's, and the tag keeps one row's levels out of the next row's reading of the
/// group they share.
fn marker(tag: &str, level: u32) -> String {
    format!("chain-{tag}-level-{level}-reached")
}

/// The namespace Lambda's own metrics live in, the two series this descent moves and the unit they
/// are counted in — every name written out as the AWS Lambda metric reference gives it, rather
/// than taken from this crate's own constants.
const NAMESPACE: &str = "AWS/Lambda";
/// See [`NAMESPACE`].
const INVOCATIONS_SERIES: &str = "Invocations";
/// See [`NAMESPACE`].
const DROPPED_SERIES: &str = "RecursiveInvocationsDropped";
/// See [`NAMESPACE`].
const COUNT_UNIT: &str = "Count";

/// The dimension that reference reports both series per: the function the invocation was for.
const FUNCTION_DIMENSION: &str = "FunctionName";

/// The `Period`, in seconds, every query reads at: the one-minute granularity Lambda's own series
/// are stored at.
const PERIOD_SECS: i64 = 60;

/// How far either side of now a query's window reaches, in seconds. Wide enough that every minute
/// the descent published in is inside it however it straddles a minute boundary.
const WINDOW_SECS: f64 = 600.0;

/// Lambda, CloudWatch and CloudWatch Logs over ONE engine — the shape `core/router/src/lib.rs`
/// mounts them in: the series Lambda publishes are CloudWatch's and the log the levels write is
/// CloudWatch Logs', so each is read in-process through its owner's own surface.
fn metered_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = router_on(engine);
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router
}

/// Create the function `name` running the descent's handler, and wait out the provisioning window
/// the create documents.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            // Far above what a level of the descent takes, so nothing a row asserts is decided by
            // how fast this host happens to be running.
            "Timeout": 120,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(DESCENT_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// `GetFunctionRecursionConfig` on `name`: the configuration the guardrail reads.
async fn recursion_config(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("{RECURSION_CONFIG_URI}/{name}/recursion-config"),
        &Value::Null,
    )
    .await
}

/// The `Sum` of the [`NAMESPACE`] series `metric` holds for `function`, as `GetMetricStatistics`
/// reports it over a window covering the whole descent.
async fn series_sum(router: &MultiServiceRouter, case: &str, metric: &str, function: &str) -> f64 {
    let now = crate::recursive_loop_guardrail::now_secs();
    let (status, stats) = crate::recursive_loop_guardrail::cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": [{ "Name": FUNCTION_DIMENSION, "Value": function }],
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + WINDOW_SECS,
            "Period": PERIOD_SECS,
            "Statistics": ["Sum"],
            "Unit": COUNT_UNIT,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMetricStatistics({metric}) answered {status} {stats}"
    );
    stats["Datapoints"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .filter_map(|point| point["Sum"].as_f64())
                .sum()
        })
        .unwrap_or_default()
}

/// The two sums of `function`, looked at again until they hold what the descent owes them or the
/// budget passes — the read a client polling for its own metrics makes. Nothing here waits a fixed
/// time: it waits for the CONDITION, and reports whatever it last saw if it never holds.
async fn settled_sums(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    owed: (f64, f64),
) -> (f64, f64) {
    let deadline = Instant::now() + CLOCK_BUDGET;
    loop {
        let seen = (
            series_sum(router, case, INVOCATIONS_SERIES, function).await,
            series_sum(router, case, DROPPED_SERIES, function).await,
        );
        let settled = seen == owed;
        if settled || Instant::now() >= deadline {
            return seen;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every message the function's log group holds, looked at again until the markers the chain
/// `tag` names wrote for levels `1..=levels` are all there or the budget passes.
async fn settled_markers(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    tag: &str,
    levels: u32,
) -> Vec<String> {
    let deadline = Instant::now() + CLOCK_BUDGET;
    loop {
        let held = crate::invocation_log_delivery::searched(router, case, group).await;
        let complete = (1..=levels).all(|level| {
            let marker = marker(tag, level);
            held.iter().any(|message| message.contains(&marker))
        });
        if complete || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// A tracing header naming one chain, in the form X-Ray documents (`Root=1-<8 hex>-<24 hex>`) —
/// `nth` distinguishes one row's chain from another's inside the id's random part.
fn chain_header(nth: u32) -> String {
    format!("Root=1-5759e988-bd862e3fe1be46a99427{nth:04};Sampled=1")
}

/// One SYNCHRONOUS invocation of `name` at `level`, descending until `stop` and marking its levels
/// under `tag`, as part of the chain `header` names — or, where it names none, of the chain Lambda
/// mints for the invocation.
async fn invoke_descent(
    router: &MultiServiceRouter,
    name: &str,
    header: Option<&str>,
    tag: &str,
    level: u32,
    stop: u32,
) -> Answer {
    let headers: Vec<(&str, &str)> = header
        .map(|value| vec![(TRACE_HEADER, value)])
        .unwrap_or_default();
    call_signed_by(
        router,
        None,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        &json!({ "level": level, "stop": stop, "tag": tag }),
        &headers,
    )
    .await
}

/// One row of the descent: how deep its chain already is, how far it is then asked to go, and
/// where it gets to.
struct Descent {
    case: &'static str,
    /// How many hops of the row's chain are made BEFORE the descent starts, each an invocation of
    /// this same function that invokes nothing itself — so what they move is the depth the chain
    /// is at and nothing else. A row with none starts a chain of its own, and names no chain at
    /// all: Lambda mints one for the invocation.
    primed: u32,
    /// The level the handler stops itself at, which is how far the row ASKS the chain to descend.
    stop: u32,
    /// The deepest level that must RUN. For a row the guardrail stops it follows from the
    /// published depth: the chain's hops are its primed ones, then the client's own invocation
    /// (level 1), so the call the handler at level `15 - primed` makes is the chain's sixteenth —
    /// the one Lambda stops.
    deepest: u32,
    /// Whether the descent ends in the guardrail's refusal.
    refused: bool,
}

/// The rows, as the module docs state them. Every count is written out rather than computed from
/// this crate's own constants, [`PUBLISHED_DEPTH`] aside — the figure AWS publishes, which the
/// stopped rows' depth follows from.
const ROWS: &[Descent] = &[
    Descent {
        case: "a single level, which invokes nothing",
        primed: 0,
        stop: 1,
        deepest: 1,
        refused: false,
    },
    Descent {
        case: "a descent well inside the published depth",
        primed: 0,
        stop: 5,
        deepest: 5,
        refused: false,
    },
    Descent {
        case: "a descent asked to go far past the published depth",
        primed: 0,
        stop: 24,
        deepest: PUBLISHED_DEPTH - 1,
        refused: true,
    },
    Descent {
        case: "a descent of three levels in a chain already twelve hops deep, which reaches the \
               hop just short of the published depth",
        primed: 12,
        stop: 3,
        deepest: 3,
        refused: false,
    },
    Descent {
        case: "that same chain, with the descent asked to go far past the published depth",
        primed: 12,
        stop: 24,
        deepest: PUBLISHED_DEPTH - 1 - 12,
        refused: true,
    },
];

/// RULE: a function invoking ITSELF synchronously descends until the chain it belongs to reaches
/// the published depth of 16 invocations of that function, and that invocation is stopped —
/// refused `RecursiveInvocationException` with its fixed sentence, never reaching the handler (so
/// the level past the refusal leaves no marker in the log group), metered as one
/// `RecursiveInvocationsDropped` datapoint while `Invocations` counts only the levels that ran. A
/// descent that stays inside that depth is served in full with no refusal and no drop at all.
#[tokio::test]
async fn a_self_invoking_descent_is_stopped_at_the_published_depth_and_metered_once() {
    const FUNCTION: &str = "recursion-depth-descent";
    let group = format!("/aws/lambda/{FUNCTION}");

    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = metered_router(&engine);
    given_function(&router, "the descent's function", FUNCTION).await;

    // The configuration the guardrail reads is the one a new function carries: nothing sets it
    // here, so what stops the descent below is the documented default.
    let configured = recursion_config(&router, FUNCTION).await;
    assert_eq!(
        (configured.status, configured.string("RecursiveLoop")),
        (200, Some(TERMINATE.to_string())),
        "a new function must read {TERMINATE}, got {} {}",
        configured.status,
        configured.text()
    );

    // The series are the FUNCTION's and carry every row's levels, so what each row owes them is
    // the running total: the levels that ran, and the invocations the guardrail stopped.
    let mut invocations = 0.0;
    let mut dropped = 0.0;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // Each row's invocations mark themselves under a tag of their own, so one row's levels are
        // told from another's in the log group they share.
        let tag = format!("row{index}");
        // A row that primes its chain has to NAME that chain, because the hops it primes with and
        // the descent that follows are hops of one chain. A row that primes nothing names none: a
        // client that traces nothing still gets a chain — the one Lambda minted for its
        // invocation — and the levels below carry that root onward, which is what the guardrail
        // counts, so such a row's descent is a chain of its own.
        let header =
            (row.primed > 0).then(|| chain_header(u32::try_from(index).unwrap_or_default()));
        for hop in 0..row.primed {
            let primed = invoke_descent(&router, FUNCTION, header.as_deref(), &tag, 1, 1).await;
            assert_eq!(
                (primed.status, primed.header("x-amz-function-error")),
                (200, None),
                "case {case:?}: hop {hop} of the chain must be served, got {} {}",
                primed.status,
                primed.text()
            );
        }
        let answered =
            invoke_descent(&router, FUNCTION, header.as_deref(), &tag, 1, row.stop).await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the invocation that starts the descent must be served, got {} {}",
            answered.status,
            answered.text()
        );
        let document = answered.json();
        let reported = |member: &str| -> Option<String> {
            document
                .get(member)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let deepest = u32::try_from(
            document
                .get("deepest")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(
            deepest, row.deepest,
            "case {case:?}: expected level {} to be the deepest that ran, got {}",
            row.deepest,
            answered.text()
        );
        let refusal = row
            .refused
            .then_some((STOPPED_CODE.to_string(), STOPPED_MESSAGE.to_string()));
        assert_eq!(
            reported("code").zip(reported("message")),
            refusal,
            "case {case:?}: expected the deepest level's own call answered {refusal:?}, got {}",
            answered.text()
        );

        // Every level that ran reached the handler and marked itself; the level past the deepest
        // marked nothing, because it never reached the handler — the handler stopped itself one
        // level above it, or the invocation that level would have run is the one Lambda stopped.
        let held = settled_markers(&router, case, &group, &tag, deepest).await;
        for level in 1..=deepest {
            let expected = marker(&tag, level);
            assert!(
                held.iter().any(|message| message.contains(&expected)),
                "case {case:?}: expected the log group to hold {expected:?} for a level that \
                 ran, got {held:?}"
            );
        }
        let beyond = marker(&tag, deepest + 1);
        assert!(
            !held.iter().any(|message| message.contains(&beyond)),
            "case {case:?}: expected no {beyond:?} marker, because that level's invocation never \
             reached the handler, got {held:?}"
        );

        // ... and the two series say the same thing: every level Lambda admitted — the hops this
        // row primed with as much as the descent's own — and the one invocation it dropped where
        // the descent was stopped.
        invocations += f64::from(row.primed + deepest);
        if row.refused {
            dropped += 1.0;
        }
        let seen = settled_sums(&router, case, FUNCTION, (invocations, dropped)).await;
        assert_eq!(
            seen,
            (invocations, dropped),
            "case {case:?}: expected ({INVOCATIONS_SERIES}, {DROPPED_SERIES}) to sum to \
             ({invocations}, {dropped}) for {FUNCTION:?}, got {seen:?}"
        );
    }
}
