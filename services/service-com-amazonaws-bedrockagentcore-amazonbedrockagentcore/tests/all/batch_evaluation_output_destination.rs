// SPDX-License-Identifier: CC0-1.0

//! Where a batch evaluation's RESULTS go, and how far through its sessions the job is:
//! `StartBatchEvaluation`'s `outputConfig` and `GetBatchEvaluation`'s `evaluationResults`.
//!
//! THE RULES under test:
//!
//! * the output destination is the SERVICE's answer, not the request's echo. The start
//!   resolves the output configuration once and stores it, and both the start and every later
//!   read report that resolved configuration: the log group this service manages for results
//!   where the request named none, the metrics namespace it publishes under where the request
//!   named none, the modelled `DEDICATED_LOG_GROUP` destination where the request named none,
//!   and the log stream of the job's own RUN whatever stream the request asked for. A request
//!   that named a group or a namespace keeps it, and a job whose results go back to the source
//!   log group is given no group of its own;
//! * `evaluationResults` reports the session counters of the job: how many sessions it has to
//!   evaluate and how many of them it has got through, read off the same clock its status
//!   comes from — none while it is `PENDING`, all of them in progress while it is running, all
//!   completed once it has run to its end, and all ignored once a stop has ended it. No
//!   session fails and no per-evaluator score summary is reported, because no judge model runs
//!   here;
//! * every timestamp these responses carry is modelled `@timestampFormat("date-time")`, so
//!   each one is an RFC 3339 date-time STRING rather than the protocol's epoch number.
//!
//! The rows span what the resolution generalises over: no output configuration at all, one
//! carrying nothing, one naming each member the service would otherwise fill in, and each
//! `ResultDestination`.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so what is asserted is the body a client parses.

use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The log group this service manages for batch evaluation results when a request names none:
/// the "service-managed default group" of its reserved `/aws/bedrock-agentcore/evaluations/`
/// namespace (source: smithy_query query="shape" shape="CloudWatchOutputConfig", member
/// `logGroupName`). Spelled out here rather than read from the emulator's own constant, so
/// each case states the expectation instead of re-stating the implementation.
const DEFAULT_RESULTS_LOG_GROUP: &str =
    "/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default";

/// The metrics namespace result metrics are published under when a request names none: "If you
/// omit this value, the service publishes metrics to `Bedrock-AgentCore/Evaluations`" (same
/// shape, member `metricsNamespace`).
const DEFAULT_METRICS_NAMESPACE: &str = "Bedrock-AgentCore/Evaluations";

/// The two values of `ResultDestination` (source: smithy_query query="shape"
/// shape="CloudWatchOutputConfig", member `resultDestination`).
const DEDICATED_LOG_GROUP: &str = "DEDICATED_LOG_GROUP";
const SOURCE_LOG_GROUP: &str = "SOURCE_LOG_GROUP";

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can age a stored job's clock without sleeping.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.us-east-1.amazonaws.com{path}"))
        .header("host", "bedrock-agentcore.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `StartBatchEvaluation`: `POST /evaluations/batch-evaluate`.
async fn start_batch_evaluation(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    send(router, "POST", "/evaluations/batch-evaluate", Some(body)).await
}

/// `GetBatchEvaluation`: `GET /evaluations/batch-evaluate/{batchEvaluationId}`.
async fn get_batch_evaluation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!("/evaluations/batch-evaluate/{id}"),
        None,
    )
    .await
}

/// `StopBatchEvaluation`: `POST /evaluations/batch-evaluate/{batchEvaluationId}/stop`.
async fn stop_batch_evaluation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/evaluations/batch-evaluate/{id}/stop"),
        None,
    )
    .await
}

/// One member of a JSON object, or `Value::Null` when it is absent.
fn member<'a>(body: &'a Value, name: &str) -> &'a Value {
    body.get(name).unwrap_or(&Value::Null)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    member(body, name).as_str().unwrap_or("")
}

/// A reported timestamp as the instant it names, insisting on the modelled `date-time`
/// STRING: an epoch number is not a value a client of this API can read.
fn instant_of(case: &str, label: &str, body: &Value) -> f64 {
    let value = member(body, label);
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {label} as an RFC 3339 date-time string, got {value:?}")
    });
    DateTime::from_str(rendered, Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {label} to parse as a date-time, got {rendered:?} ({error})")
        })
        .as_secs_f64()
}

/// The smallest `StartBatchEvaluation` request the model admits, with `output` appended when a
/// case supplies one.
fn start_request(name: &str, output: Option<Value>) -> Value {
    let mut body = json!({
        "batchEvaluationName": name,
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": ["checkout-agent"],
            "logGroupNames": ["/aws/bedrock-agentcore/checkout"],
        }},
    });
    if let Some(output) = output {
        body["outputConfig"] = output;
    }
    body
}

