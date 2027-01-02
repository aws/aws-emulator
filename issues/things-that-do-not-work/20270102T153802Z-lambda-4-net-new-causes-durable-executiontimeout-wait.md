Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-execution-checkpoint-ttl-bound lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason lambda.resume-durable-execution-client-token-past-64-chars-rejected lambda.python-invalid-client-context-rejected-before-the-handler-runs lambda.stream-invalid-client-context-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-execution-checkpoint-ttl-bound|run#11|AssertionError|assert terminal["Status"] in ("FAILED", "STOPPED", "TIMED_OUT"), (
Issue-Key: lambda|PauseDurableExecution|ResourceConflictException
Issue-Key: lambda.resume-durable-execution-client-token-past-64-chars-rejected|_poll#22|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.python-invalid-client-context-rejected-before-the-handler-runs|_error#7|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: lambda.stream-invalid-client-context-rejected|_refusal#8|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {result!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291

# lambda: 4 net-new causes — durable ExecutionTimeout/wait are not enforced, Pause is refused on a waiting execution, a resumed execution never leaves RUNNING, and ClientContext is never validated

> _Note: this issue was identified against the code base at commit `51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecution

## Description
Four distinct root causes in the lambda emulator, all grounded in failing behavioral checks that are not marked ALREADY FILED and not OWNED by any open issue. A fixer must close all four before submitting.

=== Cause 1 of 4: DurableConfig.ExecutionTimeout is never enforced and an in-handler durable wait does not hold the execution ===
AWS: Smithy (com.amazonaws.lambda): DurableConfig.ExecutionTimeout is an integer with @range min 1 max 31622400, documented as "The maximum time (in seconds) that a durable execution can run before timing out. This timeout applies to the entire durable execution, not individual function invocations." ExecutionStatus enum = RUNNING|SUCCEEDED|FAILED|TIMED_OUT|STOPPED|DELETING|PAUSING|PAUSED, and GetDurableExecution (GET /2025-12-01/durable-executions/{DurableExecutionArn}, 200) returns required Status plus optional ExpectedExecutionTimeoutTimestamp. An execution whose function is configured with ExecutionTimeout=30 and whose handler parks in a 120 s wait must therefore be forced out of RUNNING into a NON-SUCCESS terminal status (TIMED_OUT, FAILED or STOPPED) at about the 30 s mark — well before the 120 s wait could complete naturally — and GetDurableExecution must report that status.
Emulator: GetDurableExecution reports Status 'SUCCEEDED' roughly 22 s after the execution started (StartTimestamp 14:59:54, EndTimestamp 15:00:16 in the replay), with a complete Result holding all three steps, and DurableConfig {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 30}. Two things are wrong at once: the handler's 120 s wait did not hold the execution at all, and the 30 s ExecutionTimeout never fired — no non-success terminal status is ever produced.
Why: a client that bounds a stuck workflow with ExecutionTimeout gets a spurious SUCCEEDED with a fabricated complete result instead of TIMED_OUT, so a run that should be abandoned and retried is recorded as done and its output is trusted.
Fix: the durable-execution state machine and its timeout driver in the lambda crate's durable-execution state — the execution-level timeout must be armed from DurableConfig.ExecutionTimeout, and a handler wait must suspend the execution rather than resolve immediately.
Traces: lambda.durable-execution-checkpoint-ttl-bound

=== Cause 2 of 4: PauseDurableExecution refuses an execution parked in a wait as terminal ===
AWS: Smithy: PauseDurableExecution (POST /2025-12-01/durable-executions/{DurableExecutionArn}/pause, success code 202, @idempotent) models ResourceConflictException (client, httpError 409). That refusal is correct ONLY when the execution has genuinely reached a terminal status. An execution parked in a wait — GetDurableExecutionHistory holds a WaitStarted event and an InvocationCompleted event with a later EventId — is still RUNNING, so Pause must answer 202 and drive it PAUSING then PAUSED, and GetDurableExecution must then serve PauseDetails with required ExecutionTimeoutPaused true and Reason echoing the request's Reason (PauseDetails.Reason is only present when IncludeExecutionData is true).
Emulator: PauseDurableExecution answers 409 ResourceConflictException with message "Durable Execution is in a terminal state and cannot be paused." The message's fixed text is right for a genuinely terminal execution; the defect is that the execution is terminal at all — the emulator has already run the execution to completion while its wait was supposed to be holding it, so the whole pause/resume surface is unreachable for any waiting execution.
Why: pause/resume is the documented way to hold a durable workflow while a downstream dependency is degraded; a client gets a 409 for an execution AWS reports as RUNNING, and never obtains PauseDetails at all.
Fix: the wait/suspend path of the durable-execution state machine (the same component as Cause 1) plus the PauseDurableExecution handler's status gate.
Traces: lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed, lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason

=== Cause 3 of 4: an execution resumed by ResumeDurableExecution never leaves RUNNING ===
AWS: Smithy: ResumeDurableExecution (POST /2025-12-01/durable-executions/{DurableExecutionArn}/resume, 202, @idempotent) takes ClientToken (@idempotencyToken, @length min 1 max 64, pattern ^[\x21-\x7E]+$). A PAUSED execution resumed with a 64-character token continues from its checkpoint and reaches SUCCEEDED; GetDurableExecution then serves Result equal to the handler's output, and GetDurableExecutionHistory holds exactly one ExecutionResumed event even when the same token is submitted twice. Beyond the 64-character limit the call must be refused ValidationException "1 validation error detected: Value '<token>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64" — fixed text, with the rejected token value taken from the request and the limit from the model — and the execution must stay PAUSED.
Emulator: after two ResumeDurableExecution calls carrying the same 64-character ClientToken, GetDurableExecution keeps reporting Status 'RUNNING' for the entire 240 s poll (last read also shows ExpectedExecutionTimeoutTimestamp 15 minutes out), so the execution never terminates and the check never reaches its over-length-token refusal assertion.
Why: a resumed workflow never finishes and never produces a Result, so any client waiting on a resumed durable execution hangs until its own timeout.
Fix: the resume path of the durable-execution state machine — resuming must re-drive the suspended step to completion. The open issue 20261229T120000Z-lambda-2-causes-remain-a-resumed-durable-execution-never-leaves-running-and-a-provisioned-concurrency-invoke-never-answers.md names the same symptom but the replay report does not list this check as OWNED by it, so this check is not carried by that issue.
Traces: lambda.resume-durable-execution-client-token-past-64-chars-rejected

=== Cause 4 of 4: ClientContext is never validated on Invoke or InvokeWithResponseStream ===
AWS: Smithy: Invoke (POST /2015-03-31/functions/{FunctionName}/invocations) and InvokeWithResponseStream (POST /2021-11-15/functions/{FunctionName}/response-streaming-invocations) both bind ClientContext to the X-Amz-Client-Context header and both model InvalidRequestContentException (client, httpError 400). A ClientContext that is not valid base64, or that is base64 of something that is not a JSON object, is refused 400 InvalidRequestContentException with the message "Client context must be a valid Base64-encoded JSON object." — entirely fixed text, no variable parts — and the handler is never entered, so the function's log group records nothing for that request and the execution environment's invocation counter does not advance.
Emulator: neither operation validates the header. Invoke with ClientContext="not base64!!" and with base64 of "not json" answers HTTP 200 carrying x-amz-function-error: Unhandled and x-amz-executed-version: $LATEST — i.e. the request was dispatched and the HANDLER failed on the malformed context instead of the request being refused. InvokeWithResponseStream with base64 of plain text answers HTTP 200 with StatusCode 200 and a full application/vnd.amazon.eventstream EventStream. No 400, no error code, no message.
Why: a client that relies on the refusal to detect a malformed mobile/client context sees a successful invoke with a function error, charges an invocation, pollutes the function's logs with a request AWS would never have delivered, and cannot distinguish a bad request from a bad handler.
Fix: request validation in the Invoke and InvokeWithResponseStream handlers — decode and JSON-parse X-Amz-Client-Context before dispatch and emit InvalidRequestContentException.
Traces: lambda.python-invalid-client-context-rejected-before-the-handler-runs, lambda.stream-invalid-client-context-rejected

## Evidence
Cause 1 — lambda.durable-execution-checkpoint-ttl-bound:
  Expected: GetDurableExecution Status in (FAILED, STOPPED, TIMED_OUT) within ~15-100 s of start, forced by the function's 30 s DurableConfig.ExecutionTimeout, for an execution whose handler waits 120 s.
  Actual:   AssertionError: expected the execution to be forced into a non-success terminal state by its own TTL, got {... 'Status': 'SUCCEEDED', 'Result': '{"r1": {...}, "r2": {...}, "r3": {...}}', 'StartTimestamp': 2027-01-02 14:59:54.462, 'EndTimestamp': 2027-01-02 15:00:16.300, 'DurableConfig': {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 30}}

Cause 2 — lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed and lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason:
  Expected: PauseDurableExecution on an execution whose history already holds WaitStarted and a later InvocationCompleted answers 202; status settles PAUSED; PauseDetails.ExecutionTimeoutPaused is true and PauseDetails.Reason echoes the request Reason.
  Actual:   botocore.errorfactory.ResourceConflictException: An error occurred (ResourceConflictException) when calling the PauseDurableExecution operation: Durable Execution is in a terminal state and cannot be paused.

Cause 3 — lambda.resume-durable-execution-client-token-past-64-chars-rejected:
  Expected: after ResumeDurableExecution with a 64-character ClientToken (sent twice), the execution leaves RUNNING and reads SUCCEEDED with Result {"ticket": "<ticket>"} and exactly one ExecutionResumed history event.
  Actual:   AssertionError: gave up waiting for the resumed execution to finish; last read {... 'Status': 'RUNNING', 'Version': '$LATEST', 'DurableConfig': {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 900}, 'ExpectedExecutionTimeoutTimestamp': ...} — RUNNING for the whole 240 s poll.

Cause 4 — lambda.python-invalid-client-context-rejected-before-the-handler-runs:
  Expected: 400 InvalidRequestContentException, message "Client context must be a valid Base64-encoded JSON object.", handler not run.
  Actual:   AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 200, 'HTTPHeaders': {'x-amz-function-error': 'Unhandled', 'x-amz-executed-version': '$LATEST', ...}}, 'StatusCode': 200, 'FunctionError': 'Unhandled', 'ExecutedVersion': '$LATEST'}
Cause 4 — lambda.stream-invalid-client-context-rejected:
  Expected: 400 InvalidRequestContentException with the same message for InvokeWithResponseStream.
  Actual:   AssertionError: the request was expected to be refused, but it returned {... 'HTTPStatusCode': 200, 'StatusCode': 200, 'ResponseStreamContentType': 'application/vnd.amazon.eventstream', 'EventStream': <botocore.eventstream.EventStream object>}

## Steps to Reproduce
Cause 1: CreateFunction a durable-enabled function with DurableConfig {ExecutionTimeout: 30, RetentionPeriodInDays: 1}; PublishVersion; Invoke it with InvocationType=Event, a DurableExecutionName and a payload that makes the handler wait 120 s; poll GetDurableExecution. Observe SUCCEEDED in ~22 s instead of a non-success terminal status at ~30 s.
Cause 2: start a durable execution that parks in a wait, poll GetDurableExecutionHistory until it holds WaitStarted followed by InvocationCompleted, then call PauseDurableExecution with a Reason. Observe 409 ResourceConflictException 'Durable Execution is in a terminal state and cannot be paused.'
Cause 3: start a durable execution, wait for RUNNING, PauseDurableExecution, wait for PAUSED, then call ResumeDurableExecution twice with the same 64-character ClientToken and poll GetDurableExecution. Observe Status stays RUNNING indefinitely.
Cause 4: create any function, then call Invoke with ClientContext='not base64!!' and with base64('not json'), and InvokeWithResponseStream with base64('plain text, not an object'). Observe HTTP 200 in all three cases instead of 400 InvalidRequestContentException 'Client context must be a valid Base64-encoded JSON object.'
