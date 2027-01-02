Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-create-pipeline-run-order-bounds
Issue-Step: teardown#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-create-pipeline-run-order-bounds codepipeline-stage-transition-toggle-on-parked-run stop-execution-abandons-pending-approval manual-stage-rollback-to-earlier-run
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|StopPipelineExecution|2xx->4xx|status
Issue-Key: codepipeline|StopPipelineExecution|2xx->4xx|$.pipelineExecutionId
Issue-Key: codepipeline|RollbackStage|2xx->4xx|$.pipelineExecutionId
Issue-Key: codepipeline|RollbackStage|2xx->4xx|status
Issue-Related: 20261227T184206Z-codepipeline-s3-source-action-fails-on-the-emulator.md
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: b7f3a26ea776e82cc31835396fce1d6ff489b028

# codepipeline StopPipelineExecution and RollbackStage refuse an in-flight execution with HTTP 400 instead of acting on it (4 causes)

> _Note: this issue was identified against the code base at commit `b7f3a26ea776e82cc31835396fce1d6ff489b028`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopPipelineExecution

## Description
Four net-new divergence clusters show the execution-control plane refusing requests AWS accepts: StopPipelineExecution and RollbackStage answer HTTP 400 with no output member, and the execution consequently never reaches `Stopped`. All four must be closed.

Cause 1 of 4 (REPRESENTATIVE) — fixture `codepipeline-create-pipeline-run-order-bounds`, step `teardown#12`, StopPipelineExecution.
AWS: StopPipelineExecution on a pipeline execution that is still in progress returns HTTP 200 and a body carrying `pipelineExecutionId` (Smithy: StopPipelineExecutionOutput.pipelineExecutionId, @pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$). The modeled refusals are narrow: `PipelineExecutionNotStoppableException` (400) only when, as the model documents it, "Unable to stop the pipeline execution. The execution might already be in a Stopped state, or it might no longer be in progress", `DuplicatedStopRequestException` (400), `PipelineNotFoundException` (400), `ValidationException` (400) and `ConflictException` (409).
Emulator: answers HTTP 400 for the same request; no `pipelineExecutionId` is returned. The replay asserts only the status for this cluster, so the error code and message the emulator picks are whatever it emits — but no modeled refusal applies to a well-formed stop of a live execution of an existing pipeline.
Why: a client cannot cancel a running pipeline at all. Teardown and cancellation paths break, and a caller that treats 400 as a permanent client error will neither retry nor reach a terminal execution state.
Fix: StopPipelineExecution's handler — it must accept a stop for any execution whose state is still InProgress/Stopping, mint the Stopping/Stopped transition in pipeline-execution state, and reserve PipelineExecutionNotStoppableException for executions that are genuinely terminal. Also affects codepipeline-stage-transition-toggle-on-parked-run#teardown#19.

Cause 2 of 4 — fixture `stop-execution-abandons-pending-approval`, step `task#9`, StopPipelineExecution.
AWS: as above — 200 with `pipelineExecutionId` echoing the stopped execution id, including when `abandon` is true (Smithy: StopPipelineExecutionInput.abandon, boolean default false) for a run parked on a pending manual approval.
Emulator: HTTP 400 and `$.pipelineExecutionId: missing`.
Why: the abandon path — the documented way to release a run blocked on an approval — is unreachable, so the approval stays pending forever.
Fix: StopPipelineExecution's handler/validation, same component as cause 1, for the `abandon=true` branch.

Cause 3 of 4 — fixture `manual-stage-rollback-to-earlier-run`, step `task#17`, RollbackStage.
AWS: RollbackStage on a stage with a previously deployed target execution returns HTTP 200 and a REQUIRED `pipelineExecutionId` (Smithy: RollbackStageOutput.pipelineExecutionId, required, uuid @pattern) naming the new rollback execution. `UnableToRollbackStageException` (400) is documented only for "if the pipeline version has changed since the target pipeline execution was deployed, the stage is currently running, or an incorrect target pipeline execution ID was provided"; the other refusals are PipelineExecutionNotFoundException, PipelineExecutionOutdatedException, PipelineNotFoundException, StageNotFoundException, ValidationException (all 400) and ConflictException (409).
Emulator: HTTP 400 with no `pipelineExecutionId`.
Why: manual stage rollback — the recovery primitive for a bad deploy — is entirely unavailable; a client gets a client-error verdict for a request AWS honours and has no rollback execution id to track.
Fix: RollbackStage's handler and the stage-execution state it reads — it must locate the target pipeline execution for the named stage and start a rollback execution rather than rejecting.

