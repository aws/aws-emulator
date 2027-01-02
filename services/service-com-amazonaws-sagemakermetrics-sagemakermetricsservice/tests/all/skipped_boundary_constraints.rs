// SPDX-License-Identifier: CC0-1.0

//! What the two members `BatchPutMetricsRequest` takes off the request boundary
//! (`skip_validation` in `crate::ops::types`) are actually held to, over both of them at
//! once.
//!
//! RULE: neither modelled grammar of a member a `BatchPutMetrics` request takes off the
//! boundary refuses a CALL of this service at ANY layer — a batch is served and every point
//! of it ingested under the name exactly as sent, whatever `ExperimentEntityName`'s
//! `@length 1..120` / `@pattern ^[a-z0-9](-*[a-z0-9]){0,119}$` says about the name and
//! however many points `RawMetricDataList`'s `@length 1..10` admits above that maximum. What
//! IS refused is a name STATING NO VALUE — HTTP 400 `ValidationException` with
//! `Invalid resource.` — and a batch the request states carrying fewer points than that
//! list's modelled MINIMUM, which is HTTP 400 `ValidationException` with the constraint
//! sentence naming the member and the minimum.
//!
//! Both bounds a row is built from are the model's own, as
//! `smithy_query(query="shape",shape="ExperimentEntityName,RawMetricDataList")` reports
//! them; each is exercised AT the published bound and past it.
//!
//! The suite drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), reads every ingested point back through `BatchGetMetrics`, and inspects the
//! shared store for the name a batch was ingested under.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ComAmazonawsSagemakermetricsSagemakermetricsserviceState as MetricsState;
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The epoch second every point in this suite is written at: inside the window the ingest
/// side holds a point to (`crate::ingestion_window`), so every case is judged on what it
/// varies rather than on the instant it writes at.
fn t0() -> i64 {
    crate::ingestion_window::recent_epoch_second()
}

/// The series every row of this suite writes its points into.
const SERIES: &str = "loss";

/// The `Period`/`XAxisType` pair that keys a read to the iteration axis, so each point
/// reads back at the step it was written with.
const ITERATION_NUMBER: &str = "IterationNumber";

/// What one answer carries: the status, the parsed body and the error type its header named.
struct Answer {
    status: u16,
    body: Value,
    error_type: Option<String>,
}

impl Answer {
    /// The sentence the answer states, under either spelling of the member this service
    /// words a refusal in.
    fn message(&self) -> Option<&str> {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
    }
}

/// One emulator with this service mounted on a single shared engine, exactly as the router
/// mounts it, plus that engine — the store is read directly for the name a batch was
/// ingested under.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are the framework's business and are not what this suite pins.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Dispatch one restJson1 request.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: &Value) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://metrics.sagemaker.us-east-1.amazonaws.com{path}"
        ))
        .header("host", "metrics.sagemaker.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        // The SigV4 credential scope is how the router picks the service; the signature
        // itself is not verified here (authentication is off above).
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20261205/us-east-1/sagemaker/aws4_request, \
             SignedHeaders=host, Signature=not-verified",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{method} {path}: response body is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    Answer {
        status,
        body,
        error_type,
    }
}

/// `count` points of one series, each at its own iteration so each reads back in its own
/// bucket: step `i` carries the value `i + 0.5`.
fn points(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            let step = i32::try_from(index).expect("a small point count");
            json!({
                "MetricName": SERIES,
                "Timestamp": t0(),
                "Step": step,
                "Value": f64::from(step) + 0.5,
            })
        })
        .collect()
}

/// The `(XAxisValues, MetricValues)` the iteration-axis read of `component`'s series
/// answers with — empty lists for a series the store holds no point for.
async fn iteration_read(
    router: &MultiServiceRouter,
    case: &str,
    component: &str,
) -> (Vec<i64>, Vec<f64>) {
    let answer = send(
        router,
        "POST",
        "/BatchGetMetrics",
        &json!({
            "MetricQueries": [{
                "MetricName": SERIES,
                "ResourceArn": format!(
                    "arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{component}"
                ),
                "MetricStat": "Last",
                "Period": ITERATION_NUMBER,
                "XAxisType": ITERATION_NUMBER,
            }],
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the read-back must be served, got {} ({:?})",
        answer.status, answer.body
    );
    let result = &answer.body["MetricQueryResults"][0];
    let numbers = |member: &str| -> Vec<f64> {
        result[member]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an answered query carries {member}: {result:?}")
            })
            .iter()
            .map(|value| {
                value
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: {member} entries are numbers: {result:?}"))
            })
            .collect()
    };
    #[allow(clippy::cast_possible_truncation)]
    let x_axis_values = numbers("XAxisValues").into_iter().map(|x| x as i64).collect();
    (x_axis_values, numbers("MetricValues"))
}

/// What one call of the table below is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// Served: every point of the batch ingested under the name as sent.
    Served,
    /// Refused whole, with this status, error code and sentence; nothing ingested.
    Refused(u16, &'static str, &'static str),
}

