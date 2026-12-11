Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.map-iteration-reference-path-conflict-escapes-map-catchers stepfunctions.map-run-tolerated-failure-enforced stepfunctions.map-sibling-failure-aborts-the-iteration-holding-an-activity-task stepfunctions.parallel-sibling-failure-aborts-distributed-map-run stepfunctions.update-map-run-negative-max-concurrency-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.map-iteration-reference-path-conflict-escapes-map-catchers|run#19|AssertionError|assert (desc["status"], desc.get("error")) == ("FAILED", _CONFLICT), (
Issue-Key: stepfunctions.map-run-tolerated-failure-enforced|run#19|AssertionError|assert after_first["status"] == "RUNNING", (
Issue-Key: stepfunctions.map-sibling-failure-aborts-the-iteration-holding-an-activity-task|run#28|AssertionError|assert len(aborted) == 1, f"expected one MapIterationAborted event, history types: {types!r}"
Issue-Key: stepfunctions.parallel-sibling-failure-aborts-distributed-map-run|run#28|AssertionError|assert kinds.count(kind) == 1, f"expected one {kind}, parent history {kinds!r}"
Issue-Key: stepfunctions.update-map-run-negative-max-concurrency-rejected|_until#33|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last={value!r}")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: e67584a0620ec8cb1e7c3d2eb2aa2c91336f275e

# stepfunctions: 5 net-new causes in Map / Map Run semantics — ResultPath conflict in an inline iteration is not raised, toleratedFailureCount is not enforced, MapIterationAborted / MapStateAborted / MapRunAborted are never emitted, and a lifted maxConcurrency does not unblock a running Map Run

