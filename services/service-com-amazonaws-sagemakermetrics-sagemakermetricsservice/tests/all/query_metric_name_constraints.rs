// SPDX-License-Identifier: CC0-1.0

//! What a `BatchGetMetrics` query's own `MetricName` is held to, over the whole class of
//! names a query can carry.
//!
//! RULE: a query's `MetricName` is the KEY it selects a series by and is held to nothing
//! else: the bounds that member models (`@length 1..255`, `@pattern ^.+$`, as
//! `smithy_query(query="shape",shape="MetricName")` reports them) fail no query, so a name
//! past them selects whatever the ingest side stored under it — which is every name, since
//! the ingest side holds a point's own name to no such bound either. A name that states no
//! value at all — absent, `null`, empty or blank — names no series, so its query selects
//! nothing and stays `Complete` with two empty lists, as does a name nothing was stored
//! under.
//!
//! The length is exercised AT the published maximum and past it, in single-byte and in
//! three-byte characters alike, because a Smithy `@length` over a string counts CHARACTERS;
//! the one class `^.+$` does not find in a value, a line break, is exercised at each position
//! it can sit at.
//!
//! The suite drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request): it writes points through `BatchPutMetrics` and reads them back through
//! `BatchGetMetrics`, every row inside a batch whose siblings must be answered whatever the
//! row's own query does.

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

/// The trial component every point of this suite is written under.
const COMPONENT: &str = "tc-query-name";

/// The `Period`/`XAxisType` pair that keys a read to the iteration axis, so each point reads
/// back at the step it was written with.
const ITERATION_NUMBER: &str = "IterationNumber";

/// The series the sibling queries of every batch read, written with one point.
const SIBLING: &str = "anchor";

/// The step and value that sibling point carries.
const SIBLING_STEP: i64 = 9;
/// See [`SIBLING_STEP`].
const SIBLING_VALUE: f64 = 0.25;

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
             Credential=AKIDEXAMPLE/20261219/us-east-1/sagemaker/aws4_request, \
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

