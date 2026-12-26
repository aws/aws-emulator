// SPDX-License-Identifier: CC0-1.0

//! What the action-execution HISTORY reports for an action failed by the party that
//! performed its work, over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! RULE: the text a job's result reports for a failure (`FailureDetails$message`) is that
//! action execution's SUMMARY, so the history states it once — as
//! `ActionExecutionOutput$executionResult$externalExecutionSummary` — and that result's
//! `errorDetails` carries the reported `FailureType` alone, with no `message` member. The
//! action's own STATE (`GetPipelineState` -> `ActionState$latestExecution`) is the reader
//! that states both facts about the failure, so it reports the code and that same text.
//!
//! The rows differ along what the rule generalises over: the modelled `FailureType` the
//! result chose and the text it reported (including one carrying no text of its own, which
//! `FailureDetails$message` still requires a value for).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern. IAM is not mounted here, so
/// `CreatePipeline`'s role check has no answer and the declaration is accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// How long a wait for a step the clock owes looks again for before reporting what it
/// last saw; a generous ceiling, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// The custom action type the worker polls for. Its category is `Source` because the
/// first stage of a pipeline must carry a source action.
const CATEGORY: &str = "Source";
/// See [`CATEGORY`].
const PROVIDER: &str = "FailureWorker";

/// The stage and the action whose job the worker reports on.
const STAGE: &str = "Work";
/// See [`STAGE`].
const ACTION: &str = "Run";

/// One emulator: the shared engine, this service mounted on it, and the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One operation that must succeed, as its parsed body.
    async fn ok(&self, operation: &str, body: &Value) -> Value {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/codepipeline/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method("POST")
            .uri("https://codepipeline.us-east-1.amazonaws.com/")
            .header("host", "codepipeline.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET}.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or_else(|error| {
                panic!("{operation}: response body is not JSON ({error}): {body:?}")
            })
        };
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }
}

/// The custom action type the worker polls for.
fn action_type() -> Value {
    json!({"category": CATEGORY, "owner": "Custom", "provider": PROVIDER, "version": "1"})
}

