// SPDX-License-Identifier: CC0-1.0

//! The state a created function REACHES, read through `GetFunctionConfiguration`.
//!
//! RULE: a function's `State` is a property of the stored function record, brought up to
//! whatever the clock has already made due by every read of it — so a function `CreateFunction`
//! accepted leaves `Pending` for `Active` within the activation span whatever package, runtime,
//! architecture, layers, memory, timeout, environment or tags it was created with, and
//! `GetFunctionConfiguration` and `GetFunction` report the one state for one function at one
//! instant. While it has not settled the function reports exactly `Pending` with the
//! `StateReasonCode` the model documents for that phase (`Creating`, "When the code is Creating,
//! you can't invoke or modify the function") and no `LastUpdateStatus`; once it has, it reports
//! `Active` with no reason beside it and `LastUpdateStatus` `Successful` ("This is first set to
//! Successful after function creation completes").
//!
//! What grounds it: `State` is "The current state of the function. When the state is Inactive,
//! you can reactivate the function by invoking it"
//! (`smithy_query(query="shape",shape="FunctionConfiguration",member="State")`), an enum whose
//! `Pending` and `Active` this creation moves between, and `CreateFunction` documents the move
//! ("When you create a function, Lambda provisions an instance of the function and its
//! supporting resources... During this time, you can't invoke or modify the function"). Reading
//! the state is what the documented create-then-wait pattern polls, through either read.
//!
//! The rows differ along what the rule generalises over: the runtime, the architecture, how many
//! layers the function mounts, its memory and timeout, and whether it carries environment
//! variables and tags.
//!
//! Nothing here sleeps for the transition: each row WAITS FOR THE CONDITION, re-reading the
//! function until it reports `Active` or a generous deadline passes, so a loaded host delays a
//! row instead of failing it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service's signing name (`lambda`), which is what
/// routes a request here. Nothing in it is verified: the harness turns request
/// authentication off, exactly as the emulator runs unless started with it on.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// How long a row gives the activation to fall due before it fails: generous, because what is
/// under test is that the state MOVES, not how fast the host runs.
const ACTIVATION_BUDGET: Duration = Duration::from_secs(60);

/// How long between two looks while waiting for it.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one JSON request and answer its status and body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let answer = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, answer)
}

/// `GetFunctionConfiguration` (`GET /2015-03-31/functions/{FunctionName}/configuration`) — the
/// read the documented create-then-wait pattern polls.
async fn get_function_configuration(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// `GetFunction` (`GET /2015-03-31/functions/{FunctionName}`), whose `Configuration` member
/// carries the same `FunctionConfiguration` shape — the read the SDK's own waiter polls.
async fn get_function(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await
}

/// Archive bytes of a given length: only the length and the digest of a package or a layer
/// archive are reported, and the content differs per length so two archives never share a
/// digest.
fn archive_bytes(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| u8::try_from(index % 251).unwrap_or(0))
        .collect()
}

/// A base64 `ZipFile`/`Content.ZipFile` member: restJson1 carries a blob base64-encoded.
fn zip_file(length: usize) -> String {
    base64::engine::general_purpose::STANDARD.encode(archive_bytes(length))
}

/// Publish one layer version and answer the `LayerVersionArn` it minted, so a row mounts a
/// layer this store actually holds rather than an ARN made up here.
async fn published_layer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    architecture: &str,
) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/2018-10-31/layers/{name}/versions"),
        &json!({
            "Content": { "ZipFile": zip_file(256) },
            "CompatibleArchitectures": [architecture],
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected PublishLayerVersion to answer 201, got {status} with {body}"
    );
    body["LayerVersionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the published layer reports no ARN: {body}"))
        .to_string()
}

/// One function this suite creates, and what makes it differ from the others.
struct Row {
    case: &'static str,
    name: &'static str,
    runtime: &'static str,
    architecture: &'static str,
    /// How many layer versions the function mounts.
    layers: usize,
    memory_size: i64,
    timeout: i64,
    /// Whether the function carries environment variables and tags.
    decorated: bool,
}

