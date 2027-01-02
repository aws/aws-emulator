Issue-Source: trace-sweep-divergence
Issue-Trace: config-service-linked-recorder-direct-caller-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-service-linked-recorder-direct-caller-refused service-linked-recorder-delete-principal-charset
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|PutServiceLinkedConfigurationRecorder|4xx->2xx|$.Message
Issue-Key: config|PutServiceLinkedConfigurationRecorder|4xx->2xx|$.__type
Issue-Key: config|PutServiceLinkedConfigurationRecorder|4xx->2xx|status
Issue-Key: config|DescribeConfigurationRecorders|4xx->2xx|$.__type
Issue-Key: config|DescribeConfigurationRecorders|4xx->2xx|$.message
Issue-Key: config|DescribeConfigurationRecorders|4xx->2xx|status
Issue-Key: config|DeleteServiceLinkedConfigurationRecorder|4xx->2xx|$.Message
Issue-Key: config|DeleteServiceLinkedConfigurationRecorder|4xx->2xx|$.__type
Issue-Key: config|DeleteServiceLinkedConfigurationRecorder|4xx->2xx|status
Issue-Key: config|DeleteServiceLinkedConfigurationRecorder|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 91c8fad5731a2c36c81e1582f504c9613ee42ea5

# config: service-linked configuration recorder calls are served instead of refused

