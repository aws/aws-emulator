// SPDX-License-Identifier: CC0-1.0

//! A started batch evaluation EVALUATES the sessions its source log groups hold, writes one
//! result per session where its output configuration says the results go, and publishes the score
//! of each of them where it says the metrics go.
//!
//! The rule under test: **a batch evaluation job reads the agent sessions out of the CloudWatch
//! Logs groups its `dataSourceConfig` names — whether it names them outright or by prefix,
//! narrowed to the service and the sessions its filter admits — RATES each of them with each of
//! its evaluators against the ground truth the start stated for it, writes ONE result event per
//! session per evaluator carrying that score and the label it fell under into the destination its
//! `outputConfig` resolved to (the group the request named, the group this service manages for
//! results, or the very group that session's spans were read from), publishes ONE CloudWatch
//! datapoint per score into the metrics namespace that configuration resolved to, reports the
//! per-evaluator summary of those scores in `evaluationResults`, and settles in a terminal
//! status.** Until it does, a client that starts a job and then reads CloudWatch Logs for its
//! results finds nothing there, one reading the metrics namespace for the scores finds no series
//! to graph or alarm on, and one polling `GetBatchEvaluation` for completion waits for a job that
//! never finishes.
//!
//! Three crates have to agree for one row to hold: CloudWatch Logs holds the groups, the streams
//! and the events on both sides of the job — the agent spans it reads and the results it writes —
//! CloudWatch holds the metric store the scores are published into and read back from, and the
//! AgentCore data plane owns the job that reads, rates and writes. All three are mounted on one
//! engine here, in THIS crate's test target, the way `core/router/src/lib.rs` mounts them:
//! CloudWatch is already a dependency of this crate (the session gauges are appended to its
//! store) and CloudWatch Logs is a dev-dependency for this harness, so the suite drives the same
//! three services without the one test binary that links every service crate of the workspace —
//! whose compiled code has to stay inside the link budget the merge gate measures.
//!
//! The rows differ along what the rule generalises over: how the source names its groups (by
//! name and by prefix), how many groups and sessions are in play, which `ResultDestination` the
//! results go to (a group the caller named, the group the service manages when the request named
//! none, and back to the source group), where the metrics go (the namespace the service chose and
//! one the request named), what the session was measured against (its own span data, and the
//! ground truth a start stated for it, which one session meets and another does not), and what
//! narrows the sessions (a session filter, and a span belonging to another service in the same
//! group). Each row also asserts that a session the job was NOT to evaluate has no result and no
//! score anywhere, so a row cannot pass by writing a result for everything in the group.
//!
//! Every clock-owed move — the job settling, a result arriving in a group, a score reaching the
//! metric store — is POLLED for until it holds, never slept for, and the deadline is generous: a
//! row asserts that the run HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The signing name the AgentCore data plane shares with its control plane.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The `X-Amz-Target` prefix the Amazon CloudWatch model names an operation under, and the
/// signing name that service claims its requests by.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH: &str = "monitoring";

/// The dimension one score's own series is told apart by: the session it is the score of, spelled
/// as the span attribute and the result record spell it. The measure itself is named after the
/// EVALUATOR that rated the session.
const SESSION_ID_DIMENSION: &str = "session.id";

/// The metrics namespace this service publishes a job's scores into when the request named none:
/// "if you omit this value, the service publishes metrics to `Bedrock-AgentCore/Evaluations`"
/// (source: smithy_query query="shape" shape="CloudWatchOutputConfig", member
/// `metricsNamespace`), stated here as a client derives it rather than read off the service.
const DEFAULT_METRICS_NAMESPACE: &str = "Bedrock-AgentCore/Evaluations";

/// The log group this service manages for results when a request names none: the
/// "service-managed default group" of its reserved `/aws/bedrock-agentcore/evaluations/`
/// namespace (source: smithy_query query="shape" shape="CloudWatchOutputConfig", member
/// `logGroupName`), stated here as a client derives it rather than read off the service.
const DEFAULT_RESULTS_LOG_GROUP: &str =
    "/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default";

/// The statuses a batch evaluation job has finished in (source: smithy_query query="shape"
/// shape="BatchEvaluationStatus").
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// How long a run is waited for before a row gives up, and how often it looks again. Generous
/// on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00000000000000000000000000000000000000\
         00000000000000000000000000"
    )
}

/// Call one CloudWatch Logs operation, answered with its status and parsed body.
async fn logs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("logs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one CloudWatch Logs operation that must succeed, and answer its payload.
async fn logs_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, payload) = logs(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from logs {operation}, got {status} with {payload}"
    );
    payload
}

