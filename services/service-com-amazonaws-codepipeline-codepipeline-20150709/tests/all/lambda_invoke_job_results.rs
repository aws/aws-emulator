// SPDX-License-Identifier: CC0-1.0

//! What an `Invoke`/`Lambda` action's JOB RESULT does, end to end over the wire each
//! service speaks, with CodePipeline, S3 and Lambda mounted on one engine — so the
//! execution plane reaches the function the way the assembled emulator does and the
//! function reaches CodePipeline the way a real one does.
//!
//! The rules under test, each asserted over a SET of inputs rather than one case:
//!
//! * an `Invoke` action's work is a DISPATCHED invocation whose outcome the function
//!   reports itself: the action stays `InProgress` after the dispatch and is settled by
//!   the result reported for the job it was handed (`PutJobSuccessResult`), never by
//!   what the invocation answered;
//! * the `outputVariables` such a result carries are that action execution's own output
//!   — reported value for value and byte for byte, with no numeric coercion and no
//!   re-encoding, because a variable's value is an opaque string — whether or not the
//!   action declares a `namespace`, which only scopes the `#{namespace.key}` references
//!   the execution's LATER actions resolve;
//! * a function that reports its job FAILED fails the action with what it reported: the
//!   `failureDetails` it supplied are the action execution's reported `FailureType`, its
//!   `externalExecutionSummary` and the external id of the run that failed, so the
//!   operator can see in the pipeline WHAT failed;
//! * so an execution parked on such an action holds one of its pipeline's
//!   concurrent-execution slots, which is what makes the documented ceiling of 50 active
//!   executions per pipeline reachable in `PARALLEL` mode: the start past it is refused
//!   `ConcurrentPipelineExecutionsLimitExceededException` and records no execution;
//! * and every action of ONE run order is handed a job of its own and settles from the
//!   result reported for THAT job, so a stage of sibling invoke actions reaches a terminal
//!   status once each of them has been reported on — whatever the siblings reported and
//!   however many of them there are — with each action carrying its own reported outcome
//!   and the settled jobs admitting no further result.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::MAX_CONCURRENT_EXECUTIONS_PER_PIPELINE;
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    AsyncInvocationOutcome, ComAmazonawsLambdaAwsgirapiserviceState,
};

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern, for the pipeline and for the
/// function. IAM is not mounted here, so no role lookup has an answer and the
/// declarations are accepted (only a definitive "no such role" refuses one).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The module and attribute the deployment packages below carry their handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long a test waits for a condition the clock owes before giving up on it.
///
/// Each step of an execution becomes due `state::execution::ACTION_STEP` (300 ms) after
/// the one before it and a dispatched invocation is delivered on the Lambda service's own
/// queueing delay, so this is a generous ceiling at which a test reports what it last saw
/// rather than a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The sentence the service states the concurrent-execution ceiling with, written out
/// here so a reword of the handler's wording fails this suite. It carries no variable
/// part.
const AT_THE_LIMIT: &str =
    "The limit for concurrent pipeline executions has been exceeded. Please try again later.";

/// The handler of the function the output-variable rows invoke: it reports the job it was
/// handed as successful, publishing the variables its action's `UserParameters` carry.
///
/// This is the shape AWS documents for a Lambda invoke action — read the job out of
/// `event["CodePipeline.job"]`, do the work, call `put_job_success_result` — so one
/// package serves every row: what the rows differ in is the map the action declares,
/// which is what the rule generalises over.
const REPORTING_HANDLER: &str = r#"
import json

import boto3

PIPELINE = boto3.client("codepipeline")


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    declared = job["data"]["actionConfiguration"]["configuration"]["UserParameters"]
    PIPELINE.put_job_success_result(
        jobId=job["id"], outputVariables=json.loads(declared)
    )
    return {"reported": job["id"]}
"#;

/// The handler of the function the failure rows invoke: its work raises, and the except
/// branch reports the job FAILED with the type its action's `UserParameters` name, the
/// message the raise carried and the run that failed — `context.aws_request_id`, the id of
/// the invocation that did the work.
///
/// This is the shape AWS documents for a launcher: do the work in a `try`, report success
/// for the job, and report `failureDetails` from the `except` branch so the operator can
/// see in the pipeline WHAT failed.
const FAILING_HANDLER: &str = r#"
import json

import boto3

PIPELINE = boto3.client("codepipeline")


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    declared = json.loads(
        job["data"]["actionConfiguration"]["configuration"]["UserParameters"]
    )
    try:
        raise RuntimeError(declared["message"])
    except Exception as error:
        PIPELINE.put_job_failure_result(
            jobId=job["id"],
            failureDetails={
                "type": declared["type"],
                "message": str(error),
                "externalExecutionId": context.aws_request_id,
            },
        )
        return {"reported": "failure"}
"#;

/// The handler of the function the SIBLING rows invoke: one function serving several
/// actions of one stage, each deciding from its own `UserParameters` whether to report its
/// job failed or succeeded — the shape of a launcher a pipeline fans a stage out over.
const SIBLING_HANDLER: &str = r#"
import boto3

PIPELINE = boto3.client("codepipeline")

FAIL = "fail:"


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    declared = job["data"]["actionConfiguration"]["configuration"]["UserParameters"]
    if declared.startswith(FAIL):
        PIPELINE.put_job_failure_result(
            jobId=job["id"],
            failureDetails={"type": "JobFailed", "message": declared[len(FAIL):]},
        )
        return {"reported": "failure"}
    PIPELINE.put_job_success_result(
        jobId=job["id"], outputVariables={"Reported": declared}
    )
    return {"reported": "success"}
"#;

/// The handler of the function the ceiling rows invoke: it reports NOTHING, which is the
/// case a client runs into when its function returns without calling back — the action
/// then waits for a result, so its execution keeps its slot.
const SILENT_HANDLER: &str = r#"
def lambda_handler(event, context):
    return {"reported": False}
"#;

/// The handler of the function the ARTIFACT row invokes: the shape of a real job worker.
/// It reads the job back with `GetJobDetails`, takes the artifact-store credentials that
/// call vends, reads its INPUT artifact from the artifact store with them, and reports
/// what it found — so a member the job does not carry shows up as a failure the test can
/// read rather than as a function that never answers.
const ARTIFACT_HANDLER: &str = r#"
import boto3

