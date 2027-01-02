// SPDX-License-Identifier: CC0-1.0

//! How a `MetricQuery`'s `Period` and `XAxisType` are read against each other.
//!
//! RULE: the two members are iteration-keyed together or neither is, and that requirement
//! is judged on the values AS SENT — only `IterationNumber` keys either member to the
//! iteration axis, so every other value it carries, one the model enumerates for that
//! member and one it enumerates for neither alike, is a value that does not. A query asking
//! for the iteration axis in one member while the other states anything else therefore
//! contradicts itself: it is answered `Status=ValidationError` with the sentence naming the
//! member that has to change, and with no `XAxisValues`/`MetricValues` at all. A member
//! that STATES NO VALUE states no axis to disagree with, so such a query selects nothing
//! and is `Complete` with two empty lists, as does a query whose two members agree.
//!
//! Each row is answered positionally beside a control query on the iteration axis, which
//! reads the whole series back in the same request: one query's fate never becomes its
//! siblings'.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ops::batch_get_metrics::{
    ITERATION_NUMBER, PERIOD_PAIRING_MESSAGE, X_AXIS_TYPE_PAIRING_MESSAGE,
};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The trial component every point in this suite is written under.
const COMPONENT: &str = "tc-axis-pairing";

/// The series every query in this suite reads.
const METRIC: &str = "loss";

/// The iterations the series holds, and the value at each: the control query reads exactly
/// these back.
const SERIES: [(i32, f64); 3] = [(0, 0.9), (1, 0.6), (2, 0.4)];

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
             Credential=AKIDEXAMPLE/20261129/us-east-1/sagemaker/aws4_request, \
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

/// One query over the suite's series, carrying whatever the row states for the two axis
/// members. A member the row leaves `Value::Null` is not written into the body at all, so
/// the request genuinely states no value for it.
fn query(period: &Value, x_axis_type: &Value) -> Value {
    let mut members = serde_json::Map::new();
    members.insert("MetricName".to_string(), json!(METRIC));
    members.insert(
        "ResourceArn".to_string(),
        json!(format!(
            "arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{COMPONENT}"
        )),
    );
    members.insert("MetricStat".to_string(), json!("Last"));
    if !period.is_null() {
        members.insert("Period".to_string(), period.clone());
    }
    if !x_axis_type.is_null() {
        members.insert("XAxisType".to_string(), x_axis_type.clone());
    }
    Value::Object(members)
}

/// What a query must be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answered {
    /// `Complete`, with both value lists present and empty: the query selected nothing.
    NothingMatched,
    /// `Complete`, with the whole series: the query read the points back.
    TheSeries,
    /// `Complete`, with the series reduced to the one bucket a whole-hour grouping puts it
    /// in: the query was evaluated on the timestamp axis instead.
    OneBucket,
    /// `ValidationError` with this sentence, and no value lists at all.
    Refused(&'static str),
}

/// Write the suite's series, once.
async fn write_series(router: &MultiServiceRouter) {
    let at = crate::ingestion_window::recent_epoch_second();
    let data: Vec<Value> = SERIES
        .iter()
        .map(|(step, value)| {
            json!({
                "MetricName": METRIC,
                "Timestamp": at + i64::from(*step),
                "Step": step,
                "Value": value,
            })
        })
        .collect();
    let (status, body) = send(
        router,
        "PUT",
        "/BatchPutMetrics",
        &json!({ "TrialComponentName": COMPONENT, "MetricData": data }),
    )
    .await;
    assert_eq!(
        status, 200,
        "writing the suite's series: expected 200, got {status} ({body:?})"
    );
    assert_eq!(
        body["Errors"].as_array().map(Vec::len),
        Some(0),
        "writing the suite's series: every point is ingested, got {:?}",
        body["Errors"]
    );
}

/// Assert one result is what the row says it must be.
fn assert_answered(case: &str, position: &str, result: &Value, expected: Answered) {
    match expected {
        Answered::Refused(message) => {
            assert_eq!(
                (result["Status"].as_str(), result["Message"].as_str()),
                (Some("ValidationError"), Some(message)),
                "case {case:?} ({position}): expected the pairing refusal {message:?}, got \
                 {result:?}"
            );
            assert!(
                result.get("XAxisValues").is_none() && result.get("MetricValues").is_none(),
                "case {case:?} ({position}): a failing result carries no value list at all, \
                 got {result:?}"
            );
        }
        Answered::NothingMatched => {
            assert_eq!(
                (
                    result["Status"].as_str(),
                    result.get("Message").cloned(),
                    result["XAxisValues"].as_array().map(Vec::len),
                    result["MetricValues"].as_array().map(Vec::len),
                ),
                (Some("Complete"), None, Some(0), Some(0)),
                "case {case:?} ({position}): expected Complete with two empty lists, got \
                 {result:?}"
            );
        }
        Answered::OneBucket => {
            // The series is written inside one hour, so an hourly grouping reduces it to a
            // single bucket holding the latest value.
            let latest = SERIES
                .last()
                .map(|(_, value)| *value)
                .expect("the suite writes a series");
            assert_eq!(
                (
                    result["Status"].as_str(),
                    result["XAxisValues"].as_array().map(Vec::len),
                    result["MetricValues"].as_array().cloned(),
                ),
                (Some("Complete"), Some(1), Some(vec![json!(latest)])),
                "case {case:?} ({position}): expected the series in one hourly bucket, got \
                 {result:?}"
            );
        }
        Answered::TheSeries => {
            let x: Vec<Value> = SERIES.iter().map(|(step, _)| json!(step)).collect();
            let values: Vec<Value> = SERIES.iter().map(|(_, value)| json!(value)).collect();
            assert_eq!(
                (
                    result["Status"].as_str(),
                    result["XAxisValues"].as_array().cloned(),
                    result["MetricValues"].as_array().cloned(),
                ),
                (Some("Complete"), Some(x), Some(values)),
                "case {case:?} ({position}): expected the whole series, got {result:?}"
            );
        }
    }
}

