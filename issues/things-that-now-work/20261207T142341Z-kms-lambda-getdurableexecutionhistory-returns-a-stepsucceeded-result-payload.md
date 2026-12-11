Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__lambda.durable-execution-data-decrypts-for-a-caller-granted-kms-decrypt
Issue-Key: kms__lambda.durable-execution-data-decrypts-for-a-caller-granted-kms-decrypt|_untyped#25|KeyError|tag, value = node["t"], node["v"]
Issue-Commit: f55924eb9c9bcd8a9f6e745d70d17b0203c9512b

# kms__lambda: GetDurableExecutionHistory returns a StepSucceeded result payload that is not AWS's typed checkpoint value envelope

> _Note: this issue was identified against the code base at commit `f55924eb9c9bcd8a9f6e745d70d17b0203c9512b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecutionHistory

## Description
One net-new root cause in the durable-execution history read of a KMS-encrypted durable function. Open issue 20261128T011751Z-lambda-durable-execution-is-unusable-end-to-end.md describes neighbouring durable-history defects (wrong events for chained invokes, stops and callbacks) and open issue 20261204T062417Z-kms-lambda-3-causes-the-kms-refusal-texts.md describes the KMS refusal texts of the durable data read; neither carries this check or this cause — here the read succeeds and is decrypted correctly, but the step event's payload is encoded in the wrong form.

Cause 1 of 1: the StepSucceeded history event's Result.Payload is not the durable SDK's typed value envelope.
AWS: Smithy models StepSucceededDetails.Result as EventResult, whose Payload (OperationPayload, @length 0..6291456, @sensitive) is an opaque string — the model does not state its encoding, so this is recorded behavior only. The recording shows that for a durable execution the per-step checkpointed value is carried in the durable SDK's typed envelope: a JSON object {"t": <tag>, "v": <value>} where the tag names the value's type ("m" for a map, whose "v" is an object of member name to a nested typed envelope, "i" for an integer, "s" for a string). So a step that returned a map of an integer and a string is serialized as {"t":"m","v":{"<member>":{"t":"i","v":<int>},"<member>":{"t":"s","v":"<string>"}}}. The execution-level payloads are NOT typed: ExecutionStartedDetails.Input.Payload is the invoke payload as plain JSON and ExecutionSucceededDetails.Result.Payload is the handler's return value as plain JSON — both of those assertions pass against the emulator, so the divergence is confined to the step event.
Emulator: StepSucceededDetails.Result.Payload is a JSON object with no "t" member (the step's result serialized directly, untyped), so decoding it as a typed envelope raises KeyError: 't' at node["t"]. Status is 200 and the data is decrypted correctly; only the encoding of this one payload diverges.
Why: a client (including the published durable-execution SDK and any resume/audit tooling built on it) reads a step checkpoint by its type tag and dispatches on it. Against the emulator every such read fails with a missing-key error, and a client that instead tolerates the untyped form will mis-handle the real service, where "m"/"i"/"s"-tagged envelopes must be unwrapped. Nested values are also unrecoverable: without the tag there is no way to tell a map value from a scalar.
Fix: the encoding of the step checkpoint value on the write side (the value serialization in the durable SDK bundled into the Python runtime, which checkpoints the step result through SendDurableExecutionCheckpoint) and/or the history event serializer that fills StepSucceededDetails.Result.Payload in the GetDurableExecutionHistory handler (services/service-com-amazonaws-lambda-awsgirapiservice/src/ops/get_durable_execution_history.rs). Hypothesis: the emulator stores and returns the step result verbatim as the handler produced it, because no component applies the typed envelope.
Traces: kms__lambda.durable-execution-data-decrypts-for-a-caller-granted-kms-decrypt.

## Evidence
Check kms__lambda.durable-execution-data-decrypts-for-a-caller-granted-kms-decrypt, verdict error:

  File "check_kms__lambda_durable_execution_data_decrypts_for_a_caller_granted_kms_decrypt.py", line 332, in run
    assert _untyped(json.loads(step_payload)) == outcome
  File "...", line 89, in _untyped
    tag, value = node["t"], node["v"]
  KeyError: 't'

where step_payload = stepped[0]["StepSucceededDetails"]["Result"]["Payload"] from GetDurableExecutionHistory(IncludeExecutionData=True), and _untyped decodes {"t": tag, "v": value} with tags "m" (map), "i" (int) and "s" (string).

Expected (AWS, from the recording): the step payload parses to a typed envelope whose top level is {"t":"m","v":{...}} and whose leaves are {"t":"i","v":<int>} / {"t":"s","v":"<string>"}; unwrapping it yields exactly the map the durable step returned.
Actual (emulator): the step payload parses to an object carrying no "t" member, so the envelope is absent.
Passing in the same check (so not part of this cause): GetDurableExecution ExecutionDataIncluded=True, Status=SUCCEEDED, DurableConfig.KMSKeyArn, decrypted InputPayload and decrypted Result; and in the history ExecutionStartedDetails.Input.Payload (plain JSON equal to the invoke payload). The generated function name, key ARN, execution ARN and account/region in the recording are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Create a CMK and a durable Python Lambda function whose DurableConfig names that key, with a @durable_step that returns a map of an integer and a string (e.g. {"total": sum(numbers), "backwards": word[::-1]}) and a @durable_execution handler that calls context.step(...).
2. Invoke it durably and wait for Status SUCCEEDED.
3. As a caller granted lambda:GetDurableExecution/GetDurableExecutionHistory and kms:Decrypt on that key, call get_durable_execution_history(DurableExecutionArn=<arn>, IncludeExecutionData=True).
4. Take the single StepSucceeded event and json.loads(event["StepSucceededDetails"]["Result"]["Payload"]).
Observed: a plain object with no "t"/"v" members. Expected: the typed envelope {"t":"m","v":{"total":{"t":"i","v":<int>},"backwards":{"t":"s","v":"<string>"}}}.
Replay: kms__lambda.durable-execution-data-decrypts-for-a-caller-granted-kms-decrypt.