PIPELINE = boto3.client("codepipeline")


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    try:
        data = PIPELINE.get_job_details(jobId=job["id"])["jobDetails"]["data"]
        credentials = data.get("artifactCredentials")
        read = 0
        bucket = ""
        if credentials and data["inputArtifacts"]:
            store = boto3.client(
                "s3",
                aws_access_key_id=credentials["accessKeyId"],
                aws_secret_access_key=credentials["secretAccessKey"],
                aws_session_token=credentials["sessionToken"],
            )
            located = data["inputArtifacts"][0]["location"]["s3Location"]
            read = len(
                store.get_object(
                    Bucket=located["bucketName"], Key=located["objectKey"]
                )["Body"].read()
            )
            bucket = located["bucketName"]
        PIPELINE.put_job_success_result(
            jobId=job["id"],
            outputVariables={
                "EventInputArtifacts": str(len(job["data"]["inputArtifacts"])),
                "EventOutputArtifacts": str(len(job["data"]["outputArtifacts"])),
                "EventKeys": ",".join(sorted(job["data"].keys())),
                "DetailKeys": ",".join(sorted(data.keys())),
                "Bucket": bucket,
                "ArtifactBytes": str(read),
            },
        )
        return {"read": read}
    except Exception as error:
        PIPELINE.put_job_failure_result(
            jobId=job["id"],
            failureDetails={
                "type": "JobFailed",
                "message": "{}: {}".format(type(error).__name__, error),
            },
        )
        return {"reported": "failure"}
"#;

/// The handler of the function the CONTINUATION row invokes: its first run reports
/// progress with a token, and the run CodePipeline dispatches for that token reports the
/// token it was handed as the action's output.
const CONTINUING_HANDLER: &str = r#"
import boto3

PIPELINE = boto3.client("codepipeline")


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    token = job["data"].get("continuationToken")
    if token is None:
        PIPELINE.put_job_success_result(
            jobId=job["id"], continuationToken="phase-2"
        )
        return {"continued": True}
    PIPELINE.put_job_success_result(
        jobId=job["id"], outputVariables={"ResumedWith": token}
    )
    return {"resumed": token}
"#;

