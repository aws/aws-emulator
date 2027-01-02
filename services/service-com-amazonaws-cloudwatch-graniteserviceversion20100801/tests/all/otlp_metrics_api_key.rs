// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OpenTelemetry protocol's metrics export this endpoint serves at
//! `POST /v1/metrics`, authenticated by a CloudWatch API key.
//!
//! RULE: an OTLP metrics export posted to this endpoint is this service's own publish — it is
//! taken only from a caller an `Active` CloudWatch service-specific credential of this account
//! authenticates (or a SigV4 signature does), whose identity-based policies allow both the use of
//! the bearer token and the publish; the data points it carries become the datapoints of the
//! CloudWatch series the export identifies, readable through the service's own reads; and every
//! refusal is stated in the protocol's own `google.rpc.Status` — the canonical code of the class
//! and its sentence — rather than in an AWS error envelope, which an OTLP exporter cannot read.
//!
//! The rows differ along what the rule generalises over: HOW the export identifies the series it
//! reports (the identifying pairs this service's own metric-stream format writes, an AWS-qualified
//! metric name, the OpenTelemetry resource attributes, nothing at all), WHICH of the protocol's
//! data types carries the measurement (a gauge, a sum, a summary), WHICH credential is presented
//! (none, a token nothing issued, a key issued for another service, a key a caller made
//! `Inactive`, a secret a reset retired, the active key) and WHAT the key's user may do (neither
//! action, each one alone, both, both with an explicit deny).
//!
//! The IAM calls that mint a user, its policies and its API key are made through IAM's own
//! `awsQuery` API on the same engine, so the credential this endpoint verifies is the one IAM
//! really issued, and the read-back goes through this service's own `GetMetricStatistics`, so a
//! data point counts as published only where a client can see it.

