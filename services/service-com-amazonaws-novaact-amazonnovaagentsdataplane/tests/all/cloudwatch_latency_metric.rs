// SPDX-License-Identifier: CC0-1.0

//! The `AWS/NovaAct` `Latency` series this service publishes about the requests it serves,
//! asserted where a client reads it: through CloudWatch's own `GetMetricStatistics` and
//! `ListMetrics`, with both services mounted on ONE engine exactly as `core/router/src/lib.rs`
//! mounts them.
//!
//! RULE under test: a Nova Act request this service SERVES contributes exactly one `Latency`
//! observation, in `Milliseconds` of the duration measured for serving it, to the
//! `AWS/NovaAct` series dimensioned on the workflow definition the request addressed and the
//! operation it named — so over a run of N served calls that series reads back as N
//! observations with `0 < Minimum <= Maximum`, a `Sum` between N times either bound, and
//! percentiles inside those bounds; a call this service REFUSES contributes none, and a call
//! that addresses no single definition has no such series at all.
//!
//! The table below spans what the rule generalises over: which operation served the call (a
//! read, a create, an enumeration, a read of a child, the create of the definition itself),
//! how many calls the client makes, and the shape of the definition name the series is
//! dimensioned on. The recorded case — four `GetWorkflowDefinition` calls on one definition —
//! is ONE row.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::request_metrics::{
    LATENCY_METRIC, MILLISECONDS_UNIT, NAMESPACE, OPERATION_DIMENSION,
    WORKFLOW_DEFINITION_NAME_DIMENSION,
};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The signing name of the service under test.
const SIGNING_NAME: &str = "nova-act";

/// CloudWatch's `awsJson1_0` target prefix, as that service's OPERATIONS.md records its wire
/// protocol.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";

/// The period a read aggregates by, in seconds: the hour the recorded read asks for, which
/// holds every call one of these cases makes in a single datapoint.
const PERIOD_SECS: i64 = 3_600;

/// How far either side of the calls a read's window reaches, in seconds — generous, so a
/// loaded host cannot put a datapoint outside the window that is supposed to hold it.
const WINDOW_SECS: f64 = 300.0;

/// Milliseconds in a second, the unit the series is published in against the clock the run is
/// measured on.
const MILLIS_PER_SECOND: f64 = 1_000.0;

/// Nova Act and CloudWatch on one shared engine, reached through the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature is never checked here: what the credential scope carries is the key id
        // and the Region a handler reads.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One Nova Act call: its status and parsed body.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("a serializable body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("{SIGNING_NAME}.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{SIGNING_NAME}/aws4_request, \
                     SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CloudWatch call, requiring a 200.
    async fn cloudwatch(&self, operation: &str, body: &Value) -> Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("monitoring.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.0")
            .header(
                "x-amz-target",
                format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
            )
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/monitoring/aws4_request, \
                     SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("a serializable request"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed: Value = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// `CreateWorkflowDefinition` for `definition`, requiring the 201 the model gives it.
    async fn create_definition(&self, definition: &str) {
        let (status, body) = self
            .call("PUT", "/workflow-definitions", Some(json!({"name": definition})))
            .await;
        assert_eq!(
            status, 201,
            "case create {definition:?}: expected HTTP 201, got {status} {body}"
        );
    }

    /// `CreateWorkflowRun` under `definition`, answering the minted run id.
    async fn create_run(&self, definition: &str) -> String {
        let (status, body) = self.call("PUT", &run_collection(definition), Some(run_body())).await;
        assert_eq!(
            status, 201,
            "case create a run under {definition:?}: expected HTTP 201, got {status} {body}"
        );
        body["workflowRunId"]
            .as_str()
            .unwrap_or_else(|| panic!("the create must answer a run id, got {body}"))
            .to_string()
    }

    /// The datapoints `GetMetricStatistics` reports for one definition's series of
    /// `operation`, asking for the named basic `statistics`.
    async fn statistics(
        &self,
        definition: &str,
        operation: &str,
        window: (f64, f64),
        statistics: &[&str],
    ) -> Vec<Value> {
        let answered = self
            .cloudwatch(
                "GetMetricStatistics",
                &json!({
                    "Namespace": NAMESPACE,
                    "MetricName": LATENCY_METRIC,
                    "Dimensions": dimensions(definition, operation),
                    "StartTime": window.0,
                    "EndTime": window.1,
                    "Period": PERIOD_SECS,
                    "Statistics": statistics,
                }),
            )
            .await;
        datapoints(&answered)
    }

    /// The same read, asking for the named EXTENDED statistics instead — "you must specify
    /// either Statistics or ExtendedStatistics, but not both" (`GetMetricStatistics`).
    async fn extended_statistics(
        &self,
        definition: &str,
        operation: &str,
        window: (f64, f64),
        statistics: &[&str],
    ) -> Vec<Value> {
        let answered = self
            .cloudwatch(
                "GetMetricStatistics",
                &json!({
                    "Namespace": NAMESPACE,
                    "MetricName": LATENCY_METRIC,
                    "Dimensions": dimensions(definition, operation),
                    "StartTime": window.0,
                    "EndTime": window.1,
                    "Period": PERIOD_SECS,
                    "ExtendedStatistics": statistics,
                }),
            )
            .await;
        datapoints(&answered)
    }
}