Cause 4 of 4 — fixture `codepipeline-stage-transition-toggle-on-parked-run`, step `teardown#20`, GetPipelineExecution.
AWS: after an accepted StopPipelineExecution the execution converges to `Stopped` (Smithy: PipelineExecutionStatus enum = Cancelled|InProgress|Stopped|Stopping|Succeeded|Superseded|Failed).
Emulator: `pipelineExecution.status` is never in [Stopped] after 30 polling attempts; it reports `Failed`. This is the observable consequence of causes 1-3 plus the source-read failure filed separately, and is listed as its own cause because it is the read surface a client polls to confirm a stop landed.
Why: a client waiting for `Stopped` after issuing a stop waits forever and then sees `Failed`, which is a different outcome with different semantics (a failure to diagnose rather than an operator cancellation).
Fix: the pipeline-execution state machine's stop transition, so an accepted stop drives Stopping -> Stopped. Also affects manual-stage-rollback-to-earlier-run#setup#10 and #setup#16.

RELATED OPEN ISSUE (does not carry these fixture replay keys, so it does not cover these steps): 20261227T100005Z-cloudformation-codepipeline-a-repeated-stoppipelineexecution-on-a-cfn.md reports a repeated StopPipelineExecution never being answered on a CFN-deployed pipeline.

## Evidence
Cause 1 (codepipeline-create-pipeline-run-order-bounds#teardown#12, StopPipelineExecution): `status: expected 200, got 400` (2 affected steps, incl. codepipeline-stage-transition-toggle-on-parked-run#teardown#19).

Cause 2 (stop-execution-abandons-pending-approval#task#9, StopPipelineExecution): `status: expected 200, got 400`; `$.pipelineExecutionId: missing (expected the execution's uuid, got None)`.

Cause 3 (manual-stage-rollback-to-earlier-run#task#17, RollbackStage): `status: expected 200, got 400`; `$.pipelineExecutionId: missing (expected '<shaped-not-asserted>', got None)` — the member is @required in RollbackStageOutput.

Cause 4 (codepipeline-stage-transition-toggle-on-parked-run#teardown#20, GetPipelineExecution, 200 vs 200): `$.pipelineExecution.status: poll: not in ['Stopped'] after 30 attempt(s) (expected None, got 'Failed')` (3 affected steps, incl. manual-stage-rollback-to-earlier-run#setup#10 and #setup#16).

Model basis: Smithy codepipeline-2015-07-09 — StopPipelineExecutionOutput.pipelineExecutionId; PipelineExecutionNotStoppableException doc "Unable to stop the pipeline execution. The execution might already be in a Stopped state, or it might no longer be in progress."; RollbackStageOutput.pipelineExecutionId @required; UnableToRollbackStageException doc "Unable to roll back the stage. The cause might be if the pipeline version has changed since the target pipeline execution was deployed, the stage is currently running, or an incorrect target pipeline execution ID was provided."; PipelineExecutionStatus enum includes Stopping and Stopped.

## Steps to Reproduce
1. Replay fixture `codepipeline-create-pipeline-run-order-bounds` and stop at step `teardown#12` (StopPipelineExecution) — the representative binding.
2. CreatePipeline a V2 pipeline with a source stage and a manual-approval stage, then StartPipelineExecution.
3. While the execution is not terminal, call StopPipelineExecution{pipelineName, pipelineExecutionId} (and again with abandon=true, as in stop-execution-abandons-pending-approval#task#9). Observe HTTP 400 with no `pipelineExecutionId` instead of HTTP 200 echoing the execution id.
4. Call RollbackStage{pipelineName, stageName, targetPipelineExecutionId} for a stage with an earlier deployed execution (manual-stage-rollback-to-earlier-run#task#17). Observe HTTP 400 and no `pipelineExecutionId`, instead of HTTP 200 with the required new rollback execution id.
5. Poll GetPipelineExecution for the stopped execution: the status never becomes `Stopped` (30 attempts) and reports `Failed`.
6. Re-replay every binding in trace_ids to confirm all four causes are closed.
