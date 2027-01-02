// SPDX-License-Identifier: CC0-1.0

//! WHICH pipeline executions `StopPipelineExecution` serves — end to end over the wire
//! this service speaks (`awsJson1_1`, `POST /` with `X-Amz-Target:
//! CodePipeline_20150709.StopPipelineExecution`).
//!
//! RULE: a stop is served for a pipeline execution that has not reached a terminal
//! status, whatever that execution is waiting for — it answers HTTP 200 carrying that
//! execution's own id and carries the execution to `Stopped` — and
//! `PipelineExecutionNotStoppableException` is reserved for an execution that HAS reached
//! one, whichever terminal status it holds. The statuses are `PipelineExecutionStatus`
//! (`smithy_query(query="shape", shape="PipelineExecutionStatus")` reports `Cancelled`,
//! `InProgress`, `Stopped`, `Stopping`, `Succeeded`, `Superseded`, `Failed`), and which of
//! them an execution can no longer leave is what `PipelineExecution$status` documents for
//! each value.
//!
//! The rows below span the terminal status `Superseded` — "while this pipeline execution
//! was waiting for the next stage to be completed, a newer pipeline execution advanced and
//! continued through the pipeline instead" (`PipelineExecution$status`) — against the
//! execution of the SAME pipeline that is still waiting at that very boundary, so both
//! halves of the partition are asserted over one call sequence: the execution that was
//! overtaken is refused and the one that overtook it is stopped. `Succeeded`, `Failed` and
//! `Stopped` are the `terminal_state_refusals` suite's rows, and the positions a run can
//! be stopped FROM are `execution_turns_and_stops`'.
//!
//! The harness is the execution plane's own (`tests/all/execution_engine.rs`), so every
//! assertion goes through the router, over the wire each service speaks.

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, declaration, deploy_stage, source_stage, status_of, wait_for_terminal,
    Emulator,
};

/// The bucket the source object of these pipelines lives in.
const SOURCE_BUCKET: &str = "status-stop-source";

/// That object's key.
const SOURCE_KEY: &str = "source.zip";

/// The bytes it carries.
const PAYLOAD: &[u8] = b"the bytes of a run that is overtaken";

/// The artifact the source action produces.
const ARTIFACT: &str = "SourceArtifact";

/// The bucket the deploy stage of these pipelines would deliver to.
const DEPLOY_BUCKET: &str = "status-stop-deploy";

/// The stage whose inbound transition is held shut, so every execution started afterwards
/// waits at that boundary instead of racing the clock into the pipeline.
const HELD_STAGE: &str = "Source";

/// The message `PipelineExecutionNotStoppableException` carries: fixed text with the two
/// values the REQUEST gave, spelled here as the independent expectation rather than read
/// back from the crate.
fn not_stoppable_message(execution: &str, pipeline: &str) -> String {
    format!(
        "The pipeline execution with ID '{execution}' in '{pipeline}' can't be stopped now. \
         Either it does not exist in the pipeline, or the pipeline execution has no action \
         executions in progress."
    )
}

/// An emulator holding one pipeline — its artifact store, its source object and its
/// delivery bucket in place — whose first stage may not be entered, so an execution
/// started against it waits at that boundary.
async fn emulator_with(pipeline: &str) -> Emulator {
    let emulator = Emulator::new();
    emulator.bucket(&artifact_bucket(pipeline)).await;
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(DEPLOY_BUCKET).await;
    emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                    deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, "delivered.zip", false),
                ]),
                // The documented default, named explicitly: it is the mode in which an
                // execution waiting at a boundary is overtaken by a newer one.
                Some("SUPERSEDED"),
            ),
        )
        .await;
    emulator
        .ok(
            "DisableStageTransition",
            &json!({
                "pipelineName": pipeline,
                "stageName": HELD_STAGE,
                "transitionType": "Inbound",
                "reason": "holding the boundary for the test",
            }),
        )
        .await;
    emulator
}

/// Stop `execution`, answering the HTTP status, the error code, the message and the
/// `pipelineExecutionId` of the answer (the code and the message empty for an accepted
/// stop, the id absent from a refusal).
async fn stop(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    abandon: bool,
) -> (u16, String, String, Value) {
    let (status, body) = emulator
        .cp(
            "StopPipelineExecution",
            &json!({
                "pipelineName": pipeline,
                "pipelineExecutionId": execution,
                "abandon": abandon,
                "reason": "stopping the run under test",
            }),
        )
        .await;
    let code = body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = body["message"].as_str().unwrap_or_default().to_string();
    (status, code, message, body["pipelineExecutionId"].clone())
}

