Issue-Source: trace-sweep-divergence
Issue-Trace: iotjobsdata-command-execution-cloud-timeout-not-deletable
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotjobsdata-command-execution-cloud-timeout-not-deletable
Issue-Shape-Id: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Key: iot|GetCommandExecution|2xx->2xx|$.completedAt
Issue-Key: iot|GetCommandExecution|2xx->2xx|$.statusReason
Issue-Commit: 8ed3386dcf9d7de720509f71daaead22573dd44f

# GetCommandExecution on a cloud-side timed-out execution omits statusReason and invents a completedAt timestamp

> _Note: this issue was identified against the code base at commit `8ed3386dcf9d7de720509f71daaead22573dd44f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCommandExecution

## Description
One cause, observed at two polls of the same command execution in one fixture.

Cause 1 of 1: when the emulator times a command execution out on the CLOUD side (the targeted device never responded, so the execution reaches TIMED_OUT without any device-reported terminal update), the GetCommandExecution response it serves for that execution is wrong in two linked ways that both come from the same state transition: it carries no `statusReason` at all, and it carries a `completedAt` timestamp. Fixture iotjobsdata-command-execution-cloud-timeout-not-deletable, steps task#5 and task#8 (both GET /command-executions/{executionId}, HTTP 200 expected and 200 served, so the divergence is purely in the body).

AWS: Smithy (com.amazonaws.iot) GetCommandExecution -> GET /command-executions/{executionId}, output shape GetCommandExecutionResponse, success code 200. Its member `statusReason` targets com.amazonaws.iot#StatusReason, a structure whose `reasonCode` member is @required (@length 0..64, @pattern ^[A-Z0-9_-]+$) with optional `reasonDescription`; the member is documented "Your devices can use this parameter to provide additional context about the status of a command execution using a reason code and description." Its member `completedAt` targets DateType (timestamp) and is documented "The timestamp, when the command execution was completed." For a cloud-materialised timeout the recording is the authority on the exact values (recorded behavior only, since the model does not enumerate service-reserved reason codes): AWS populates `statusReason` with the service-reserved `reasonCode` `$NO_RESPONSE_FROM_DEVICE` — a fixed literal, not derived from the request, and note the leading `$` marks it as service-authored rather than a device-supplied code matching StatusReason.reasonCode's pattern — and leaves `reasonDescription` absent, because no device supplied one. AWS leaves `completedAt` ABSENT for this execution: the execution was never completed by the device, it expired, so there is no completion timestamp to report (`startedAt`/`lastUpdatedAt` carry the timing instead).

Emulator: the replayed response omits `statusReason` entirely ($.statusReason: missing — expected {"reasonCode": "$NO_RESPONSE_FROM_DEVICE", "reasonDescription": null}, got None) and emits `$.completedAt` as a populated epoch timestamp where AWS has no value at all ($.completedAt: type_mismatch — expected None, got a timestamp; the concrete number in the recording is a per-run clock value and is not itself the requirement — the requirement is that the member is absent). Both fields are wrong at every poll after the timeout fires, i.e. at task#5 and again at task#8.

Why: a client cannot tell WHY the execution is terminal. `status` alone does not distinguish a cloud-side expiry with no device response from a device-reported timeout, and the documented way to make that distinction is `statusReason.reasonCode` — fleet tooling that branches on `$NO_RESPONSE_FROM_DEVICE` (to re-target the command, mark the device unreachable, or suppress a retry) finds the field missing and falls through to its unknown-reason path. The invented `completedAt` compounds it: a client reading a completion timestamp concludes the device DID complete the command, computes a bogus execution duration from startedAt..completedAt, and will treat an expired execution as a finished one. SDKs that model completedAt as optional will hand back Some(t) where real AWS hands back None, so the "was this ever completed?" test inverts.

Fix: the command-execution timeout materialiser in the iot service's command-execution state (the transition that moves an execution to TIMED_OUT when no device response arrives before executionTimeoutSeconds) must record the service-reserved reason code `$NO_RESPONSE_FROM_DEVICE` on the execution and must NOT stamp a completion time; and GetCommandExecution's response serializer must emit the stored `statusReason` structure (reasonCode only, reasonDescription omitted when unset) and must omit `completedAt` whenever the execution has no device-reported completion. Device-reported terminal transitions are unaffected and must keep setting completedAt.

No open issue covers this. The nearest ones are jobs-data-plane timeout findings — 20261208T025511Z-iot-jobs-data-plane-updatejobexecution-event-propagation and 20261208T101427Z-iot-jobs-data-plane-updatejobexecution-wrong-behavior--r2, both about a clock-materialised TIMED_OUT not settling the job's retry/abort ROLLOUT — and they say nothing about the GetCommandExecution response body's statusReason/completedAt, so neither carries this replay key.

## Evidence
Fixture iotjobsdata-command-execution-cloud-timeout-not-deletable, step task#5 (cluster also covers task#8), operation GetCommandExecution, verdict mismatch.
Expected status 200, actual status 200 — body divergence only.
divergence_key: service=iot|GetCommandExecution|status=200->200|keys=$.completedAt,$.statusReason

  $.statusReason  expected {"reasonCode": "$NO_RESPONSE_FROM_DEVICE", "reasonDescription": null}
                  actual   <member absent>
  $.completedAt   expected <member absent>
                  actual   a populated epoch-second timestamp (1796823534 in this run; a per-run clock value, not a requirement)

Fixed vs variable parts of the expected values: `$NO_RESPONSE_FROM_DEVICE` is FIXED service-authored text (not taken from the request or from emulator state); `reasonDescription` is absent because no device supplied one; `completedAt` must be absent, so there is no value to template.

Model references used: smithy_query operation=GetCommandExecution (input executionId @httpLabel @required, targetArn @httpQuery @required, includeResult @httpQuery; output includes status:CommandExecutionStatus enum [CREATED, IN_PROGRESS, SUCCEEDED, FAILED, REJECTED, TIMED_OUT], statusReason:StatusReason, createdAt/lastUpdatedAt/startedAt/completedAt:DateType; errors InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 400, ValidationException 400); smithy_query shape=StatusReason (reasonCode @required @length 0..64 @pattern ^[A-Z0-9_-]+$, reasonDescription @length 0..1024); smithy_query doc=GetCommandExecutionResponse member completedAt/statusReason.

## Steps to Reproduce
1. Replay fixture iotjobsdata-command-execution-cloud-timeout-not-deletable against the emulator (replay_wire_corpus).
2. The fixture creates a command execution against a target that never responds and lets the execution exceed its executionTimeoutSeconds so the CLOUD materialises the timeout (no device-reported terminal update).
3. At step task#5, GET /command-executions/{executionId}?targetArn=<target> (GetCommandExecution). The emulator answers 200 but the JSON body has no `statusReason` member and has a populated `completedAt`.
4. Poll again at step task#8: the same two fields are still wrong, confirming it is the stored execution state and not a transient.
5. Expected: `statusReason` present as {"reasonCode": "$NO_RESPONSE_FROM_DEVICE"} with `reasonDescription` omitted, and `completedAt` omitted entirely.
