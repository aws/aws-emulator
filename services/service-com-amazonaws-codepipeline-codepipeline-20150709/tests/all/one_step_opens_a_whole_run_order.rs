// SPDX-License-Identifier: CC0-1.0

//! How many actions of one RUN ORDER one step of the execution engine opens, over the wire
//! this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`), with Amazon S3 mounted beside
//! CodePipeline on one engine because the pipeline's source action reads its object there.
//!
//! RULE: the actions of ONE run order run concurrently, so they all become due at the same
//! instant and reaching that run order opens EVERY one of them: the first read taken after
//! that instant reports an action execution for each of them, not one more per read. A
//! stage of N concurrent actions therefore costs one step, not N — which is what lets a
//! client that polls on its own schedule see the whole stage open and the execution carry
//! on past it.
//!
//! The rows differ along what the rule generalises over: how many actions the run order
//! holds, from a single action to a stage wide enough that opening them one per read would
//! take tens of reads.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern. IAM is not mounted here, so
/// `CreatePipeline`'s role check has no answer and the declaration is accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The stages and the source action this pipeline declares.
const SOURCE_STAGE: &str = "Fetch";
/// See [`SOURCE_STAGE`].
const SOURCE_ACTION: &str = "Bundle";
/// See [`SOURCE_STAGE`].
const GATE_STAGE: &str = "Panel";

/// How long a wait for a step the clock owes looks again for before reporting what it last
/// saw; a generous ceiling, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// One emulator: the shared engine with CodePipeline and Amazon S3 on it, and the router
/// that dispatches to both.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One CodePipeline operation that must succeed, as its parsed body.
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

    /// Create `bucket` and write the object the source action reads.
    async fn with_source(&self, bucket: &str, key: &str) {
        for (uri, body) in [
            (format!("/{bucket}"), b"".as_slice()),
            (format!("/{bucket}/{key}"), b"the application bytes".as_slice()),
        ] {
            let authorization = "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
            let request = http::Request::builder()
                .method("PUT")
                .uri(format!("https://s3.us-east-1.amazonaws.com{uri}"))
                .header("host", "s3.us-east-1.amazonaws.com")
                .header("authorization", authorization)
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("a valid request");
            let status = self.router.dispatch(request).await.status().as_u16();
            assert_eq!(status, 200, "the write of {uri} must answer 200, got {status}");
        }
    }

    /// Every action execution `ListActionExecutions` reports for one execution.
    async fn action_executions(&self, pipeline: &str, execution: &str) -> Vec<Value> {
        self.ok(
            "ListActionExecutions",
            &json!({
                "pipelineName": pipeline,
                "filter": {"pipelineExecutionId": execution},
            }),
        )
        .await["actionExecutionDetails"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

/// The declaration of a pipeline whose first stage reads one Amazon S3 object and whose
/// second stage holds `gates` manual approvals, all at run order 1 — so reaching that
/// stage is reaching one run order of `gates` concurrent actions.
fn declaration(name: &str, bucket: &str, key: &str, gates: usize) -> Value {
    let actions: Vec<Value> = (0..gates)
        .map(|index| {
            json!({
                "name": format!("Approve{index}"),
                "actionTypeId": {
                    "category": "Approval", "owner": "AWS",
                    "provider": "Manual", "version": "1",
                },
                "runOrder": 1,
            })
        })
        .collect();
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "pipelineType": "V2",
        "artifactStore": {"type": "S3", "location": bucket},
        "stages": [
            {
                "name": SOURCE_STAGE,
                "actions": [{
                    "name": SOURCE_ACTION,
                    "actionTypeId": {
                        "category": "Source", "owner": "AWS",
                        "provider": "S3", "version": "1",
                    },
                    "configuration": {
                        "S3Bucket": bucket,
                        "S3ObjectKey": key,
                        "PollForSourceChanges": "false",
                    },
                    "outputArtifacts": [{"name": "Bundle"}],
                }],
            },
            {"name": GATE_STAGE, "actions": actions},
        ],
    }})
}

/// RULE: reaching a run order opens every action of it, so the first read that reports
/// more than the source action reports one entry per declared action — never a stage
/// opening one action at a time.
#[tokio::test]
async fn one_step_opens_every_action_of_a_run_order() {
    // (case, how many concurrent actions the run order holds)
    let rows: Vec<(&str, usize)> = vec![
        ("a run order of one action", 1),
        ("a run order of a handful", 6),
        ("a stage wide enough to cost tens of reads one at a time", 40),
    ];

    for (index, (case, gates)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("run-order-{index}");
        let bucket = format!("run-order-bucket-{index}");
        emulator.with_source(&bucket, "source.zip").await;
        emulator
            .ok(
                "CreatePipeline",
                &declaration(&pipeline, &bucket, "source.zip", gates),
            )
            .await;

        let listed = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let execution = listed["pipelineExecutionSummaries"][0]["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the creation started a run, got {listed}"))
            .to_string();

        // The first read taken once the run order has been reached: every action of it is
        // open, so the history already lists one entry per declared action.
        let deadline = Instant::now() + WAIT;
        let opened = loop {
            let listed = emulator.action_executions(&pipeline, &execution).await;
            if listed.len() > 1 {
                break listed;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the run order behind the source was never reached, last \
                 {listed:?}"
            );
            tokio::time::sleep(LOOK).await;
        };
        assert_eq!(
            opened.len(),
            gates + 1,
            "case {case:?}: expected the source action and all {gates} actions of the run \
             order, got {} entries: {opened:?}",
            opened.len()
        );
        for position in 0..gates {
            let name = format!("Approve{position}");
            let entry = opened
                .iter()
                .find(|detail| detail["actionName"] == json!(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {name} must be opened, got {opened:?}")
                });
            assert_eq!(
                (entry["stageName"].clone(), entry["status"].clone()),
                (json!(GATE_STAGE), json!("InProgress")),
                "case {case:?}: {name} is open and waiting for its reviewer, got {entry}"
            );
        }
    }
}