/// One row of [`a_stop_follows_the_executions_status_and_an_overtaken_run_is_terminal`].
struct Row {
    case: &'static str,
    /// How many executions are started while the first stage's boundary is held shut, so
    /// the row differs in how many of them the newest one overtakes.
    starts: usize,
    /// `StopPipelineExecutionInput$abandon` of the stop addressed at an execution that was
    /// overtaken.
    abandon_overtaken: bool,
    /// ... and of the stop addressed at the one still waiting.
    abandon_waiting: bool,
}

/// RULE: stoppability follows the execution's STATUS — the execution overtaken at a
/// boundary is terminal and its stop is refused with AWS's one statement, changing
/// nothing, while the execution still waiting at that same boundary is stopped, reports
/// its own id and settles at `Stopped`.
#[tokio::test]
async fn a_stop_follows_the_executions_status_and_an_overtaken_run_is_terminal() {
    let rows = [
        Row {
            case: "one execution overtaken, both stops abandoning",
            starts: 2,
            abandon_overtaken: true,
            abandon_waiting: true,
        },
        Row {
            case: "one execution overtaken, both stops letting in-progress actions finish",
            starts: 2,
            abandon_overtaken: false,
            abandon_waiting: false,
        },
        Row {
            case: "two executions overtaken by the newest start",
            starts: 3,
            abandon_overtaken: true,
            abandon_waiting: false,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let pipeline = format!("overtaken-{index}");
        let emulator = emulator_with(&pipeline).await;

        // Every execution started now waits at the held boundary, so the newest of them is
        // the one that would advance and every older one waiting there is overtaken.
        let mut started = Vec::new();
        for start in 0..row.starts {
            let answer = emulator
                .ok("StartPipelineExecution", &json!({"name": pipeline}))
                .await;
            started.push(
                answer["pipelineExecutionId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: start {start} must report an id, got {answer}")
                    })
                    .to_string(),
            );
        }
        let (waiting, overtaken) = started
            .split_last()
            .unwrap_or_else(|| panic!("case {case:?}: every row starts an execution"));
        for execution in overtaken {
            assert_eq!(
                status_of(&emulator, &pipeline, execution).await,
                "Superseded",
                "case {case:?}: {execution} was overtaken at the boundary it waited at"
            );
        }
        assert_eq!(
            status_of(&emulator, &pipeline, waiting).await,
            "InProgress",
            "case {case:?}: the newest execution is the one still waiting"
        );

        // The terminal half of the partition: an execution that was overtaken has nothing
        // in progress to stop, so the stop is refused in the one statement the service
        // makes for both reasons a stop cannot be served — and the refusal changes nothing.
        for execution in overtaken {
            let (status, code, message, reported) =
                stop(&emulator, &pipeline, execution, row.abandon_overtaken).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "PipelineExecutionNotStoppableException"),
                "case {case:?}: an overtaken execution is not stoppable, got {message:?}"
            );
            assert_eq!(
                message,
                not_stoppable_message(execution, &pipeline),
                "case {case:?}: the refusal carries AWS's statement"
            );
            assert_eq!(
                reported,
                Value::Null,
                "case {case:?}: a refused stop reports no execution id, got {reported}"
            );
            assert_eq!(
                status_of(&emulator, &pipeline, execution).await,
                "Superseded",
                "case {case:?}: a refused stop leaves the status exactly as it was"
            );
        }

        // The non-terminal half: the execution waiting at that very boundary is stopped,
        // whichever way the stop was asked for, and it is the execution the answer names.
        let (status, code, message, reported) =
            stop(&emulator, &pipeline, waiting, row.abandon_waiting).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (200, "", ""),
            "case {case:?}: an execution that has not settled is stoppable"
        );
        assert_eq!(
            reported,
            json!(waiting),
            "case {case:?}: the stop reports the execution it stopped, got {reported}"
        );
        let settled = wait_for_terminal(&emulator, &pipeline, waiting).await;
        assert_eq!(
            settled["pipelineExecution"]["status"],
            json!("Stopped"),
            "case {case:?}: an accepted stop carries the execution to Stopped, got {settled}"
        );

        // ... and stopping it changed nothing about the executions it overtook.
        for execution in overtaken {
            assert_eq!(
                status_of(&emulator, &pipeline, execution).await,
                "Superseded",
                "case {case:?}: stopping one execution moves no other one"
            );
        }
    }
}
