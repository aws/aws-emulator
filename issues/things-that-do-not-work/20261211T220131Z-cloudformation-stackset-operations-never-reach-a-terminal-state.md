Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-detect-stackset-drift-operation-id-replay
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-detect-stackset-drift-operation-id-replay cloudformation-stackset-drift-detection-refusals cloudformation-stack-instance-describe-and-resource-drift
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ListStackSetOperations|2xx->2xx|$.ListStackSetOperationsResponse.ListStackSetOperationsResult.Summaries.member.EndTimestamp
Issue-Key: cloudformation|ListStackSetOperations|2xx->2xx|$.ListStackSetOperationsResponse.ListStackSetOperationsResult.Summaries.member.Status
Issue-Key: cloudformation|ListStackSetOperations|2xx->2xx|$.ListStackSetOperationsResponse.ListStackSetOperationsResult.Summaries.member.StatusDetails.FailedStackInstancesCount
Issue-Key: cloudformation|DeleteStackSet|2xx->4xx|status
Issue-Key: cloudformation|DescribeStackSetOperation|2xx->2xx|$.DescribeStackSetOperationResponse.DescribeStackSetOperationResult.StackSetOperation.StatusDetails.TotalAccountsCount
Issue-Key: cloudformation|DetectStackSetDrift|4xx->4xx|status
Issue-Key: cloudformation|DeleteStackSet|2xx->4xx|$.DeleteStackSetResponse
Issue-Key: cloudformation|DescribeStackSet|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|DescribeStackSet|4xx->2xx|status
Issue-Related: 20261127T141002Z-cloudformation-detectstacksetdrift-on-a-stack-set-with-no-instances.md
Issue-Related: 20261209T114523Z-cloudformation-stackset-and-stack-read-paths-omit-modeled-output.md
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 4269bc9bede3a5839d34f8c98d125346b158e94c

# CloudFormation StackSet operations never reach a terminal state, leaving the stack set permanently locked

