// SPDX-License-Identifier: CC0-1.0

//! An end-to-end test of a durable execution PAUSED and then RESUMED under a `ClientToken`, over
//! real HTTP requests through the router: `Invoke`, `PauseDurableExecution`,
//! `ResumeDurableExecution`, `GetDurableExecution` and `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **an accepted `ResumeDurableExecution` re-admits the
//! execution to the work its handler parked on — it "resumes a paused durable execution […] the
//! status changes to `RUNNING` when Lambda processes the request" — so the execution runs on past
//! its durable wait to the terminal status its handler produced, carrying the handler's own value
//! as its `Result`, and a repeat of the same `ClientToken` is the SAME resume, so the history
//! carries exactly one `ExecutionResumed`.**
//!
//! Sources: `smithy_query(query="operation", operation="ResumeDurableExecution")` for the move and
//! for `ClientToken` (`@idempotencyToken`, `@length(min: 1, max: 64)`), and
//! `smithy_query(query="shape", shape="EventType")` for the event types.
//!
//! The rows differ along what the rule generalises over: how long the handler's parked wait is
//! against the span its function's own `Timeout` allows one invocation — a wait far past that span
//! and one inside it — because neither decides whether a resumed execution finishes.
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

/// The `EventType` values this suite counts
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_WAIT_STARTED: &str = "WaitStarted";
/// See [`EVENT_WAIT_STARTED`].
const EVENT_EXECUTION_RESUMED: &str = "ExecutionResumed";

/// The module the package holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` every row runs under, in seconds: far longer than any of
/// their waits, so no row is ended by it.
const EXECUTION_TIMEOUT: u64 = 900;

/// A `ClientToken` exactly at the longest the member admits
/// (`ResumeDurableExecution$ClientToken`, `@length(min: 1, max: 64)`, pattern
/// `^[\x21-\x7E]+$`): 64 printable characters.
const SIXTY_FOUR_CHARACTER_TOKEN: &str = "resume-0123456789-0123456789-0123456789-0123456789-0123456789-ab";

/// How long a poll may look for a move the clock owes before the test gives up: generous against
/// the spans those moves are owed after and the waits the rows take, so a loaded host still
/// reaches them. Nothing is asserted about how long any of them really took.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The handler: one durable WAIT, and then its own input answered back.
const WAITS_AND_RETURNS: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]), name="cool-off")
    return {"ticket": event["ticket"]}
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

/// One lifecycle move, asked of the execution `arn` addresses with the request body `body`.
async fn lifecycle_call(
    router: &MultiServiceRouter,
    arn: &str,
    operation: &str,
    body: &Value,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/{operation}", in_path(arn)),
        body,
    )
    .await
}

/// The `EventType` of every event the history of `arn` reports, in order.
async fn event_types(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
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
            .filter_map(|event| event["EventType"].as_str().map(str::to_string))
            .collect()
    })
    .unwrap_or_default()
}

/// Look at the execution `arn` addresses until `wanted` is the `Status` it reports, and answer
/// that reading; `case` names the row in whatever this fails with.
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

