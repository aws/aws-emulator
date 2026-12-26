Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact codepipeline.lambda-continuation-token-reaches-the-reinvoked-function codepipeline.lambda-output-variables-resolve-in-the-downstream-action codepipeline.put-job-success-output-variables-with-continuation-token-rejected codepipeline.list-action-executions-default-page-is-100 codepipeline.put-job-failure-result-surfaces-details-and-retry-dispatches-a-new-job codepipeline.unreported-lambda-job-holds-until-a-put-job-failure-result-settles-it
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.lambda-continuation-token-reaches-the-reinvoked-function|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.lambda-output-variables-resolve-in-the-downstream-action|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.put-job-success-output-variables-with-continuation-token-rejected|_settled_execution#30|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.list-action-executions-default-page-is-100|_wait#19|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: codepipeline.put-job-failure-result-surfaces-details-and-retry-dispatches-a-new-job|run#40|AssertionError|assert result["errorDetails"] == {"code": "JobFailed"}, (
Issue-Key: codepipeline.unreported-lambda-job-holds-until-a-put-job-failure-result-settles-it|run#26|AssertionError|assert result.get("errorDetails") == {"code": "JobFailed"}, (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: ebc235cb9cf2cfbbe705c1fb3bb66dd433b8d994

# codepipeline: 3 causes — Lambda-invoke executions never leave InProgress, an execution started after an abandon never opens its actions, and a failed job's executionResult.errorDetails carries a message AWS omits

> _Note: this issue was identified against the code base at commit `ebc235cb9cf2cfbbe705c1fb3bb66dd433b8d994`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionExecutions

## Description
Three distinct root causes in CodePipeline's execution engine and its action-execution projection, all grounded in failing behavioral checks listed under the `codepipeline` service heading. The resolved issue 20261216T210933Z-codepipeline-job-worker-plane-7-causes-getjobdetails-drops.md carried these same checks in its replay key set and claimed its causes 6 and 7; it is CLOSED, and the two stuck-execution causes below still reproduce unchanged, while the third cause is a projection defect that is now the first thing the two job-result checks reach (their externalExecutionId assertion, that issue's cause 5, now passes). None of the currently open codepipeline issues carries these checks: 20261221T012213Z-codepipeline-lambda-an-s3-source-lambda-invoke-pipeline.md describes the same stuck-execution symptom but is filed under the `codepipeline__lambda` heading for a single other check, and 20261220T025243Z-codepipeline-execution-detail-records-drop-modeled-output-members.md names other output members. None of these failures is marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 3 — an execution of an S3-source + Invoke/AWS/Lambda pipeline never reaches a terminal status.
AWS: Smithy: ListPipelineExecutions -> PipelineExecutionSummary.status targets PipelineExecutionStatus with values [Cancelled, InProgress, Stopped, Stopping, Succeeded, Superseded, Failed]; CreatePipeline starts an execution immediately (trigger.triggerType CreatePipeline). That execution runs its Source/AWS/S3 action, records sourceRevisions, hands each Invoke/AWS/Lambda action's job to the configured function (which reports back with PutJobSuccessResult / PutJobFailureResult — Smithy: PutJobSuccessResult { jobId, currentRevision, continuationToken, executionDetails, outputVariables }), and then leaves InProgress for Succeeded or Failed. Both the engine-side invocation of the function and the settlement on the worker's report are required for the execution to settle; the status is the only observable, so the requirement is that the single execution reaches a terminal PipelineExecutionStatus, not any particular duration.
Emulator: recorded behavior only — the execution created with the pipeline stays status 'InProgress' for the entire poll budget, with lastUpdateTime equal to startTime on every read, so no action ever advances past the source stage. Where the job is reported by the harness itself (externally) the engine does settle, so what never happens is the dispatch of the job TO the Lambda function: a function that is supposed to be invoked and to call PutJobSuccessResult itself is never invoked, and the execution hangs.
Why: a client that creates a pipeline with a Lambda invoke action and polls ListPipelineExecutions / GetPipelineExecution for completion waits forever. Everything that depends on the function actually running — continuation tokens handed back to a re-invoked job, output variables resolving into a downstream action's configuration, a worker reading its input artifact through GetJobDetails' artifactCredentials — is unreachable.
Fix: the execution engine's action scheduling/advance loop for Invoke/AWS/Lambda actions (invoking the configured function with the job event and settling the execution on the worker's PutJobSuccessResult / PutJobFailureResult).
Traces: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact, codepipeline.lambda-continuation-token-reaches-the-reinvoked-function, codepipeline.lambda-output-variables-resolve-in-the-downstream-action, codepipeline.put-job-success-output-variables-with-continuation-token-rejected

