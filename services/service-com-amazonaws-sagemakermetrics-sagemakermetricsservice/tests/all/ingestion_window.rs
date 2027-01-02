// SPDX-License-Identifier: CC0-1.0

//! The window of instants `BatchPutMetrics` ingests a data point at.
//!
//! RULE: a data point is ingested only when the instant it names lies inside the span
//! around the CALL that this service ingests at — no further behind it than
//! `INGESTION_WINDOW_BEHIND` and no further ahead than `INGESTION_WINDOW_AHEAD`. A point
//! outside that span is reported at its own index with the modelled `VALIDATION_ERROR`,
//! stores nothing at all and stays unreadable afterwards, while every sibling of the same
//! batch inside the span is ingested and reads back.
//!
//! The span is measured from the call, never from a fixed instant, so the rows below are
//! OFFSETS from the test's own reading of the clock and every bound is exercised an hour
//! inside it and an hour past it — a margin no host's scheduling can close.
//!
//! This suite also holds the instant the rest of this crate's suites stamp their points
//! with ([`recent_epoch_second`]): a point is ingested for the window it falls in, so a
//! suite that writes one has to write it inside that window.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ops::batch_put_metrics::{
    INGESTION_WINDOW_AHEAD, INGESTION_WINDOW_BEHIND,
};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A whole hour, in seconds: the margin every row below sits inside or past a bound by.
const ONE_HOUR: i64 = 60 * 60;

/// A whole day, in seconds.
const ONE_DAY: i64 = 24 * ONE_HOUR;

/// The epoch second this process is running at.
fn now_epoch_second() -> i64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the host clock is at or after the epoch");
    i64::try_from(since_epoch.as_secs()).expect("an epoch second fits in a signed 64-bit count")
}

/// The hour [`recent_hour_start`] answers with, read from the clock ONCE per test binary.
///
/// Every suite in a run stamps its points with an instant derived from this one, so two
/// values computed from it minutes apart still describe the same hour — a row that computes
/// a bucket key cannot disagree with the point it was written beside because the clock
/// crossed an hour between the two readings.
static RECENT_HOUR_START: OnceLock<i64> = OnceLock::new();

/// The first second of the hour before the one this process started its first write in.
///
/// Aligned to the hour so a suite can state the bucket a point falls in for every `Period`
/// as an offset from it, and a whole hour back so a point stamped an hour past it is still
/// behind the call rather than ahead of it.
pub(crate) fn recent_hour_start() -> i64 {
    *RECENT_HOUR_START.get_or_init(|| {
        let now = now_epoch_second();
        now - now.rem_euclid(ONE_HOUR) - ONE_HOUR
    })
}

/// The instant this crate's suites stamp a data point with: 20 seconds into a minute, 200
/// seconds into a five-minute window and 800 seconds into an hour, so each `Period` puts it
/// in a different bucket — and between one and two hours behind the call, which is inside
/// the window the ingest side holds a point to.
pub(crate) fn recent_epoch_second() -> i64 {
    recent_hour_start() + 800
}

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

/// A SageMaker trial-component reference for `component`.
fn trial_component_arn(component: &str) -> String {
    format!("arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{component}")
}

