// SPDX-License-Identifier: CC0-1.0

//! The one reading of "does this modelled `@pattern` admit this value" this service takes.
//!
//! RULE: wherever this service holds a request value to a `@pattern` the request boundary
//! declares and does not apply (`skip_validation` in `crate::ops::types`), the question is
//! answered by the workspace's one statement of it
//! (`service_common::unapplied_patterns::modelled_pattern_admits`) over the member's own
//! modelled expression — a FIND over the value, judged by the engine the framework's
//! constraint walk validates with. So the wire outcome agrees, value for value, with what
//! that one helper answers for that member's expression.
//!
//! The member that carries such an expression on the read path is `MetricQuery.ResourceArn`,
//! whose expression `BatchGetMetrics` resolves ahead of everything else: a value outside it
//! refuses the whole call. The other member the model writes a `@pattern` on,
//! `RawMetricData.MetricName`, is held to NO expression on either path — a point's name is an
//! opaque series key, stored and served as sent — which the second suite below pins against
//! that same shared reading, so the two members cannot come to be judged the same way by
//! accident.
//!
//! Each row asserts the helper's answer and the wire answer together, so a layer that went
//! back to asking the question its own way would have to disagree with the shared reading to
//! pass. The reference's length bound is pinned by `resource_arn_refusal` and the name's by
//! `metric_name_as_sent`; every value here is well inside them, so the expression is the only
//! thing the rows differ by.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ops::batch_get_metrics::{
    INVALID_RESOURCE_ARN_CODE, INVALID_RESOURCE_ARN_MESSAGE, SAGEMAKER_RESOURCE_ARN_PATTERN,
};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::EmulatedService;
use service_common::unapplied_patterns::modelled_pattern_admits;
use smithy_server_runtime::MultiServiceRouter;

/// `MetricName`'s modelled `@pattern`, as
/// `smithy_query(query="shape",shape="MetricName")` reports it, copied character for
/// character — the expression this service holds no value of that member to.
const METRIC_NAME_PATTERN: &str = "^.+$";

/// The epoch second every point in this suite is written at: inside the window the ingest
/// side holds a point to (`crate::ingestion_window`), so every case is judged on what it
/// varies rather than on the instant it writes at.
fn t0() -> i64 {
    crate::ingestion_window::recent_epoch_second()
}

/// The trial component every point of this suite is written under, and the resource the
/// read side addresses.
const COMPONENT: &str = "tc-one-pattern-reading";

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

/// One `MetricQuery` over `resource_arn`, every other member well inside its constraints.
fn query(resource_arn: &str, metric_name: &str) -> Value {
    json!({
        "MetricName": metric_name,
        "ResourceArn": resource_arn,
        "MetricStat": "Last",
        "Period": "IterationNumber",
        "XAxisType": "IterationNumber",
    })
}

/// `POST /BatchGetMetrics` over one query naming `resource_arn`.
async fn get_metrics(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    send(
        router,
        "POST",
        "/BatchGetMetrics",
        &json!({ "MetricQueries": [query(resource_arn, "loss")] }),
    )
    .await
}

/// `PUT /BatchPutMetrics` with one data point carrying `metric_name`.
async fn put_metric(router: &MultiServiceRouter, metric_name: &str, step: i64) -> (u16, Value) {
    send(
        router,
        "PUT",
        "/BatchPutMetrics",
        &json!({
            "TrialComponentName": COMPONENT,
            "MetricData": [{
                "MetricName": metric_name,
                "Timestamp": t0(),
                "Step": step,
                "Value": 1.5,
            }],
        }),
    )
    .await
}