> _Note: this issue was identified against the code base at commit `91c8fad5731a2c36c81e1582f504c9613ee42ea5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutServiceLinkedConfigurationRecorder

## Description
The emulator's service-linked configuration recorder surface (PutServiceLinkedConfigurationRecorder, DeleteServiceLinkedConfigurationRecorder and the ServicePrincipal-filtered DescribeConfigurationRecorders) answers success, or its own invented refusal, where AWS Config refuses. 4 net-new causes, all on service `config`.

Cause 1 of 4: PutServiceLinkedConfigurationRecorder from a direct (non-service) caller is accepted.
AWS: a service-linked configuration recorder may only be created by the AWS service that owns it; a direct API caller is refused 400 with error code `AccessDeniedException` and the message `The service-linked configuration recorder can only be managed by an authorized AWS service.` That sentence is fixed text with no variable parts. Smithy: PutServiceLinkedConfigurationRecorder input ServicePrincipal (required, @length 1..128, @pattern ^[\w+=,.@-]+$); the model's bound errors are ConflictException / InsufficientPermissionsException / LimitExceededException / ValidationException, so the AccessDeniedException classification itself is recorded behavior only (status and code taken from the recorded response).
Emulator: answers 200 with a recorder body; no `__type` and no `Message` member at all.
Why: a client that relies on AWS's authorization boundary sees the call succeed, so it believes it has created a service-linked recorder that AWS would never have let it own. Any later code path that assumes the recorder is service-managed (it cannot be stopped or deleted by the caller) is then exercised against state AWS cannot reach, and a negative test of the authorization boundary passes against the emulator and fails against AWS.
Fix: the PutServiceLinkedConfigurationRecorder handler — it needs the caller-identity gate that refuses a non-service principal before any state is written.
Traces: config-service-linked-recorder-direct-caller-refused#task#1.

Cause 2 of 4: DescribeConfigurationRecorders for an unknown ServicePrincipal answers an empty success instead of NoSuchConfigurationRecorderException.
AWS: when DescribeConfigurationRecorders is filtered by a ServicePrincipal for which no service-linked recorder exists, AWS refuses 400 with error code `NoSuchConfigurationRecorderException` and the message `The service principal of the configuration recorder you entered cannot be found. Verify the configuration recorder service principal, and try again.` — fixed text, no variable parts. Smithy: DescribeConfigurationRecorders input member ServicePrincipal (@length 1..128, @pattern ^[\w+=,.@-]+$); error NoSuchConfigurationRecorderException is bound to the operation, httpError 400.
Emulator: answers 200 (presumably with an empty ConfigurationRecorders list); no `__type`, no `message`.
Why: a lookup miss is indistinguishable from a successful read of nothing, so a client that branches on the modeled NoSuchConfigurationRecorderException never takes its not-found branch and treats an absent recorder as present-but-empty.
Fix: the DescribeConfigurationRecorders handler's ServicePrincipal filter path — an unmatched principal must raise NoSuchConfigurationRecorderException rather than fall through to the empty-list result.
Traces: config-service-linked-recorder-direct-caller-refused#task#2.

Cause 3 of 4: DeleteServiceLinkedConfigurationRecorder from a direct caller is accepted.
AWS: deletion of a service-linked configuration recorder is likewise reserved to the owning AWS service; a direct caller is refused 400 with error code `AccessDeniedException` and the same fixed message `The service-linked configuration recorder can only be managed by an authorized AWS service.` Smithy: DeleteServiceLinkedConfigurationRecorder takes ServicePrincipal / Arn and binds ConflictException / NoSuchConfigurationRecorderException / ValidationException, so the AccessDeniedException classification is recorded behavior only.
Emulator: answers 200 with a delete result; no `__type`, no `Message`.
Why: a client can delete a recorder AWS would protect, so recording state the emulator reports as service-managed can be torn down by an unauthorized caller — the emulator's authorization model is strictly weaker than AWS's, and the refusal a client must handle never arrives.
Fix: the DeleteServiceLinkedConfigurationRecorder handler — same caller-identity gate, applied before the recorder is removed from state.
Traces: config-service-linked-recorder-direct-caller-refused#task#3.

Cause 4 of 4: DeleteServiceLinkedConfigurationRecorder invents an "invalid service principal" refusal for a pattern-valid principal.
AWS: the ServicePrincipal member is constrained only by @length 1..128 and @pattern ^[\w+=,.@-]+$ (Smithy: ServicePrincipal). A principal string that satisfies that pattern but names no service-linked recorder is a lookup miss, and AWS answers 400 `NoSuchConfigurationRecorderException` with the message `The service principal of the configuration recorder you entered cannot be found. Verify the configuration recorder service principal, and try again.` — fixed text, no variable parts, and in particular the rejected principal is NOT echoed.
Emulator: answers 400 but with the message `The ServicePrincipal '<servicePrincipal>' provided in the request is not a valid service principal for a service-linked configuration recorder.` — an extra well-known-principal allow-list the model does not state, rendered as a message AWS never writes, with the request's ServicePrincipal interpolated into it.
Why: the client sees a charset/validity complaint about a principal that is in fact syntactically valid, instead of the not-found verdict, so error-code-driven retry or provisioning logic branches the wrong way and the emulator refuses legitimate principals merely because they are outside its hardcoded list.
Fix: the DeleteServiceLinkedConfigurationRecorder validation — drop the allow-list check for pattern-valid principals and let the state lookup produce NoSuchConfigurationRecorderException with AWS's fixed message.
Traces: service-linked-recorder-delete-principal-charset#task#3.

No open issue covers these: the existing config recorder issues (e.g. 20261208T013732Z-config-sqs-a-stopped-then-restarted-configuration-recorder--r4.md, 20261227T202354Z-config-a-cloudformation-deployed-configuration-recorder-that-reports.md) are about configuration-item production from ordinary recorders, not the service-linked recorder authorization surface.

## Evidence
Cause 1 — config-service-linked-recorder-direct-caller-refused#task#1, PutServiceLinkedConfigurationRecorder:
  expected status 400, got 200
  $.__type: expected 'AccessDeniedException', got None
  $.Message: expected 'The service-linked configuration recorder can only be managed by an authorized AWS service.', got None

Cause 2 — config-service-linked-recorder-direct-caller-refused#task#2, DescribeConfigurationRecorders:
  expected status 400, got 200
  $.__type: expected 'NoSuchConfigurationRecorderException', got None
  $.message: expected 'The service principal of the configuration recorder you entered cannot be found. Verify the configuration recorder service principal, and try again.', got None

Cause 3 — config-service-linked-recorder-direct-caller-refused#task#3, DeleteServiceLinkedConfigurationRecorder:
  expected status 400, got 200
  $.__type: expected 'AccessDeniedException', got None
  $.Message: expected 'The service-linked configuration recorder can only be managed by an authorized AWS service.', got None

Cause 4 — service-linked-recorder-delete-principal-charset#task#3, DeleteServiceLinkedConfigurationRecorder (status 400 both sides):
  $.message expected 'The service principal of the configuration recorder you entered cannot be found. Verify the configuration recorder service principal, and try again.'
  $.message actual   "The ServicePrincipal '<principal from the request>' provided in the request is not a valid service principal for a service-linked configuration recorder."
  (the recorded run's principal value is a per-run generated name and is not part of the requirement; the requirement is that AWS's message is fixed text that echoes nothing)

Model citations: Smithy PutServiceLinkedConfigurationRecorder / DeleteServiceLinkedConfigurationRecorder / DescribeConfigurationRecorders; ServicePrincipal @length 1..128 @pattern ^[\w+=,.@-]+$; NoSuchConfigurationRecorderException httpError 400 bound to DescribeConfigurationRecorders and DeleteServiceLinkedConfigurationRecorder.

## Steps to Reproduce
1. Replay fixture config-service-linked-recorder-direct-caller-refused against the emulator.
   - task#1: call PutServiceLinkedConfigurationRecorder with a ServicePrincipal as an ordinary (non-service) caller -> emulator 200, AWS 400 AccessDeniedException.
   - task#2: call DescribeConfigurationRecorders with that ServicePrincipal -> emulator 200, AWS 400 NoSuchConfigurationRecorderException.
   - task#3: call DeleteServiceLinkedConfigurationRecorder with that ServicePrincipal -> emulator 200, AWS 400 AccessDeniedException.
2. Replay fixture service-linked-recorder-delete-principal-charset, task#3: call DeleteServiceLinkedConfigurationRecorder with a ServicePrincipal that satisfies ^[\w+=,.@-]+$ but names no recorder -> emulator 400 with its own 'not a valid service principal' message, AWS 400 NoSuchConfigurationRecorderException with the fixed 'cannot be found. Verify the configuration recorder service principal, and try again.' message.
3. Compare status, $.__type and $.message/$.Message in each response.
