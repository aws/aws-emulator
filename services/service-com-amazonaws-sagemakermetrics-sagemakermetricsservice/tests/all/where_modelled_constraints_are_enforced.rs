// SPDX-License-Identifier: CC0-1.0

//! WHERE this service enforces a modelled constraint of either of its batch operations.
//!
//! RULE: a constraint is enforced on the request's OWN member and nowhere inside a batch
//! item. A collection member the request STATES, carrying fewer items than that member's
//! modelled `@length` minimum, refuses the whole call with HTTP 400 `ValidationException`
//! and the constraint sentence naming the member and the minimum; the constraints on the
//! values INSIDE one item of such a batch — a data point's `MetricName` (`@length 1..255`,
//! `@pattern ^.+$`) and its `Step` (`@range min 0`), and a query's own `MetricName` — refuse
//! nothing at all: the point is ingested as sent and the query selects the series stored
//! under it, so a value one of those bounds excludes is stored at its own coordinate and
//! read back there, negative iterations in their place on the iteration axis.
//!
//! Every bound a row is built from is the model's own, as
//! `smithy_query(query="shape",shape="RawMetricDataList,MetricQueryList,MetricName,Step")`
//! reports it (`RawMetricDataList` 1..10, `MetricQueryList` 1..100, `MetricName` 1..255 with
//! `^.+$`, `Step` min 0); each is exercised at the published bound and past it, and the
//! minima are exercised below, at and above.
//!
//! The suite drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request): what a `BatchPutMetrics` ingests is read back through `BatchGetMetrics`, so an
//! item is shown to be in the store rather than merely unreported.

use std::sync::Arc;

use serde_json::{json, Value};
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

/// The trial component this suite writes under and reads back.
const COMPONENT: &str = "tc-constraint-placement";

/// One emulator with this service mounted on a single shared engine, exactly as the router
/// mounts it in production.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are the framework's business and are not what this suite pins.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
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
             Credential=AKIDEXAMPLE/20261229/us-east-1/sagemaker/aws4_request, \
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

/// One `RawMetricData` entry, with `Step` stated only when the row states one.
fn point(metric_name: &str, step: Option<i32>, value: f64) -> Value {
    let mut entry = json!({
        "MetricName": metric_name,
        "Timestamp": t0(),
        "Value": value,
    });
    if let Some(step) = step {
        entry["Step"] = json!(step);
    }
    entry
}

/// One `MetricQuery` reading `metric_name`'s series on the iteration axis.
fn query(metric_name: &str) -> Value {
    json!({
        "MetricName": metric_name,
        "ResourceArn": format!(
            "arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{COMPONENT}"
        ),
        "MetricStat": "Last",
        "Period": ITERATION_NUMBER,
        "XAxisType": ITERATION_NUMBER,
    })
}