/// The dimension set one series of this publication is identified by.
fn dimensions(definition: &str, operation: &str) -> Value {
    json!([
        {"Name": WORKFLOW_DEFINITION_NAME_DIMENSION, "Value": definition},
        {"Name": OPERATION_DIMENSION, "Value": operation},
    ])
}

/// The `Datapoints` of one read.
fn datapoints(answered: &Value) -> Vec<Value> {
    answered
        .get("Datapoints")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The collection a run of `definition` is created in and enumerated from.
fn run_collection(definition: &str) -> String {
    format!("/workflow-definitions/{definition}/workflow-runs")
}

/// The body a `CreateWorkflowRun` request carries.
fn run_body() -> Value {
    json!({"modelId": "nova-act-v1", "clientInfo": {"compatibilityVersion": 1}})
}

/// Wall-clock now as epoch seconds, the clock a metric window is measured against.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// The statistic `name` of every datapoint of a span, summed.
fn folded(points: &[Value], name: &str) -> f64 {
    points
        .iter()
        .filter_map(|point| point.get(name).and_then(Value::as_f64))
        .sum()
}

/// The smallest `name` any datapoint of the span reports.
fn smallest(points: &[Value], name: &str) -> Option<f64> {
    points
        .iter()
        .filter_map(|point| point.get(name).and_then(Value::as_f64))
        .fold(None, |best: Option<f64>, value| {
            Some(best.map_or(value, |best| best.min(value)))
        })
}

/// The largest `name` any datapoint of the span reports.
fn largest(points: &[Value], name: &str) -> Option<f64> {
    points
        .iter()
        .filter_map(|point| point.get(name).and_then(Value::as_f64))
        .fold(None, |best: Option<f64>, value| {
            Some(best.map_or(value, |best| best.max(value)))
        })
}

/// Which call a row's client makes, over and over, under the definition it addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// The create of the definition itself, which names it in the request BODY.
    CreateDefinition,
    /// A read of the definition.
    GetDefinition,
    /// A run created under it.
    CreateRun,
    /// An enumeration of its runs.
    ListRuns,
    /// A read of one run under it.
    GetRun,
}

impl Call {
    /// The operation this call names, as the model spells it — the value the series is
    /// dimensioned on (`smithy_query(query="digest")`).
    fn operation(self) -> &'static str {
        match self {
            Self::CreateDefinition => "CreateWorkflowDefinition",
            Self::GetDefinition => "GetWorkflowDefinition",
            Self::CreateRun => "CreateWorkflowRun",
            Self::ListRuns => "ListWorkflowRuns",
            Self::GetRun => "GetWorkflowRun",
        }
    }

    /// Whether a row making this call needs a run to exist under the definition first.
    fn needs_run(self) -> bool {
        self == Self::GetRun
    }

    /// Make the call once, requiring the status the model gives it.
    async fn issue(self, emulator: &Emulator, definition: &str, run_id: Option<&str>) {
        let (method, path, body, expected) = match self {
            Self::CreateDefinition => (
                "PUT",
                "/workflow-definitions".to_string(),
                Some(json!({"name": definition})),
                201,
            ),
            Self::GetDefinition => (
                "GET",
                format!("/workflow-definitions/{definition}"),
                None,
                200,
            ),
            Self::CreateRun => ("PUT", run_collection(definition), Some(run_body()), 201),
            Self::ListRuns => ("POST", run_collection(definition), Some(json!({})), 200),
            Self::GetRun => (
                "GET",
                format!(
                    "{}/{}",
                    run_collection(definition),
                    run_id.expect("a row reading a run is given one")
                ),
                None,
                200,
            ),
        };
        let (status, answered) = emulator.call(method, &path, body).await;
        assert_eq!(
            status,
            expected,
            "case {:?} on {definition:?}: expected HTTP {expected}, got {status} {answered}",
            self.operation()
        );
    }
}