/// Look at the history of `arn` until it carries an event of type `wanted`.
async fn wait_for_event(router: &MultiServiceRouter, arn: &str, wanted: &str, case: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let recorded = event_types(router, arn).await;
        if recorded.iter().any(|event| event == wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the history never carried {wanted}, got {recorded:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: how long the handler's parked wait is, the runtime it runs on, and the function
/// `Timeout` it runs under — `None` for a function whose create states none, which a durable
/// function starts at the span its execution timeout allows.
struct ResumedRow {
    case: &'static str,
    /// The span the handler's own durable wait asks for, in seconds.
    wait_seconds: u64,
    /// The managed runtime the handler runs on.
    runtime: &'static str,
    /// The function's own `Timeout`, in seconds, where the create states one.
    function_timeout: Option<u64>,
}

/// The rows: a parked wait far past the span this host waits a handler's own wait out for, under
/// a function whose create states no `Timeout` at all, and a short one under a stated `Timeout`.
fn resumed_rows() -> Vec<ResumedRow> {
    vec![
        ResumedRow {
            case: "a parked wait past the span this host waits one out for",
            wait_seconds: 25,
            runtime: "python3.13",
            function_timeout: None,
        },
        ResumedRow {
            case: "a parked wait well inside the span the function's Timeout allows",
            wait_seconds: 5,
            runtime: "python3.12",
            function_timeout: Some(60),
        },
    ]
}

/// RULE (the other side): the execution is the durable handle and not the caller's connection,
/// so an execution whose SYNCHRONOUS invocation the caller abandons still runs on to its terminal
/// status — a client that comes back to it, pauses it or polls it reads what its handler produced
/// rather than `RUNNING` for ever.
#[tokio::test]
async fn an_abandoned_synchronous_invocation_still_settles_its_execution() {
    let case = "a synchronous invocation the caller abandoned";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = Arc::new(router_on(&engine));
    let function = "durable-abandoned-caller";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 60,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package(WAITS_AND_RETURNS)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    // The invocation is made SYNCHRONOUSLY, which is the mode whose caller waits for the
    // execution's outcome…
    let calling = Arc::clone(&router);
    let invoking = tokio::spawn(async move {
        send(
            &calling,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({ "wait_seconds": 5, "ticket": "t-abandoned" }))
                .expect("the event serializes"),
            &[(NAME_HEADER, "abandoned".to_string())],
        )
        .await
    });
    // …and the ARN of the execution it started is read off the function, because the caller
    // never waits for the answer that carries it.
    let arn = format!(
        "arn:aws:lambda:us-east-1:000000000000:function:{function}:$LATEST\
         /durable-execution/abandoned/"
    );
    let arn = wait_for_started_execution(&router, &arn, case).await;
    wait_for_event(&router, &arn, EVENT_WAIT_STARTED, case).await;

    // The caller goes away while its handler is still parked in the wait.
    invoking.abort();

    // The execution is the handle on that work, so it still reaches the status its handler
    // produced: nothing of it was the caller's connection.
    let settled = wait_for_status(&router, &arn, SUCCEEDED, case).await;
    assert_eq!(
        settled.string("Result"),
        Some("{\"ticket\": \"t-abandoned\"}".to_string()),
        "case {case:?}: expected the handler's own value as the result, got {}",
        String::from_utf8_lossy(&settled.body)
    );
}

/// The `DurableExecutionArn` of the one execution the function holds under the prefix `prefix`,
/// looked for until it is there: the invocation that started it never answered its caller, so the
/// handle is read off the execution itself.
async fn wait_for_started_execution(
    router: &MultiServiceRouter,
    prefix: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = json_call(
            router,
            "GET",
            &format!(
                "/2025-12-01/functions/{}/durable-executions",
                prefix
                    .split(":function:")
                    .nth(1)
                    .and_then(|rest| rest.split(':').next())
                    .unwrap_or_default()
            ),
            &Value::Null,
        )
        .await;
        let found = listed
            .json()
            .get("DurableExecutions")
            .and_then(Value::as_array)
            .and_then(|executions| {
                executions
                    .iter()
                    .filter_map(|entry| entry["DurableExecutionArn"].as_str())
                    .find(|arn| arn.starts_with(prefix))
                    .map(str::to_string)
            });
        if let Some(arn) = found {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the invocation started no execution under {prefix}: {} {}",
            listed.status,
            String::from_utf8_lossy(&listed.body)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE (the same rule, a WARM environment): the execution an invocation served in an execution
/// environment that has already served another is resumed and runs on exactly as the first one
/// did — what a standing environment carries over from the invocation before it is no part of the
/// execution this one is the run of.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resumed_execution_of_a_warm_environment_runs_on() {
    let case = "an execution served in an environment that already served one";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-resume-warm";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": HANDLER,
            "DurableConfig": {
                "ExecutionTimeout": EXECUTION_TIMEOUT,
                "RetentionPeriodInDays": 1,
            },
            "Code": { "ZipFile": zip_file(&package(WAITS_AND_RETURNS)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    // The FIRST execution runs to its end, which leaves the environment that served it standing.
    let first = start_parked_execution(&router, function, "warmed-0", 1, case).await;
    wait_for_status(&router, &first, SUCCEEDED, case).await;

    // The SECOND is the one that is paused and resumed.
    let arn = start_parked_execution(&router, function, "warmed-1", 25, case).await;
    wait_for_event(&router, &arn, EVENT_WAIT_STARTED, case).await;
    let paused = lifecycle_call(&router, &arn, "pause", &json!({})).await;
    assert_eq!(
        paused.status,
        202,
        "case {case:?}: the pause must be accepted, got {} {}",
        paused.status,
        String::from_utf8_lossy(&paused.body)
    );
    wait_for_status(&router, &arn, PAUSED, case).await;
    let resumed = lifecycle_call(
        &router,
        &arn,
        "resume",
        &json!({ "ClientToken": SIXTY_FOUR_CHARACTER_TOKEN }),
    )
    .await;
    assert_eq!(
        resumed.status,
        202,
        "case {case:?}: the resume must be accepted, got {} {}",
        resumed.status,
        String::from_utf8_lossy(&resumed.body)
    );
    let settled = wait_for_status(&router, &arn, SUCCEEDED, case).await;
    assert_eq!(
        settled.string("Result"),
        Some("{\"ticket\": \"warmed-1\"}".to_string()),
        "case {case:?}: expected the handler's own value as the result, got {}",
        String::from_utf8_lossy(&settled.body)
    );
}

/// Start the execution `name` of `function`, whose handler waits `wait_seconds`, through an
/// invocation nobody waits for, and answer the ARN it was registered under.
async fn start_parked_execution(
    router: &MultiServiceRouter,
    function: &str,
    name: &str,
    wait_seconds: u64,
    case: &str,
) -> String {
    let started = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(&json!({ "wait_seconds": wait_seconds, "ticket": name }))
            .expect("the event serializes"),
        &[
            (INVOCATION_TYPE_HEADER, "Event".to_string()),
            (NAME_HEADER, name.to_string()),
        ],
    )
    .await;
    assert_eq!(
        started.status,
        202,
        "case {case:?}: an asynchronous Invoke must be accepted, got {} {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    started
        .header(ARN_HEADER)
        .expect("the invocation of a durable function answers its execution's ARN")
}

/// RULE: an accepted resume re-admits the parked execution, which runs on to the terminal status
/// its handler produced; a repeat of the same `ClientToken` is the same resume.
///
/// Driven on a MULTI-THREADED runtime, which is how the emulator serves requests when it is
/// booted: the lifecycle calls a client makes while a handler is parked are served on other
/// threads than the run's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resumed_execution_runs_on_to_its_terminal_status() {
    for (index, row) in resumed_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-resume-runs-on";
        let mut body = json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": row.runtime,
            "Handler": HANDLER,
            "DurableConfig": {
                "ExecutionTimeout": EXECUTION_TIMEOUT,
                "RetentionPeriodInDays": 1,
            },
            "Code": { "ZipFile": zip_file(&package(WAITS_AND_RETURNS)) },
        });
        if let Some(timeout) = row.function_timeout {
            body["Timeout"] = json!(timeout);
        }
        let created = create_function(&router, &body).await;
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
        // pauses and resumes one drives it.
        let ticket = format!("t-{index}");
        let started = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({
                "wait_seconds": row.wait_seconds,
                "ticket": ticket,
            }))
            .expect("the event serializes"),
            &[
                (INVOCATION_TYPE_HEADER, "Event".to_string()),
                (NAME_HEADER, format!("parked-{index}")),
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
        // The handler has reached the wait, so the pause below meets a run that is really parked.
        wait_for_event(&router, &arn, EVENT_WAIT_STARTED, row.case).await;

        let paused = lifecycle_call(&router, &arn, "pause", &json!({})).await;
        assert_eq!(
            paused.status,
            202,
            "case {:?}: the pause must be accepted, got {} {}",
            row.case,
            paused.status,
            String::from_utf8_lossy(&paused.body)
        );
        wait_for_status(&router, &arn, PAUSED, row.case).await;

        // A `ClientToken` one character past the longest the member admits is refused, and the
        // execution it named is left exactly as it stood.
        let over_length = lifecycle_call(
            &router,
            &arn,
            "resume",
            &json!({ "ClientToken": format!("{SIXTY_FOUR_CHARACTER_TOKEN}x") }),
        )
        .await;
        assert_eq!(
            over_length.status,
            400,
            "case {:?}: a client token past its bound must be refused 400, got {} {}",
            row.case,
            over_length.status,
            String::from_utf8_lossy(&over_length.body)
        );
        let still_paused = get_execution(&router, &arn).await;
        assert_eq!(
            still_paused.string("Status"),
            Some(PAUSED.to_string()),
            "case {:?}: a refused resume must leave the execution {PAUSED}, got {}",
            row.case,
            String::from_utf8_lossy(&still_paused.body)
        );

        // …and the resume re-admits it, under a `ClientToken` at the longest the member admits.
        let asked = json!({ "ClientToken": SIXTY_FOUR_CHARACTER_TOKEN });
        let resumed = lifecycle_call(&router, &arn, "resume", &asked).await;
        assert_eq!(
            resumed.status,
            202,
            "case {:?}: the resume must be accepted, got {} {}",
            row.case,
            resumed.status,
            String::from_utf8_lossy(&resumed.body)
        );
        // The same token repeated is the SAME resume: success again, applying nothing twice.
        let repeat = lifecycle_call(&router, &arn, "resume", &asked).await;
        assert_eq!(
            repeat.status,
            202,
            "case {:?}: the repeated token must answer success again, got {} {}",
            row.case,
            repeat.status,
            String::from_utf8_lossy(&repeat.body)
        );

        let settled = wait_for_status(&router, &arn, SUCCEEDED, row.case).await;
        assert_eq!(
            settled.string("Result"),
            // The handler's own value, as the runtime that ran it renders a document.
            Some(format!("{{\"ticket\": \"{ticket}\"}}")),
            "case {:?}: expected the handler's own value as the result, got {}",
            row.case,
            String::from_utf8_lossy(&settled.body)
        );

        let recorded = event_types(&router, &arn).await;
        assert_eq!(
            recorded
                .iter()
                .filter(|event| *event == EVENT_EXECUTION_RESUMED)
                .count(),
            1,
            "case {:?}: expected exactly one resume to be recorded, got {recorded:?}",
            row.case
        );
    }
}
