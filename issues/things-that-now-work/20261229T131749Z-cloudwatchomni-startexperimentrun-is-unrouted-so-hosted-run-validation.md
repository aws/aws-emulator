Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found cloudwatchomni-start-experiment-run-refuses-a-hosted-run-of-a-custom-target
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|StartExperimentRun|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|StartExperimentRun|4xx->4xx|$.message
Issue-Key: cloudwatchomni|StartExperimentRun|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# cloudwatchomni StartExperimentRun is unrouted, so hosted-run validation and not-found errors never reach the client

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExperimentRun

## Description
TWO causes in the cloudwatchomni emulator, both grounded in replayed wire fixture steps. Both have the SAME underlying fault: the operation StartExperimentRun is not bound in the cloudwatchomni request dispatcher, so every StartExperimentRun request — valid or invalid — is answered by the generic unknown-operation fallback instead of the operation's own validation and lookup. A fixer must close BOTH causes (each is a different modeled error the operation owes a caller) before submitting.

Cause 1 of 2 — a hosted run started against an experiment whose target is a custom target must be refused with ValidationException (400), not with an unknown-operation 404.
AWS: Smithy (com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend): StartExperimentRun is documented "Starts a hosted run of an experiment. The service runs the dataset's cases against the given version of the experiment's target with an Amazon Bedrock AgentCore batch evaluation..."; its input member `target` targets the union TargetConfig {agentCoreRuntime | httpsEndpoint | custom}, documented "The version of the experiment's target that a run tests. The member must match the experiment's target definition." StartExperimentRun models ValidationException (errorKind client, httpError 400). The recorded response for a hosted run whose experiment's target is `custom` is HTTP 400 with __type 'com.amazon.cloudwatchomnifrontend#ValidationException' and message 'HOSTED_TARGET_UNSUPPORTED: hosted runs need an experiment whose target is agentCoreRuntime, not custom'. In that message the fixed text is 'HOSTED_TARGET_UNSUPPORTED: hosted runs need an experiment whose target is agentCoreRuntime, not ' and the only variable part is the trailing TargetConfig member name of the experiment under test ('custom' in this recording), taken from the experiment in the emulator's state — not a literal to be hard-coded.
Emulator: answers HTTP 404 with __type 'UnknownOperationError' and message 'operation not found: StartExperimentRun'.
Why: a client that legitimately cannot start a hosted run on a custom-target experiment is told the API does not exist. SDK error handling never sees ValidationException, so retry/branching on a modeled client error is impossible and the misconfiguration (a custom target) is never surfaced; the 404 also reads as a wrong-endpoint/wrong-region problem.
Fix: the cloudwatchomni operation dispatcher (bind StartExperimentRun) plus a StartExperimentRun handler and its input validation, which must compare the request's TargetConfig member against the stored experiment's target definition and raise ValidationException with the HOSTED_TARGET_UNSUPPORTED errorCode/message before doing any work.
Traces: cloudwatchomni-start-experiment-run-refuses-a-hosted-run-of-a-custom-target#task#5, #task#6, #task#7, #task#8, and cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found#task#5.

Cause 2 of 2 — StartExperimentRun against an experiment that does not exist (here, one that was deleted) must be refused with ResourceNotFoundException, naming the experiment.
AWS: Smithy: StartExperimentRun models ResourceNotFoundException (errorKind client, httpError 404), documented "The specified resource does not exist." with members message (required), resourceType, resourceId, errorCode. Input member `experimentId` is required, @length 30 and @pattern ^exp-[0-9A-Z]{26}$. The recorded response is HTTP 404 with __type 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException' and message 'Experiment not found: exp-51N1DHTXGD9BJ9XPRG4FT7WXK8'. Fixed text: 'Experiment not found: '; the variable part is the experimentId from the request (the id in the recording is one run's value, not part of the template).
Emulator: the status happens to be 404, but the body is the dispatcher's fallback: __type 'UnknownOperationError', message 'operation not found: StartExperimentRun'. The error code and message are both wrong, so a client matching on ResourceNotFoundException does not match at all.
Why: a caller cannot distinguish "this experiment is gone" from "this API is not served". Code that creates-or-reuses an experiment, or that treats ResourceNotFoundException as the signal to re-create a deleted experiment, takes the wrong branch and fails hard.
Fix: same component — once StartExperimentRun is bound in the dispatcher, the handler must look the experimentId up in the experiment state and raise ResourceNotFoundException with the 'Experiment not found: <experimentId>' message when it is absent or deleted.
Traces: cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found#task#7, #task#8.

NOTE ON RELATED OPEN ISSUES: 20261220T095203Z-cloudwatchomni-putexperimentrunresults-is-still-unrouted-unknownoperationerror-and-domain.md records the same unrouted symptom for PutExperimentRunResults (now routed — this replay exercises it successfully) and does not carry StartExperimentRun or either of these replay keys, so it does not cover these causes. The CreateIntegration and ListExperimentRuns stub issues cover different operations.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (428 steps, 379 passed, 49 mismatched).

[mismatch] cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found#task#5 (StartExperimentRun)
  status: expected 400, got 404
  $.__type: expected 'com.amazon.cloudwatchomnifrontend#ValidationException', got 'UnknownOperationError'
  $.message: expected 'HOSTED_TARGET_UNSUPPORTED: hosted runs need an experiment whose target is agentCoreRuntime, not custom', got 'operation not found: StartExperimentRun'
  Same cluster (4 more steps): cloudwatchomni-start-experiment-run-refuses-a-hosted-run-of-a-custom-target#task#5, #task#6, #task#7, #task#8

[mismatch] cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found#task#7 (StartExperimentRun)
  status 404 == 404, but:
  $.__type: expected 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException', got 'UnknownOperationError'
  $.message: expected 'Experiment not found: exp-51N1DHTXGD9BJ9XPRG4FT7WXK8', got 'operation not found: StartExperimentRun'
  Same cluster: cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found#task#8

The identical fallback body on both an input-validation case and a lookup case shows nothing operation-specific runs: the request never reaches a StartExperimentRun handler. Every other operation in these fixtures (CreateExperiment, PutExperimentRunResults, GetExperimentRun, StopExperimentRun, CompleteExperimentRun) is routed and answers, so this is a missing binding for one operation, not a dead service.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture cloudwatchomni-start-experiment-run-refuses-a-hosted-run-of-a-custom-target, steps task#5..task#8: create an experiment whose target is a custom target, then call StartExperimentRun with a matching custom TargetConfig, required evaluators and dataset. Expect HTTP 400 / ValidationException with message 'HOSTED_TARGET_UNSUPPORTED: hosted runs need an experiment whose target is agentCoreRuntime, not <target member>'; observe HTTP 404 / UnknownOperationError 'operation not found: StartExperimentRun'.
3. Replay fixture cloudwatchomni-start-experiment-run-on-a-deleted-experiment-is-not-found, steps task#5, task#7 and task#8: create an experiment, delete it, then call StartExperimentRun with its experimentId. Expect HTTP 404 / ResourceNotFoundException with message 'Experiment not found: <experimentId>'; observe the UnknownOperationError fallback body instead.
4. Confirm the fix by re-replaying both fixtures end to end.