/// The `(XAxisValues, MetricValues)` the one query of a `BatchGetMetrics` answers with, after
/// asserting the result is `Complete` and carries both lists.
async fn read_series(router: &MultiServiceRouter, case: &str, metric_name: &str) -> (Vec<i64>, Vec<f64>) {
    let (status, body) = send(
        router,
        "POST",
        "/BatchGetMetrics",
        &json!({ "MetricQueries": [query(metric_name)] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back must be served, got {status} ({body:?})"
    );
    let result = &body["MetricQueryResults"][0];
    assert_eq!(
        result["Status"].as_str(),
        Some("Complete"),
        "case {case:?}: a query naming a stored series is Complete, got {result:?}"
    );
    let numbers = |member: &str| -> Vec<f64> {
        result[member]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected {member}, got {result:?}"))
            .iter()
            .map(|value| {
                value.as_f64().unwrap_or_else(|| {
                    panic!("case {case:?}: {member} entries are numbers, got {result:?}")
                })
            })
            .collect()
    };
    #[allow(clippy::cast_possible_truncation)]
    let x_axis = numbers("XAxisValues")
        .into_iter()
        .map(|x| x as i64)
        .collect();
    (x_axis, numbers("MetricValues"))
}

/// One row of the boundary table: the case, the method and path it is sent to, the body as
/// sent, the status it is answered at, and the sentence that answer states.
type BoundaryRow = (&'static str, &'static str, &'static str, Value, u16, Option<&'static str>);

/// RULE (see the module header), the boundary half: a collection the request STATES below its
/// member's modelled minimum refuses the whole call with the constraint sentence, while a
/// member the request states no value for at all keeps the refusal its own absence earns and
/// a collection at or above the minimum is served.
///
/// The rows span what the rule generalises over: which operation and which member carries the
/// collection, how many items it holds (none, one, and the model's own maximum), and every
/// spelling of stating no collection at all (absent, `null`).
#[tokio::test]
async fn a_batch_stated_below_its_modelled_minimum_refuses_the_whole_call() {
    let router = emulator();
    let one_point = point("loss", Some(0), 1.5);

    // (case, method, path, the body as sent, the status, the sentence the body states)
    let rows: Vec<BoundaryRow> = vec![
        (
            "put: a batch carrying no point",
            "PUT",
            "/BatchPutMetrics",
            json!({"TrialComponentName": COMPONENT, "MetricData": []}),
            400,
            Some("MetricData must contain at least 1 item."),
        ),
        (
            "put: a batch carrying one point",
            "PUT",
            "/BatchPutMetrics",
            json!({"TrialComponentName": COMPONENT, "MetricData": [one_point.clone()]}),
            200,
            None,
        ),
        (
            "put: a batch at the model's own maximum",
            "PUT",
            "/BatchPutMetrics",
            json!({
                "TrialComponentName": COMPONENT,
                "MetricData": (0..10)
                    .map(|step| point("at-the-maximum", Some(step), f64::from(step)))
                    .collect::<Vec<_>>(),
            }),
            200,
            None,
        ),
        (
            // A member the request states NO value for broke no minimum: it stated no
            // collection at all, which is the refusal that member's own absence earns.
            "put: the batch member is null",
            "PUT",
            "/BatchPutMetrics",
            json!({"TrialComponentName": COMPONENT, "MetricData": Value::Null}),
            500,
            Some("Unhandled internal failure"),
        ),
        (
            "put: no batch member at all",
            "PUT",
            "/BatchPutMetrics",
            json!({"TrialComponentName": COMPONENT}),
            500,
            Some("Unhandled internal failure"),
        ),
        (
            "get: a batch carrying no query",
            "POST",
            "/BatchGetMetrics",
            json!({"MetricQueries": []}),
            500,
            None,
        ),
        (
            "get: a batch carrying one query",
            "POST",
            "/BatchGetMetrics",
            json!({"MetricQueries": [query("loss")]}),
            200,
            None,
        ),
        (
            "get: the batch member is null",
            "POST",
            "/BatchGetMetrics",
            json!({"MetricQueries": Value::Null}),
            500,
            None,
        ),
    ];

    for (case, method, path, body, expected_status, sentence) in &rows {
        let (status, answered) = send(&router, method, path, body).await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected status {expected_status}, got {status} ({answered:?})"
        );
        let stated = answered
            .get("message")
            .or_else(|| answered.get("Message"))
            .and_then(Value::as_str);
        assert_eq!(
            stated, *sentence,
            "case {case:?}: expected the sentence {sentence:?}, got {stated:?}"
        );
    }
}

/// RULE (see the module header), the per-item half: a value a BATCH ITEM's own member
/// constrains refuses nothing — the point is ingested as sent and the query carrying that
/// same value reads it back at the coordinate it was written at.
///
/// The rows differ along which member carries the value and how far outside its modelled
/// bound it sits: a name at the modelled maximum length, one character past it, far past it
/// and in multi-byte characters, a name carrying the one class its modelled expression does
/// not find (a line break) at each position it can sit at, and a step at the modelled minimum,
/// one below it and at the far end of the member's own width.
#[tokio::test]
async fn a_value_a_batch_items_member_constrains_refuses_no_item() {
    let router = emulator();

    // `MetricName` is `@length 1..255 @pattern ^.+$` and `Step` is `@range min 0`
    // (smithy_query query="shape" shape="MetricName,Step"); a Smithy `@length` over a string
    // counts CHARACTERS, so the bound is exercised in single-byte and in three-byte
    // characters alike. Every name stays inside the store's own key cap
    // (`crate::state::MAX_NAME_BYTES`), which is the one bound a name is held to.
    let at_max_length = "n".repeat(255);
    let past_max_length = "n".repeat(256);
    let far_past_max_length = "n".repeat(1_000);
    let wide_past_max_length = "\u{640d}".repeat(256);

    // (case, the name the item carries, the step it states, the value)
    let rows: Vec<(&str, &str, Option<i32>, f64)> = vec![
        ("a name at the modelled maximum length", &at_max_length, Some(0), 1.5),
        (
            "a name one character past the modelled maximum length",
            &past_max_length,
            Some(1),
            2.5,
        ),
        (
            "a name far past the modelled maximum length",
            &far_past_max_length,
            Some(2),
            3.5,
        ),
        (
            "a multi-byte name past the modelled maximum length",
            &wide_past_max_length,
            Some(3),
            4.5,
        ),
        ("a line break inside the name", "loss\nrate", Some(4), 5.5),
        ("a line break ending the name", "loss\n", Some(5), 6.5),
        ("a line break opening the name", "\nloss", Some(6), 7.5),
        ("a name of nothing but blanks", "   ", Some(7), 8.5),
        ("a step at the modelled minimum", "step-at-the-minimum", Some(0), 9.5),
        ("a step one below the modelled minimum", "step-below", Some(-1), 10.5),
        (
            "the most negative step the member's width holds",
            "step-far-below",
            Some(i32::MIN),
            11.5,
        ),
        ("a line break in a name carrying a negative step", "warm\nup", Some(-3), 12.5),
    ];

    for (case, metric_name, step, value) in &rows {
        let (status, body) = send(
            &router,
            "PUT",
            "/BatchPutMetrics",
            &json!({
                "TrialComponentName": COMPONENT,
                "MetricData": [point(metric_name, *step, *value)],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a point's fate is reported inside a 200, got {status} ({body:?})"
        );
        let errors = body["Errors"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected Errors, got {body:?}"));
        assert!(
            errors.is_empty(),
            "case {case:?}: a bound on an item's own member refuses no item, got {errors:?}"
        );

        let expected_x = step.map(i64::from).expect("every row states a step");
        let read = read_series(&router, case, metric_name).await;
        assert_eq!(
            read,
            (vec![expected_x], vec![*value]),
            "case {case:?}: the item reads back at the coordinate it states, got {read:?}"
        );
    }
}

/// RULE (see the module header), on the axis a series is reported on: an iteration below the
/// `Step` member's modelled minimum occupies its own place in the series, so a read on the
/// iteration axis reports every stored iteration ascending in x, those below zero among them.
///
/// The rows differ along how many iterations below zero a series holds and where they sit
/// relative to the non-negative ones, and the series is written in an order that is NOT the
/// ascending one, so the order reported is the axis's rather than the order of writing.
#[tokio::test]
async fn a_series_on_the_iteration_axis_reports_iterations_below_zero_in_their_place() {
    let router = emulator();

    // (case, the steps the series is written in, the iterations the read must report)
    let rows: Vec<(&str, Vec<i32>, Vec<i64>)> = vec![
        ("one iteration below zero", vec![0, -1], vec![-1, 0]),
        (
            "several below zero, written out of order",
            vec![2, -5, 0, -1],
            vec![-5, -1, 0, 2],
        ),
        ("every iteration below zero", vec![-2, -9], vec![-9, -2]),
    ];

    for (index, (case, written, expected_x)) in rows.iter().enumerate() {
        let series = format!("warmup-{index}");
        // Each point's value is its own iteration, so the read is checked against the x-axis
        // it reports rather than against one constant.
        for step in written {
            let (status, body) = send(
                &router,
                "PUT",
                "/BatchPutMetrics",
                &json!({
                    "TrialComponentName": COMPONENT,
                    "MetricData": [point(&series, Some(*step), f64::from(*step))],
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: writing iteration {step} must be served, got {status} ({body:?})"
            );
            assert_eq!(
                body["Errors"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: writing iteration {step} must ingest it, got {body:?}"
            );
        }

        let expected_values: Vec<f64> = expected_x
            .iter()
            .map(|step| {
                #[allow(clippy::cast_precision_loss)]
                let value = *step as f64;
                value
            })
            .collect();
        let read = read_series(&router, case, &series).await;
        assert_eq!(
            read,
            (expected_x.clone(), expected_values),
            "case {case:?}: expected the series ascending in x, got {read:?}"
        );
    }
}