/// What a row's call is expected to answer.
#[derive(Debug, Clone, Copy)]
enum Outcome {
    /// The call is served, and still publishes nothing: it names no single definition.
    Served,
    /// The call is refused, so it is no served request.
    Refused,
    /// Either answer leaves the series untouched.
    EitherWay,
}

/// One case of the rule's other half: a call that publishes no observation, and the series it
/// must leave empty.
struct Unobserved {
    case: &'static str,
    /// The operation the call names, which is the series' `Operation` dimension.
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The definition the series would be dimensioned on, if there were one.
    definition: &'static str,
    outcome: Outcome,
}

/// One case: a definition, the call its client makes and how many times it makes it.
struct Row {
    case: &'static str,
    definition: &'static str,
    call: Call,
    calls: usize,
}

/// The cases, spanning which operation served the call, how many calls were made and the shape
/// of the definition name the series is dimensioned on.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "four reads of one definition",
            definition: "latency-workflow",
            call: Call::GetDefinition,
            calls: 4,
        },
        Row {
            case: "a single read",
            definition: "a",
            call: Call::GetDefinition,
            calls: 1,
        },
        Row {
            case: "a read of a definition named at the modelled maximum length",
            // `WorkflowDefinitionName` is `len 1..40, pattern ^[a-zA-Z0-9_-]{1,40}$`
            // (`smithy_query(query="operation",operation="GetWorkflowDefinition")`).
            definition: "Workflow_0123456789-0123456789-012345678",
            call: Call::GetDefinition,
            calls: 2,
        },
        Row {
            case: "the create of the definition itself, named in the body",
            definition: "created-workflow",
            call: Call::CreateDefinition,
            calls: 1,
        },
        Row {
            case: "two runs created under one definition",
            definition: "run-creating-workflow",
            call: Call::CreateRun,
            calls: 2,
        },
        Row {
            case: "three enumerations of one definition's runs",
            definition: "enumerated-workflow",
            call: Call::ListRuns,
            calls: 3,
        },
        Row {
            case: "two reads of a run under one definition",
            definition: "run-reading-workflow",
            call: Call::GetRun,
            calls: 2,
        },
    ]
}