/// RULE: a modelled constraint of either member `BatchPutMetricsRequest` takes off the
/// request boundary refuses no call of this service for the value it ADMITS LESS OF — a batch
/// whose `TrialComponentName` lies outside `ExperimentEntityName`'s grammar, or which carries
/// more points than `RawMetricDataList`'s `@length 1..10` admits, is served and every point is
/// ingested under that name exactly as sent — while a name stating no value at all, and a
/// batch stated below that list's modelled minimum, each refuse the whole call.
///
/// The rows differ along both members at once: the case of a letter, the characters a name
/// is made of, where a hyphen sits and the name's length (at the modelled maximum of 120
/// characters and past it), crossed with the batch's size (at the modelled maximum of 10
/// points, past it, and below the modelled minimum of 1), plus the row whose name states no
/// value.
#[tokio::test]
async fn no_modelled_constraint_taken_off_the_boundary_refuses_a_call() {
    let (router, engine) = emulator_with_engine();

    // `ExperimentEntityName` is `@length 1..120` with
    // `@pattern ^[a-z0-9](-*[a-z0-9]){0,119}$`, and `RawMetricDataList` is `@length 1..10`
    // (smithy_query query="shape" shape="ExperimentEntityName,RawMetricDataList"): each is
    // exercised at its published bound and past it.
    let at_max_length = "a".repeat(120);
    let past_max_length = "b".repeat(121);

    // (case, the `TrialComponentName` the call states, how many points it carries, its fate)
    let cases: Vec<(&str, &str, usize, Fate)> = vec![
        ("a name the grammar admits, one point", "tc-1", 1, Fate::Served),
        (
            "a name the grammar admits, the modelled batch maximum",
            "tc-2",
            10,
            Fate::Served,
        ),
        (
            "a name the grammar admits, one point past the modelled batch maximum",
            "tc-3",
            11,
            Fate::Served,
        ),
        (
            "a name at the modelled maximum length, far past the modelled batch maximum",
            &at_max_length,
            30,
            Fate::Served,
        ),
        (
            "a name one character past the modelled maximum length, past the batch maximum",
            &past_max_length,
            11,
            Fate::Served,
        ),
        (
            "an entirely uppercase name, past the modelled batch maximum",
            "TC-4",
            12,
            Fate::Served,
        ),
        (
            "a name of characters the grammar does not admit, past the batch maximum",
            "-tc_5.run/x ",
            11,
            Fate::Served,
        ),
        // The faults about either member this service refuses a call for: a name that states
        // no value at all, so the request named no trial component to associate its metrics
        // with, and a batch the request STATES carrying fewer points than its member's
        // modelled minimum.
        (
            "a name of blanks",
            "   ",
            11,
            Fate::Refused(400, "ValidationException", "Invalid resource."),
        ),
        (
            "a batch stating no data point at all",
            "tc-6",
            0,
            Fate::Refused(
                400,
                "ValidationException",
                "MetricData must contain at least 1 item.",
            ),
        ),
    ];

    for (case, component, count, fate) in &cases {
        let answer = send(
            &router,
            "PUT",
            "/BatchPutMetrics",
            &json!({
                "TrialComponentName": component,
                "MetricData": points(*count),
            }),
        )
        .await;

        match fate {
            Fate::Served => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: no modelled constraint off the boundary refuses the call, \
                     got {} ({:?})",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.body["Errors"].as_array().map(Vec::len),
                    Some(0),
                    "case {case:?}: every point was ingested, so Errors is [], got {:?}",
                    answer.body
                );
                let held = engine
                    .state::<MetricsState>()
                    .lock()
                    .components
                    .contains_key(*component);
                assert!(
                    held,
                    "case {case:?}: the store key is the name as sent, got {:?}",
                    engine
                        .state::<MetricsState>()
                        .lock()
                        .components
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                );
                let steps: Vec<i32> = (0..*count)
                    .map(|index| i32::try_from(index).expect("a small point count"))
                    .collect();
                let expected_steps: Vec<i64> = steps.iter().copied().map(i64::from).collect();
                let expected_values: Vec<f64> =
                    steps.iter().map(|step| f64::from(*step) + 0.5).collect();
                let read = iteration_read(&router, case, component).await;
                assert_eq!(
                    read,
                    (expected_steps, expected_values),
                    "case {case:?}: every point of the batch reads back under the name it was \
                     ingested under, got {read:?}"
                );
            }
            Fate::Refused(status, code, message) => {
                assert_eq!(
                    answer.status, *status,
                    "case {case:?}: expected the whole call refused with {status}, got {} ({:?})",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_type.as_deref(),
                    Some(*code),
                    "case {case:?}: expected the code {code}, got {:?}",
                    answer.error_type
                );
                assert_eq!(
                    answer.message(),
                    Some(*message),
                    "case {case:?}: expected the sentence {message:?}, got {:?}",
                    answer.body
                );
                let held = engine
                    .state::<MetricsState>()
                    .lock()
                    .components
                    .contains_key(*component);
                assert!(
                    !held,
                    "case {case:?}: a refused call ingests nothing, yet the store holds that name"
                );
            }
        }
    }
}
