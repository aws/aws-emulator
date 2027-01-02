// SPDX-License-Identifier: CC0-1.0

//! WHICH modelled `PutMetricsErrorCode` one data point of a `BatchPutMetrics` batch earns,
//! over the whole class of faults a point can carry.
//!
//! RULE: the code a point is reported with names the CLASS of its fault, as the model
//! documents each code (`smithy_query(query="shape",shape="BatchPutMetricsError")`): data
//! this service cannot STORE — a point that addresses no series, or a name longer than this
//! store holds — is "The metric data failed validation.", so it is `VALIDATION_ERROR`; "The
//! maximum amount of metrics per resource is exceeded." is `METRIC_LIMIT_EXCEEDED` and
//! reports an AMOUNT of metrics held past a cap, not the size of a name; and "An internal
//! error occured." is `INTERNAL_ERROR`, which is what INGESTING a point fails with when there
//! is no measurement to store — a `Value` that is not a number, the member being a plain
//! double no constraint of which such a value breaks.
//!
//! What the constraints a point's members MODEL say about its values faults nothing: a
//! `MetricName` past the modelled `@length` maximum or carrying a character its modelled
//! `@pattern` would not find, and a `Step` below the modelled `@range` minimum, are the
//! opaque key and the iteration the point is stored under and read back by — a name made of
//! nothing but blanks included.
//!
//! The suite drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), reads an ingested point back through `BatchGetMetrics`, and inspects the shared
//! store where a reported point must have left nothing behind.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ops::types::PUT_METRICS_ERROR_CODE_VALUES;
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::state::{
    MAX_METRIC_NAMES_PER_TRIAL_COMPONENT, MAX_NAME_BYTES,
};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ComAmazonawsSagemakermetricsSagemakermetricsserviceState as MetricsState;
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The epoch second every point in this suite is written at: inside the window the ingest
/// side holds a point to (`crate::ingestion_window`), so every case is judged on what it
/// varies rather than on the instant it writes at.
fn t0() -> i64 {
    crate::ingestion_window::recent_epoch_second()
}

/// The `Period`/`XAxisType` pair that keys a read to the iteration axis, so a point reads
/// back at the step it was written with.
const ITERATION_NUMBER: &str = "IterationNumber";

/// The series every row writes a sibling point into: it must be ingested whatever the row's
/// own point earns.
const SIBLING: &str = "anchor";

/// `PutMetricsErrorCode` members, as the model lists them.
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
/// See [`VALIDATION_ERROR`].
const METRIC_LIMIT_EXCEEDED: &str = "METRIC_LIMIT_EXCEEDED";
/// See [`VALIDATION_ERROR`].
const CONFLICT_ERROR: &str = "CONFLICT_ERROR";
/// See [`VALIDATION_ERROR`].
const INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// What this handler must do with one data point.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fate {
    /// Stored under the name as sent, holding this value.
    Ingested(f64),
    /// Reported at the point's own index with this modelled code, storing nothing.
    Reported(&'static str),
}

/// One emulator with this service mounted on a single shared engine, exactly as the router
/// mounts it, plus that engine — the store is read directly where a reported point must have
/// written nothing.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are the framework's business and are not what this suite pins.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Dispatch one restJson1 request and return `(status, parsed body)`.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: &Value) -> (u16, Value) {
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
             Credential=AKIDEXAMPLE/20261225/us-east-1/sagemaker/aws4_request, \
             SignedHeaders=host, Signature=not-verified",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{method} {path}: response body is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// Ingest `data` for `component` and return the `(MetricIndex, Code)` pairs the answer