> _Note: this issue was identified against the code base at commit `4269bc9bede3a5839d34f8c98d125346b158e94c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStackSetOperations

## Description
Seven net-new wire causes, all rooted in the same defect: a StackSet operation the emulator starts (here DETECT_DRIFT) is recorded as RUNNING and never advances to a terminal status. Because the StackSets concurrency guard refuses any further operation while one is in progress, the stack set is locked for the rest of its life: it cannot be drift-detected again and it cannot be deleted, and every later read in the fixture reports the stale, still-running world. Open issues 20261127T141002Z-cloudformation-detectstacksetdrift-on-a-stack-set-with-no-instances.md and 20261209T124555Z-cloudformation-7-net-new-causes-in-stacksets-operation.md concern DetectStackSetDrift being REFUSED and other StackSets behaviour; neither covers an accepted operation that never completes, nor any of the causes below.

Cause 1 of 7: ListStackSetOperations reports the operation as never finished.
AWS: ListStackSetOperations returns a StackSetOperationSummary per operation. Smithy: StackSetOperationSummary members Status (enum StackSetOperationStatus, documented SUCCEEDED = "the operation completed ... without exceeding the failure tolerance"), EndTimestamp ("the time at which the StackSet operation ended"), and StatusDetails (StackSetOperationStatusDetails with Stages, TotalAccountsCount, TotalStackInstancesCount, FailedStackInstancesCount). A drift-detection operation on a stack set with no role provisioning and no instance deployment settles at Status SUCCEEDED, carries an EndTimestamp, and reports StatusDetails.FailedStackInstancesCount = 0 and StatusDetails.Stages with both stages present (StackInstancesDeployment and RoleProvisioning) each at Status NOT_APPLICABLE.
Emulator: Status is 'RUNNING', EndTimestamp is absent, StatusDetails.Stages is absent and StatusDetails.FailedStackInstancesCount is absent. HTTP 200 either way.
Why: the normal client pattern is to poll ListStackSetOperations/DescribeStackSetOperation until the status is terminal. Against the emulator that poll never terminates, so any StackSets workflow hangs until its own timeout, and the counts a client uses to decide whether the deployment succeeded are simply missing members.
Fix: the StackSets operation state machine (the operation record's status/EndTimestamp transition) and the StackSetOperationSummary serializer that must emit StatusDetails.Stages and FailedStackInstancesCount.
Traces: cfn-detect-stackset-drift-operation-id-replay#task#5 (cluster also covers cloudformation-stackset-drift-detection-refusals#task#6).

Cause 2 of 7: DeleteStackSet is refused because the stuck operation is still 'in progress'.
AWS: DeleteStackSet on a stack set with no instances and no running operation succeeds with HTTP 200 and an empty DeleteStackSetResult. Smithy: DeleteStackSet errors are only OperationInProgressException (409) and StackSetNotEmptyException (409); OperationInProgressException applies when another operation really is running.
Emulator: HTTP 409 OperationInProgressException. The message's fixed text is 'Another Operation on StackSet ' + the stack set ARN + ' is in progress: ' + the in-progress operation id (the ARN and operation id come from emulator state).
Why: a client can never tear a stack set down after any operation, so test and provisioning flows leak stack sets and their teardown step fails.
Fix: the StackSets concurrency guard consulted by the DeleteStackSet handler — it must not see a completed operation as in progress (same root cause as 1).
Traces: cfn-detect-stackset-drift-operation-id-replay#teardown#6.

Cause 3 of 7: DescribeStackSetOperation omits StatusDetails.Stages and under-counts targeted accounts.
AWS: Smithy: DescribeStackSetOperation output StackSetOperation.StatusDetails is a StackSetOperationStatusDetails; Stages carries 'the detailed progress information for the individual stages ... the role provisioning stage and the stack instances deployment stage', and TotalAccountsCount is 'the total number of accounts targeted by this StackSet operation'. For an operation targeting one account, StatusDetails.TotalAccountsCount is 1 and Stages reports StackInstancesDeployment and RoleProvisioning (NOT_APPLICABLE here).
Emulator: HTTP 200 but StatusDetails.Stages is absent entirely and StatusDetails.TotalAccountsCount is 0 even though one account is targeted.
Why: a client that reports or gates on per-stage progress, or that computes completion from TotalAccountsCount, reads a modelled member that is not there and an account count that contradicts the stack instances the same stack set returns.
Fix: the DescribeStackSetOperation serializer and the operation record's target-account resolution in the StackSets state.
Traces: cloudformation-stack-instance-describe-and-resource-drift#task#11.

Cause 4 of 7: DetectStackSetDrift reports the concurrency conflict instead of validating its input first.
AWS: OperationPreferences requires exactly one of FailureToleranceCount / FailureTolerancePercentage; supplying both (or neither where one is required) is refused with HTTP 400, code ValidationError and message 'Exactly one of FailureToleranceCount or FailureTolerancePercentage must be specified' — the whole message is fixed text, with no values interpolated. Input validation precedes the stack-set concurrency check, so this refusal is returned even when another operation is running.
Emulator: HTTP 409 with code OperationInProgressException and the message 'Another Operation on StackSet <stackset-arn> is in progress: <operation-id>' (fixed text 'Another Operation on StackSet ', ' is in progress: '; ARN and operation id from emulator state).
Why: a client that sent a malformed OperationPreferences is told to retry later instead of being told its request is invalid, so the bad request is retried forever and the real defect is never surfaced.
Fix: the DetectStackSetDrift handler's ordering — run OperationPreferences validation before the in-progress-operation guard (the guard itself is wrong here for the reason in cause 1).
Traces: cloudformation-stackset-drift-detection-refusals#task#7.

Cause 5 of 7: DeleteStackSet is refused for the same stuck-operation reason in the drift-refusal fixture.
AWS: HTTP 200 with an empty DeleteStackSetResult and a ResponseMetadata.RequestId.
Emulator: HTTP 409 OperationInProgressException, no DeleteStackSetResponse body at all; message as in cause 2.
Why: same as cause 2 — the stack set cannot be deleted, so it stays in the account and every later step behaves as if it still exists.
Fix: as cause 2 — the StackSets concurrency guard on the DeleteStackSet path.
Traces: cloudformation-stackset-drift-detection-refusals#task#8.

Cause 6 of 7: DetectStackSetDrift on a deleted stack set reports a concurrency conflict instead of StackSetNotFoundException.
AWS: Smithy: DetectStackSetDrift error StackSetNotFoundException, httpError 404, awsQueryError code StackSetNotFoundException. Naming a stack set that does not exist is refused with HTTP 404, code StackSetNotFoundException and message 'StackSet <name> not found' — fixed text 'StackSet ' and ' not found' with the name taken from the request's StackSetName.
Emulator: HTTP 409, code OperationInProgressException, message 'Another Operation on StackSet <stackset-arn> is in progress: <operation-id>'.
Why: a client cannot distinguish 'this stack set is gone' from 'try again shortly'. The 409 is a documented retryable condition, so SDK and automation retry loops spin on a stack set that will never come back.
Fix: the DetectStackSetDrift handler must resolve the stack set (404 when absent) before consulting the in-progress-operation guard; the guard must also not key on a deleted stack set's stale operation.
Traces: cloudformation-stackset-drift-detection-refusals#task#9.

Cause 7 of 7: DescribeStackSet still returns a deleted stack set with HTTP 200.
AWS: Smithy: DescribeStackSet's only modelled error is StackSetNotFoundException, httpError 404, awsQueryError code StackSetNotFoundException. After the stack set is deleted, DescribeStackSet is refused with HTTP 400-class status 404 and ErrorResponse.Error = {Type: Sender, Code: StackSetNotFoundException, Message: 'StackSet <name> not found'} — fixed text 'StackSet ' / ' not found', name echoed from the request.
Emulator: HTTP 200 with a full DescribeStackSetResult and no ErrorResponse — the deleted stack set is still readable.
Why: a client that uses DescribeStackSet to confirm deletion (or to decide whether to recreate) concludes the stack set still exists, so delete-then-recreate flows either loop or collide. Note this is downstream of causes 2/5 for the deletion that was refused, but the read path must also refuse a stack set in DELETED state independently.
Fix: the DescribeStackSet handler's stack-set lookup / the StackSets state's deletion bookkeeping.
Traces: cloudformation-stackset-drift-detection-refusals#task#10.

## Evidence
Cause 1 — expected $.ListStackSetOperationsResponse...Summaries.member.Status 'SUCCEEDED', got 'RUNNING'; Summaries.member.EndTimestamp expected present, got None; Summaries.member.StatusDetails.FailedStackInstancesCount expected '0', got None; Summaries.member.StatusDetails.Stages expected {'StackInstancesDeployment': {'Status': 'NOT_APPLICABLE'}, 'RoleProvisioning': {'Status': 'NOT_APPLICABLE'}}, got None. Status 200 -> 200.
Cause 2 — DeleteStackSet status: expected 200, got 409 (OperationInProgressException, 'Another Operation on StackSet <stackset-arn> is in progress: <operation-id>').
Cause 3 — DescribeStackSetOperation: StackSetOperation.StatusDetails.Stages expected {'StackInstancesDeployment': {'Status': 'NOT_APPLICABLE'}, 'RoleProvisioning': {'Status': 'NOT_APPLICABLE'}}, got None; StatusDetails.TotalAccountsCount expected '1', got '0'. Status 200 -> 200.
Cause 4 — DetectStackSetDrift status: expected 400, got 409; Error.Code expected 'ValidationError', got 'OperationInProgressException'; Error.Message expected 'Exactly one of FailureToleranceCount or FailureTolerancePercentage must be specified', got 'Another Operation on StackSet <stackset-arn> is in progress: <operation-id>'.
Cause 5 — DeleteStackSet status: expected 200, got 409; $.DeleteStackSetResponse expected {'DeleteStackSetResult': '', 'ResponseMetadata': {'RequestId': ...}}, got None.
Cause 6 — DetectStackSetDrift status: expected 404, got 409; Error.Code expected 'StackSetNotFoundException', got 'OperationInProgressException'; Error.Message expected 'StackSet <name> not found', got 'Another Operation on StackSet <stackset-arn> is in progress: <operation-id>'.
Cause 7 — DescribeStackSet status: expected 404, got 200; $.ErrorResponse expected {'Error': {'Type': 'Sender', 'Code': 'StackSetNotFoundException', 'Message': 'StackSet <name> not found'}, 'RequestId': ...}, got None.

## Steps to Reproduce
1. Replay fixtures cfn-detect-stackset-drift-operation-id-replay, cloudformation-stackset-drift-detection-refusals and cloudformation-stack-instance-describe-and-resource-drift against the emulator.
2. Causes 1/3: CreateStackSet, call DetectStackSetDrift, then poll ListStackSetOperations and DescribeStackSetOperation — the operation stays Status RUNNING with no EndTimestamp, no StatusDetails.Stages, no FailedStackInstancesCount, and TotalAccountsCount 0.
3. Cause 4: with that operation outstanding, call DetectStackSetDrift with OperationPreferences carrying both FailureToleranceCount and FailureTolerancePercentage — expect 400 ValidationError, observe 409 OperationInProgressException.
4. Causes 2/5: call DeleteStackSet on the same stack set — expect 200, observe 409 OperationInProgressException.
5. Causes 6/7: after the stack set is deleted, call DetectStackSetDrift and DescribeStackSet on its name — expect 404 StackSetNotFoundException from both, observe 409 OperationInProgressException and 200 respectively.