Cause 2 of 3 — an execution started after the previous one was abandoned never opens its stage's actions.
AWS: after StopPipelineExecution(abandon=true) drives the first execution of a pipeline (one Source/AWS/S3 action plus a stage of N Approval/AWS/Manual actions) to a terminal status, a fresh StartPipelineExecution returns a new pipelineExecutionId whose execution runs the source action to Succeeded and then opens every approval, so ListActionExecutions filtered on that execution lists N+1 entries (Smithy: ListActionExecutions -> ActionExecutionDetailList, filter ActionExecutionFilter.pipelineExecutionId). The first execution of the same pipeline does reach N+1 entries, so the divergence is specific to the run that follows the abandon.
Emulator: recorded behavior only — the second execution lists exactly ONE action-execution entry, the S3 source action, status 'InProgress', and it never completes or opens the approval stage for the whole budget; the listing stays at 1 of the expected N+1 entries.
Why: a pipeline is permanently wedged after an abandoning stop — every later execution stalls on its source action, so no release can follow a cancelled one, and a real action history (and therefore ListActionExecutions' default 100-entry page and its nextToken) can never be built up.
Fix: the execution engine's stage-unlock path after an abandoning stop, and source-action completion for a re-started execution.
Traces: codepipeline.list-action-executions-default-page-is-100

Cause 3 of 3 — the action-execution record of a failed Lambda job reports errorDetails.message, which AWS leaves unset there.
AWS: Smithy: ListActionExecutions -> ActionExecutionDetail.output : ActionExecutionOutput { outputArtifacts, executionResult : ActionExecutionResult { externalExecutionId, externalExecutionSummary, externalExecutionUrl, errorDetails : ErrorDetails { code, message }, logStreamARN }, outputVariables }. For an Invoke/AWS/Lambda action failed by PutJobFailureResult(failureDetails={type, message, externalExecutionId}), AWS's action-execution record carries the worker's reported message in output.executionResult.externalExecutionSummary and sets output.executionResult.errorDetails to the failure TYPE only — errorDetails == {"code": "<FailureType>"} with no message member. (The action STATE from GetPipelineState is the place that carries errorDetails.message; that part of the recording matches.) Fixed text: the code is the FailureType enum value from the request ('JobFailed' in these recordings); the summary is the worker's message verbatim.
Emulator: output.executionResult.errorDetails is {'code': 'JobFailed', 'message': '<the message the worker reported>'} — the message is duplicated into errorDetails alongside externalExecutionSummary, so a client comparing the record's errorDetails to AWS's sees an extra member. Both checks reach this on a 200 response, immediately after the (now correct) externalExecutionId == function-name assertion.
Why: a client or audit consumer that reads the action-execution history and keys off errorDetails (for example to distinguish the service-side failure classification from the provider's free-text summary, or to diff records) gets a member AWS never populates there, and the same text reported twice in one record.
Fix: the action-execution record projection for job-reported failures (the ActionExecutionResult serializer / the state that builds it from FailureDetails) — errorDetails must carry only code for this path.
Traces: codepipeline.put-job-failure-result-surfaces-details-and-retry-dispatches-a-new-job, codepipeline.unreported-lambda-job-holds-until-a-put-job-failure-result-settles-it

## Evidence
Cause 1: AssertionError "no execution of <pipeline> settled in <budget>s; last {'pipelineExecutionId': '...', 'status': 'InProgress', 'startTime': <t>, 'lastUpdateTime': <t>, 'sourceRevisions': [{'actionName': 'Get', 'revisionId': '...', 'revisionSummary': 'Amazon S3 version id: ...'}], 'trigger': {'triggerType': 'CreatePipeline', ...}, 'executionMode': 'SUPERSEDED', 'executionType': 'STANDARD'}" — reproduced in four checks (pipeline names sim2real-cp-jobd-*, sim2real-cp-cont-*, sim2real-cp-vars-*, sim2real-cp-both-*; the names, ids, timestamps and residual budgets are per-run values, not requirements). Expected: the single execution reaches a terminal PipelineExecutionStatus ('Succeeded' for the happy-path checks) so the Lambda action's job result becomes observable.

Cause 2: AssertionError "timed out waiting for the second execution to start every approval; last read [ one entry: stageName 'Fetch', actionName 'Bundle', status 'InProgress', input.actionTypeId {category 'Source', owner 'AWS', provider 'S3', version '1'} ]" after 180 s. Expected: 51 action-execution entries (1 source + 50 manual approvals) for the execution started after the first one was stopped with abandon=true; the first execution of the same pipeline did reach 51.

Cause 3: AssertionError "executionResult errorDetails were {'code': 'JobFailed', 'message': 'probe rejected build of <pipeline>'}, the job failed as JobFailed" and AssertionError "the reported failure type should be the action's error code: {'externalExecutionId': '<fn>', 'externalExecutionSummary': 'declined by <fn>', 'errorDetails': {'code': 'JobFailed', 'message': 'declined by <fn>'}}". Expected in both: output.executionResult.errorDetails == {'code': 'JobFailed'} (code only), with the worker's message appearing solely in externalExecutionSummary. HTTP status is 200 in both the recording and the emulator; the divergence is the extra errorDetails.message member.

## Steps to Reproduce
Cause 1:
1. Create a versioned S3 bucket and put a zip at a key (e.g. 'bundle.zip').
2. Create an IAM role for lambda.amazonaws.com allowing codepipeline:GetJobDetails / PutJobSuccessResult / PutJobFailureResult, and a python3.13 function whose handler reads event['CodePipeline.job'] and calls PutJobSuccessResult(jobId=..., outputVariables={...}) itself.
3. Create an IAM role for codepipeline.amazonaws.com allowing the bucket's s3 reads/writes and lambda:InvokeFunction on that function.
4. CreatePipeline (pipelineType V2) with stage 'Source' = one Source/AWS/S3 action (PollForSourceChanges 'false') producing artifact 'Bundle', and stage 'Report' = one Invoke/AWS/Lambda action with configuration {'FunctionName': <fn>} and inputArtifacts [{'name':'Bundle'}].
5. Poll ListPipelineExecutions(pipelineName=<pipeline>) — the single summary stays status 'InProgress' with lastUpdateTime == startTime indefinitely instead of reaching 'Succeeded'; the function is never invoked, so it never reports the job.

Cause 2:
1. Create a V2 pipeline with stage 'Fetch' = one Source/AWS/S3 action producing 'BundleOut' and stage 'Panel' = 50 Approval/AWS/Manual actions all at runOrder 1.
2. Wait until ListActionExecutions lists 51 entries for the execution CreatePipeline started (this passes).
3. StopPipelineExecution(pipelineName=<pipeline>, pipelineExecutionId=<first>, abandon=True) and wait for it to reach a terminal status.
4. StartPipelineExecution(name=<pipeline>) and poll ListActionExecutions(pipelineName=<pipeline>, filter={'pipelineExecutionId': <second>}) — only the source action is ever listed, status 'InProgress'; the 50 approvals never open.

Cause 3:
1. Create a pipeline with an S3 source stage and a stage holding one Invoke/AWS/Lambda action.
2. Take the dispatched job id and call PutJobFailureResult(jobId=<job>, failureDetails={'type': 'JobFailed', 'message': '<note>', 'externalExecutionId': '<ext>'}).
3. After the action settles Failed, call ListActionExecutions(pipelineName=<pipeline>, filter={'pipelineExecutionId': <exec>}) and read output.executionResult — errorDetails is {'code': 'JobFailed', 'message': '<note>'} instead of {'code': 'JobFailed'}, while externalExecutionSummary already holds '<note>'.