/// Register that action type and create the pipeline `name`, answering the id of the
/// execution its creation started.
async fn start(emulator: &Emulator, name: &str) -> String {
    emulator
        .ok(
            "CreateCustomActionType",
            &json!({
                "category": CATEGORY,
                "provider": PROVIDER,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
    emulator
        .ok(
            "CreatePipeline",
            &json!({"pipeline": {
                "name": name,
                "roleArn": ROLE_ARN,
                "artifactStore": {"type": "S3", "location": format!("{name}-artifacts")},
                "stages": [
                    {"name": STAGE, "actions": [{
                        "name": ACTION,
                        "actionTypeId": action_type(),
                        "configuration": {"ProjectName": name},
                    }]},
                    {"name": "Gate", "actions": [{
                        "name": "Approve",
                        "actionTypeId": {
                            "category": "Approval",
                            "owner": "AWS",
                            "provider": "Manual",
                            "version": "1",
                        },
                    }]},
                ],
            }}),
        )
        .await;
    let listed = emulator
        .ok("ListPipelineExecutions", &json!({"pipelineName": name}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|summary| summary["trigger"]["triggerType"] == json!("CreatePipeline"))
        .and_then(|summary| summary["pipelineExecutionId"].as_str())
        .unwrap_or_else(|| panic!("creating {name} ran it once, got {listed}"))
        .to_string()
}

/// Poll until the worker's job is served, claim it, and answer its id.
async fn claimed_job(emulator: &Emulator, case: &str) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let polled = emulator
            .ok(
                "PollForJobs",
                &json!({"actionTypeId": action_type(), "maxBatchSize": 10}),
            )
            .await;
        if let Some(job) = polled["jobs"].as_array().and_then(|jobs| jobs.first()) {
            let id = job["id"].as_str().expect("a job carries its id").to_string();
            let nonce = job["nonce"].as_str().expect("a polled job carries a nonce");
            emulator
                .ok("AcknowledgeJob", &json!({"jobId": id, "nonce": nonce}))
                .await;
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no job was served, last {polled}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The worker action's history record, waited for until its status is `Failed`.
async fn failed_detail(emulator: &Emulator, case: &str, pipeline: &str, execution: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .ok(
                "ListActionExecutions",
                &json!({
                    "pipelineName": pipeline,
                    "filter": {"pipelineExecutionId": execution},
                }),
            )
            .await;
        let detail = listed["actionExecutionDetails"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| detail["actionName"] == json!(ACTION))
            .cloned();
        if let Some(detail) = detail
            .as_ref()
            .filter(|detail| detail["status"] == json!("Failed"))
        {
            return detail.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the action never failed, last {detail:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// What `GetPipelineState` reports as that action's latest execution.
async fn latest_execution(emulator: &Emulator, pipeline: &str) -> Value {
    let state = emulator
        .ok("GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|stage| stage["stageName"] == json!(STAGE))
        .filter_map(|stage| stage["actionStates"].as_array())
        .flatten()
        .find(|action| action["actionName"] == json!(ACTION))
        .map(|action| action["latestExecution"].clone())
        .unwrap_or_else(|| panic!("no action state for {STAGE}/{ACTION} in {state}"))
}

/// RULE: a failure the party performing an action REPORTED is summarised once in the
/// action-execution history — its text is `externalExecutionSummary` and its
/// `errorDetails` carries the reported `FailureType` alone — while the action's STATE
/// reports that code and that text together.
#[tokio::test]
async fn a_reported_failure_is_summarised_once_in_the_history() {
    // (case, the FailureType the result reports, the text it reports with it) — the types
    // are the model's own (`smithy_query query="shape" shape="FailureType"` -> JobFailed,
    // ConfigurationError, PermissionError, RevisionOutOfSync, RevisionUnavailable,
    // SystemUnavailable).
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "the work the job stands for failed",
            "JobFailed",
            "the probe rejected the build it was asked for",
        ),
        (
            "the worker found the action misconfigured",
            "ConfigurationError",
            "UserParameters names no job for this action to run",
        ),
        (
            "the revision the worker was handed is gone",
            "RevisionUnavailable",
            "s3://bundles/app.zip no longer holds the version this run sources",
        ),
        (
            "a failure the worker reported no text of its own for",
            "SystemUnavailable",
            " ",
        ),
    ];

    for (index, (case, failure_type, message)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("reported-failure-{index}");
        let execution = start(&emulator, &pipeline).await;
        let job_id = claimed_job(&emulator, case).await;
        emulator
            .ok(
                "PutJobFailureResult",
                &json!({
                    "jobId": job_id,
                    "failureDetails": {"type": failure_type, "message": message},
                }),
            )
            .await;

        // The history: the reported text is the summary for the action execution, and the
        // result's `errorDetails` states the reported `FailureType` and nothing else.
        let detail = failed_detail(&emulator, case, &pipeline, &execution).await;
        let result = &detail["output"]["executionResult"];
        assert_eq!(
            result["externalExecutionSummary"],
            json!(message),
            "case {case:?}: expected the reported text as the summary, got {detail}"
        );
        assert_eq!(
            result["errorDetails"],
            json!({"code": failure_type}),
            "case {case:?}: expected the code alone, got {}",
            result["errorDetails"]
        );

        // The state: both facts about the failure, the reported text included.
        let latest = latest_execution(&emulator, &pipeline).await;
        assert_eq!(
            (
                latest["errorDetails"]["code"].clone(),
                latest["errorDetails"]["message"].clone(),
                latest["summary"].clone(),
            ),
            (json!(failure_type), json!(message), json!(message)),
            "case {case:?}: the state reports the code and the reported text, got {latest}"
        );
    }
}