/// RULE (see the module header), on the read side: a `ResourceArn` is served exactly when
/// the workspace's one reading of `SageMakerResourceArn`'s modelled expression admits it,
/// and refused with this service's one sentence when it does not.
///
/// The rows differ along what that expression generalises over — the partition, the Region,
/// the account field's digits, the resource type and the resource path, plus where in the
/// value a well-formed reference sits (the expression anchors its own start, so a reference
/// with anything before it is not one).
#[tokio::test]
async fn a_resource_reference_is_judged_by_the_shared_reading_of_its_modelled_expression() {
    let router = emulator();

    // (case, the reference, whether the modelled expression admits it)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a model package group in another Region",
            "arn:aws:sagemaker:us-west-2:123456789012:model-package-group/mpg".to_string(),
            true,
        ),
        (
            "an isolated partition",
            "arn:aws-iso-b:sagemaker:us-isob-east-1:210987654321:training-job/job".to_string(),
            true,
        ),
        (
            // `.*` after the resource type admits further separators in the identifier.
            "a resource path of several segments",
            "arn:aws:sagemaker:eu-west-1:111122223333:pipeline/p/execution/e".to_string(),
            true,
        ),
        (
            // `[0-9]{12}` is followed by `:`, so a thirteenth digit leaves no account field.
            "an account field of thirteen digits",
            "arn:aws:sagemaker:us-east-1:1234567890123:experiment-trial-component/tc".to_string(),
            false,
        ),
        (
            // `[a-z\-]` opens the resource field, so a digit cannot.
            "a resource type opening with a digit",
            "arn:aws:sagemaker:us-east-1:123456789012:1pipeline/p".to_string(),
            false,
        ),
        (
            // `^` anchors the expression at the start of the value.
            "a well-formed reference preceded by text",
            "see arn:aws:sagemaker:us-east-1:123456789012:training-job/job".to_string(),
            false,
        ),
    ];

    for (case, resource_arn, admitted) in &rows {
        let shared = modelled_pattern_admits(SAGEMAKER_RESOURCE_ARN_PATTERN, resource_arn);
        assert_eq!(
            shared, *admitted,
            "case {case:?}: expected the shared reading to answer {admitted}, got {shared}"
        );

        let (status, body) = get_metrics(&router, resource_arn).await;
        if *admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a reference the shared reading admits is served, \
                 got {status} ({body:?})"
            );
            assert_eq!(
                body["MetricQueryResults"][0]["Status"].as_str(),
                Some("Complete"),
                "case {case:?}: expected the query to select nothing and stay Complete, \
                 got {body:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a reference the shared reading refuses fails the whole call, \
                 got {status} ({body:?})"
            );
            assert_eq!(
                body["__type"].as_str(),
                Some(INVALID_RESOURCE_ARN_CODE),
                "case {case:?}: expected __type {INVALID_RESOURCE_ARN_CODE}, got {body:?}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(INVALID_RESOURCE_ARN_MESSAGE),
                "case {case:?}: expected the sentence {INVALID_RESOURCE_ARN_MESSAGE:?}, \
                 got {body:?}"
            );
        }
    }
}

/// RULE (see the module header), on the other member the model writes an expression on:
/// `RawMetricData.MetricName` is held to NO expression at all, so a name the shared reading
/// of that member's own `^.+$` REFUSES is ingested all the same, and the query carrying that
/// same name reads its series back rather than being failed for it.
///
/// The rows differ along what `^.+$` generalises over: the characters a name carries
/// (single-byte, multi-byte, surrounding blanks) and where the one class that expression does
/// not admit — a line terminator — sits in the value. Every row is read back through
/// `BatchGetMetrics`, so each point is shown to be in the store rather than merely
/// unreported.
#[tokio::test]
async fn a_metric_name_is_held_to_no_modelled_expression() {
    let router = emulator();
    let resource_arn =
        format!("arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/{COMPONENT}");

    // (case, the name, whether the member's own modelled expression admits it)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("a word", "loss", true),
        ("blanks around a word", "  val-loss  ", true),
        ("characters outside ASCII", "\u{640d}\u{5931}-loss", true),
        ("a line break inside the name", "loss\nrate", false),
        ("a line break ending the name", "loss\n", false),
        ("a line break opening the name", "\nloss", false),
        ("a carriage return and a line break", "loss\r\nrate", false),
    ];

    for (index, (case, metric_name, admitted)) in rows.iter().enumerate() {
        // The shared reading is stated per row so the rule is pinned against what that
        // expression answers, not against a guess about it: the rows the reading refuses are
        // exactly the ones this member is shown not to be held to.
        let shared = modelled_pattern_admits(METRIC_NAME_PATTERN, metric_name);
        assert_eq!(
            shared, *admitted,
            "case {case:?}: expected the shared reading to answer {admitted}, got {shared}"
        );

        let step = i64::try_from(index).expect("the row index fits an iteration");
        let (status, body) = put_metric(&router, metric_name, step).await;
        assert_eq!(
            status, 200,
            "case {case:?}: one point's fate is reported inside a 200, got {status} ({body:?})"
        );
        let errors = body["Errors"].as_array().cloned().unwrap_or_default();
        assert!(
            errors.is_empty(),
            "case {case:?}: the member's expression refuses no point, got {errors:?}"
        );

        let (read_status, read_body) = send(
            &router,
            "POST",
            "/BatchGetMetrics",
            &json!({ "MetricQueries": [query(&resource_arn, metric_name)] }),
        )
        .await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: the read-back must be served, got {read_status} ({read_body:?})"
        );
        let result = &read_body["MetricQueryResults"][0];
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
        #[allow(clippy::cast_precision_loss)]
        let expected_x = vec![step as f64];
        assert_eq!(
            (
                result["Status"].as_str(),
                numbers("XAxisValues"),
                numbers("MetricValues")
            ),
            (Some("Complete"), expected_x, vec![1.5]),
            "case {case:?}: expected the stored point back at step {step}, got {result:?}"
        );
    }
}