/// Move a stored job's lifecycle clock `by` further into the past — the instant it was started
/// and, when a stop has been asked for, the instant that stop was served — so a case can reach
/// the far side of a lifecycle span without sleeping for it. This is the test reaching into
/// the store the handlers share, not an emulator behaviour.
fn age_batch_evaluation(engine: &engine::InMemoryEngine, id: &str, by: Duration) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .batch_evaluations
        .get_mut(id)
        .expect("the batch evaluation that was just started");
    job.created_at -= by;
    if let Some(stop_requested_at) = job.stop_requested_at {
        job.stop_requested_at = Some(stop_requested_at - by);
    }
}

/// Give a stored job `sessions` sessions to evaluate, the way a dataset run whose version
/// holds that many scenarios would: this suite drives the COUNTERS, and the sibling
/// `batch_evaluation_dataset_run` suite is what drives where the number comes from. The test
/// reaching into the store the handlers share, not an emulator behaviour.
fn give_sessions(engine: &engine::InMemoryEngine, id: &str, sessions: i32) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .batch_evaluations
        .get_mut(id)
        .expect("the batch evaluation that was just started");
    job.sessions_to_evaluate = sessions;
}

/// One row of the resolution table: the output configuration a start carries, and the one the
/// service must report for it.
struct OutputRow<'a> {
    case: &'a str,
    /// What the request carries under `outputConfig`, or `None` to carry none at all.
    requested: Option<Value>,
    /// The log group the results must be reported as going to, or `None` where the job is
    /// given none of its own.
    expected_group: Option<&'a str>,
    /// The metrics namespace the results must be reported as publishing under.
    expected_namespace: &'a str,
    /// The destination the results must be reported as going to.
    expected_destination: &'a str,
}

fn output_rows() -> Vec<OutputRow<'static>> {
    vec![
        OutputRow {
            case: "no-output-configuration-at-all",
            requested: None,
            expected_group: Some(DEFAULT_RESULTS_LOG_GROUP),
            expected_namespace: DEFAULT_METRICS_NAMESPACE,
            expected_destination: DEDICATED_LOG_GROUP,
        },
        OutputRow {
            case: "a-cloud-watch-configuration-carrying-nothing",
            requested: Some(json!({"cloudWatchConfig": {}})),
            expected_group: Some(DEFAULT_RESULTS_LOG_GROUP),
            expected_namespace: DEFAULT_METRICS_NAMESPACE,
            expected_destination: DEDICATED_LOG_GROUP,
        },
        OutputRow {
            case: "a-named-log-group-is-kept",
            requested: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/evaluation-results"}})),
            expected_group: Some("/acme/evaluation-results"),
            expected_namespace: DEFAULT_METRICS_NAMESPACE,
            expected_destination: DEDICATED_LOG_GROUP,
        },
        OutputRow {
            case: "a-named-log-stream-gives-way-to-the-run-s-own",
            requested: Some(json!({"cloudWatchConfig": {"logStreamName": "helpfulness-results"}})),
            expected_group: Some(DEFAULT_RESULTS_LOG_GROUP),
            expected_namespace: DEFAULT_METRICS_NAMESPACE,
            expected_destination: DEDICATED_LOG_GROUP,
        },
        OutputRow {
            case: "a-named-namespace-and-group-under-the-dedicated-destination-are-kept",
            requested: Some(json!({"cloudWatchConfig": {
                "resultDestination": DEDICATED_LOG_GROUP,
                "logGroupName": "/acme/nightly",
                "logStreamName": "nightly",
                "metricsNamespace": "Acme/Evaluations",
            }})),
            expected_group: Some("/acme/nightly"),
            expected_namespace: "Acme/Evaluations",
            expected_destination: DEDICATED_LOG_GROUP,
        },
        OutputRow {
            case: "results-written-back-to-the-source-log-group-get-no-group-of-their-own",
            requested: Some(json!({"cloudWatchConfig": {"resultDestination": SOURCE_LOG_GROUP}})),
            expected_group: None,
            expected_namespace: DEFAULT_METRICS_NAMESPACE,
            expected_destination: SOURCE_LOG_GROUP,
        },
    ]
}