/// Read one series back on the iteration axis, as the `(XAxisValues, MetricValues)` pair
/// the query was answered with.
async fn read_back(
    router: &MultiServiceRouter,
    component: &str,
    metric_name: &str,
) -> (Vec<i64>, Vec<f64>) {
    let (status, body) = send(
        router,
        "POST",
        "/BatchGetMetrics",
        &json!({ "MetricQueries": [{
            "MetricName": metric_name,
            "ResourceArn": trial_component_arn(component),
            "MetricStat": "Last",
            "Period": "IterationNumber",
            "XAxisType": "IterationNumber",
        }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "reading {metric_name:?} back: expected 200, got {status} ({body:?})"
    );
    let result = &body["MetricQueryResults"][0];
    assert_eq!(
        result["Status"].as_str(),
        Some("Complete"),
        "reading {metric_name:?} back: expected Complete, got {result:?}"
    );
    let x = result["XAxisValues"]
        .as_array()
        .unwrap_or_else(|| panic!("reading {metric_name:?} back: expected XAxisValues, {result:?}"))
        .iter()
        .map(|value| {
            value
                .as_i64()
                .unwrap_or_else(|| panic!("reading {metric_name:?} back: {result:?}"))
        })
        .collect();
    let values = result["MetricValues"]
        .as_array()
        .unwrap_or_else(|| panic!("reading {metric_name:?} back: expected MetricValues, {result:?}"))
        .iter()
        .map(|value| {
            value
                .as_f64()
                .unwrap_or_else(|| panic!("reading {metric_name:?} back: {result:?}"))
        })
        .collect();
    (x, values)
}

/// The indices of `Errors` entries carrying `VALIDATION_ERROR`, and the whole `Errors`
/// member as answered, for the assertion messages.
fn validation_error_indices(body: &Value) -> (Vec<i64>, Value) {
    let errors = body["Errors"]
        .as_array()
        .unwrap_or_else(|| panic!("expected an Errors member on every answer, got {body:?}"));
    let indices = errors
        .iter()
        .filter(|entry| entry["Code"].as_str() == Some("VALIDATION_ERROR"))
        .map(|entry| {
            entry["MetricIndex"]
                .as_i64()
                .unwrap_or_else(|| panic!("every error entry carries its index, got {entry:?}"))
        })
        .collect();
    (indices, body["Errors"].clone())
}

/// RULE: a point is ingested only for an instant inside the window around the call; a point
/// outside it is `VALIDATION_ERROR` at its own index, stores nothing, and its siblings
/// inside the window are ingested in the same batch.
///
/// One row per way of being inside or outside the span, on both sides of both bounds and
/// far past each of them, all in ONE batch so the per-index reporting is exercised as well.
#[tokio::test]
async fn a_point_is_ingested_only_for_an_instant_inside_the_window_around_the_call() {
    let router = emulator();
    let component = "tc-ingestion-window";
    let now = now_epoch_second();
    let behind = i64::try_from(INGESTION_WINDOW_BEHIND.as_secs()).expect("a span of seconds");
    let ahead = i64::try_from(INGESTION_WINDOW_AHEAD.as_secs()).expect("a span of seconds");

    // (case, the point's instant as an offset from the call, whether it is ingested)
    let rows: Vec<(&str, i64, bool)> = vec![
        ("four hundred days behind the call", -400 * ONE_DAY, false),
        ("an hour past the window behind", -(behind + ONE_HOUR), false),
        ("an hour inside the window behind", -(behind - ONE_HOUR), true),
        ("a day behind the call", -ONE_DAY, true),
        ("the call's own second", 0, true),
        ("an hour inside the window ahead", ahead - ONE_HOUR, true),
        ("an hour past the window ahead", ahead + ONE_HOUR, false),
        ("four hundred days ahead of the call", 400 * ONE_DAY, false),
    ];

    // One metric name per row, so each point has a series of its own to read back, and the
    // row's position in the batch is its `Step` as well as its index.
    let names: Vec<String> = (0..rows.len()).map(|index| format!("m{index}")).collect();
    let data: Vec<Value> = rows
        .iter()
        .zip(&names)
        .enumerate()
        .map(|(index, ((_, offset, _), name))| {
            json!({
                "MetricName": name,
                "Timestamp": now + offset,
                "Step": i32::try_from(index).expect("one step per row"),
                "Value": 1.0 + index as f64,
            })
        })
        .collect();

    let (status, body) = send(
        &router,
        "PUT",
        "/BatchPutMetrics",
        &json!({ "TrialComponentName": component, "MetricData": data }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a batch of points is answered 200 whatever each point's fate, got {status} ({body:?})"
    );

    let (reported, errors) = validation_error_indices(&body);
    let expected: Vec<i64> = rows
        .iter()
        .enumerate()
        .filter(|(_, (_, _, ingested))| !ingested)
        .map(|(index, _)| i64::try_from(index).expect("one index per row"))
        .collect();
    assert_eq!(
        reported, expected,
        "expected VALIDATION_ERROR at the indices of the points outside the window \
         ({expected:?}), got {errors:?}"
    );

    // A later write inside the window becomes readable; the rejected points do not, so they
    // were never stored rather than merely delayed.
    let (status, body) = send(
        &router,
        "PUT",
        "/BatchPutMetrics",
        &json!({ "TrialComponentName": component, "MetricData": [{
            "MetricName": "sentinel",
            "Timestamp": recent_epoch_second(),
            "Step": 0,
            "Value": 7.5,
        }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the sentinel write is served, got {status} ({body:?})"
    );
    assert_eq!(
        body["Errors"].as_array().map(Vec::len),
        Some(0),
        "the sentinel is inside the window, so nothing is reported for it: {:?}",
        body["Errors"]
    );
    let (sentinel_x, _) = read_back(&router, component, "sentinel").await;
    assert_eq!(
        sentinel_x,
        vec![0],
        "the sentinel reads back on the iteration axis, got {sentinel_x:?}"
    );

    for (index, ((case, _, ingested), name)) in rows.iter().zip(&names).enumerate() {
        let (x, values) = read_back(&router, component, name).await;
        let step = i64::try_from(index).expect("one step per row");
        if *ingested {
            assert_eq!(
                (x.as_slice(), values.as_slice()),
                (&[step][..], &[1.0 + index as f64][..]),
                "case {case:?}: an ingested point reads back at its own iteration, got \
                 ({x:?}, {values:?})"
            );
        } else {
            assert!(
                x.is_empty() && values.is_empty(),
                "case {case:?}: a point outside the window stores nothing, got ({x:?}, \
                 {values:?})"
            );
        }
    }
}

/// RULE (the same window, over instants a request names outright rather than as an offset
/// from the call): an instant the modelled `Timestamp` holds but the window does not admit
/// stores nothing and is reported at its own index, whatever number the request spells it
/// as; one the window admits is ingested whatever remainder it carries.
#[tokio::test]
async fn an_instant_the_window_does_not_admit_is_reported_whatever_it_is_spelled_as() {
    let router = emulator();
    let component = "tc-absolute-instants";
    let far_ahead = now_epoch_second() + 1_000 * 365 * ONE_DAY;

    // (case, the number the body states as the instant, whether the point is ingested)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("the epoch itself", json!(0), false),
        ("a whole second before 1970", json!(-1), false),
        ("a fraction of a second before 1970", json!(-0.5), false),
        ("a thousand years ahead of the call", json!(far_ahead), false),
        (
            "an instant inside the window, with a sub-second remainder",
            json!(recent_epoch_second() as f64 + 0.25),
            true,
        ),
    ];

    for (index, (case, timestamp, ingested)) in rows.into_iter().enumerate() {
        let metric = format!("absolute-{index}");
        let (status, body) = send(
            &router,
            "PUT",
            "/BatchPutMetrics",
            &json!({ "TrialComponentName": component, "MetricData": [{
                "MetricName": metric,
                "Timestamp": timestamp,
                "Step": 0,
                "Value": 1.25,
            }] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a point's fate is reported inside a 200, got {status} ({body:?})"
        );
        let (reported, errors) = validation_error_indices(&body);
        let expected: Vec<i64> = if ingested { Vec::new() } else { vec![0] };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected VALIDATION_ERROR at {expected:?}, got {errors:?}"
        );
        let (x, values) = read_back(&router, component, &metric).await;
        if ingested {
            assert_eq!(
                (x.as_slice(), values.as_slice()),
                (&[0_i64][..], &[1.25_f64][..]),
                "case {case:?}: a point inside the window reads back, got ({x:?}, {values:?})"
            );
        } else {
            assert!(
                x.is_empty() && values.is_empty(),
                "case {case:?}: a point outside the window stores nothing, got ({x:?}, \
                 {values:?})"
            );
        }
    }
}

/// RULE (the same span, stated about the constants themselves): the window is a span around
/// the call measured in hours and days, so a point stamped at the call is inside it and one
/// stamped a year either side is not.
///
/// This pins the relation the rows above are built on — that both bounds are far shorter
/// than the offsets the rows call "far past" them — so a change to either constant that
/// would make the table vacuous fails here instead.
#[test]
fn the_ingestion_window_is_a_bounded_span_either_side_of_the_call() {
    let rows: [(&str, Duration, Duration); 2] = [
        (
            "behind the call",
            INGESTION_WINDOW_BEHIND,
            Duration::from_secs(u64::try_from(400 * ONE_DAY).expect("a span of seconds")),
        ),
        (
            "ahead of the call",
            INGESTION_WINDOW_AHEAD,
            Duration::from_secs(u64::try_from(400 * ONE_DAY).expect("a span of seconds")),
        ),
    ];
    for (case, bound, far) in rows {
        assert!(
            bound >= Duration::from_secs(u64::try_from(ONE_HOUR).expect("a span of seconds")),
            "case {case:?}: the window leaves room for a clock an hour out, got {bound:?}"
        );
        assert!(
            bound < far,
            "case {case:?}: the window is far shorter than the offsets the table calls far \
             past it, got {bound:?} against {far:?}"
        );
    }
}