/// The `<name>=<value>` dimensions of one listed metric, ordered by name — the dimension SET,
/// which is what identifies the series whatever order a reader reports it in.
fn listed_dimensions(metric: &Value) -> Vec<String> {
    let mut named: Vec<String> = metric
        .get("Dimensions")
        .and_then(Value::as_array)
        .map(|dimensions| {
            dimensions
                .iter()
                .map(|dimension| {
                    format!(
                        "{}={}",
                        dimension["Name"].as_str().unwrap_or_default(),
                        dimension["Value"].as_str().unwrap_or_default()
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    named.sort();
    named
}

/// `ListMetrics` surfaces the series dimensioned on exactly the definition and the operation.
async fn assert_listed(emulator: &Emulator, case: &str, definition: &str, operation: &str) {
    let listed = emulator
        .cloudwatch(
            "ListMetrics",
            &json!({"Namespace": NAMESPACE, "MetricName": LATENCY_METRIC,
                    "Dimensions": dimensions(definition, operation)}),
        )
        .await;
    let metrics = listed
        .get("Metrics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let expected = vec![
        format!("{OPERATION_DIMENSION}={operation}"),
        format!("{WORKFLOW_DEFINITION_NAME_DIMENSION}={definition}"),
    ];
    let surfaced: Vec<Vec<String>> = metrics.iter().map(listed_dimensions).collect();
    assert_eq!(
        surfaced,
        vec![expected.clone()],
        "case {case:?}: ListMetrics must surface {LATENCY_METRIC} dimensioned on exactly \
         {expected:?}, got {listed}"
    );
    for metric in &metrics {
        assert_eq!(
            (
                metric.get("Namespace").and_then(Value::as_str),
                metric.get("MetricName").and_then(Value::as_str)
            ),
            (Some(NAMESPACE), Some(LATENCY_METRIC)),
            "case {case:?}: the surfaced series must be {NAMESPACE} {LATENCY_METRIC}, got \
             {metric}"
        );
    }
}

/// RULE: every served request publishes exactly one `Latency` observation in `Milliseconds`
/// under the definition it addressed and the operation it named, so a run of N served calls
/// reads back as N observations with `0 < Minimum <= Maximum`, a `Sum` between N times either
/// bound, and percentiles inside those bounds.
#[tokio::test]
async fn every_served_request_publishes_one_latency_sample_in_milliseconds() {
    for row in rows() {
        let case = row.case;
        let operation = row.call.operation();
        let emulator = Emulator::new();
        if row.call != Call::CreateDefinition {
            emulator.create_definition(row.definition).await;
        }
        let run_id = if row.call.needs_run() {
            Some(emulator.create_run(row.definition).await)
        } else {
            None
        };

        let opened = now_secs();
        for _ in 0..row.calls {
            row.call
                .issue(&emulator, row.definition, run_id.as_deref())
                .await;
        }
        let closed = now_secs();
        let window = (opened - WINDOW_SECS, closed + WINDOW_SECS);
        #[allow(clippy::cast_precision_loss)]
        let expected_samples = row.calls as f64;

        let points = emulator
            .statistics(
                row.definition,
                operation,
                window,
                &["SampleCount", "Sum", "Minimum", "Maximum"],
            )
            .await;
        assert!(
            !points.is_empty(),
            "case {case:?}: {} served {operation} call(s) must publish {LATENCY_METRIC} \
             datapoints for {:?}, got none",
            row.calls,
            row.definition
        );
        let samples = folded(&points, "SampleCount");
        assert!(
            (samples - expected_samples).abs() < 0.5,
            "case {case:?}: {LATENCY_METRIC} must carry one observation per served call \
             ({expected_samples}), got {samples} from {points:?}"
        );
        let minimum = smallest(&points, "Minimum")
            .unwrap_or_else(|| panic!("case {case:?}: no Minimum in {points:?}"));
        let maximum = largest(&points, "Maximum")
            .unwrap_or_else(|| panic!("case {case:?}: no Maximum in {points:?}"));
        assert!(
            minimum > 0.0 && minimum <= maximum,
            "case {case:?}: serving a request takes time, so the bounds must satisfy \
             0 < Minimum <= Maximum, got {minimum} and {maximum}"
        );
        let sum = folded(&points, "Sum");
        assert!(
            sum >= expected_samples * minimum - f64::EPSILON
                && sum <= expected_samples * maximum + f64::EPSILON,
            "case {case:?}: the Sum of {expected_samples} observations must lie between \
             {expected_samples} x {minimum} and {expected_samples} x {maximum}, got {sum}"
        );
        // The whole run's own wall time bounds what the series may account for, plus the
        // fraction of a millisecond each observation's rounding up to a whole millisecond adds.
        let ceiling = (closed - opened) * MILLIS_PER_SECOND + expected_samples;
        assert!(
            sum <= ceiling,
            "case {case:?}: {LATENCY_METRIC} must account for at most the {ceiling} ms the run \
             took, got {sum}"
        );
        for point in &points {
            assert_eq!(
                point.get("Unit").and_then(Value::as_str),
                Some(MILLISECONDS_UNIT),
                "case {case:?}: {LATENCY_METRIC} must be published in {MILLISECONDS_UNIT}, got \
                 {point:?}"
            );
        }

        let percentiles = emulator
            .extended_statistics(row.definition, operation, window, &["p50", "p99"])
            .await;
        assert!(
            !percentiles.is_empty(),
            "case {case:?}: the published values must yield percentiles, got {percentiles:?}"
        );
        for point in &percentiles {
            for statistic in ["p50", "p99"] {
                let value = point
                    .pointer(&format!("/ExtendedStatistics/{statistic}"))
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: no {statistic} in {point:?}")
                    });
                assert!(
                    (minimum..=maximum).contains(&value),
                    "case {case:?}: {statistic} must fall inside [{minimum}, {maximum}], got \
                     {value}"
                );
            }
        }

        assert_listed(&emulator, case, row.definition, operation).await;
    }
}

/// RULE (the other half): a request this service does not SERVE publishes no observation, and a
/// request that addresses no single workflow definition has no such series at all — the
/// definition is part of the metric's identity.
///
/// The rows span every way a call fails to observe: a read refused because the definition does
/// not exist, a create refused for the same reason, a call refused by a modelled constraint, an
/// enumeration of the account's definitions, and the model catalog, which names no definition.
#[tokio::test]
async fn a_request_that_was_not_served_publishes_no_latency_sample() {
    const SERVED: &str = "served-workflow";
    const ABSENT: &str = "absent-workflow";

    let emulator = Emulator::new();
    let opened = now_secs();
    emulator.create_definition(SERVED).await;
    // One served read, so the namespace exists and an absent series below is the refusal's
    // doing rather than an empty store.
    Call::GetDefinition.issue(&emulator, SERVED, None).await;

    let rows: Vec<Unobserved> = vec![
        Unobserved {
            case: "a read of a definition that does not exist",
            operation: "GetWorkflowDefinition",
            method: "GET",
            path: format!("/workflow-definitions/{ABSENT}"),
            body: None,
            definition: ABSENT,
            outcome: Outcome::Refused,
        },
        Unobserved {
            case: "a run created under a definition that does not exist",
            operation: "CreateWorkflowRun",
            method: "PUT",
            path: run_collection(ABSENT),
            body: Some(run_body()),
            definition: ABSENT,
            outcome: Outcome::Refused,
        },
        Unobserved {
            case: "an enumeration of the runs of a definition that does not exist",
            operation: "ListWorkflowRuns",
            method: "POST",
            path: run_collection(ABSENT),
            body: Some(json!({})),
            definition: ABSENT,
            outcome: Outcome::Refused,
        },
        Unobserved {
            case: "a create refused by a modelled constraint",
            operation: "CreateWorkflowDefinition",
            method: "PUT",
            path: "/workflow-definitions".to_string(),
            body: Some(json!({"name": "not a valid name"})),
            definition: "not a valid name",
            outcome: Outcome::Refused,
        },
        Unobserved {
            case: "an enumeration of the account's definitions, which names none",
            operation: "ListWorkflowDefinitions",
            method: "POST",
            path: "/workflow-definitions".to_string(),
            body: Some(json!({})),
            definition: SERVED,
            outcome: Outcome::Served,
        },
        Unobserved {
            // Whatever this operation answers — it is still scaffolded in this emulator — it
            // names no workflow definition, so it observes nothing either way.
            case: "the model catalog, which names no definition at all",
            operation: "ListModels",
            method: "POST",
            path: "/models".to_string(),
            body: Some(json!({})),
            definition: SERVED,
            outcome: Outcome::EitherWay,
        },
    ];

    for row in rows {
        let case = row.case;
        let (status, answered) = emulator.call(row.method, &row.path, row.body).await;
        match row.outcome {
            Outcome::Served => assert!(
                (200..300).contains(&status),
                "case {case:?}: expected the call to be served, got {status} {answered}"
            ),
            Outcome::Refused => assert!(
                !(200..300).contains(&status),
                "case {case:?}: expected the call to be refused, got {status} {answered}"
            ),
            Outcome::EitherWay => (),
        }
        let window = (opened - WINDOW_SECS, now_secs() + WINDOW_SECS);
        let points = emulator
            .statistics(row.definition, row.operation, window, &["SampleCount"])
            .await;
        assert!(
            points.is_empty(),
            "case {case:?}: no {LATENCY_METRIC} observation may be published for it, got \
             {points:?}"
        );
    }

    // The one served read still accounts for itself, and for nothing the refusals did.
    let window = (opened - WINDOW_SECS, now_secs() + WINDOW_SECS);
    let served = emulator
        .statistics(SERVED, "GetWorkflowDefinition", window, &["SampleCount"])
        .await;
    assert!(
        (folded(&served, "SampleCount") - 1.0).abs() < 0.5,
        "only the one served read may be observed, got {served:?}"
    );
}

/// RULE: reading the series reports it without changing it — a metric read is not a Nova Act
/// request, so the same window answers the same observations however often it is read, and the
/// next served call adds its own.
#[tokio::test]
async fn reading_the_latency_series_reports_it_without_changing_it() {
    const DEFINITION: &str = "reread-workflow";

    let emulator = Emulator::new();
    let opened = now_secs();
    emulator.create_definition(DEFINITION).await;
    Call::GetDefinition.issue(&emulator, DEFINITION, None).await;
    let window = (opened - WINDOW_SECS, now_secs() + WINDOW_SECS);

    let counted = |points: &[Value]| folded(points, "SampleCount");
    let once = counted(
        &emulator
            .statistics(DEFINITION, "GetWorkflowDefinition", window, &["SampleCount"])
            .await,
    );
    let twice = counted(
        &emulator
            .statistics(DEFINITION, "GetWorkflowDefinition", window, &["SampleCount"])
            .await,
    );
    assert!(
        (once - 1.0).abs() < 0.5 && (twice - 1.0).abs() < 0.5,
        "two reads of one window must both report the one call served, got {once} then {twice}"
    );

    Call::GetDefinition.issue(&emulator, DEFINITION, None).await;
    let after = counted(
        &emulator
            .statistics(
                DEFINITION,
                "GetWorkflowDefinition",
                (opened - WINDOW_SECS, now_secs() + WINDOW_SECS),
                &["SampleCount"],
            )
            .await,
    );
    assert!(
        (after - 2.0).abs() < 0.5,
        "a second served call must add its own observation to the one already published, got \
         {after}"
    );
}