/// The start resolves where the results go, and the start and the read report the same
/// resolved configuration — whatever the request named.
#[tokio::test]
async fn where_a_batch_evaluation_s_results_go_is_resolved_once_and_reported_the_same_way_twice() {
    let (router, _engine) = emulator();

    for (at, row) in output_rows().into_iter().enumerate() {
        let OutputRow {
            case,
            requested,
            expected_group,
            expected_namespace,
            expected_destination,
        } = row;
        let (status, started) =
            start_batch_evaluation(&router, start_request(&format!("output_{at}"), requested)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from StartBatchEvaluation, got {status} with {started:?}"
        );
        let id = text(&started, "batchEvaluationId").to_string();

        let mut cloud_watch = json!({
            // The stream is the job's own run, which is a function of the id the start
            // minted rather than of anything the caller sent.
            "logStreamName": format!("run-{id}"),
            "metricsNamespace": expected_namespace,
            "resultDestination": expected_destination,
        });
        if let Some(group) = expected_group {
            cloud_watch["logGroupName"] = json!(group);
        }
        let expected = json!({"cloudWatchConfig": cloud_watch});

        let (status, read) = get_batch_evaluation(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetBatchEvaluation, got {status} with {read:?}"
        );
        for (surface, body) in [
            ("StartBatchEvaluation", &started),
            ("GetBatchEvaluation", &read),
        ] {
            assert_eq!(
                member(body, "outputConfig"),
                &expected,
                "case {case:?}: expected {surface} to report the resolved outputConfig {expected:?}, got {body:?}"
            );
        }
        // Reading the job again reports the same destination: the resolution happened once,
        // at the start, and nothing a read does changes it.
        let (_, again) = get_batch_evaluation(&router, &id).await;
        assert_eq!(
            member(&again, "outputConfig"),
            &expected,
            "case {case:?}: expected a second read to report the same destination, got {again:?}"
        );
        // Both timestamps are the modelled date-time strings, on both surfaces.
        let started_at = instant_of(case, "createdAt", &started);
        let read_at = instant_of(case, "createdAt", &read);
        assert!(
            (started_at - read_at).abs() < 1.0,
            "case {case:?}: expected the read to report the createdAt the start did ({started_at}), got {read_at}"
        );
        let _ = instant_of(case, "updatedAt", &read);
    }
}

/// One row of the counter table: where the clock has carried the job, and how far through its
/// sessions it must therefore report itself.
struct CounterRow<'a> {
    case: &'a str,
    /// Whether a stop is asked for before the clock is moved.
    stopped: bool,
    /// How far past the instant it was started (or stopped) the job is read.
    aged: Duration,
    expected_status: &'a str,
    expected_completed: i64,
    expected_in_progress: i64,
    expected_ignored: i64,
}

/// The session counters follow the lifecycle, for a job that has sessions to evaluate.
#[tokio::test]
async fn a_batch_evaluation_reports_how_far_through_its_sessions_it_is() {
    // Four sessions to get through, so a row cannot pass by reporting zero.
    const SESSIONS: i32 = 4;
    let span = agentcore::state::BATCH_EVALUATION_TRANSITION_SPAN;

    let rows: Vec<CounterRow<'_>> = vec![
        CounterRow {
            case: "just started, nothing taken up yet",
            stopped: false,
            aged: Duration::ZERO,
            expected_status: "PENDING",
            expected_completed: 0,
            expected_in_progress: 0,
            expected_ignored: 0,
        },
        CounterRow {
            case: "running, every session in progress",
            stopped: false,
            aged: span + span / 2,
            expected_status: "IN_PROGRESS",
            expected_completed: 0,
            expected_in_progress: i64::from(SESSIONS),
            expected_ignored: 0,
        },
        CounterRow {
            case: "run to its end, every session evaluated",
            stopped: false,
            aged: span * 3,
            expected_status: "COMPLETED",
            expected_completed: i64::from(SESSIONS),
            expected_in_progress: 0,
            expected_ignored: 0,
        },
        CounterRow {
            case: "a stop has ended the run, so what was left was ignored",
            stopped: true,
            aged: span * 2,
            expected_status: "STOPPED",
            expected_completed: 0,
            expected_in_progress: 0,
            expected_ignored: i64::from(SESSIONS),
        },
    ];

    for (at, row) in rows.into_iter().enumerate() {
        let CounterRow {
            case,
            stopped,
            aged,
            expected_status,
            expected_completed,
            expected_in_progress,
            expected_ignored,
        } = row;
        let (router, engine) = emulator();
        let (status, started) =
            start_batch_evaluation(&router, start_request(&format!("counters_{at}"), None)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from StartBatchEvaluation, got {status} with {started:?}"
        );
        let id = text(&started, "batchEvaluationId").to_string();
        give_sessions(&engine, &id, SESSIONS);
        if stopped {
            let (status, stop) = stop_batch_evaluation(&router, &id).await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected HTTP 202 from StopBatchEvaluation, got {status} with {stop:?}"
            );
        }
        age_batch_evaluation(&engine, &id, aged);

        let (status, read) = get_batch_evaluation(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetBatchEvaluation, got {status} with {read:?}"
        );
        assert_eq!(
            text(&read, "status"),
            expected_status,
            "case {case:?}: expected status {expected_status}, got {read:?}"
        );
        assert_eq!(
            member(&read, "evaluationResults"),
            &json!({
                "totalNumberOfSessions": SESSIONS,
                "numberOfSessionsCompleted": expected_completed,
                "numberOfSessionsInProgress": expected_in_progress,
                "numberOfSessionsFailed": 0,
                "numberOfSessionsIgnored": expected_ignored,
            }),
            "case {case:?}: expected the counters of a {expected_status} job with {SESSIONS} sessions, got {read:?}"
        );
    }
}