/// Call one AgentCore data-plane operation over its REST surface, answered with its status and
/// parsed body.
async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{AGENTCORE}.{REGION}.amazonaws.com{path}"))
        .header("host", format!("{AGENTCORE}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(AGENTCORE))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// Call one Amazon CloudWatch operation over its JSON wire, answered with its status and parsed
/// body — the surface a client reads a published series through.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("monitoring.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization(CLOUDWATCH))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The series of `namespace` that name `session_id`, read the way a client finds a session's
/// scores: `ListMetrics` narrowed to that namespace and that dimension.
async fn score_series_of(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    session_id: &str,
) -> Vec<Value> {
    let (status, payload) = cloudwatch(
        router,
        "ListMetrics",
        &json!({
            "Namespace": namespace,
            "Dimensions": [{"Name": SESSION_ID_DIMENSION, "Value": session_id}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch ListMetrics, got {status} with {payload}"
    );
    payload["Metrics"].as_array().cloned().unwrap_or_default()
}

/// Look again until `namespace` holds a series for `session_id`, or the deadline passes.
async fn score_series_once_published(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    session_id: &str,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let found = score_series_of(router, case, namespace, session_id).await;
        if !found.is_empty() || Instant::now() >= giving_up_at {
            return found;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One form parameter of an awsQuery request body, encoded the way a client's form writer
/// encodes it.
fn form_encode(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// The text of every `<name>…</name>` element of an XML answer, in document order. A reader,
/// not an XML parser, and only for documents this emulator itself produced.
fn xml_elements(body: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        found.push(after[..end].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// The measures of `namespace` that name `session_id`, as an AWS SDK reads them: CloudWatch's
/// awsQuery wire, the one every AWS SDK speaks to this service, answered as XML.
///
/// The same question [`score_series_of`] asks over the JSON wire, so a score a client finds with
/// its SDK is the score this suite finds.
async fn score_series_over_the_sdk_wire(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    session_id: &str,
) -> Vec<String> {
    let members = [
        ("Namespace", namespace),
        ("Dimensions.member.1.Name", SESSION_ID_DIMENSION),
        ("Dimensions.member.1.Value", session_id),
    ];
    let mut form = "Action=ListMetrics&Version=2010-08-01".to_string();
    for (key, value) in members {
        form.push('&');
        form.push_str(&form_encode(key));
        form.push('=');
        form.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{CLOUDWATCH}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(CLOUDWATCH))
        .body(Bytes::from(form))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch ListMetrics over its awsQuery wire, got \
         {status} with {body}"
    );
    xml_elements(&body, "MetricName")
}

/// What one score series holds, read the way a client reads a published score:
/// `GetMetricStatistics` over a window the whole suite falls in, on the series of `of_session` —
/// or, with no session named, on the evaluator's own series over the whole namespace.
///
/// The two series this suite names by hand; [`published_score_of`] is the same read for ANY
/// dimension set, and is the one place the question is put.
async fn published_score(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    evaluator: &str,
    of_session: Option<&str>,
) -> Vec<Value> {
    let dimensions: Vec<Value> = of_session
        .map(|session_id| vec![json!({"Name": SESSION_ID_DIMENSION, "Value": session_id})])
        .unwrap_or_default();
    published_score_of(router, case, namespace, evaluator, dimensions).await
}

/// The values one score series holds, read the OTHER way a client reads a published score:
/// `GetMetricData` over the same window, naming the same series. Both surfaces answer from one
/// store, so a score a dashboard query reads is the score a statistics read reports.
async fn score_data(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    evaluator: &str,
    session_id: &str,
) -> Vec<Value> {
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64();
    let (status, payload) = cloudwatch(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": "score",
                "MetricStat": {
                    "Metric": {
                        "Namespace": namespace,
                        "MetricName": evaluator,
                        "Dimensions": [{"Name": SESSION_ID_DIMENSION, "Value": session_id}],
                    },
                    "Period": 60,
                    "Stat": "Maximum",
                },
                "ReturnData": true,
            }],
            "StartTime": now - 3_600.0,
            "EndTime": now + 60.0,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch GetMetricData, got {status} with {payload}"
    );
    payload["MetricDataResults"][0]["Values"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One agent span as a trace record of a source log group: the service it belongs to on the
/// resource, the session it belongs to on the span's own attributes — the shape an agent's
/// traces carry those attributes in (`serviceNames` "matches the `service.name` resource
/// attribute in its traces", source: smithy_query query="shape"
/// shape="CloudWatchLogsSourceConfig").
fn span(service_name: &str, session_id: &str, name: &str) -> String {
    json!({
        "resource": {"attributes": {"service.name": service_name}},
        "name": name,
        "attributes": {"session.id": session_id},
    })
    .to_string()
}

/// The same span, recording the TOOL it called — `gen_ai.tool.name` of the OpenTelemetry GenAI
/// conventions — which is what an expected trajectory is measured against.
fn tool_span(service_name: &str, session_id: &str, tool_name: &str) -> String {
    json!({
        "resource": {"attributes": {"service.name": service_name}},
        "name": "execute_tool",
        "attributes": {"session.id": session_id, "gen_ai.tool.name": tool_name},
    })
    .to_string()
}

/// Hold one log group with the spans `spans` in it, as an agent's traces would be.
async fn given_source_group(
    router: &MultiServiceRouter,
    case: &str,
    log_group: &str,
    spans: &[String],
) {
    logs_ok(
        router,
        case,
        "CreateLogGroup",
        &json!({"logGroupName": log_group}),
    )
    .await;
    logs_ok(
        router,
        case,
        "CreateLogStream",
        &json!({"logGroupName": log_group, "logStreamName": "spans"}),
    )
    .await;
    let at = i64::try_from(
        ::std::time::SystemTime::now()
            .duration_since(::std::time::SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry");
    let events: Vec<Value> = spans
        .iter()
        .map(|message| json!({"timestamp": at, "message": message}))
        .collect();
    logs_ok(
        router,
        case,
        "PutLogEvents",
        &json!({
            "logGroupName": log_group,
            "logStreamName": "spans",
            "logEvents": events,
        }),
    )
    .await;
}

/// Read `GetBatchEvaluation` until the job has finished AND its counters report the sessions
/// its run was to evaluate, or the deadline passes; answer whatever it reported then.
///
/// Both halves are polled for, never slept for: the status is the clock's and the counters are
/// the run's, so a host that takes its time over either must not make a row fail.
async fn once_settled(router: &MultiServiceRouter, case: &str, id: &str, evaluated: i64) -> Value {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, read) = agentcore(
            router,
            "GET",
            &format!("/evaluations/batch-evaluate/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetBatchEvaluation, got {status} with {read}"
        );
        let settled = TERMINAL_STATUSES.contains(&text(&read, "status"))
            && read["evaluationResults"]["totalNumberOfSessions"].as_i64() == Some(evaluated);
        if settled || Instant::now() >= giving_up_at {
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The events of `log_group` carrying `marker`, read the way a client reads a job's results:
/// `FilterLogEvents` with the marker as the pattern's one term. An absent group answers no
/// event, which is what a destination nothing was written to is.
async fn results_in(router: &MultiServiceRouter, log_group: &str, marker: &str) -> Vec<Value> {
    let (status, payload) = logs(
        router,
        "FilterLogEvents",
        &json!({"logGroupName": log_group, "filterPattern": format!("\"{marker}\"")}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    payload["events"].as_array().cloned().unwrap_or_default()
}

/// Look again until `log_group` carries `expected` events for `marker`, or the deadline passes.
async fn results_once_written(
    router: &MultiServiceRouter,
    log_group: &str,
    marker: &str,
    expected: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let events = results_in(router, log_group, marker).await;
        if events.len() >= expected || Instant::now() >= giving_up_at {
            return events;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row of the table.
#[derive(Default)]
struct Row<'a> {
    case: &'a str,
    /// The source log groups the row holds, each with the spans in it.
    groups: Vec<(String, Vec<String>)>,
    /// The `dataSourceConfig` the start carries.
    source: Value,
    /// The `outputConfig` the start carries, or `None` to carry none at all.
    output: Option<Value>,
    /// The `evaluationMetadata` the start carries, which is where the ground truth a session is
    /// measured against comes from, or `None` to carry none at all.
    metadata: Option<Value>,
    /// The results the run must leave behind: the log group each one lands in, and the session
    /// it is the result for.
    expected_results: Vec<(String, &'a str)>,
    /// The verdict each of those sessions must be rated under, where the row states one: a
    /// session whose spans meet the ground truth stated for it passes, and one whose spans do not
    /// fails.
    expected_labels: Vec<(&'a str, &'a str)>,
    /// Sessions in those groups the job was NOT to evaluate, which must have no result in any
    /// of the groups the row touches and no score in the job's metrics namespace.
    unevaluated: Vec<&'a str>,
}

/// The service whose traces every row evaluates, and a second one whose spans share a group.
const AGENT: &str = "checkout-agent";
const OTHER_AGENT: &str = "search-agent";

/// The evaluator every job here runs, one of the built-in family (`EvaluatorId`'s `Builtin.`
/// alternative, source: smithy_query query="shape" shape="Evaluator").
const EVALUATOR: &str = "Builtin.Helpfulness";

fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "a result group the request named, for the sessions of one source group",
            groups: vec![(
                "/acme/agents/checkout".to_string(),
                vec![
                    span(AGENT, "session-alpha", "invoke_agent"),
                    span(AGENT, "session-alpha", "invoke_tool"),
                    span(AGENT, "session-beta", "invoke_agent"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/checkout"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/nightly-results"}})),
            expected_results: vec![
                ("/acme/nightly-results".to_string(), "session-alpha"),
                ("/acme/nightly-results".to_string(), "session-beta"),
            ],
            ..Row::default()
        },
        Row {
            case: "the group this service manages, where the request named none",
            groups: vec![(
                "/acme/agents/support".to_string(),
                vec![span(AGENT, "session-gamma", "invoke_agent")],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/support"],
            }}),
            output: None,
            expected_results: vec![(DEFAULT_RESULTS_LOG_GROUP.to_string(), "session-gamma")],
            ..Row::default()
        },
        Row {
            case: "back into the source group the spans were read from",
            groups: vec![(
                "/acme/agents/refunds".to_string(),
                vec![span(AGENT, "session-delta", "invoke_agent")],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/refunds"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"resultDestination": "SOURCE_LOG_GROUP"}})),
            expected_results: vec![("/acme/agents/refunds".to_string(), "session-delta")],
            ..Row::default()
        },
        Row {
            case: "every group a prefix matches, each session into the named result group",
            groups: vec![
                (
                    "/acme/fleet/one".to_string(),
                    vec![span(AGENT, "session-epsilon", "invoke_agent")],
                ),
                (
                    "/acme/fleet/two".to_string(),
                    vec![span(AGENT, "session-zeta", "invoke_agent")],
                ),
                (
                    "/acme/elsewhere/three".to_string(),
                    vec![span(AGENT, "session-eta", "invoke_agent")],
                ),
            ],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNamePrefixes": ["/acme/fleet/"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/fleet-results"}})),
            expected_results: vec![
                ("/acme/fleet-results".to_string(), "session-epsilon"),
                ("/acme/fleet-results".to_string(), "session-zeta"),
            ],
            // The group outside the prefix is no source of this job, so its session is not
            // evaluated.
            unevaluated: vec!["session-eta"],
            ..Row::default()
        },
        Row {
            case: "only the sessions the filter names",
            groups: vec![(
                "/acme/agents/filtered".to_string(),
                vec![
                    span(AGENT, "session-theta", "invoke_agent"),
                    span(AGENT, "session-iota", "invoke_agent"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/filtered"],
                "filterConfig": {"sessionIds": ["session-theta"]},
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/filtered-results"}})),
            expected_results: vec![("/acme/filtered-results".to_string(), "session-theta")],
            unevaluated: vec!["session-iota"],
            ..Row::default()
        },
        Row {
            case: "only the service the source names, where another writes to the same group",
            groups: vec![(
                "/acme/agents/shared".to_string(),
                vec![
                    span(AGENT, "session-kappa", "invoke_agent"),
                    span(OTHER_AGENT, "session-lambda", "invoke_agent"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/shared"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/shared-results"}})),
            expected_results: vec![("/acme/shared-results".to_string(), "session-kappa")],
            unevaluated: vec!["session-lambda"],
            ..Row::default()
        },
        Row {
            case: "ground truth, scored into the metrics namespace the request named",
            groups: vec![(
                "/acme/agents/ground-truth".to_string(),
                vec![
                    // The session that called the tool its ground truth expects, and the one that
                    // called another: the same expectation, met by one and not by the other.
                    tool_span(AGENT, "session-mu", "search_catalog"),
                    tool_span(AGENT, "session-nu", "refund_order"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/ground-truth"],
            }}),
            output: Some(json!({"cloudWatchConfig": {
                "logGroupName": "/acme/ground-truth-results",
                "metricsNamespace": "acme/evaluations",
            }})),
            metadata: Some(json!({"sessionMetadata": [
                {
                    "sessionId": "session-mu",
                    "groundTruth": {"inline": {
                        "expectedTrajectory": {"toolNames": ["search_catalog"]},
                    }},
                },
                {
                    "sessionId": "session-nu",
                    "groundTruth": {"inline": {
                        "expectedTrajectory": {"toolNames": ["search_catalog"]},
                    }},
                },
            ]})),
            expected_results: vec![
                ("/acme/ground-truth-results".to_string(), "session-mu"),
                ("/acme/ground-truth-results".to_string(), "session-nu"),
            ],
            expected_labels: vec![("session-mu", "pass"), ("session-nu", "fail")],
            unevaluated: Vec::new(),
        },
    ]
}

/// Every row of the table: the job reads its sources, rates every session it evaluated, writes
/// one result per session carrying that rating where its output configuration says, publishes one
/// datapoint per score where it says the metrics go, summarises them per evaluator, and settles.
#[tokio::test]
async fn a_batch_evaluation_writes_one_result_per_session_where_its_output_says() {
    for (at, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            groups,
            source,
            output,
            metadata,
            expected_results,
            expected_labels,
            unevaluated,
        } = row;
        let router = build_router();
        for (log_group, spans) in &groups {
            given_source_group(&router, case, log_group, spans).await;
        }

        let mut request = json!({
            "batchEvaluationName": format!("results_{at}"),
            "dataSourceConfig": source,
            "evaluators": [{"evaluatorId": EVALUATOR}],
        });
        if let Some(output) = output {
            request["outputConfig"] = output;
        }
        if let Some(metadata) = metadata {
            request["evaluationMetadata"] = metadata;
        }
        // Where this job's scores are to go: the namespace the request named, or the one this
        // service publishes into when a request names none.
        let expected_namespace = request["outputConfig"]["cloudWatchConfig"]["metricsNamespace"]
            .as_str()
            .unwrap_or(DEFAULT_METRICS_NAMESPACE)
            .to_string();
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&request),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();
        let stream = format!("run-{id}");

        // The job settles, and its counters report exactly the sessions it evaluated.
        let evaluated = i64::try_from(expected_results.len()).expect("a small count");
        let settled = once_settled(&router, case, &id, evaluated).await;
        assert_eq!(
            text(&settled, "status"),
            "COMPLETED",
            "case {case:?}: expected the job to settle as COMPLETED, got {settled}"
        );
        let counted = settled["evaluationResults"].clone();
        assert_eq!(
            counted["totalNumberOfSessions"].as_i64(),
            Some(evaluated),
            "case {case:?}: expected {evaluated} session(s) to be evaluated, got {settled}"
        );
        assert_eq!(
            counted["numberOfSessionsCompleted"].as_i64(),
            Some(evaluated),
            "case {case:?}: expected every evaluated session to be counted completed, got {settled}"
        );
        assert_eq!(
            counted["numberOfSessionsFailed"].as_i64(),
            Some(0),
            "case {case:?}: expected no session to be counted failed, got {settled}"
        );

        // One result per session, in the group the output configuration resolved to, in the
        // stream of the job's own run, carrying the rating its evaluator gave that session.
        let mut rated: Vec<(String, f64, String)> = Vec::new();
        for (log_group, session) in &expected_results {
            let expected_here = expected_results
                .iter()
                .filter(|(group, _)| group == log_group)
                .count();
            let events = results_once_written(&router, log_group, &id, expected_here).await;
            let naming: Vec<&Value> = events
                .iter()
                .filter(|event| {
                    event["message"]
                        .as_str()
                        .is_some_and(|message| message.contains(session))
                })
                .collect();
            assert_eq!(
                naming.len(),
                1,
                "case {case:?}: expected exactly one result for {session} in {log_group}, got \
                 {events:?}"
            );
            let result = naming[0];
            assert_eq!(
                result["logStreamName"].as_str(),
                Some(stream.as_str()),
                "case {case:?}: expected the result for {session} in the stream of the job's own \
                 run, got {result}"
            );
            let reported: Value = serde_json::from_str(result["message"].as_str().unwrap_or(""))
                .unwrap_or(Value::Null);
            assert_eq!(
                text(&reported, "sessionId"),
                *session,
                "case {case:?}: expected the result to name the session it is for, got {result}"
            );
            assert_eq!(
                text(&reported, "batchEvaluationId"),
                id,
                "case {case:?}: expected the result to name the job that evaluated it, got \
                 {result}"
            );
            // The RATING the evaluator gave it: a score inside the published range, the label
            // that score falls under and the sentence saying what was measured.
            let attributes = reported["attributes"].clone();
            let score = attributes["gen_ai.evaluation.score.value"]
                .as_f64()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a score on the result for {session}, got \
                         {reported}"
                    )
                });
            assert!(
                (0.0..=1.0).contains(&score),
                "case {case:?}: expected the score of {session} inside 0..=1, got {reported}"
            );
            let label = text(&attributes, "gen_ai.evaluation.score.label").to_string();
            assert!(
                !label.is_empty(),
                "case {case:?}: expected the result for {session} to carry the label its score \
                 falls under, got {reported}"
            );
            assert!(
                !text(&attributes, "gen_ai.evaluation.explanation").is_empty(),
                "case {case:?}: expected the result for {session} to say what was measured, got \
                 {reported}"
            );
            if let Some((_, expected_label)) =
                expected_labels.iter().find(|(named, _)| named == session)
            {
                assert_eq!(
                    label, *expected_label,
                    "case {case:?}: expected {session} to be rated {expected_label:?} against the \
                     ground truth stated for it, got {reported}"
                );
            }
            rated.push(((*session).to_string(), score, label));
        }

        // The job reports what its evaluator made of those sessions: one summary per evaluator,
        // over the very scores the results carry.
        let summaries = counted["evaluatorSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: expected one summary for the job's one evaluator, got {settled}"
        );
        let summary = &summaries[0];
        assert_eq!(
            text(summary, "evaluatorId"),
            EVALUATOR,
            "case {case:?}: expected the summary to name the evaluator that rated the sessions, \
             got {settled}"
        );
        assert_eq!(
            summary["totalEvaluated"].as_i64(),
            Some(evaluated),
            "case {case:?}: expected the summary to count every session it rated, got {settled}"
        );
        let mean = rated.iter().map(|(_, score, _)| score).sum::<f64>() / rated.len() as f64;
        let reported_mean = summary["statistics"]["averageScore"]
            .as_f64()
            .unwrap_or(f64::NAN);
        assert!(
            (reported_mean - mean).abs() < 1e-9,
            "case {case:?}: expected the summary's averageScore to be the mean {mean} of the \
             scores the results carry, got {settled}"
        );

        // Every score reaches the metrics namespace this job publishes into, as one datapoint of
        // the session it is the score of.
        let namespace =
            text(&settled["outputConfig"]["cloudWatchConfig"], "metricsNamespace").to_string();
        assert_eq!(
            namespace, expected_namespace,
            "case {case:?}: expected the job to publish into {expected_namespace}, got {settled}"
        );
        for (session, score, _label) in &rated {
            let series = score_series_once_published(&router, case, &namespace, session).await;
            assert_eq!(
                series.len(),
                1,
                "case {case:?}: expected exactly one series of {namespace} for {session}, got \
                 {series:?}"
            );
            assert_eq!(
                text(&series[0], "MetricName"),
                EVALUATOR,
                "case {case:?}: expected the score of {session} under the measure its evaluator \
                 names, got {series:?}"
            );
            let datapoints =
                published_score(&router, case, &namespace, EVALUATOR, Some(session)).await;
            assert_eq!(
                datapoints.len(),
                1,
                "case {case:?}: expected one datapoint of the score of {session}, got \
                 {datapoints:?}"
            );
            assert_eq!(
                datapoints[0]["Maximum"].as_f64(),
                Some(*score),
                "case {case:?}: expected the datapoint of {session} to carry the score its result \
                 reports, got {datapoints:?}"
            );
            // The same series, read the way a dashboard query reads it.
            let values = score_data(&router, case, &namespace, EVALUATOR, session).await;
            assert_eq!(
                values.iter().filter_map(Value::as_f64).collect::<Vec<f64>>(),
                vec![*score],
                "case {case:?}: expected GetMetricData to answer the score of {session} from the \
                 same series, got {values:?}"
            );
            // And the way an AWS SDK finds it: CloudWatch's own awsQuery wire.
            let named = score_series_over_the_sdk_wire(&router, case, &namespace, session).await;
            assert!(
                named.iter().any(|measure| measure == EVALUATOR),
                "case {case:?}: expected an SDK reading {namespace} to find the score of \
                 {session} under {EVALUATOR}, got {named:?}"
            );
        }
        // The evaluator's own series over the whole namespace carries every one of those scores,
        // which is what a dashboard of this evaluation plots.
        let over_the_namespace = published_score(&router, case, &namespace, EVALUATOR, None).await;
        let samples: f64 = over_the_namespace
            .iter()
            .map(|point| point["SampleCount"].as_f64().unwrap_or_default())
            .sum();
        assert_eq!(
            samples,
            rated.len() as f64,
            "case {case:?}: expected the evaluator's own series to carry one observation per \
             score, got {over_the_namespace:?}"
        );

        // A session the job was not to evaluate has no result anywhere this row touched, and no
        // score in the namespace the job publishes into.
        let touched: Vec<String> = groups
            .iter()
            .map(|(log_group, _)| log_group.clone())
            .chain(expected_results.iter().map(|(group, _)| group.clone()))
            .chain([DEFAULT_RESULTS_LOG_GROUP.to_string()])
            .collect();
        for session in &unevaluated {
            for log_group in &touched {
                let events = results_in(&router, log_group, session).await;
                let results: Vec<&Value> = events
                    .iter()
                    .filter(|event| {
                        event["message"]
                            .as_str()
                            .is_some_and(|message| message.contains(&id))
                    })
                    .collect();
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected no result for {session}, which this job was not to \
                     evaluate, got {results:?} in {log_group}"
                );
            }
            let series = score_series_of(&router, case, &namespace, session).await;
            assert!(
                series.is_empty(),
                "case {case:?}: expected no score of {session}, which this job was not to \
                 evaluate, got {series:?}"
            );
        }
    }
}

/// RULE: a job whose filter matches no logged session rates nothing, so it writes no result and
/// publishes no metric at all — while the very same group, read with a filter that matches, does
/// both.
#[tokio::test]
async fn a_filter_matching_no_logged_session_publishes_no_score() {
    let router = build_router();
    let case = "a filter naming a session the group does not hold";
    let log_group = "/acme/agents/absent";
    given_source_group(
        &router,
        case,
        log_group,
        &[span(AGENT, "session-xi", "invoke_agent")],
    )
    .await;

    let start = |session: &str, namespace: &str, name: &str| {
        json!({
            "batchEvaluationName": name,
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": [log_group],
                "filterConfig": {"sessionIds": [session]},
            }},
            "evaluators": [{"evaluatorId": EVALUATOR}],
            "outputConfig": {"cloudWatchConfig": {
                "logGroupName": "/acme/absent-results",
                "metricsNamespace": namespace,
            }},
        })
    };

    // The filter that matches nothing: the job settles with no session, no result and no score.
    let absent_namespace = "acme/absent";
    let (status, started) = agentcore(
        &router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&start("session-omicron", absent_namespace, "absent_filter")),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
    );
    let absent_id = text(&started, "batchEvaluationId").to_string();
    let settled = once_settled(&router, case, &absent_id, 0).await;
    assert_eq!(
        settled["evaluationResults"]["totalNumberOfSessions"].as_i64(),
        Some(0),
        "case {case:?}: expected no session to be evaluated, got {settled}"
    );
    assert_eq!(
        settled["evaluationResults"].get("evaluatorSummaries"),
        None,
        "case {case:?}: expected no per-evaluator summary for a job that rated nothing, got \
         {settled}"
    );

    // The same group with a filter that DOES match, so the absence above is the filter's doing
    // and not a plane that publishes nothing: this one leaves a score behind.
    let present_namespace = "acme/present";
    let (status, started) = agentcore(
        &router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&start("session-xi", present_namespace, "present_filter")),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
    );
    let present_id = text(&started, "batchEvaluationId").to_string();
    once_settled(&router, case, &present_id, 1).await;
    let series = score_series_once_published(&router, case, present_namespace, "session-xi").await;
    assert_eq!(
        series.len(),
        1,
        "case {case:?}: expected the matching filter to leave one score of session-xi, got \
         {series:?}"
    );

    // Only then is the empty namespace evidence: nothing was published for the job whose filter
    // matched no logged session.
    let (status, payload) = cloudwatch(
        &router,
        "ListMetrics",
        &json!({"Namespace": absent_namespace}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch ListMetrics, got {status} with {payload}"
    );
    assert_eq!(
        payload["Metrics"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: expected {absent_namespace} to hold no series at all, got {payload}"
    );
    for session in ["session-xi", "session-omicron"] {
        let series = score_series_of(&router, case, absent_namespace, session).await;
        assert!(
            series.is_empty(),
            "case {case:?}: expected no score in {absent_namespace} for {session}, got {series:?}"
        );
    }
    let events = results_in(&router, "/acme/absent-results", &absent_id).await;
    assert!(
        events.is_empty(),
        "case {case:?}: expected no result from a job that evaluated no session, got {events:?}"
    );
}

/// The dimension naming the SERVICE whose sessions a score belongs to, and the one naming the
/// JOB that measured it, spelled as a client reading a published evaluation score names them.
const SERVICE_NAME_DIMENSION: &str = "service.name";
const EVALUATION_JOB_DIMENSION: &str = "evaluationJobId";

/// What `GetMetricStatistics` answers for the series of `namespace` that carries exactly
/// `dimensions`, over a window the whole suite falls in — the one place this suite puts that
/// question, whichever projection of a score it is asking about ([`published_score`] names the
/// two the rows above read).
async fn published_score_of(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    evaluator: &str,
    dimensions: Vec<Value>,
) -> Vec<Value> {
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64();
    let (status, payload) = cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": evaluator,
            "Dimensions": dimensions,
            // An hour back and a minute on, so a datapoint published by now is inside the read
            // whatever minute it was published in.
            "StartTime": now - 3_600.0,
            "EndTime": now + 60.0,
            "Period": 60,
            "Statistics": ["SampleCount", "Sum", "Maximum"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch GetMetricStatistics, got {status} with \
         {payload}"
    );
    payload["Datapoints"].as_array().cloned().unwrap_or_default()
}

/// Look again until the series of `dimensions` holds a datapoint, or the deadline passes: the
/// run that publishes it is the clock's, so the condition is polled for rather than slept on.
async fn published_score_of_once_published(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    evaluator: &str,
    dimensions: Vec<Value>,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let found =
            published_score_of(router, case, namespace, evaluator, dimensions.clone()).await;
        if !found.is_empty() || Instant::now() >= giving_up_at {
            return found;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One agent span recording the task it ran under the GenAI conventions' TASK attributes, which
/// is how an `invoke_agent` span of a session carries what it was given and what it answered.
fn task_span(service_name: &str, session_id: &str, input: &str, output: &str) -> String {
    json!({
        "resource": {"attributes": {"service.name": service_name}},
        "name": "invoke_agent",
        "attributes": {
            "session.id": session_id,
            "gen_ai.task.input": input,
            "gen_ai.task.output": output,
        },
    })
    .to_string()
}

/// One row of the table below: the case, the service the job evaluates, and the sessions it
/// rates with the score each must come to.
type PublishedRow = (&'static str, &'static str, Vec<(&'static str, f64)>);

/// RULE: a completed batch evaluation's score reaches the metrics namespace its output
/// configuration resolved to under every projection a reader takes those scores by — the whole
/// namespace, the session, the evaluated SERVICE and the job that measured it — and the score
/// itself measures what the session's spans record under every spelling the GenAI conventions
/// give the input and the answer.
///
/// The rows differ along what the rule generalises over: which service the evaluated sessions
/// belong to (two of them publishing into ONE namespace, so a projection that mixed them up
/// would be caught), how many sessions each job rated, and what its spans record — the task
/// attributes of an `invoke_agent` span, and a span that records nothing of what happened inside
/// it.
#[tokio::test]
async fn a_published_score_is_readable_by_the_service_and_the_job_it_belongs_to() {
    let router = build_router();
    let case = "two services evaluated into one namespace";
    let log_group = "/acme/agents/published";
    given_source_group(
        &router,
        case,
        log_group,
        &[
            // Two sessions of the agent under evaluation: one whose span records the task it ran
            // and one whose span records nothing of what happened inside it.
            task_span(AGENT, "session-rho", "where is my order", "it ships today"),
            span(AGENT, "session-sigma", "invoke_agent"),
            // And one session of ANOTHER agent writing to the same group.
            task_span(OTHER_AGENT, "session-tau", "refund please", "refunded"),
        ],
    )
    .await;

    // (case, the service the job evaluates, the sessions it rates and the score each must come
    // to: a session that recorded its task is complete, one that recorded nothing is not)
    let rows: Vec<PublishedRow> = vec![
        (
            "the agent under evaluation",
            AGENT,
            vec![("session-rho", 1.0), ("session-sigma", 0.0)],
        ),
        (
            "the other agent writing to the same group",
            OTHER_AGENT,
            vec![("session-tau", 1.0)],
        ),
    ];
    // One namespace for both jobs, so each service's own series must hold only its own scores.
    let namespace = "acme/published-scores";
    for (row, (row_case, service, sessions)) in rows.iter().enumerate() {
        let request = json!({
            "batchEvaluationName": format!("published_{row}"),
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [service],
                "logGroupNames": [log_group],
            }},
            "evaluators": [{"evaluatorId": EVALUATOR}],
            "outputConfig": {"cloudWatchConfig": {
                "logGroupName": "/acme/published-results",
                "metricsNamespace": namespace,
            }},
        });
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&request),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {row_case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();
        let arn = text(&started, "batchEvaluationArn").to_string();
        let rated = i64::try_from(sessions.len()).expect("a small count");
        let settled = once_settled(&router, row_case, &id, rated).await;
        assert_eq!(
            text(&settled, "status"),
            "COMPLETED",
            "case {row_case:?}: expected the job to settle as COMPLETED, got {settled}"
        );

        // Each session's own score, measured from what its spans record.
        for (session, expected) in sessions {
            let datapoints = published_score_of_once_published(
                &router,
                row_case,
                namespace,
                EVALUATOR,
                vec![json!({"Name": SESSION_ID_DIMENSION, "Value": session})],
            )
            .await;
            let maximum = datapoints
                .first()
                .and_then(|point| point["Maximum"].as_f64());
            assert_eq!(
                maximum,
                Some(*expected),
                "case {row_case:?}: expected the score of {session} to be {expected}, got \
                 {datapoints:?}"
            );
        }

        // The series of the SERVICE whose sessions were evaluated: one observation per score of
        // that service, and none of the other service's.
        let of_the_service = published_score_of_once_published(
            &router,
            row_case,
            namespace,
            EVALUATOR,
            vec![json!({"Name": SERVICE_NAME_DIMENSION, "Value": service})],
        )
        .await;
        let samples: f64 = of_the_service
            .iter()
            .map(|point| point["SampleCount"].as_f64().unwrap_or_default())
            .sum();
        assert_eq!(
            samples,
            sessions.len() as f64,
            "case {row_case:?}: expected the series of {service} to carry one observation per \
             session it rated, got {of_the_service:?}"
        );
        let total: f64 = of_the_service
            .iter()
            .map(|point| point["Sum"].as_f64().unwrap_or_default())
            .sum();
        let expected_total: f64 = sessions.iter().map(|(_, score)| score).sum();
        assert!(
            (total - expected_total).abs() < 1e-9,
            "case {row_case:?}: expected the series of {service} to total the scores it rated \
             ({expected_total}), got {of_the_service:?}"
        );

        // And the series of the JOB that measured them, which is how a reader takes the scores of
        // ONE run of a namespace several jobs publish into.
        let of_the_job = published_score_of_once_published(
            &router,
            row_case,
            namespace,
            EVALUATOR,
            vec![
                json!({"Name": SERVICE_NAME_DIMENSION, "Value": service}),
                json!({"Name": EVALUATION_JOB_DIMENSION, "Value": arn}),
            ],
        )
        .await;
        let job_samples: f64 = of_the_job
            .iter()
            .map(|point| point["SampleCount"].as_f64().unwrap_or_default())
            .sum();
        assert_eq!(
            job_samples,
            sessions.len() as f64,
            "case {row_case:?}: expected the job's own series to carry one observation per session \
             it rated, got {of_the_job:?}"
        );
    }

    // A service nothing was evaluated for has no series of its own in the namespace at all.
    let absent = published_score_of(
        &router,
        case,
        namespace,
        EVALUATOR,
        vec![json!({"Name": SERVICE_NAME_DIMENSION, "Value": "no-such-agent"})],
    )
    .await;
    assert!(
        absent.is_empty(),
        "case {case:?}: expected no series for a service nothing was evaluated for, got {absent:?}"
    );
}