/// RULE: over the class of values either axis member can carry — an enumerated one, one the
/// model enumerates for neither member, and no value at all — a query is refused exactly
/// when one member asks for the iteration axis and the other states something that is not
/// it.
#[tokio::test]
async fn the_two_axis_members_are_read_against_each_other_as_sent() {
    let router = emulator();
    write_series(&router).await;

    // (case, Period as sent, XAxisType as sent, how the query must be answered)
    let rows: Vec<(&str, Value, Value, Answered)> = vec![
        // Both name the iteration axis: the query is evaluated and reads the series back.
        (
            "both iteration-keyed",
            json!(ITERATION_NUMBER),
            json!(ITERATION_NUMBER),
            Answered::TheSeries,
        ),
        // Neither does: the query is evaluated, on the timestamp axis, where an hourly
        // grouping puts this whole series in one bucket.
        (
            "neither iteration-keyed",
            json!("OneHour"),
            json!("Timestamp"),
            Answered::OneBucket,
        ),
        // One enumerated value against the other: the period has to change.
        (
            "an enumerated period against the iteration axis",
            json!("OneMinute"),
            json!(ITERATION_NUMBER),
            Answered::Refused(PERIOD_PAIRING_MESSAGE),
        ),
        (
            "the iteration period against the timestamp axis",
            json!(ITERATION_NUMBER),
            json!("Timestamp"),
            Answered::Refused(X_AXIS_TYPE_PAIRING_MESSAGE),
        ),
        // A value the model enumerates for neither member is not the iteration one either,
        // so it contradicts a sibling asking for the iteration axis exactly as an
        // enumerated value naming another period does.
        (
            "a period outside the enumeration against the iteration axis",
            json!("TenMinute"),
            json!(ITERATION_NUMBER),
            Answered::Refused(PERIOD_PAIRING_MESSAGE),
        ),
        (
            "a period spelled as a number of seconds",
            json!("60"),
            json!(ITERATION_NUMBER),
            Answered::Refused(PERIOD_PAIRING_MESSAGE),
        ),
        (
            "the enumerated period in another case",
            json!("iterationnumber"),
            json!(ITERATION_NUMBER),
            Answered::Refused(PERIOD_PAIRING_MESSAGE),
        ),
        (
            "an axis outside the enumeration against the iteration period",
            json!(ITERATION_NUMBER),
            json!("Epoch"),
            Answered::Refused(X_AXIS_TYPE_PAIRING_MESSAGE),
        ),
        (
            "the enumerated axis in another case",
            json!(ITERATION_NUMBER),
            json!("iterationnumber"),
            Answered::Refused(X_AXIS_TYPE_PAIRING_MESSAGE),
        ),
        // Neither member names the iteration axis, so there is nothing to contradict: the
        // unreadable period names no grouping, which selects nothing.
        (
            "both outside the enumeration",
            json!("TenMinute"),
            json!("Epoch"),
            Answered::NothingMatched,
        ),
        (
            "a period outside the enumeration on the timestamp axis",
            json!("TenMinute"),
            json!("Timestamp"),
            Answered::NothingMatched,
        ),
        // A member stating no value states no axis: nothing disagrees, and the query
        // selects nothing.
        (
            "no period at all",
            Value::Null,
            json!(ITERATION_NUMBER),
            Answered::NothingMatched,
        ),
        (
            "no axis at all",
            json!(ITERATION_NUMBER),
            Value::Null,
            Answered::NothingMatched,
        ),
        (
            "a period of blanks",
            json!("   "),
            json!(ITERATION_NUMBER),
            Answered::NothingMatched,
        ),
        (
            "an axis of blanks",
            json!(ITERATION_NUMBER),
            json!(" \t "),
            Answered::NothingMatched,
        ),
    ];

    let control = query(&json!(ITERATION_NUMBER), &json!(ITERATION_NUMBER));
    for (case, period, x_axis_type, expected) in rows {
        let subject = query(&period, &x_axis_type);
        // The row's query before and after a control query on the iteration axis: the
        // control reads the whole series back either way, so no query's fate is its
        // sibling's.
        for (position, queries) in [
            ("first of two", vec![subject.clone(), control.clone()]),
            ("last of two", vec![control.clone(), subject.clone()]),
        ] {
            let (status, body) = send(
                &router,
                "POST",
                "/BatchGetMetrics",
                &json!({ "MetricQueries": queries }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} ({position}): a query's own fault is reported inside a 200, \
                 got {status} ({body:?})"
            );
            let results = body["MetricQueryResults"].as_array().unwrap_or_else(|| {
                panic!("case {case:?} ({position}): expected results, got {body:?}")
            });
            assert_eq!(
                results.len(),
                2,
                "case {case:?} ({position}): expected one result per query, got {results:?}"
            );
            let (subject_result, control_result) = if position == "first of two" {
                (&results[0], &results[1])
            } else {
                (&results[1], &results[0])
            };
            assert_answered(case, position, subject_result, expected);
            assert_answered(case, position, control_result, Answered::TheSeries);
        }
    }
}