use serde_json::{json, Value};
use service_common::iam_authorization::{
    no_identity_policy_allows, not_authorized_to_perform_action, IDENTITY_POLICY_EXPLICIT_DENY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::now_secs;
use crate::metric_identity_authorization::{
    call_as, emulator, setup_query, xml_element, ACCOUNT_KEY,
};

/// IAM's own API version, which its `awsQuery` calls name, and the signing name that routes one
/// to it.
const IAM_API_VERSION: &str = "2010-05-08";
const IAM_SIGNING_NAME: &str = "iam";

/// The service principal a CloudWatch API key is issued for.
const CLOUDWATCH_SERVICE: &str = "cloudwatch.amazonaws.com";

/// Another service that issues the same form of credential, whose key authenticates nothing here.
const LOGS_SERVICE: &str = "logs.amazonaws.com";

/// The route the protocol's metrics export is posted to.
const EXPORT_PATH: &str = "/v1/metrics";

/// The media type an export in the protocol's JSON encoding declares, which is the encoding its
/// answer comes back in.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The status a refused export carries, and the canonical `google.rpc.Code` of that class.
const DENIED_STATUS: u16 = 403;
const PERMISSION_DENIED: i64 = 7;

/// The whole sentence an export no API key of this account authenticated is refused with.
const UNAUTHENTICATED: &str = "Authentication failed: invalid API key.";

/// The two actions an export authenticated by an API key asks for.
const BEARER_TOKEN_ACTION: &str = "cloudwatch:CallWithBearerToken";
const PUBLISH_ACTION: &str = "cloudwatch:PutMetricData";

/// The resource attribute an exporter names the producing service with.
const SERVICE_NAME_ATTRIBUTE: &str = "service.name";

/// The identifying pairs this service's own OpenTelemetry metric format carries.
const NAMESPACE_KEY: &str = "Namespace";
const METRIC_NAME_KEY: &str = "MetricName";

/// One identity-based policy document allowing every action in `actions` over every resource.
fn allowing(actions: &[&str]) -> String {
    let statements: Vec<Value> = actions
        .iter()
        .map(|action| json!({"Effect": "Allow", "Action": action, "Resource": "*"}))
        .collect();
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// The same, with an explicit deny of `denied` beside the grants.
fn allowing_but_denying(actions: &[&str], denied: &str) -> String {
    let mut statements: Vec<Value> = actions
        .iter()
        .map(|action| json!({"Effect": "Allow", "Action": action, "Resource": "*"}))
        .collect();
    statements.push(json!({"Effect": "Deny", "Action": denied, "Resource": "*"}));
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// An API key of `service_name`, issued to a new IAM user carrying `policies`: the user's ARN, the
/// id the account holds the credential under and the secret it was shown once.
struct ApiKey {
    user_arn: String,
    credential_id: String,
    secret: String,
    user_name: String,
}

/// Create the user, attach its policies and mint the credential through IAM's own API.
async fn api_key(
    router: &MultiServiceRouter,
    user_name: &str,
    policies: &[String],
    service_name: &str,
) -> ApiKey {
    let created = setup_query(
        router,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let user_arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateUser answers the user's Arn, got {created}"));
    for (index, policy) in policies.iter().enumerate() {
        setup_query(
            router,
            IAM_SIGNING_NAME,
            IAM_API_VERSION,
            "PutUserPolicy",
            &[
                ("UserName", user_name.to_string()),
                ("PolicyName", format!("inline-{index}")),
                ("PolicyDocument", policy.clone()),
            ],
        )
        .await;
    }
    let minted = setup_query(
        router,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        "CreateServiceSpecificCredential",
        &[
            ("UserName", user_name.to_string()),
            ("ServiceName", service_name.to_string()),
        ],
    )
    .await;
    ApiKey {
        user_arn,
        credential_id: xml_element(&minted, "ServiceSpecificCredentialId").unwrap_or_else(|| {
            panic!("the mint answers a ServiceSpecificCredentialId, got {minted}")
        }),
        secret: xml_element(&minted, "ServiceCredentialSecret")
            .unwrap_or_else(|| panic!("the mint answers a ServiceCredentialSecret, got {minted}")),
        user_name: user_name.to_string(),
    }
}

/// POST one export, presenting `token` as a bearer credential where one is given: the status and
/// the document the endpoint answered.
async fn export(router: &MultiServiceRouter, token: Option<&str>, body: &Value) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(EXPORT_PATH)
        .header("host", "monitoring.us-east-1.amazonaws.com")
        .header("content-type", JSON_MEDIA_TYPE);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One OTLP export carrying `metric`, exported by a resource describing itself with `resource`.
fn one_metric(resource: Vec<Value>, metric: Value) -> Value {
    json!({
        "resourceMetrics": [{
            "resource": {"attributes": resource},
            "scopeMetrics": [{"metrics": [metric]}],
        }]
    })
}

/// One string-valued attribute, as the protocol's JSON encoding writes one.
fn attribute(key: &str, value: &str) -> Value {
    json!({"key": key, "value": {"stringValue": value}})
}

/// One gauge data point of `value`, stamped `at` and carrying `attributes`.
fn gauge(name: &str, unit: &str, at: f64, attributes: Vec<Value>, value: f64) -> Value {
    json!({
        "name": name,
        "unit": unit,
        "gauge": {"dataPoints": [{
            "attributes": attributes,
            "timeUnixNano": nanos(at),
            "asDouble": value,
        }]},
    })
}

/// `at` epoch seconds as the nanoseconds a data point states an instant in, written as the string
/// the protocol's JSON encoding carries a 64-bit integer as.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn nanos(at: f64) -> String {
    ((at * 1_000_000_000.0) as u64).to_string()
}

/// What this service reports about one series over the window around `at`: the statistics of its
/// datapoints, or `None` where it holds none.
async fn statistics(
    router: &MultiServiceRouter,
    namespace: &str,
    metric_name: &str,
    dimensions: &[Value],
    at: f64,
) -> Option<Value> {
    let (status, answered) = call_as(
        router,
        ACCOUNT_KEY,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": metric_name,
            "Dimensions": dimensions,
            "StartTime": at - 600.0,
            "EndTime": at + 600.0,
            "Period": 60,
            "Statistics": ["Sum", "SampleCount", "Minimum", "Maximum"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the read of {namespace}/{metric_name} must be served, got {status} {answered}"
    );
    answered
        .get("Datapoints")
        .and_then(Value::as_array)
        .and_then(|datapoints| datapoints.first())
        .cloned()
}

/// One row of the publishing table: how the export identifies its series and what it measures,
/// with the series and the statistics the publish must leave behind.
struct PublishRow {
    case: &'static str,
    /// The resource attributes the exporting resource describes itself with.
    resource: Vec<Value>,
    /// The metric the export carries, built around the instant under test.
    metric: Box<dyn Fn(f64) -> Value>,
    namespace: &'static str,
    metric_name: &'static str,
    /// The dimension set the published series is read back by, which is what the data point's
    /// remaining attributes named.
    dimensions: Vec<Value>,
    /// The `(Sum, SampleCount)` the published series must report.
    reported: (f64, f64),
}

/// The rows of the publishing table.
fn publish_rows() -> Vec<PublishRow> {
    vec![
        PublishRow {
            case: "the identifying pairs of this service's own metric-stream format",
            resource: vec![attribute(SERVICE_NAME_ATTRIBUTE, "checkout")],
            metric: Box::new(|at| {
                gauge(
                    "amazonaws.com/Emulator/Otlp/Latency",
                    "ms",
                    at,
                    vec![
                        attribute(NAMESPACE_KEY, "Emulator/Stated"),
                        attribute(METRIC_NAME_KEY, "StatedLatency"),
                        attribute("Service", "checkout"),
                    ],
                    12.5,
                )
            }),
            namespace: "Emulator/Stated",
            metric_name: "StatedLatency",
            dimensions: vec![json!({"Name": "Service", "Value": "checkout"})],
            reported: (12.5, 1.0),
        },
        PublishRow {
            case: "an AWS-qualified metric name",
            resource: vec![attribute(SERVICE_NAME_ATTRIBUTE, "checkout")],
            metric: Box::new(|at| {
                gauge(
                    "amazonaws.com/Emulator/Qualified/Latency",
                    "ms",
                    at,
                    Vec::new(),
                    4.0,
                )
            }),
            namespace: "Emulator/Qualified",
            metric_name: "Latency",
            dimensions: Vec::new(),
            reported: (4.0, 1.0),
        },
        PublishRow {
            case: "the resource's own service name, with an integer sum",
            resource: vec![attribute(SERVICE_NAME_ATTRIBUTE, "Emulator/Conventions")],
            metric: Box::new(|at| {
                json!({
                    "name": "http.server.request.count",
                    "unit": "{Count}",
                    "sum": {"dataPoints": [{
                        "timeUnixNano": nanos(at),
                        "asInt": "7",
                    }]},
                })
            }),
            namespace: "Emulator/Conventions",
            metric_name: "http.server.request.count",
            dimensions: Vec::new(),
            reported: (7.0, 1.0),
        },
        PublishRow {
            case: "a summary, which reports a whole population",
            resource: vec![attribute(SERVICE_NAME_ATTRIBUTE, "Emulator/Population")],
            metric: Box::new(|at| {
                json!({
                    "name": "http.server.duration",
                    "unit": "ms",
                    "summary": {"dataPoints": [{
                        "timeUnixNano": nanos(at),
                        "count": "4",
                        "sum": 100.0,
                        "quantileValues": [
                            {"quantile": 0.0, "value": 10.0},
                            {"quantile": 1.0, "value": 40.0},
                        ],
                    }]},
                })
            }),
            namespace: "Emulator/Population",
            metric_name: "http.server.duration",
            dimensions: Vec::new(),
            reported: (100.0, 4.0),
        },
    ]
}

/// RULE: an export an active CloudWatch API key authenticates is accepted, and every data point it
/// carries becomes a datapoint of the series the export identifies — read back through this
/// service's own `GetMetricStatistics`, whichever way the export named the series and whichever of
/// the protocol's data types carried the measurement.
#[tokio::test]
async fn an_accepted_export_publishes_the_series_it_identifies() {
    let router = emulator();
    let key = api_key(
        &router,
        "otlp-publisher",
        &[allowing(&[BEARER_TOKEN_ACTION, PUBLISH_ACTION])],
        CLOUDWATCH_SERVICE,
    )
    .await;
    for row in publish_rows() {
        let PublishRow {
            case,
            resource,
            metric,
            namespace,
            metric_name,
            dimensions,
            reported,
        } = row;
        let at = now_secs();
        let body = one_metric(resource, metric(at));
        let (status, answered) = export(&router, Some(&key.secret), &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the export to be accepted, got {status} {answered}"
        );
        assert_eq!(
            answered,
            json!({}),
            "case {case:?}: an export every data point of which was taken carries no partial \
             success, got {answered}"
        );
        let datapoint = statistics(&router, namespace, metric_name, &dimensions, at)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {namespace}/{metric_name} to hold a datapoint")
            });
        let (sum, sample_count) = reported;
        assert_eq!(
            (
                datapoint.get("Sum").and_then(Value::as_f64),
                datapoint.get("SampleCount").and_then(Value::as_f64)
            ),
            (Some(sum), Some(sample_count)),
            "case {case:?}: expected Sum {sum} over {sample_count} samples, got {datapoint}"
        );
    }
    // The dimensions the data point's remaining attributes named are part of the series' own
    // identity, so the series is read back BY them and a read naming none of them is a read of
    // another series.
    let at = now_secs();
    let body = one_metric(
        Vec::new(),
        gauge(
            "amazonaws.com/Emulator/Dimensioned/Latency",
            "ms",
            at,
            vec![attribute("Service", "checkout")],
            9.0,
        ),
    );
    let (status, answered) = export(&router, Some(&key.secret), &body).await;
    assert_eq!(
        status, 200,
        "case \"a dimensioned data point\": expected the export to be accepted, got {status} \
         {answered}"
    );
    let (read, reported) = call_as(
        &router,
        ACCOUNT_KEY,
        "GetMetricStatistics",
        &json!({
            "Namespace": "Emulator/Dimensioned",
            "MetricName": "Latency",
            "Dimensions": [{"Name": "Service", "Value": "checkout"}],
            "StartTime": at - 600.0,
            "EndTime": at + 600.0,
            "Period": 60,
            "Statistics": ["Sum"],
        }),
    )
    .await;
    assert_eq!(
        read, 200,
        "case \"a dimensioned data point\": the read must be served, got {read} {reported}"
    );
    assert_eq!(
        reported["Datapoints"][0]["Sum"].as_f64(),
        Some(9.0),
        "case \"a dimensioned data point\": expected the series under its dimension, got {reported}"
    );
    assert!(
        statistics(&router, "Emulator/Dimensioned", "Latency", &[], at)
            .await
            .is_none(),
        "case \"a dimensioned data point\": the undimensioned series must hold nothing"
    );
}

/// RULE: only an `Active` CloudWatch service-specific credential of this account authenticates an
/// export; anything else is refused with the protocol's own status message, and publishes nothing.
#[tokio::test]
async fn only_an_active_cloudwatch_api_key_authenticates_an_export() {
    let router = emulator();
    let granted = allowing(&[BEARER_TOKEN_ACTION, PUBLISH_ACTION]);
    let active = api_key(
        &router,
        "otlp-active",
        std::slice::from_ref(&granted),
        CLOUDWATCH_SERVICE,
    )
    .await;
    let logs = api_key(
        &router,
        "otlp-logs",
        std::slice::from_ref(&granted),
        LOGS_SERVICE,
    )
    .await;
    let deactivated = api_key(
        &router,
        "otlp-inactive",
        std::slice::from_ref(&granted),
        CLOUDWATCH_SERVICE,
    )
    .await;
    setup_query(
        &router,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        "UpdateServiceSpecificCredential",
        &[
            ("UserName", deactivated.user_name.clone()),
            (
                "ServiceSpecificCredentialId",
                deactivated.credential_id.clone(),
            ),
            ("Status", "Inactive".to_string()),
        ],
    )
    .await;
    let reset = api_key(
        &router,
        "otlp-reset",
        std::slice::from_ref(&granted),
        CLOUDWATCH_SERVICE,
    )
    .await;
    let re_minted = setup_query(
        &router,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        "ResetServiceSpecificCredential",
        &[
            ("UserName", reset.user_name.clone()),
            ("ServiceSpecificCredentialId", reset.credential_id.clone()),
        ],
    )
    .await;
    let re_minted = xml_element(&re_minted, "ServiceCredentialSecret")
        .unwrap_or_else(|| panic!("a reset answers the new secret, got {re_minted}"));

    // (case, the token presented, whether the export is taken)
    let rows: Vec<(&str, Option<String>, bool)> = vec![
        ("no credential at all", None, false),
        (
            "a token this account never issued",
            Some("not-an-api-key-of-this-account".to_string()),
            false,
        ),
        (
            "an API key issued for another service",
            Some(logs.secret.clone()),
            false,
        ),
        (
            "a key its holder made Inactive",
            Some(deactivated.secret.clone()),
            false,
        ),
        (
            "the secret a reset retired",
            Some(reset.secret.clone()),
            false,
        ),
        ("the secret that reset minted", Some(re_minted), true),
        ("an active key of this service", Some(active.secret), true),
    ];
    for (index, (case, token, taken)) in rows.into_iter().enumerate() {
        let at = now_secs();
        let metric_name = format!("Probe{index}");
        let body = one_metric(
            Vec::new(),
            gauge(
                &format!("amazonaws.com/Emulator/Keys/{metric_name}"),
                "",
                at,
                Vec::new(),
                1.0,
            ),
        );
        let (status, answered) = export(&router, token.as_deref(), &body).await;
        let published = statistics(&router, "Emulator/Keys", &metric_name, &[], at).await;
        if taken {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the export to be accepted, got {status} {answered}"
            );
            assert!(
                published.is_some(),
                "case {case:?}: an accepted export must publish its data point"
            );
            continue;
        }
        assert_eq!(
            status, DENIED_STATUS,
            "case {case:?}: expected the export to be refused {DENIED_STATUS}, got {status} \
             {answered}"
        );
        assert_eq!(
            answered,
            json!({"code": PERMISSION_DENIED, "message": UNAUTHENTICATED}),
            "case {case:?}: expected the protocol's own status message, got {answered}"
        );
        assert!(
            published.is_none(),
            "case {case:?}: a refused export must publish nothing, got {published:?}"
        );
    }
}

/// One row of the permission table: what the key's user may do, and the action the export is
/// refused for where one is missing.
struct PermissionRow {
    case: &'static str,
    user: &'static str,
    policies: Vec<String>,
    /// The action the refusal must name, with the reason clause it carries, or `None` where the
    /// export must be taken.
    refused: Option<(&'static str, String)>,
}

/// The rows of the permission table.
fn permission_rows() -> Vec<PermissionRow> {
    vec![
        PermissionRow {
            case: "a user allowed both the bearer-token call and the publish",
            user: "otlp-both",
            policies: vec![allowing(&[BEARER_TOKEN_ACTION, PUBLISH_ACTION])],
            refused: None,
        },
        PermissionRow {
            case: "a user holding no policy at all",
            user: "otlp-none",
            policies: Vec::new(),
            refused: Some((
                BEARER_TOKEN_ACTION,
                no_identity_policy_allows(BEARER_TOKEN_ACTION),
            )),
        },
        PermissionRow {
            case: "a user missing the bearer-token call",
            user: "otlp-no-bearer",
            policies: vec![allowing(&[PUBLISH_ACTION])],
            refused: Some((
                BEARER_TOKEN_ACTION,
                no_identity_policy_allows(BEARER_TOKEN_ACTION),
            )),
        },
        PermissionRow {
            case: "a user missing the publish",
            user: "otlp-no-publish",
            policies: vec![allowing(&[BEARER_TOKEN_ACTION])],
            refused: Some((PUBLISH_ACTION, no_identity_policy_allows(PUBLISH_ACTION))),
        },
        PermissionRow {
            case: "a user whose policy denies the publish beside a grant of every action",
            user: "otlp-denied",
            policies: vec![allowing_but_denying(&["cloudwatch:*"], PUBLISH_ACTION)],
            refused: Some((PUBLISH_ACTION, IDENTITY_POLICY_EXPLICIT_DENY.to_string())),
        },
    ]
}

/// RULE: an export authenticated by an API key asks for the use of that key and for the publish it
/// performs, each decided against the key user's own identity-based policies in the order the call
/// performs them — so a refusal names the permission actually missing, and nothing is published.
#[tokio::test]
async fn an_export_asks_for_the_bearer_token_call_and_the_publish() {
    let router = emulator();
    for (index, row) in permission_rows().into_iter().enumerate() {
        let PermissionRow {
            case,
            user,
            policies,
            refused,
        } = row;
        let key = api_key(&router, user, &policies, CLOUDWATCH_SERVICE).await;
        let at = now_secs();
        let metric_name = format!("Grant{index}");
        let body = one_metric(
            Vec::new(),
            gauge(
                &format!("amazonaws.com/Emulator/Grants/{metric_name}"),
                "",
                at,
                Vec::new(),
                1.0,
            ),
        );
        let (status, answered) = export(&router, Some(&key.secret), &body).await;
        let published = statistics(&router, "Emulator/Grants", &metric_name, &[], at).await;
        let Some((action, reason)) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the export to be accepted, got {status} {answered}"
            );
            assert!(
                published.is_some(),
                "case {case:?}: an accepted export must publish its data point"
            );
            continue;
        };
        assert_eq!(
            status, DENIED_STATUS,
            "case {case:?}: expected the export to be refused {DENIED_STATUS}, got {status} \
             {answered}"
        );
        let expected = format!(
            "{} {reason}",
            not_authorized_to_perform_action(&key.user_arn, action)
        );
        assert_eq!(
            answered,
            json!({"code": PERMISSION_DENIED, "message": expected}),
            "case {case:?}: expected the refusal to name {action}, got {answered}"
        );
        assert!(
            published.is_none(),
            "case {case:?}: a refused export must publish nothing, got {published:?}"
        );
    }
}