/// reported, in the order they arrived. Every code is checked to be a modelled one.
async fn put(
    router: &MultiServiceRouter,
    case: &str,
    component: &str,
    data: Vec<Value>,
) -> Vec<(i64, String)> {
    let (status, body) = send(
        router,
        "PUT",
        "/BatchPutMetrics",
        &json!({ "TrialComponentName": component, "MetricData": data }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a point's fate is reported inside a 200, got {status} ({body:?})"
    );
    let errors = body["Errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: Errors is on every answer, got {body:?}"))
        .clone();
    errors
        .iter()
        .map(|entry| {
            let code = entry["Code"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an entry carries a Code: {errors:?}"));
            assert!(
                PUT_METRICS_ERROR_CODE_VALUES.contains(&code),
                "case {case:?}: code {code:?} is not a modelled PutMetricsErrorCode"
            );
            let index = entry["MetricIndex"]
                .as_i64()
                .unwrap_or_else(|| panic!("case {case:?}: an entry names an index: {errors:?}"));
            (index, code.to_string())
        })
        .collect()
}

/// One `RawMetricData` entry stating every member.
fn point(metric_name: &str, step: i32, value: f64) -> Value {
    json!({
        "MetricName": metric_name,
        "Timestamp": t0(),
        "Step": step,
        "Value": value,
    })
}

/// The values the store holds for `(component, metric_name)`, as written.
fn stored_values(
    engine: &engine::InMemoryEngine,
    component: &str,
    metric_name: &str,
) -> Option<Vec<f64>> {
    engine
        .state::<MetricsState>()
        .lock()
        .components
        .get(component)
        .and_then(|metrics| metrics.series.get(metric_name))
        .map(|series| series.iter().map(|datum| datum.value).collect())
}

/// The `MetricValues` one query of `metric_name` on the iteration axis answers with.
async fn read_series(
    router: &MultiServiceRouter,
    case: &str,
    component: &str,
    metric_name: &str,
) -> Vec<f64> {
    let (status, body) = send(
        router,
        "POST",
        "/BatchGetMetrics",
        &json!({ "MetricQueries": [{
            "MetricName": metric_name,
            "ResourceArn": format!(
                "arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{component}"
            ),
            "MetricStat": "Last",
            "Period": ITERATION_NUMBER,
            "XAxisType": ITERATION_NUMBER,
        }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back must be served, got {status} ({body:?})"
    );
    let result = &body["MetricQueryResults"][0];
    result["MetricValues"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: an answered query carries MetricValues: {result:?}"))
        .iter()
        .map(|value| {
            value
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: MetricValues entries are doubles: {result:?}"))
        })
        .collect()
}

/// RULE: a point this service cannot STORE earns the code the model documents as "The metric
/// data failed validation.", and a point that states no measurement to store earns the one
/// documented as "An internal error occured." — each at its own index and storing nothing,
/// while a point this store can hold and that IS a measurement is ingested under the name as
/// sent, whatever the constraints its members model say about its values.
///
/// The rows span the classes of data a point can be faulted for — which member carries the
/// value (`MetricName`, `Step`, `Value`), the bound or expression the model declares for it
/// (`@length 1..255` and `@pattern ^.+$` on the name, `@range min 0` on the step, as
/// `smithy_query(query="shape",shape="RawMetricData")` reports them, none of which faults a
/// point), and what the point states at all (a `Value` stated as the quoted spelling this
/// codec reads a float from, and a point stating no `Value`), and whether a point carries a
/// fault of each class at once — so the code is pinned to the class of the fault rather than
/// to one spelling of it.
#[tokio::test]
async fn metric_data_at_fault_earns_the_modelled_code_of_its_class() {
    let (router, engine) = emulator_with_engine();
    let component = "tc-code-classes";

    // `MetricName` is `@length 1..255` counted in CHARACTERS, so the bound is exercised at
    // the published maximum and past it — and neither is a fault.
    let at_max_length = "n".repeat(255);
    let past_max_length = "n".repeat(256);
    // Another name past that maximum, for the row whose point states no measurement: a row
    // that stores nothing must not be checked against a series an earlier row wrote.
    let long_valueless_name = "q".repeat(256);
    // Past the store's own name cap, which is the one bound a name is still held to.
    let past_the_store_cap = "n".repeat(MAX_NAME_BYTES + 1);

    // (case, the name the point states, the point itself, its fate)
    let rows: Vec<(&str, &str, Value, Fate)> = vec![
        ("a word", "loss", point("loss", 0, 1.5), Fate::Ingested(1.5)),
        (
            "a name at the modelled maximum length",
            &at_max_length,
            point(&at_max_length, 0, 2.5),
            Fate::Ingested(2.5),
        ),
        // A key is any text with a character in it, so a name of blanks — and one carrying a
        // line break — is the series key its point is stored under.
        (
            "a name of nothing but blanks",
            "   ",
            point("   ", 0, 3.5),
            Fate::Ingested(3.5),
        ),
        (
            "a value unbounded above",
            "unbounded",
            json!({"MetricName": "unbounded", "Timestamp": t0(), "Step": 0, "Value": "Infinity"}),
            Fate::Ingested(f64::INFINITY),
        ),
        (
            "a name carrying no character at all",
            "",
            point("", 0, 4.5),
            Fate::Reported(VALIDATION_ERROR),
        ),
        (
            "a name past the store's own name cap",
            &past_the_store_cap,
            point(&past_the_store_cap, 0, 5.0),
            Fate::Reported(VALIDATION_ERROR),
        ),
        (
            "a name one character past the modelled maximum length",
            &past_max_length,
            point(&past_max_length, 0, 5.5),
            Fate::Ingested(5.5),
        ),
        (
            "a name carrying a line break, which the modelled expression does not find",
            "loss\nrate",
            point("loss\nrate", 0, 6.5),
            Fate::Ingested(6.5),
        ),
        (
            "a step below the modelled minimum",
            "negative-step",
            point("negative-step", -1, 7.5),
            Fate::Ingested(7.5),
        ),
        // `Value` is a plain double: a value that is not a number breaks no constraint the
        // member models, so the point is admitted as far as ingestion and fails there.
        (
            "a value that is not a number",
            "not-a-number",
            json!({"MetricName": "not-a-number", "Timestamp": t0(), "Step": 0, "Value": "NaN"}),
            Fate::Reported(INTERNAL_ERROR),
        ),
        (
            "a point stating no value at all",
            "valueless",
            json!({"MetricName": "valueless", "Timestamp": t0(), "Step": 0}),
            Fate::Reported(INTERNAL_ERROR),
        ),
        // Both at once: nothing about the name keeps the point from being stored, so what is
        // reported is the fault that remains — there is no measurement to store.
        (
            "a value that is not a number under a name past the modelled maximum length",
            &long_valueless_name,
            json!({
                "MetricName": long_valueless_name,
                "Timestamp": t0(),
                "Step": 0,
                "Value": "NaN",
            }),
            Fate::Reported(INTERNAL_ERROR),
        ),
        // A point the store cannot key a series for AND that states no measurement: whether
        // there is a measurement to store is asked before the store is reached, so the
        // ingestion class is the one reported.
        (
            "a value that is not a number under a name past the store's cap",
            &past_the_store_cap,
            json!({
                "MetricName": past_the_store_cap,
                "Timestamp": t0(),
                "Step": 0,
                "Value": "NaN",
            }),
            Fate::Reported(INTERNAL_ERROR),
        ),
    ];

    for (index, (case, metric_name, offending, fate)) in rows.iter().enumerate() {
        let step = i32::try_from(index).expect("one step per row fits in an integer");
        let errors = put(
            &router,
            case,
            component,
            vec![
                point(SIBLING, step, f64::from(step)),
                offending.clone(),
            ],
        )
        .await;

        match fate {
            Fate::Ingested(value) => {
                assert!(
                    errors.is_empty(),
                    "case {case:?}: a point this store can hold is ingested, got {errors:?}"
                );
                let held = stored_values(&engine, component, metric_name);
                assert_eq!(
                    held,
                    Some(vec![*value]),
                    "case {case:?}: the series key is the name as sent and holds the value \
                     sent, got {held:?}"
                );
            }
            Fate::Reported(code) => {
                assert_eq!(
                    errors,
                    vec![(1, (*code).to_string())],
                    "case {case:?}: expected only {code} at the offending point's index, \
                     got {errors:?}"
                );
                let held = stored_values(&engine, component, metric_name);
                assert_eq!(
                    held, None,
                    "case {case:?}: a reported point stores nothing, got {held:?}"
                );
            }
        }
    }

    // A name of blanks is addressable as the key it was stored under, so the rule holds
    // end-to-end and not only in the store.
    let read = read_series(&router, "a name of nothing but blanks", component, "   ").await;
    assert_eq!(
        read,
        vec![3.5],
        "case \"a name of nothing but blanks\": the point reads back under the name as sent, \
         got {read:?}"
    );

    // Every row's sibling point was ingested, whatever the point beside it earned.
    let count = i32::try_from(rows.len()).expect("a small row count");
    let siblings = stored_values(&engine, component, SIBLING);
    assert_eq!(
        siblings,
        Some((0..count).map(f64::from).collect::<Vec<_>>()),
        "every row's sibling is ingested whatever the point beside it earned, got {siblings:?}"
    );
}

/// RULE: `METRIC_LIMIT_EXCEEDED` reports what the model documents it for — an AMOUNT of
/// metrics held for one resource past what this store keeps — while the SIZE of a name the
/// caller chose is a fault in the data it sent, so it earns the validation code instead; and
/// a second value at a coordinate a series already holds is the conflict code, unchanged by
/// either.
#[tokio::test]
async fn an_amount_past_a_cap_is_the_only_metric_limit_fault() {
    let (router, engine) = emulator_with_engine();

    // One distinct metric name per point, filling the per-trial-component cap this emulator
    // keeps (`crate::state::MAX_METRIC_NAMES_PER_TRIAL_COMPONENT`), then one more.
    let amount = "tc-amount";
    let names: Vec<String> = (0..=MAX_METRIC_NAMES_PER_TRIAL_COMPONENT)
        .map(|nth| format!("m{nth:03}"))
        .collect();
    let filled: Vec<Value> = names[..MAX_METRIC_NAMES_PER_TRIAL_COMPONENT]
        .iter()
        .map(|name| point(name, 0, 1.0))
        .collect();
    let errors = put(&router, "names at the cap", amount, filled).await;
    assert!(
        errors.is_empty(),
        "case \"names at the cap\": a batch within the cap is ingested, got {errors:?}"
    );

    let past_cap = &names[MAX_METRIC_NAMES_PER_TRIAL_COMPONENT];
    let errors = put(
        &router,
        "one name past the cap",
        amount,
        vec![point(past_cap, 0, 1.0), point(&names[0], 1, 2.0)],
    )
    .await;
    assert_eq!(
        errors,
        vec![(0, METRIC_LIMIT_EXCEEDED.to_string())],
        "case \"one name past the cap\": an amount of metrics past the cap is the metric-limit \
         code, and only for the point that would exceed it, got {errors:?}"
    );

    // The same batch's second point wrote to a name already held, so it was ingested; a
    // DIFFERENT value at that same coordinate is the conflict code.
    let errors = put(
        &router,
        "a different value at a coordinate already held",
        amount,
        vec![point(&names[0], 1, 9.0)],
    )
    .await;
    assert_eq!(
        errors,
        vec![(0, CONFLICT_ERROR.to_string())],
        "case \"a different value at a coordinate already held\": expected the conflict code, \
         got {errors:?}"
    );

    // A trial component longer than this store holds (`crate::state::MAX_NAME_BYTES`): no
    // amount of metrics is exceeded, the name the caller sent is simply one this service
    // will not key its store by, so every point of the batch earns the validation code and
    // the store gains no entry.
    let long_component = "c".repeat(MAX_NAME_BYTES + 1);
    let errors = put(
        &router,
        "a trial component longer than the store holds",
        &long_component,
        vec![point("loss", 0, 1.0), point("other", 0, 2.0)],
    )
    .await;
    assert_eq!(
        errors,
        vec![
            (0, VALIDATION_ERROR.to_string()),
            (1, VALIDATION_ERROR.to_string()),
        ],
        "case \"a trial component longer than the store holds\": the size of a submitted name \
         is a validation fault at every point's index, got {errors:?}"
    );
    assert!(
        !engine
            .state::<MetricsState>()
            .lock()
            .components
            .contains_key(&long_component),
        "case \"a trial component longer than the store holds\": a reported batch leaves no \
         entry behind"
    );
}