/// One emulator: the shared engine with CodePipeline, S3 and Lambda on it, and the router
/// that dispatches to all three. The execution plane invokes the function through the
/// framework's in-process callback and the function calls CodePipeline back through the
/// same emulator, so all three have to be there.
struct Emulator {
    router: MultiServiceRouter,
    /// The one engine every mounted service was built from, so a test can read the
    /// Lambda store a dispatched invocation settles in — which is how it waits for the
    /// function to have RUN rather than for a span of wall clock.
    engine: std::sync::Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// The same emulator with IAM and the token service mounted beside the three above,
    /// the way `core/router` assembles them: the roles a declaration and a function name
    /// are then roles the account really holds, and the session the function's run is
    /// handed resolves to that role's own identity policies — so what the function may do
    /// is decided by the grant it was given rather than by nothing at all.
    fn with_identity() -> Self {
        let mut emulator = Self::new();
        emulator.router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                std::sync::Arc::clone(&emulator.engine),
            ),
        );
        emulator.router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                std::sync::Arc::clone(&emulator.engine),
            ),
        );
        emulator
    }

    /// One awsQuery call against the IAM service mounted beside this one.
    async fn iam(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&crate::pipeline_lifecycle::form_encode(name));
            body.push('=');
            body.push_str(&crate::pipeline_lifecycle::form_encode(value));
        }
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/iam/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method("POST")
            .uri("https://iam.amazonaws.com/")
            .header("host", "iam.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(bytes::Bytes::from(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = String::from_utf8(response.into_body().to_vec()).expect("a UTF-8 body");
        (status, payload)
    }

    /// Create the role `name`, trusted by `principal` and carrying `document` as its
    /// inline permissions policy, and answer the ARN IAM holds it under.
    async fn role(&self, name: &str, principal: &str, document: &Value) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": principal},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let (status, body) = self
            .iam(
                "CreateRole",
                &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
            )
            .await;
        assert_eq!(status, 200, "CreateRole {name} must succeed, got {body}");
        let (status, body) = self
            .iam(
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "granted"),
                    ("PolicyDocument", &document.to_string()),
                ],
            )
            .await;
        assert_eq!(status, 200, "PutRolePolicy {name} must succeed, got {body}");
        format!(
            "arn:aws:iam::{}:role/{name}",
            ::engine::emulator_account_id()
        )
    }

    /// Wait until an invocation of `function` has been DELIVERED — the function has run
    /// and its run has settled — so what a test asserts next is asserted about a service
    /// that has already seen whatever that run did.
    async fn function_has_run(&self, case: &str, function: &str) {
        let deadline = Instant::now() + WAIT;
        loop {
            let state = self
                .engine
                .state::<ComAmazonawsLambdaAwsgirapiserviceState>();
            let settled = {
                let store = state.lock();
                store
                    .functions
                    .get(function)
                    .map(|record| {
                        record.async_invocations.iter().any(|entry| {
                            !matches!(
                                entry.outcome,
                                AsyncInvocationOutcome::Queued
                                    | AsyncInvocationOutcome::Delivering
                            )
                        })
                    })
                    .unwrap_or(false)
            };
            if settled {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: no invocation of the function {function:?} ever ran"
            );
            tokio::time::sleep(LOOK).await;
        }
    }

    /// One CodePipeline operation, as its status and parsed body.
    async fn cp(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/codepipeline/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method("POST")
            .uri("https://codepipeline.us-east-1.amazonaws.com/")
            .header("host", "codepipeline.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{PIPELINE_TARGET}.{operation}"))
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
        (status, parsed)
    }

    /// One CodePipeline operation that must succeed.
    async fn cp_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self.cp(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One Lambda call: the service speaks restJson1, so each operation has its own
    /// method and URI.
    async fn lambda(&self, method: &str, uri: &str, body: &Value) -> (u16, Value) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let payload = if body.is_null() {
            bytes::Bytes::new()
        } else {
            bytes::Bytes::from(body.to_string())
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://lambda.us-east-1.amazonaws.com{uri}"))
            .header("host", "lambda.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(payload)
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One S3 request, path style, the way the emulated S3 service routes it.
    async fn s3(&self, method: &str, uri: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.us-east-1.amazonaws.com{uri}"))
            .header("host", "s3.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), body.to_vec())
    }

    /// Create a bucket.
    async fn bucket(&self, name: &str) {
        let (status, body) = self.s3("PUT", &format!("/{name}"), b"").await;
        assert_eq!(
            status,
            200,
            "the bucket {name:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Put one object.
    async fn put_object(&self, bucket: &str, key: &str, body: &[u8]) {
        let (status, answered) = self.s3("PUT", &format!("/{bucket}/{key}"), body).await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{key} must be written, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Create a `python3.12` function whose code is `source`, and wait for it to reach
    /// `Active` — the state an invocation needs.
    async fn function(&self, name: &str, source: &str) {
        self.function_as(name, source, ROLE_ARN).await
    }

    /// [`Emulator::function`] for a function whose execution role is `role` — the role its
    /// run happens as, and the one the credentials its own SDK signs with are vended from.
    async fn function_as(&self, name: &str, source: &str, role: &str) {
        let (status, created) = self
            .lambda(
                "POST",
                "/2015-03-31/functions",
                &json!({
                    "FunctionName": name,
                    "Role": role,
                    "Runtime": "python3.12",
                    "Handler": HANDLER,
                    "Timeout": 30,
                    // The deployment package is a blob, carried base64-encoded.
                    "Code": {
                        "ZipFile": base64::engine::general_purpose::STANDARD
                            .encode(package(source)),
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateFunction {name:?} must succeed, got {status} with {created}"
        );
        let uri = format!("/2015-03-31/functions/{name}/configuration");
        let deadline = Instant::now() + WAIT;
        loop {
            let (status, configuration) = self.lambda("GET", &uri, &Value::Null).await;
            assert_eq!(
                status, 200,
                "GetFunctionConfiguration {name:?} must succeed, got {configuration}"
            );
            if configuration["State"] == json!("Active") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the function {name:?} never became Active, last {configuration}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// A .zip deployment package holding `source` as `lambda_function.py`, written in memory
/// the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A pipeline declaration: an S3 source stage reading `bucket`/`source.zip`, and an
/// `Invoke` stage whose action invokes `function` with `parameters` as its
/// `UserParameters`, under the `namespace` it declares, if any.
fn declaration(
    name: &str,
    bucket: &str,
    function: &str,
    parameters: &str,
    namespace: Option<&str>,
    execution_mode: Option<&str>,
) -> Value {
    let mut invoke = json!({
        "name": "InvokeLambda",
        "actionTypeId": {
            "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
        },
        "configuration": {"FunctionName": function, "UserParameters": parameters},
        "inputArtifacts": [{"name": "SourceOutput"}],
    });
    if let Some(namespace) = namespace {
        invoke["namespace"] = json!(namespace);
    }
    let mut pipeline = json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": bucket},
        "stages": [
            {
                "name": "Source",
                "actions": [{
                    "name": "SourceAction",
                    "actionTypeId": {
                        "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
                    },
                    "configuration": {
                        "S3Bucket": bucket,
                        "S3ObjectKey": "source.zip",
                        "PollForSourceChanges": "false",
                    },
                    "outputArtifacts": [{"name": "SourceOutput"}],
                }],
            },
            {"name": "InvokeStage", "actions": [invoke]},
        ],
    });
    if let Some(mode) = execution_mode {
        pipeline["pipelineType"] = json!("V2");
        pipeline["executionMode"] = json!(mode);
    }
    json!({"pipeline": pipeline})
}

/// The `pipelineExecutionId` the invoke stage's `latestExecution` reports, waited for.
async fn invoke_stage_execution(emulator: &Emulator, case: &str, pipeline: &str) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = emulator
            .cp_ok("GetPipelineState", &json!({"name": pipeline}))
            .await;
        let reported = state["stageStates"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|stage| stage["stageName"] == json!("InvokeStage"))
            .and_then(|stage| stage["latestExecution"]["pipelineExecutionId"].as_str())
            .map(str::to_string);
        if let Some(id) = reported {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the invoke stage never reported an execution, last {state}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Every action execution `ListActionExecutions` reports for one execution of `pipeline`.
async fn action_executions(emulator: &Emulator, pipeline: &str, execution: &str) -> Vec<Value> {
    let listed = emulator
        .cp_ok(
            "ListActionExecutions",
            &json!({
                "pipelineName": pipeline,
                "filter": {"pipelineExecutionId": execution},
            }),
        )
        .await;
    listed["actionExecutionDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The invoke action's execution detail, waited for until its status is `terminal`.
async fn terminal_invoke_action(
    emulator: &Emulator,
    case: &str,
    pipeline: &str,
    execution: &str,
) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = action_executions(emulator, pipeline, execution).await;
        let detail = listed
            .iter()
            .find(|detail| detail["actionName"] == json!("InvokeLambda"))
            .cloned();
        if let Some(detail) = &detail {
            let status = detail["status"].as_str().unwrap_or_default();
            if matches!(status, "Succeeded" | "Failed" | "Abandoned") {
                return detail.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the invoke action never reached a terminal status, last {detail:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The summaries `ListPipelineExecutions` reports for `pipeline`, newest first.
async fn summaries(emulator: &Emulator, pipeline: &str) -> Vec<Value> {
    let listed = emulator
        .cp_ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: a Lambda invoke action's outcome is the RESULT its function reports for the job
/// it was handed, and the `outputVariables` of that result are the action execution's own
/// output — value for value and byte for byte.
///
/// The rows differ along what the rule generalises over: what the values ARE (a long
/// integer literal, a long decimal literal, non-ASCII text, text carrying the syntax of
/// the document they travel in), how MANY of them there are, and whether the action
/// declares a namespace at all — which is what the issue's own case turns on, because an
/// action declaring none still publishes what it published.
#[tokio::test]
async fn a_reported_job_results_variables_are_the_action_executions_output() {
    // (case, namespace, variables)
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        (
            "a long integer literal and a long decimal literal, no namespace declared",
            None,
            json!({
                "BigInteger": "9007199254740993000000000000000001",
                "PreciseDecimal": "0.123456789012345678901234567890123456",
            }),
        ),
        (
            "non-ASCII text, under a declared namespace",
            Some("InvokeVariables"),
            json!({"UnicodeText": "ρυθμός 日本語 — Ünïcödé 🙂"}),
        ),
        (
            "one variable whose value carries the syntax of the document it travels in",
            Some("Published"),
            json!({"Quoted": "{\"not\": \"parsed\"} #{codepipeline.NotPublished} \\n"}),
        ),
        (
            "several variables at once",
            None,
            json!({
                "One": "1",
                "Two": "2",
                "Three": "0003",
                "Empty": " ",
                "Padded": "  spaces kept  ",
            }),
        ),
    ];

    let emulator = Emulator::new();
    let bucket = "reported-variables";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("reporter", REPORTING_HANDLER).await;

    for (index, (case, namespace, variables)) in rows.into_iter().enumerate() {
        let pipeline = format!("reported-{index}");
        let parameters = variables.to_string();
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    bucket,
                    "reporter",
                    &parameters,
                    namespace,
                    None,
                ),
            )
            .await;

        let execution = invoke_stage_execution(&emulator, case, &pipeline).await;
        let detail = terminal_invoke_action(&emulator, case, &pipeline, &execution).await;
        assert_eq!(
            detail["status"],
            json!("Succeeded"),
            "case {case:?}: the action's outcome is the success its function reported, got \
             {detail}"
        );
        assert_eq!(
            detail["output"]["outputVariables"],
            variables,
            "case {case:?}: expected the variables the result reported, got {detail}"
        );
        assert_eq!(
            detail["pipelineExecutionId"],
            json!(execution),
            "case {case:?}: the action execution belongs to the execution asked for, got \
             {detail}"
        );
    }
}

/// RULE: an `Invoke` action is DISPATCHED and then waits for its function's result, so
/// the action is `InProgress` with no output while nothing has been reported for it —
/// and a function that reports nothing leaves it there rather than settling it from what
/// the invocation answered.
#[tokio::test]
async fn an_invoke_action_waits_for_the_result_its_function_reports() {
    let case = "a function that reports no result";
    let emulator = Emulator::new();
    let bucket = "silent-reporter";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("silent", SILENT_HANDLER).await;
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration("silent-pipeline", bucket, "silent", "{}", None, None),
        )
        .await;

    let execution = invoke_stage_execution(&emulator, case, "silent-pipeline").await;
    // The function has RUN and answered — the invocation is settled — and it reported no
    // result, so there is nothing to settle the action with: it is still running, with no
    // output at all, and its execution has not finished either.
    emulator.function_has_run(case, "silent").await;
    let listed = action_executions(&emulator, "silent-pipeline", &execution).await;
    let detail = listed
        .iter()
        .find(|detail| detail["actionName"] == json!("InvokeLambda"))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the invoke action was reached, got {listed:?}"));
    assert_eq!(
        detail["status"],
        json!("InProgress"),
        "case {case:?}: an action nobody reported a result for is still running, got {detail}"
    );
    assert_eq!(
        (
            detail["output"]["outputArtifacts"].clone(),
            detail["output"]["outputVariables"].clone(),
        ),
        (json!([]), json!({})),
        "case {case:?}: an action that has reported nothing has produced nothing — both \
         output collections are present and empty, got {detail}"
    );
    assert_eq!(
        detail["input"]["actionTypeId"]["provider"],
        json!("Lambda"),
        "case {case:?}: the action waiting is the invoke action, got {detail}"
    );
    let statuses: Vec<String> = summaries(&emulator, "silent-pipeline")
        .await
        .iter()
        .map(|summary| summary["status"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        statuses,
        vec!["InProgress".to_string()],
        "case {case:?}: the execution is parked on the action, so it has not finished, got \
         {statuses:?}"
    );
}

/// RULE: an execution parked on a dispatched invoke action holds one of its pipeline's
/// concurrent-execution slots, so a `PARALLEL` pipeline whose every execution waits on
/// its function reaches the ceiling of 50 active executions — and the start past it is
/// refused `ConcurrentPipelineExecutionsLimitExceededException` with the fixed sentence,
/// having recorded nothing.
#[tokio::test]
async fn invoke_actions_fill_a_parallel_pipelines_execution_slots() {
    let case = "a PARALLEL pipeline whose invoke actions wait on their function";
    let emulator = Emulator::new();
    let bucket = "parallel-invokes";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("waiter", SILENT_HANDLER).await;
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                "parallel-pipeline",
                bucket,
                "waiter",
                "{}",
                None,
                Some("PARALLEL"),
            ),
        )
        .await;

    // One slot is already taken by the run the pipeline's creation started, so the starts
    // that fit inside the bound are one fewer than the bound. Each is accepted while
    // fewer than the bound are active, and each reports an id of its own.
    let mut accepted: Vec<String> = Vec::new();
    for index in 0..MAX_CONCURRENT_EXECUTIONS_PER_PIPELINE - 1 {
        let answered = emulator
            .cp_ok(
                "StartPipelineExecution",
                &json!({"name": "parallel-pipeline"}),
            )
            .await;
        let id = answered["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: start {index} reports an execution id, got {answered}")
            })
            .to_string();
        assert!(
            !accepted.contains(&id),
            "case {case:?}: start {index} reports an id of its own, got {id} again"
        );
        accepted.push(id);
    }

    // Every slot is taken: the executions are parked on their invoke action, waiting for
    // a result their function never reports, so none of them gives its slot back.
    let deadline = Instant::now() + WAIT;
    let listed = loop {
        let listed = summaries(&emulator, "parallel-pipeline").await;
        let active = listed
            .iter()
            .filter(|summary| summary["status"] == json!("InProgress"))
            .count();
        if active == MAX_CONCURRENT_EXECUTIONS_PER_PIPELINE {
            break listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {MAX_CONCURRENT_EXECUTIONS_PER_PIPELINE} active \
             executions, got {active} of {}",
            listed.len()
        );
        tokio::time::sleep(LOOK).await;
    };
    for id in &accepted {
        assert!(
            listed
                .iter()
                .any(|summary| summary["pipelineExecutionId"] == json!(id)),
            "case {case:?}: every accepted execution is visible, {id} is not among {}",
            listed.len()
        );
    }

    // The start past the ceiling is refused, and the refusal states the condition with
    // its fixed sentence.
    let (status, refused) = emulator
        .cp(
            "StartPipelineExecution",
            &json!({"name": "parallel-pipeline"}),
        )
        .await;
    assert_eq!(
        (
            status,
            refused["__type"].as_str(),
            refused["message"].as_str()
        ),
        (
            400,
            Some("ConcurrentPipelineExecutionsLimitExceededException"),
            Some(AT_THE_LIMIT)
        ),
        "case {case:?}: a start past the ceiling is refused, got {status} with {refused}"
    );

    // And it recorded nothing: the pipeline still holds exactly its bound, and no
    // execution beyond the accepted ones and the creation run is reported.
    let retained = summaries(&emulator, "parallel-pipeline").await;
    assert_eq!(
        retained.len(),
        MAX_CONCURRENT_EXECUTIONS_PER_PIPELINE,
        "case {case:?}: a refused start records no execution, got {} entries",
        retained.len()
    );
    let unaccounted = retained
        .iter()
        .filter(|summary| {
            summary["pipelineExecutionId"]
                .as_str()
                .is_none_or(|id| !accepted.iter().any(|accepted| accepted == id))
        })
        .count();
    assert_eq!(
        unaccounted, 1,
        "case {case:?}: exactly one execution beyond the accepted ones — the run the \
         pipeline's creation started — is reported, got {unaccounted}"
    );
}

/// RULE: a function that reports its job FAILED fails the action with what it reported —
/// the `failureDetails` it supplied are the action execution's reported `FailureType` (the
/// history's `errorDetails` code, stated without a message), its
/// `externalExecutionSummary` and the external id of the run that failed — and the
/// execution fails with it.
///
/// The rows differ along what the rule generalises over: the modelled `FailureType` the
/// function chose and the message its own work failed with.
#[tokio::test]
async fn a_reported_job_failure_is_the_actions_failure_and_says_what_failed() {
    // (case, the FailureType the function reports, the message its work failed with) —
    // the types are the model's (`smithy_query query="shape" shape="FailureType"` ->
    // JobFailed, ConfigurationError, PermissionError, RevisionOutOfSync,
    // RevisionUnavailable, SystemUnavailable).
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "the work the launcher does raised",
            "JobFailed",
            "the run of the job this action launches could not be started",
        ),
        (
            "the launcher found its own action misconfigured",
            "ConfigurationError",
            "UserParameters names no job for this action to launch",
        ),
        (
            "the launcher may not pass the role the run needs",
            "PermissionError",
            "this action's role may not pass the role the run needs",
        ),
    ];

    let emulator = Emulator::new();
    let bucket = "failing-reporter";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("launcher", FAILING_HANDLER).await;

    for (index, (case, failure_type, message)) in rows.into_iter().enumerate() {
        let pipeline = format!("reported-failure-{index}");
        let parameters = json!({"type": failure_type, "message": message}).to_string();
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(&pipeline, bucket, "launcher", &parameters, None, None),
            )
            .await;

        let execution = invoke_stage_execution(&emulator, case, &pipeline).await;
        let detail = terminal_invoke_action(&emulator, case, &pipeline, &execution).await;
        assert_eq!(
            detail["status"],
            json!("Failed"),
            "case {case:?}: the action takes the failure its function reported, got {detail}"
        );
        let reported = &detail["output"]["executionResult"];
        assert_eq!(
            (
                reported["errorDetails"]["code"].clone(),
                reported["errorDetails"]["message"].clone(),
                reported["externalExecutionSummary"].clone(),
            ),
            // The text the function reported is stated ONCE in the history record, as the
            // summary for the action execution; its `errorDetails` carries the reported
            // `FailureType` alone.
            (json!(failure_type), Value::Null, json!(message)),
            "case {case:?}: the action says what failed, got {detail}"
        );
        // WHICH run performed the action is CodePipeline's own fact about it: it invoked
        // that function, so the action execution names the function — not the id the
        // function reported for its own invocation, which names a process outside the
        // action record.
        let external = reported["externalExecutionId"].as_str().unwrap_or_default();
        assert_eq!(
            external, "launcher",
            "case {case:?}: expected the function CodePipeline invoked, got {external:?} in \
             {detail}"
        );

        let deadline = Instant::now() + WAIT;
        let settled = loop {
            let status = summaries(&emulator, &pipeline)
                .await
                .iter()
                .find(|summary| summary["pipelineExecutionId"] == json!(execution))
                .map(|summary| summary["status"].as_str().unwrap_or_default().to_string())
                .unwrap_or_default();
            if matches!(status.as_str(), "Failed" | "Succeeded" | "Stopped") {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the execution never finished, last {status:?}"
            );
            tokio::time::sleep(LOOK).await;
        };
        assert_eq!(
            settled, "Failed",
            "case {case:?}: the execution fails with the action its function failed"
        );
    }
}

/// RULE: the job a dispatched action's worker is handed STATES the artifacts it reads and
/// the artifacts it writes — as the empty list where the action carries none — and, where
/// it carries any, the credentials for the artifact store, so a worker can read its input
/// and write its output. The event the function receives is that same job data minus the
/// two members naming what CodePipeline itself knows about the action (`actionTypeId` and
/// `pipelineContext`).
///
/// The rows differ along what the rule generalises over: whether the action carries an
/// artifact at all, which is what decides whether its worker needs credentials for the
/// store.
#[tokio::test]
async fn a_dispatched_job_states_its_artifacts_and_the_credentials_to_reach_them() {
    // (case, whether the invoke action declares the source artifact as its input)
    let rows: Vec<(&str, bool)> = vec![
        ("an action that reads an input artifact", true),
        ("an action that touches no artifact", false),
    ];

    let emulator = Emulator::new();
    let bucket = "artifact-reader";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("reader", ARTIFACT_HANDLER).await;

    for (index, (case, reads_an_artifact)) in rows.into_iter().enumerate() {
        let pipeline = format!("artifact-pipeline-{index}");
        let mut body = declaration(&pipeline, bucket, "reader", "{}", None, None);
        if !reads_an_artifact {
            body["pipeline"]["stages"][1]["actions"][0]
                .as_object_mut()
                .expect("the invoke action is an object")
                .remove("inputArtifacts");
        }
        emulator.cp_ok("CreatePipeline", &body).await;

        let execution = invoke_stage_execution(&emulator, case, &pipeline).await;
        let detail = terminal_invoke_action(&emulator, case, &pipeline, &execution).await;
        assert_eq!(
            detail["status"],
            json!("Succeeded"),
            "case {case:?}: the worker performed the job it was handed, got {detail}"
        );
        let reported = &detail["output"]["outputVariables"];
        // BOTH artifact members are stated, as the empty list where the action carries
        // none: a worker reads them to learn what it is to read and write.
        let expected_inputs = if reads_an_artifact { "1" } else { "0" };
        assert_eq!(
            (
                reported["EventInputArtifacts"].clone(),
                reported["EventOutputArtifacts"].clone(),
            ),
            (json!(expected_inputs), json!("0")),
            "case {case:?}: the job states the artifacts it reads and writes, got {detail}"
        );
        let detail_keys = reported["DetailKeys"].as_str().unwrap_or_default();
        let event_keys: Vec<&str> = reported["EventKeys"]
            .as_str()
            .unwrap_or_default()
            .split(',')
            .collect();
        // Every member the event carries is a member of the job's data, and neither of
        // the two CodePipeline knows the action by is among them.
        for key in &event_keys {
            assert!(
                detail_keys.split(',').any(|held| held == *key)
                    && !matches!(*key, "actionTypeId" | "pipelineContext"),
                "case {case:?}: the event carries the job's own data, got {detail}"
            );
        }
        if !reads_an_artifact {
            // A job needing no credentials: the event is exactly the job's data minus
            // those two members, member for member.
            let shared: Vec<&str> = detail_keys
                .split(',')
                .filter(|key| !matches!(*key, "actionTypeId" | "pipelineContext"))
                .collect();
            assert_eq!(
                event_keys, shared,
                "case {case:?}: the event is the job's data minus the two members \
                 CodePipeline knows the action by, got {detail}"
            );
            assert_eq!(
                reported["ArtifactBytes"],
                json!("0"),
                "case {case:?}: an action touching no artifact reads none, got {detail}"
            );
            continue;
        }
        // A job carrying artifacts is vended credentials for the artifact store, and
        // those credentials reached the artifact: the worker read its input artifact's
        // object with them.
        assert!(
            detail_keys.split(',').any(|key| key == "artifactCredentials"),
            "case {case:?}: a job carrying artifacts is vended credentials for them, got \
             {detail}"
        );
        let read: usize = reported["ArtifactBytes"]
            .as_str()
            .unwrap_or_default()
            .parse()
            .unwrap_or_default();
        assert_eq!(
            (read > 0, reported["Bucket"].clone()),
            (true, json!(bucket)),
            "case {case:?}: the worker read its input artifact with the vended \
             credentials, got {detail}"
        );
        // The external id of the run that performed the action is the function
        // CodePipeline invoked for it.
        assert_eq!(
            detail["output"]["executionResult"]["externalExecutionId"],
            json!("reader"),
            "case {case:?}: the action names the function CodePipeline invoked, got \
             {detail}"
        );
    }
}

/// RULE: a result that carries a `continuationToken` leaves the action running and
/// identifies the running instance of it — "future jobs use this token to identify the
/// running instance of the action" — so for an action CodePipeline performs itself the
/// work is handed over AGAIN, carrying that token, and the run it reaches reports it. It
/// is one action execution throughout, settled by the report that carries no token.
#[tokio::test]
async fn a_continuation_token_reaches_the_run_the_action_is_dispatched_to_again() {
    let case = "a function that reports progress with a token";
    let emulator = Emulator::new();
    let bucket = "continuing-reporter";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("continuer", CONTINUING_HANDLER).await;
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                "continuing-pipeline",
                bucket,
                "continuer",
                "{}",
                None,
                None,
            ),
        )
        .await;

    let execution = invoke_stage_execution(&emulator, case, "continuing-pipeline").await;
    let detail = terminal_invoke_action(&emulator, case, "continuing-pipeline", &execution).await;
    assert_eq!(
        (
            detail["status"].clone(),
            detail["output"]["outputVariables"]["ResumedWith"].clone(),
        ),
        (json!("Succeeded"), json!("phase-2")),
        "case {case:?}: the token the first report published reached the run that \
         continued the action, got {detail}"
    );
    // One action execution, not two: a continued action is the same run carrying on.
    let listed = action_executions(&emulator, "continuing-pipeline", &execution).await;
    let runs = listed
        .iter()
        .filter(|entry| entry["actionName"] == json!("InvokeLambda"))
        .count();
    assert_eq!(
        runs, 1,
        "case {case:?}: a continued action is one action execution, got {runs} in \
         {listed:?}"
    );
}

/// RULE: the outcome a function reported for its job is the action's, and nothing reverses
/// it — the execution reaches the terminal status that failure gives it, and a SUCCESS
/// reported afterwards for the same job is refused `InvalidJobStateException`, leaving the
/// action and the execution exactly as they were.
///
/// What a job refuses is a second, DIFFERENT outcome: a report RESTATING the one the job
/// already holds is the no-op it asks for, which `job_result_state_statements.rs` pins over
/// both results.
#[tokio::test]
async fn a_reported_failure_is_not_reversed_by_a_later_result() {
    let case = "a success reported for a job its function already failed";
    let emulator = Emulator::new();
    let bucket = "irreversible-failure";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "source.zip", b"the application bytes")
        .await;
    emulator.function("failer", FAILING_HANDLER).await;
    let parameters =
        json!({"type": "JobFailed", "message": "the work this action launches failed"}).to_string();
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                "irreversible-pipeline",
                bucket,
                "failer",
                &parameters,
                None,
                None,
            ),
        )
        .await;

    // The action takes the failure its function reported, and the execution reaches the
    // terminal status that failure gives it — which is what a client polling for an
    // outcome is waiting for.
    let execution = invoke_stage_execution(&emulator, case, "irreversible-pipeline").await;
    let detail = terminal_invoke_action(&emulator, case, "irreversible-pipeline", &execution).await;
    assert_eq!(
        detail["status"],
        json!("Failed"),
        "case {case:?}: the action takes the failure its function reported, got {detail}"
    );
    let deadline = Instant::now() + WAIT;
    let settled = loop {
        let status = summaries(&emulator, "irreversible-pipeline")
            .await
            .iter()
            .find(|summary| summary["pipelineExecutionId"] == json!(execution))
            .map(|summary| summary["status"].as_str().unwrap_or_default().to_string())
            .unwrap_or_default();
        if matches!(status.as_str(), "Failed" | "Succeeded" | "Stopped") {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never finished, last {status:?}"
        );
        tokio::time::sleep(LOOK).await;
    };
    assert_eq!(
        settled, "Failed",
        "case {case:?}: the execution reaches the terminal status its action's failure \
         gives it"
    );

    // The job CodePipeline handed that function, read from the store: the id the function
    // reported its failure for is the one a late report would name, and no call of this
    // service hands a dispatched job's id to a client.
    let job_id = {
        let state = emulator
            .engine
            .state::<service_com_amazonaws_codepipeline_codepipeline_20150709::state::ComAmazonawsCodepipelineCodepipeline20150709State>();
        let store = state.lock();
        store
            .jobs
            .values()
            .flatten()
            .find(|job| job.pipeline_execution_id == execution)
            .map(|job| job.job_id.clone())
            .unwrap_or_else(|| panic!("case {case:?}: the dispatched job is retained"))
    };

    // A SECOND, different outcome for that job is refused as the state error, naming the
    // job the request named — the job has terminated, so its outcome is settled.
    let (status, refused) = emulator
        .cp("PutJobSuccessResult", &json!({"jobId": job_id}))
        .await;
    assert_eq!(
        (
            status,
            refused["__type"].as_str(),
            refused["message"].as_str(),
        ),
        (
            400,
            Some("InvalidJobStateException"),
            Some(format!("Job with id {job_id} has already terminated").as_str()),
        ),
        "case {case:?}: a success for a terminated job is refused, got {status} with {refused}"
    );

    // And the refusal moved nothing: the action and its execution stand where its function
    // left them.
    let after = action_executions(&emulator, "irreversible-pipeline", &execution)
        .await
        .into_iter()
        .find(|detail| detail["actionName"] == json!("InvokeLambda"))
        .unwrap_or_else(|| panic!("case {case:?}: the invoke action is still reported"));
    assert_eq!(
        after["status"],
        json!("Failed"),
        "case {case:?}: the refused report left the action failed, got {after}"
    );
    let still = summaries(&emulator, "irreversible-pipeline")
        .await
        .iter()
        .find(|summary| summary["pipelineExecutionId"] == json!(execution))
        .map(|summary| summary["status"].clone())
        .unwrap_or_default();
    assert_eq!(
        still,
        json!("Failed"),
        "case {case:?}: the refused report left the execution failed"
    );
}

/// A pipeline whose source stage reads `bucket`/`feed/input.zip` into the artifact `Feed`,
/// and whose second stage holds ONE invoke action per entry of `actions` — every one of
/// them at the default run order, so the stage runs them all at once — each invoking
/// `function` with its own `UserParameters` and reading that same input artifact.
fn sibling_declaration(
    name: &str,
    bucket: &str,
    role: &str,
    function: &str,
    actions: &[(&str, &str)],
) -> Value {
    let invokes: Vec<Value> = actions
        .iter()
        .map(|(action, parameters)| {
            json!({
                "name": action,
                "actionTypeId": {
                    "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
                },
                "configuration": {"FunctionName": function, "UserParameters": parameters},
                "inputArtifacts": [{"name": "Feed"}],
            })
        })
        .collect();
    json!({
        "pipeline": {
            "name": name,
            "roleArn": role,
            "artifactStore": {"type": "S3", "location": bucket},
            "stages": [
                {
                    "name": "Ingest",
                    "actions": [{
                        "name": "Feed",
                        "actionTypeId": {
                            "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
                        },
                        "configuration": {
                            "S3Bucket": bucket,
                            "S3ObjectKey": "feed/input.zip",
                            "PollForSourceChanges": "false",
                        },
                        "outputArtifacts": [{"name": "Feed"}],
                    }],
                },
                {"name": "Work", "actions": invokes},
            ],
        }
    })
}

/// The `(pipelineExecutionId, status)` of the newest summary `ListPipelineExecutions`
/// reports for `pipeline`, waited for until that status is terminal.
async fn settled_execution(emulator: &Emulator, case: &str, pipeline: &str) -> (String, String) {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = summaries(emulator, pipeline).await;
        let newest = listed.first().cloned().unwrap_or_default();
        let status = newest["status"].as_str().unwrap_or_default().to_string();
        // PipelineExecutionStatus (`smithy_query query="shape" shape="PipelineExecutionStatus"`):
        // Cancelled, InProgress, Stopped, Stopping, Succeeded, Superseded, Failed — of which
        // these are the ones an execution stops at.
        if matches!(
            status.as_str(),
            "Cancelled" | "Stopped" | "Succeeded" | "Superseded" | "Failed"
        ) {
            let id = newest["pipelineExecutionId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            return (id, status);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no finished execution of {pipeline:?}, last {listed:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The action states `GetPipelineState` reports for the stage `Work` of `pipeline`.
async fn work_action_states(emulator: &Emulator, pipeline: &str) -> Vec<Value> {
    let state = emulator
        .cp_ok("GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|stage| stage["stageName"] == json!("Work"))
        .and_then(|stage| stage["actionStates"].as_array().cloned())
        .unwrap_or_default()
}

/// One row of [`sibling_invoke_actions_each_settle_from_their_own_reported_result`]: the
/// case, the stage's actions as `(name, UserParameters)` pairs, and the terminal status
/// its execution reaches.
type SiblingRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str);

/// RULE: every action of one run order is handed its own job and settles from the result
/// reported for THAT job, so a stage of sibling `Invoke`/`Lambda` actions reaches a
/// terminal status once each of them has been reported on — the execution then leaves
/// `InProgress` for `Failed` when any sibling's job was reported failed and for
/// `Succeeded` when none was; each failed action's state carries the reported failure type
/// as `errorDetails.code` with the reported message, each succeeded action's history
/// carries the reported `outputVariables`, and the settled job admits no further result.
///
/// The rows differ along what the rule generalises over: how MANY actions the stage runs
/// at once, WHICH of them report failure, and so which terminal status the execution
/// reaches.
#[tokio::test]
async fn sibling_invoke_actions_each_settle_from_their_own_reported_result() {
    // (case, the stage's actions as (name, UserParameters), the status the execution
    // reaches) — `UserParameters` beginning with `fail:` is what makes the function report
    // that job failed, and the rest of it is the message it reports.
    let rows: Vec<SiblingRow<'_>> = vec![
        (
            "one failing sibling beside one succeeding one",
            vec![("Echo", "pass-1"), ("Trip", "fail:halted-1")],
            "Failed",
        ),
        (
            "two siblings, both reporting success",
            vec![("Echo", "pass-a"), ("Chime", "pass-b")],
            "Succeeded",
        ),
        (
            "three siblings, the first of them failing",
            vec![
                ("Trip", "fail:halted-2"),
                ("Echo", "pass-2"),
                ("Chime", "pass-3"),
            ],
            "Failed",
        ),
    ];

    let emulator = Emulator::with_identity();
    let bucket = "sibling-invokes";
    emulator.bucket(bucket).await;
    emulator
        .put_object(bucket, "feed/input.zip", b"the application bytes")
        .await;
    // The function's run may report its job's outcome and nothing else, and the pipeline's
    // own role may read and write the artifact store and invoke that function — the
    // least-privilege pair a client gives this topology.
    let function_role = emulator
        .role(
            "sibling-function-role",
            "lambda.amazonaws.com",
            &json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": [
                        "codepipeline:PutJobSuccessResult",
                        "codepipeline:PutJobFailureResult",
                    ],
                    "Resource": "*",
                }],
            }),
        )
        .await;
    let pipeline_role = emulator
        .role(
            "sibling-pipeline-role",
            "codepipeline.amazonaws.com",
            &json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Action": ["s3:GetObject", "s3:GetObjectVersion", "s3:PutObject"],
                        "Resource": format!("arn:aws:s3:::{bucket}/*"),
                    },
                    {
                        "Effect": "Allow",
                        "Action": "lambda:InvokeFunction",
                        "Resource": "*",
                    },
                ],
            }),
        )
        .await;
    emulator
        .function_as("sibling", SIBLING_HANDLER, &function_role)
        .await;

    for (index, (case, actions, settles)) in rows.into_iter().enumerate() {
        let pipeline = format!("sibling-{index}");
        emulator
            .cp_ok(
                "CreatePipeline",
                &sibling_declaration(&pipeline, bucket, &pipeline_role, "sibling", &actions),
            )
            .await;

        let (execution, status) = settled_execution(&emulator, case, &pipeline).await;
        assert_eq!(
            status, settles,
            "case {case:?}: expected the execution to reach {settles}, got {status}"
        );

        // Each action's own state: the ones whose job was reported failed carry the
        // reported failure type and message, the ones reported successful are succeeded.
        let states = work_action_states(&emulator, &pipeline).await;
        for (action, parameters) in &actions {
            let reported = states
                .iter()
                .find(|state| state["actionName"] == json!(action))
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the action {action:?} is reported, got {states:?}")
                });
            let latest = &reported["latestExecution"];
            match parameters.strip_prefix("fail:") {
                Some(message) => assert_eq!(
                    (
                        latest["status"].clone(),
                        latest["errorDetails"]["code"].clone(),
                        latest["errorDetails"]["message"].clone(),
                    ),
                    (json!("Failed"), json!("JobFailed"), json!(message)),
                    "case {case:?}: {action:?} carries the failure its job was reported \
                     with, got {reported}"
                ),
                None => assert_eq!(
                    latest["status"],
                    json!("Succeeded"),
                    "case {case:?}: {action:?} takes the success its job was reported with, \
                     got {reported}"
                ),
            }
        }

        // And the history of each succeeded sibling carries exactly the variables its own
        // job's result reported — one function served them all, so each one's output is
        // its own.
        let listed = action_executions(&emulator, &pipeline, &execution).await;
        for (action, parameters) in &actions {
            if parameters.starts_with("fail:") {
                continue;
            }
            let detail = listed
                .iter()
                .find(|detail| detail["actionName"] == json!(action))
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the action {action:?} is listed, got {listed:?}")
                });
            assert_eq!(
                detail["output"]["outputVariables"],
                json!({"Reported": parameters}),
                "case {case:?}: {action:?} published what its job reported, got {detail}"
            );
        }

        // A job its function already settled takes no second, different outcome: the
        // report is refused as the state error naming that job, and moves nothing.
        let Some((failed_action, _)) = actions
            .iter()
            .find(|(_, parameters)| parameters.starts_with("fail:"))
        else {
            continue;
        };
        let job_id = {
            let state = emulator
                .engine
                .state::<service_com_amazonaws_codepipeline_codepipeline_20150709::state::ComAmazonawsCodepipelineCodepipeline20150709State>();
            let store = state.lock();
            store
                .jobs
                .values()
                .flatten()
                .find(|job| {
                    job.pipeline_execution_id == execution && job.action_name == *failed_action
                })
                .map(|job| job.job_id.clone())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the job handed to {failed_action:?} is retained")
                })
        };
        let (refused_status, refused) = emulator
            .cp("PutJobSuccessResult", &json!({"jobId": job_id}))
            .await;
        assert_eq!(
            (
                refused_status,
                refused["__type"].as_str(),
                refused["message"].as_str(),
            ),
            (
                400,
                Some("InvalidJobStateException"),
                Some(format!("Job with id {job_id} has already terminated").as_str()),
            ),
            "case {case:?}: a success for the settled job is refused, got {refused_status} \
             with {refused}"
        );
    }
}