> _Note: this issue was identified against the code base at commit `e67584a0620ec8cb1e7c3d2eb2aa2c91336f275e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Five distinct, net-new root causes in the Step Functions execution interpreter's Map and Map Run machinery. All five are in service `stepfunctions`; none is marked ALREADY FILED or OWNED in the replay report. The open issue 20261109T210043Z-lambda-stepfunctions-8-net-new-causes-step-functions-ignores-task.md (activities inside Map/Parallel) and 20261118T223438Z-stepfunctions-a-distributed-map-with-an-s3-csv.md (S3 CSV ItemReader) touch neighbouring ground but cover none of the causes below; 20261209T031050Z-stepfunctions-2-causes-a-failing-parallel-branch-records.md owns the plain Parallel-branch abort case, not the Map/Map Run cases here.

=== Cause 1 of 5: a Task ResultPath that cannot be merged into a non-object Map item is not raised at all ===
AWS: recorded behavior only (the States.* runtime error codes are not in the Smithy model; Smithy only models the history event types). When an inline Map iteration's Task state carries ResultPath (`$.note`) and the iteration's effective input is a non-object item (the number 42), the result cannot be merged into a reference path: the execution ends FAILED with error `States.ReferencePathConflict`, no `output` member, and that failure is NOT handled by the Map state's Catch — not by a catcher naming `States.ReferencePathConflict`, not by one naming `States.ResultPathMatchFailure`, and not by `States.ALL`; the Catch target state is never entered. The same definition with an object item (`{"sku":"a"}`) succeeds and the result lands at the ResultPath.
Emulator: the execution ends `SUCCEEDED` with `error` absent — the merge of a Task result into a non-object item silently succeeds and the Map produces output.
Why: a client that relies on this failure class gets a workflow that reports success on data it never actually merged; error routing (Catch/Retry) and any alarm built on the FAILED status never fire, and downstream consumers read fabricated output.
Fix: the ResultPath application step of the Task state evaluator inside the inline Map iteration evaluator — detect the reference-path conflict, fail the execution with `States.ReferencePathConflict`, and make that failure bypass the Map state's catchers (including States.ALL).
Traces: stepfunctions.map-iteration-reference-path-conflict-escapes-map-catchers

=== Cause 2 of 5: UpdateMapRun's toleratedFailureCount is accepted and reported but not enforced ===
AWS: Smithy: UpdateMapRun input `toleratedFailureCount` (target ToleratedFailureCount, @range min 0); DescribeMapRun output `toleratedFailureCount` (required) and `itemCounts` (MapRunItemCounts). A running Distributed Map Run whose tolerance has been raised to 1 stays `RUNNING` while `itemCounts.failed` is within tolerance, and flips to `FAILED` only once the threshold is breached; that terminal Map Run failure then propagates to the parent execution (FAILED).
Emulator: after `update_map_run(toleratedFailureCount=1, maxConcurrency=1)` DescribeMapRun does report `toleratedFailureCount == 1`, but as soon as the first child item fails (`itemCounts.failed >= 1`) the Map Run status is already `FAILED` instead of `RUNNING` — the stored tolerance is never consulted when deciding Map Run failure.
Why: a client using tolerated-failure thresholds to allow partial failure gets the whole fan-out aborted on the first failing item, so a tolerance-based workflow can never complete.
Fix: the Map Run failure-threshold evaluation in the Map Run state (compare failed/timedOut item counts against the stored toleratedFailureCount / toleratedFailurePercentage before going terminal).
Traces: stepfunctions.map-run-tolerated-failure-enforced

=== Cause 3 of 5: MapIterationAborted is never recorded for an inline iteration closed by a sibling's failure ===
AWS: Smithy: HistoryEventType includes `MapIterationAborted`, and its details shape MapIterationEventDetails carries `name` (the iteration's parent Map state name) and `index` (the item index). When one inline Map iteration fails (the worker answers SendTaskFailure) while a sibling iteration still holds a claimed activity task, the history records exactly one `MapIterationAborted` with details `{"name": "<Map state name>", "index": <index of the still-open iteration>}`, `MapIterationFailed` at the failing index, no `MapIterationSucceeded`, one `TaskStateAborted` per open Task state and no `TaskStateExited`, plus `MapStateFailed`.
Emulator: the recorded history for that execution was ['ExecutionStarted','MapStateEntered','MapStateStarted','MapIterationStarted','MapIterationStarted','ChoiceStateEntered','ChoiceStateExited','TaskStateEntered','ActivityScheduled','ChoiceStateEntered','ChoiceStateExited','TaskStateEntered','ActivityScheduled','ActivityStarted','ActivityStarted','ActivityFailed','MapIterationFailed','TaskStateAborted','TaskStateAborted','MapStateFailed','MapStateExited','PassStateEntered','PassStateExited','ExecutionSucceeded'] — `MapIterationAborted` does not appear at all, although both Task states are aborted.
Why: a client reconciling iterations by index from GetExecutionHistory cannot distinguish an iteration that was aborted mid-flight from one that never started; per-item audit and retry tooling built on the iteration events under-reports.
Fix: the history-event emitter for inline Map iteration teardown — emit one MapIterationAborted (with name + index) for every iteration still open when the Map state fails.
Traces: stepfunctions.map-sibling-failure-aborts-the-iteration-holding-an-activity-task

=== Cause 4 of 5: a Distributed Map Run inside a Parallel branch reports success immediately and is never aborted when a sibling branch fails ===
AWS: Smithy: HistoryEventType includes `MapRunStarted`, `MapRunAborted`, `MapStateAborted`; MapRunStatus includes `ABORTED`; MapRunItemCounts.aborted is documented as items "stopped by the user or by Step Functions". When a Parallel branch running a DISTRIBUTED Map (children in a long Wait) is torn down because the sibling branch's activity task is failed, the parent history records exactly one each of `MapRunStarted`, `MapStateAborted`, `MapRunAborted` and `ParallelStateFailed`, records NONE of `MapRunSucceeded`, `MapRunFailed`, `MapStateSucceeded`, `MapStateFailed`, `MapStateExited`, has MapRunStarted before MapRunAborted and ends in `ExecutionFailed`; DescribeMapRun ends `ABORTED` with executionCounts total = number of items, succeeded = 0, failed = 0, aborted >= 1, and every child execution ends `ABORTED`.
Emulator: the parent history was ['ExecutionStarted','ParallelStateEntered','ParallelStateStarted','MapStateEntered','TaskStateEntered','MapRunStarted','ActivityScheduled','MapStateStarted','MapStateSucceeded','MapRunSucceeded','MapStateExited','ActivityStarted','ActivityFailed','TaskStateAborted','ParallelStateFailed','ExecutionFailed'] — the Map state and the Map Run are reported SUCCEEDED (and the Map state exits) while their child executions are still RUNNING, and no `MapStateAborted`/`MapRunAborted` is ever emitted. The surrounding assertions passed, so the children were observed RUNNING and the parent did end FAILED with the sibling's error/cause.
Why: a client sees a Map Run that "succeeded" without any item having been processed, and loses the abort signal entirely — orphaned child executions keep running after the parent execution failed, and MapRun item/execution counts never reflect the abort.
Fix: the Distributed Map Run completion rule (do not mark the Map state / Map Run terminal until its child executions settle) and the abort-propagation path from a failing Parallel branch into the in-flight Map Run (status ABORTED, aborted counts, MapStateAborted + MapRunAborted history events, children stopped).
Traces: stepfunctions.parallel-sibling-failure-aborts-distributed-map-run

=== Cause 5 of 5: maxConcurrency lifted to 0 on a running Map Run is stored but does not unblock the remaining items ===
AWS: Smithy: UpdateMapRun `maxConcurrency` (@range min 0), DescribeMapRun `maxConcurrency` (required). Updating a RUNNING Map Run to maxConcurrency = 0 removes the concurrency limit; the remaining items then run, the parent execution reaches `SUCCEEDED`, and DescribeMapRun ends `SUCCEEDED` with maxConcurrency 0 and itemCounts succeeded == total, failed == 0.
Emulator: the refusal half of this contract is correct — UpdateMapRun with maxConcurrency = -1 is refused `ValidationException` with the message "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" (fixed text: "1 validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must have value greater than or equal to 0"; variable parts: the rejected value and the member name, both from the request), and the declared limit of 1 is kept. After the accepted `update_map_run(maxConcurrency=0)` DescribeMapRun does report maxConcurrency 0, but the parent execution never leaves `RUNNING` (last observed status 'RUNNING') and the check never reaches the terminal DescribeMapRun/itemCounts assertions. Hypothesis: the new limit is written to the Map Run record but not applied to the already-running dispatcher, so the remaining items stay queued behind the original limit of 1.
Why: a client that raises (or removes) a Map Run's concurrency limit to drain a fan-out gets no change in throughput, and DescribeMapRun's reported maxConcurrency no longer describes how the Map Run actually behaves.
Fix: the UpdateMapRun handler / Map Run state must re-arm the running Map Run's item dispatcher when maxConcurrency changes (0 = unlimited).
Traces: stepfunctions.update-map-run-negative-max-concurrency-rejected

## Evidence
Cause 1 — stepfunctions.map-iteration-reference-path-conflict-escapes-map-catchers:
  Expected: DescribeExecution -> status FAILED, error 'States.ReferencePathConflict', no 'output'; Catch targets ('Recovered', 'WrongCatcher') never entered.
  Actual:   AssertionError: merging a Task result into a non-object item ended 'SUCCEEDED' with error None

Cause 2 — stepfunctions.map-run-tolerated-failure-enforced:
  Expected: after UpdateMapRun(toleratedFailureCount=1), DescribeMapRun status RUNNING while itemCounts.failed == 1, then FAILED once failed >= 2.
  Actual:   AssertionError: map run should tolerate 1 failure and stay RUNNING, got FAILED (DescribeMapRun already reported toleratedFailureCount == 1)

Cause 3 — stepfunctions.map-sibling-failure-aborts-the-iteration-holding-an-activity-task:
  Expected: exactly one MapIterationAborted event with mapIterationAbortedEventDetails {'name': '<Map state>', 'index': 0}; MapIterationFailed at index 1; no MapIterationSucceeded.
  Actual:   AssertionError: expected one MapIterationAborted event, history types: ['ExecutionStarted','MapStateEntered','MapStateStarted','MapIterationStarted','MapIterationStarted','ChoiceStateEntered','ChoiceStateExited','TaskStateEntered','ActivityScheduled','ChoiceStateEntered','ChoiceStateExited','TaskStateEntered','ActivityScheduled','ActivityStarted','ActivityStarted','ActivityFailed','MapIterationFailed','TaskStateAborted','TaskStateAborted','MapStateFailed','MapStateExited','PassStateEntered','PassStateExited','ExecutionSucceeded']

Cause 4 — stepfunctions.parallel-sibling-failure-aborts-distributed-map-run:
  Expected: exactly one each of MapRunStarted, MapStateAborted, MapRunAborted, ParallelStateFailed; none of MapRunSucceeded/MapRunFailed/MapStateSucceeded/MapStateFailed/MapStateExited; DescribeMapRun ABORTED with executionCounts {total: 3, succeeded: 0, failed: 0, aborted >= 1} and all children ABORTED.
  Actual:   AssertionError: expected one MapStateAborted, parent history ['ExecutionStarted','ParallelStateEntered','ParallelStateStarted','MapStateEntered','TaskStateEntered','MapRunStarted','ActivityScheduled','MapStateStarted','MapStateSucceeded','MapRunSucceeded','MapStateExited','ActivityStarted','ActivityFailed','TaskStateAborted','ParallelStateFailed','ExecutionFailed']

Cause 5 — stepfunctions.update-map-run-negative-max-concurrency-rejected:
  Expected: UpdateMapRun(maxConcurrency=-1) -> ValidationException "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" (this part matched, and the stored limit of 1 was kept); then UpdateMapRun(maxConcurrency=0) -> execution SUCCEEDED, Map Run SUCCEEDED with maxConcurrency 0 and every item succeeded.
  Actual:   DescribeMapRun reported maxConcurrency 0, but DescribeExecution never left RUNNING — AssertionError: execution end not reached within 16s; last='RUNNING'

## Steps to Reproduce
All five run against the emulator's stepfunctions endpoint with an IAM role trusting states.amazonaws.com.

Cause 1: CreateActivity; CreateStateMachine with an inline Map (ItemsPath $.items, MaxConcurrency 1) whose ItemProcessor is one Task on that activity with ResultPath '$.note', the Map having ResultPath '$.mapped' and Catch entries for States.Timeout / States.ResultPathMatchFailure / States.ReferencePathConflict / States.ALL. StartExecution with {"items":[{"sku":"a"}]} and answer the activity task with SendTaskSuccess -> SUCCEEDED (control). StartExecution with {"items":[42]}, answer the task with SendTaskSuccess({"grade":"ok"}), then DescribeExecution: expect FAILED / States.ReferencePathConflict with no catcher entered.

Cause 2: CreateStateMachine with a DISTRIBUTED Map (ItemsPath $.regions/$.items, MaxConcurrency 1) whose ItemProcessor waits on SecondsPath then Choice -> Fail for items with outcome 'fail'. StartExecution with two failing items (delays 20s, 9s), ListMapRuns, wait for DescribeMapRun status RUNNING, call UpdateMapRun(toleratedFailureCount=1, maxConcurrency=1), then poll DescribeMapRun until itemCounts.failed >= 1 and read status: expect RUNNING, observe FAILED.

Cause 3: CreateActivity twice ('hold', 'trip'); CreateStateMachine with an inline Map over two items routed by Choice to a Task on each activity, the Map carrying Catch for the worker's error. StartExecution, GetActivityTask on both activities, SendTaskFailure on the 'trip' token only, then GetExecutionHistory: expect one MapIterationAborted {name: <Map>, index: 0}.

Cause 4: CreateActivity (gate); CreateStateMachine with a Parallel of two branches — branch A a DISTRIBUTED Map over 3 items whose ItemProcessor is Wait Seconds 300, branch B a Task on the gate activity. StartExecution, confirm ListMapRuns/ListExecutions show RUNNING children, GetActivityTask the gate task and SendTaskFailure, then GetExecutionHistory on the parent and DescribeMapRun: expect MapStateAborted + MapRunAborted and Map Run ABORTED.

Cause 5: CreateStateMachine with a DISTRIBUTED Map (Label 'Spread', MaxConcurrency 1) whose ItemProcessor is Wait Seconds 20, over 3 items. StartExecution, ListMapRuns, DescribeMapRun (maxConcurrency 1), UpdateMapRun(maxConcurrency=-1) -> expect the ValidationException above, UpdateMapRun(maxConcurrency=0) -> then poll DescribeExecution for a terminal status: expect SUCCEEDED, observe RUNNING indefinitely.