/// Write one point into `metric_name`'s series of [`COMPONENT`], at `step` with `value`.
async fn write_point(router: &MultiServiceRouter, metric_name: &str, step: i64, value: f64) {
    let (status, body) = send(
        router,
        "PUT",
        "/BatchPutMetrics",
        &json!({
            "TrialComponentName": COMPONENT,
            "MetricData": [{
                "MetricName": metric_name,
                "Timestamp": t0(),
                "Step": step,
                "Value": value,
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "writing the series {metric_name:?} must be served, got {status} ({body:?})"
    );
    assert_eq!(
        body["Errors"].as_array().map(Vec::len),
        Some(0),
        "writing the series {metric_name:?} must ingest its point, got {body:?}"
    );
}

/// One `MetricQuery` over the iteration axis, carrying `metric_name` as the row states it:
/// `None` leaves the member out of the query altogether.
fn query(metric_name: Option<&Value>) -> Value {
    let mut sent = json!({
        "ResourceArn": format!(
            "arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{COMPONENT}"
        ),
        "MetricStat": "Last",
        "Period": ITERATION_NUMBER,
        "XAxisType": ITERATION_NUMBER,
    });
    if let Some(metric_name) = metric_name {
        sent["MetricName"] = metric_name.clone();
    }
    sent
}

/// What one query of the table must be answered with: `Complete`, with these `XAxisValues`
/// and `MetricValues` — the empty lists for a query that selects nothing.
#[derive(Debug, Clone, PartialEq)]
struct Answered(Vec<i64>, Vec<f64>);

/// Assert one `MetricQueryResult` is what the row expects of it.
fn assert_answered(case: &str, position: &str, result: &Value, expected: &Answered) {
    let Answered(x_axis_values, metric_values) = expected;
    assert_eq!(
        result["Status"].as_str(),
        Some("Complete"),
        "case {case:?} ({position}): expected Status Complete, got {result:?}"
    );
    assert!(
        result.get("Message").is_none(),
        "case {case:?} ({position}): a Complete result states nothing, got {result:?}"
    );
    let numbers = |member: &str| -> Vec<f64> {
        result[member]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?} ({position}): expected {member}, got {result:?}")
            })
            .iter()
            .map(|value| {
                value.as_f64().unwrap_or_else(|| {
                    panic!(
                        "case {case:?} ({position}): {member} entries are numbers, \
                         got {result:?}"
                    )
                })
            })
            .collect()
    };
    #[allow(clippy::cast_possible_truncation)]
    let actual_x: Vec<i64> = numbers("XAxisValues").into_iter().map(|x| x as i64).collect();
    let actual_values = numbers("MetricValues");
    assert_eq!(
        (&actual_x, &actual_values),
        (x_axis_values, metric_values),
        "case {case:?} ({position}): expected the selection \
         {x_axis_values:?}/{metric_values:?}, got {actual_x:?}/{actual_values:?}"
    );
}

/// RULE (see the module header): a query's `MetricName` selects the series stored under it
/// whatever the bounds that member models say about the value, and a name stating no value at
/// all selects nothing — neither being a failure of that query.
///
/// Every row is sent as the MIDDLE query of a batch whose first and last queries read a
/// series that exists, so one query's answer is also shown to be its own: it reports nothing
/// about its siblings, and nothing about them is withheld.
#[tokio::test]
async fn a_query_name_selects_its_series_whatever_its_modelled_bounds_say() {
    let router = emulator();

    // `MetricName` is `@length 1..255` with `@pattern ^.+$` (smithy_query query="shape"
    // shape="MetricName"), and a Smithy `@length` over a string counts CHARACTERS: the bound
    // is exercised at that maximum and past it, in single-byte and in three-byte characters
    // alike, and a name past it selects its series like any other.
    let at_max_length = "n".repeat(255);
    let past_max_length = "n".repeat(256);
    // Far past that maximum, and still inside the store's own name cap, which is the one
    // bound a name is held to (`crate::state::MAX_NAME_BYTES`).
    let far_past_max_length = "n".repeat(1_000);
    let wide_at_max_length = "\u{640d}".repeat(255);
    let wide_past_max_length = "\u{640d}".repeat(256);
    // The one class `^.+$` does not find in a value.
    let with_a_line_break = "loss\nrate";

    // The series this suite writes: one point each, read back by the rows that name them.
    write_point(&router, SIBLING, SIBLING_STEP, SIBLING_VALUE).await;
    write_point(&router, "loss", 0, 1.5).await;
    write_point(&router, &at_max_length, 1, 2.5).await;
    write_point(&router, &wide_at_max_length, 2, 3.5).await;
    write_point(&router, &past_max_length, 3, 4.5).await;
    write_point(&router, &wide_past_max_length, 4, 5.5).await;
    write_point(&router, &far_past_max_length, 5, 6.5).await;
    write_point(&router, with_a_line_break, 6, 7.5).await;

    // (case, what the query carried for `MetricName`, how it must be answered)
    let rows: Vec<(&str, Option<Value>, Answered)> = vec![
        (
            "the name a point was written under",
            Some(json!("loss")),
            Answered(vec![0], vec![1.5]),
        ),
        (
            "a name at the modelled maximum length",
            Some(json!(at_max_length)),
            Answered(vec![1], vec![2.5]),
        ),
        (
            "a multi-byte name at the modelled maximum length",
            Some(json!(wide_at_max_length)),
            Answered(vec![2], vec![3.5]),
        ),
        (
            "a name within the bounds that nothing was written under",
            Some(json!("unwritten")),
            Answered(Vec::new(), Vec::new()),
        ),
        (
            "one character past the modelled maximum length",
            Some(json!(past_max_length)),
            Answered(vec![3], vec![4.5]),
        ),
        (
            "a multi-byte name one character past the modelled maximum length",
            Some(json!(wide_past_max_length)),
            Answered(vec![4], vec![5.5]),
        ),
        (
            "far past the modelled maximum length",
            Some(json!(far_past_max_length)),
            Answered(vec![5], vec![6.5]),
        ),
        // `^.+$` is anchored at both ends over a run of characters none of which is a line
        // break, so a name carrying one is outside the expression wherever it sits — and
        // selects its series all the same.
        (
            "a line break inside the name",
            Some(json!(with_a_line_break)),
            Answered(vec![6], vec![7.5]),
        ),
        (
            "a line break ending a name nothing was written under",
            Some(json!("loss\n")),
            Answered(Vec::new(), Vec::new()),
        ),
        (
            "a line break opening a name nothing was written under",
            Some(json!("\nloss")),
            Answered(Vec::new(), Vec::new()),
        ),
        (
            "a name of several lines nothing was written under",
            Some(json!("loss\r\nrate\r\n")),
            Answered(Vec::new(), Vec::new()),
        ),
        // A name that states NO value names no series, however it says nothing, so its query
        // selects nothing.
        (
            "nothing at all",
            Some(json!("")),
            Answered(Vec::new(), Vec::new()),
        ),
        (
            "a name of blanks",
            Some(json!("   ")),
            Answered(Vec::new(), Vec::new()),
        ),
        (
            "a name of blanks of several kinds",
            Some(json!(" \t\r\n ")),
            Answered(Vec::new(), Vec::new()),
        ),
        (
            "a null name",
            Some(Value::Null),
            Answered(Vec::new(), Vec::new()),
        ),
        ("no name member at all", None, Answered(Vec::new(), Vec::new())),
    ];

    let sibling = Answered(vec![SIBLING_STEP], vec![SIBLING_VALUE]);
    let sibling_query = query(Some(&json!(SIBLING)));
    for (case, metric_name, expected) in &rows {
        let (status, body) = send(
            &router,
            "POST",
            "/BatchGetMetrics",
            &json!({
                "MetricQueries": [
                    sibling_query.clone(),
                    query(metric_name.as_ref()),
                    sibling_query.clone(),
                ],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a query's fate is reported inside a 200, got {status} ({body:?})"
        );
        let results = body["MetricQueryResults"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected MetricQueryResults, got {body:?}"));
        assert_eq!(
            results.len(),
            3,
            "case {case:?}: one result per query, got {results:?}"
        );
        assert_answered(case, "the query under test", &results[1], expected);
        assert_answered(case, "the first sibling", &results[0], &sibling);
        assert_answered(case, "the last sibling", &results[2], &sibling);
    }

    // Reading is reporting: every series this suite wrote still answers exactly what it did
    // before the queries above, so no query consumed or changed anything.
    let (status, body) = send(
        &router,
        "POST",
        "/BatchGetMetrics",
        &json!({ "MetricQueries": [query(Some(&json!("loss")))] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"after every query\": the read-back must be served, got {status} ({body:?})"
    );
    assert_answered(
        "after every query",
        "the written series",
        &body["MetricQueryResults"][0],
        &Answered(vec![0], vec![1.5]),
    );
}
