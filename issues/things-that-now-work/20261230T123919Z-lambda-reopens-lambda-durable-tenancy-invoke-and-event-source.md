Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-async-only-version-refuses-sync-invoke-rejected lambda.durable-sync-invoke-over-execution-limit-rejected lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected lambda.sqs-mapping-onto-tenant-isolated-function-rejected lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-async-only-version-refuses-sync-invoke-rejected|run#28|AssertionError|assert got == _REFUSAL, f"a synchronous invoke of the long version was answered {got!r}"
Issue-Key: lambda.durable-sync-invoke-over-execution-limit-rejected|run#21|AssertionError|assert got == (
Issue-Key: lambda|Invoke|ModeNotSupportedException
Issue-Key: lambda.sqs-mapping-onto-tenant-isolated-function-rejected|run#32|AssertionError|assert got == (
Issue-Key: lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected|run#21|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 756253f05f9cbfa1c7431ba799c70627ab479ad6

# REOPENS lambda durable/tenancy invoke and event-source-mapping guards: the new refusals use the wrong error class, the wrong bound and the emulator's own wording (3 causes)

> _Note: this issue was identified against the code base at commit `756253f05f9cbfa1c7431ba799c70627ab479ad6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
REOPENS 20261229T142911Z-lambda-7-causes-durable-execution-listing-and-async.md: its fix left the call refused.

That issue's Cause 1 (the invocation-mode guard in the Invoke handler for durable versions) and its Cause 7 (the target-function tenancy guard in the Create/UpdateEventSourceMapping handlers) now DO refuse — but each refusal is the emulator's own, not AWS's, and the invoke guard refuses one call AWS accepts. Three net-new root causes follow, each with its own failing check ids.

Cause 1 of 3: the durable synchronous-invoke guard answers the wrong modelled error class with the emulator's own message.
AWS: Smithy: Invoke declares both InvalidParameterValueException (client, httpError 400) and ModeNotSupportedException (client, httpError 400). For a durable function whose DurableConfig.ExecutionTimeout exceeds 30 minutes, a RequestResponse Invoke is refused 400 InvalidParameterValueException with the message "You cannot synchronously invoke a durable function with an executionTimeout greater than 30 minutes." — that text is entirely FIXED: it names no function, no ARN and no number, so there is no variable part to fill from the request or from state. No durable execution is started by the refused call.
Emulator: 400 ModeNotSupportedException with the message "You cannot invoke <function ARN> synchronously: its durable execution timeout of <N> seconds is greater than the 900 seconds a single invocation may run. Invoke it with InvocationType Event." — a different error class, and a message that is the emulator's own sentence and additionally interpolates the function ARN and the configured timeout, neither of which appears in AWS's text.
Why: a client that catches InvalidParameterValueException (or matches on AWS's sentence) to fall back to an Event/durable start never catches this refusal; botocore raises a ModeNotSupportedException the caller's handler does not cover, so the fallback path is dead here and live on AWS.
Fix: the durable invocation-mode precondition in the Invoke handler — raise the modelled InvalidParameterValueException with AWS's fixed sentence instead of a ModeNotSupportedException carrying emulator-authored text.
Traces: lambda.durable-async-only-version-refuses-sync-invoke-rejected (ExecutionTimeout 3600 s on a published version), lambda.durable-sync-invoke-over-execution-limit-rejected (ExecutionTimeout 1801 s).

Cause 2 of 3: the same guard is bounded by the 900-second single-invocation limit instead of the 30-minute synchronous durable cap, so it refuses an Invoke AWS accepts.
AWS: the bound on a SYNCHRONOUS durable invocation is an ExecutionTimeout of 30 minutes INCLUSIVE — 1800 s is accepted and runs (Invoke answers 200 with no FunctionError and the handler's payload), 1801 s and above are refused per Cause 1. Lowering an over-cap function's ExecutionTimeout back to 1800 s makes the very same call, with the same DurableExecutionName, run and return its result. The 900-second figure is the limit on a single invocation's duration and is not the gate on this request.
Emulator: a RequestResponse Invoke of a durable function configured with ExecutionTimeout 1800 s is refused outright — the guard compares the durable execution timeout against 900 seconds, so everything above 900 s is rejected and the whole 900 s < ExecutionTimeout <= 1800 s range, which AWS serves, is unreachable. The check errors out on the unhandled refusal of its positive control.
Why: this turns a legal, working synchronous invocation into a client error — strictly worse than the missing guard this replaced. No durable function with an execution timeout between 15 and 30 minutes can be invoked synchronously at all, so the accept-then-refuse-then-accept progression a caller relies on after lowering the timeout can never be observed.
Fix: the same precondition in the Invoke handler — gate on the durable ExecutionTimeout exceeding the 30-minute synchronous cap (inclusive at the cap), not on the 900-second per-invocation limit.
Traces: lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected.

Cause 3 of 3: the event-source-mapping tenancy refusal carries the emulator's own message instead of AWS's.
AWS: Smithy: CreateEventSourceMapping and UpdateEventSourceMapping both declare InvalidParameterValueException (client, httpError 400) and neither declares ModeNotSupportedException. A mapping naming a function whose TenancyConfig.TenantIsolationMode is PER_TENANT — created against it, or retargeted onto it by UpdateEventSourceMapping — is refused 400 InvalidParameterValueException with the message "Event source is not supported for functions enabled with tenancy configuration." That text is entirely FIXED: it names neither the function nor the isolation mode, so nothing in it comes from the request or from state. Nothing is created and an existing mapping keeps its previous FunctionArn.
Emulator: the status (400) and the error code (InvalidParameterValueException) are right, but the message is "Event source mapping is not supported for function <function name>, which is enabled with tenancy configuration TenantIsolationMode PER_TENANT." — the emulator's own sentence, with the function name and the isolation mode interpolated into text AWS keeps fixed.
Why: a client or test that asserts on the refusal message (the only thing distinguishing this InvalidParameterValueException from the many others the operation declares) fails here and passes on AWS, and the reverse.
Fix: the target-function tenancy guard in the Create/UpdateEventSourceMapping handlers — emit AWS's fixed sentence, with no interpolated function name or tenancy mode.
Traces: lambda.sqs-mapping-onto-tenant-isolated-function-rejected (CreateEventSourceMapping), lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected (UpdateEventSourceMapping).

## Evidence
Cause 1 — lambda.durable-async-only-version-refuses-sync-invoke-rejected: expected ('InvalidParameterValueException', 'You cannot synchronously invoke a durable function with an executionTimeout greater than 30 minutes.'); got ('ModeNotSupportedException', 'You cannot invoke arn:aws:lambda:us-west-2:000000000000:function:<fn>:1 synchronously: its durable execution timeout of 3600 seconds is greater than the 900 seconds a single invocation may run. Invoke it with InvocationType Event.').
Cause 1 — lambda.durable-sync-invoke-over-execution-limit-rejected: same expectation; got ('ModeNotSupportedException', '... its durable execution timeout of 1801 seconds is greater than the 900 seconds a single invocation may run. ...'). (The ARN, function name and the 3600/1801 values are this run's values filling the emulator's template; the requirement is the error class and AWS's fixed sentence.)
Cause 2 — lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected: the check's positive control, a RequestResponse Invoke of a durable function at ExecutionTimeout 1800 s, must answer StatusCode 200 with the handler payload {"order": "control-order", "accepted": true}; instead botocore raised botocore.errorfactory.ModeNotSupportedException: An error occurred (ModeNotSupportedException) when calling the Invoke operation: You cannot invoke arn:aws:lambda:us-west-2:000000000000:function:<fn> synchronously: its durable execution timeout of 1800 seconds is greater than the 900 seconds a single invocation may run. Invoke it with InvocationType Event.
Cause 3 — lambda.sqs-mapping-onto-tenant-isolated-function-rejected and lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected: expected ('InvalidParameterValueException', 'Event source is not supported for functions enabled with tenancy configuration.'); got ('InvalidParameterValueException', 'Event source mapping is not supported for function <fn>, which is enabled with tenancy configuration TenantIsolationMode PER_TENANT.') from both CreateEventSourceMapping and UpdateEventSourceMapping.

## Steps to Reproduce
Cause 1: create a durable function (DurableConfig with ExecutionTimeout 3600, or 1801), wait for Active, then POST /2015-03-31/functions/{name}/invocations with InvocationType RequestResponse and an X-Amz-Durable-Execution-Name header. Expect 400 InvalidParameterValueException with "You cannot synchronously invoke a durable function with an executionTimeout greater than 30 minutes."; observe 400 ModeNotSupportedException with the emulator's ARN-and-900-seconds sentence. Confirm no durable execution was started for that name.
Cause 2: create the same durable function with DurableConfig.ExecutionTimeout = 1800 and invoke it synchronously — expect 200 and the handler's payload, observe the ModeNotSupportedException refusal. Then raise the timeout to 1801 (refused, per cause 1), and lower it back to 1800 and replay the same synchronous invoke with the same execution name — on AWS it runs and returns its result.
Cause 3: create a function with TenancyConfig {"TenantIsolationMode": "PER_TENANT"} plus a plain twin, and an SQS queue. (a) POST /2015-03-31/event-source-mappings naming the PER_TENANT function; (b) create the mapping against the plain twin, then PUT /2015-03-31/event-source-mappings/{UUID} with FunctionName set to the PER_TENANT function. Both must answer 400 InvalidParameterValueException with "Event source is not supported for functions enabled with tenancy configuration."; observe the emulator's interpolated message instead. Check that no mapping is listed on the isolated function and that the moved mapping still names its original FunctionArn.