/// The rows: a bare function, the relay shape a cloud-extension client creates (one layer,
/// x86_64, a generous timeout and memory, environment and tags), a two-layer function, and an
/// arm64 function on another runtime.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bare zip function",
            name: "bare",
            runtime: "python3.12",
            architecture: "x86_64",
            layers: 0,
            memory_size: 128,
            timeout: 3,
            decorated: false,
        },
        Row {
            case: "a layer-carrying relay function",
            name: "relay",
            runtime: "python3.13",
            architecture: "x86_64",
            layers: 1,
            memory_size: 256,
            timeout: 120,
            decorated: true,
        },
        Row {
            case: "a function mounting two layers",
            name: "two-layers",
            runtime: "python3.13",
            architecture: "x86_64",
            layers: 2,
            memory_size: 512,
            timeout: 30,
            decorated: true,
        },
        Row {
            case: "an arm64 function on another runtime",
            name: "arm-runner",
            runtime: "nodejs22.x",
            architecture: "arm64",
            layers: 1,
            memory_size: 1024,
            timeout: 60,
            decorated: false,
        },
    ]
}

/// The request body that creates `row`'s function, with the layer ARNs it mounts.
fn create_request(row: &Row, layers: &[String]) -> Value {
    let mut body = json!({
        "FunctionName": row.name,
        "Role": ROLE,
        "Runtime": row.runtime,
        "Handler": "index.handler",
        "Architectures": [row.architecture],
        "MemorySize": row.memory_size,
        "Timeout": row.timeout,
        "Code": { "ZipFile": zip_file(1_024) },
    });
    if !layers.is_empty() {
        body["Layers"] = json!(layers);
    }
    if row.decorated {
        body["Environment"] = json!({ "Variables": { "RELAY_PROFILE": row.name } });
        body["Tags"] = json!({ "suite": "function-state" });
    }
    body
}

/// The `State`, `StateReason`, `StateReasonCode` and `LastUpdateStatus` a configuration
/// reports, as one tuple, so a row compares the whole lifecycle projection at once.
fn lifecycle(configuration: &Value) -> (Value, Value, Value, Value) {
    (
        configuration["State"].clone(),
        configuration["StateReason"].clone(),
        configuration["StateReasonCode"].clone(),
        configuration["LastUpdateStatus"].clone(),
    )
}

/// RULE: a created function leaves `Pending` for `Active` on the read the create-then-wait
/// pattern polls, whatever it was created with, and never reports any other state on the way.
#[tokio::test]
async fn a_created_function_reaches_active_through_get_function_configuration() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in rows() {
        let case = row.case;
        let mut layers = Vec::with_capacity(row.layers);
        for index in 0..row.layers {
            layers.push(
                published_layer(
                    &router,
                    case,
                    &format!("{}-layer-{index}", row.name),
                    row.architecture,
                )
                .await,
            );
        }

        let (status, created) = call(
            &router,
            "POST",
            FUNCTIONS_URI,
            &create_request(&row, &layers),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateFunction to answer 201, got {status} with {created}"
        );

        // Wait for the CONDITION — the state the clock owes — rather than for a span: every
        // read until then must be exactly `Pending`, with the phase the model words for it.
        let deadline = Instant::now() + ACTIVATION_BUDGET;
        let settled = loop {
            let (status, read) = get_function_configuration(&router, row.name).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from GetFunctionConfiguration, got {status} \
                 with {read}"
            );
            let reported = lifecycle(&read);
            if reported.0 == json!("Active") {
                break read;
            }
            assert_eq!(
                reported,
                (
                    json!("Pending"),
                    json!("The function is being created."),
                    json!("Creating"),
                    Value::Null,
                ),
                "case {case:?}: an unsettled function reports the creation phase, got {read}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the function never left Pending: {read}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        };

        assert_eq!(
            lifecycle(&settled),
            (
                json!("Active"),
                Value::Null,
                Value::Null,
                json!("Successful"),
            ),
            "case {case:?}: a settled function reports Active with no reason beside it, got \
             {settled}"
        );
        // The layers it was created with are still the ones it carries: the lifecycle move
        // changed the state and nothing else.
        assert_eq!(
            settled["Layers"]
                .as_array()
                .map(|carried| carried
                    .iter()
                    .filter_map(|layer| layer["Arn"].as_str().map(str::to_string))
                    .collect::<Vec<String>>())
                .unwrap_or_default(),
            layers,
            "case {case:?}: expected the mounted layers to be reported, got {settled}"
        );

        // And the OTHER read of the same function reports the same state at the same instant:
        // one function has one lifecycle, whichever read asks for it.
        let (status, whole) = get_function(&router, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetFunction, got {status} with {whole}"
        );
        assert_eq!(
            lifecycle(&whole["Configuration"]),
            lifecycle(&settled),
            "case {case:?}: the two reads of one function must report one lifecycle, got \
             {whole} against {settled}"
        );
    }
}
