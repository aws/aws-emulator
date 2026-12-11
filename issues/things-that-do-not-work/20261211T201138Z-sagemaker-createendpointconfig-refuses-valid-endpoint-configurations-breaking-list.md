Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-endpoint-config-listing-by-name
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-endpoint-config-listing-by-name sagemaker-endpoint-model-and-config-ops-reject-invalid-input
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateEndpointConfig|2xx->4xx|$.EndpointConfigArn
Issue-Key: sagemaker|CreateEndpointConfig|2xx->4xx|status
Issue-Key: sagemaker|ListEndpointConfigs|2xx->2xx|$.EndpointConfigs[*]
Issue-Key: sagemaker|ListEndpointConfigs|2xx->2xx|$.EndpointConfigs[*].EndpointConfigArn
Issue-Key: sagemaker|ListEndpointConfigs|2xx->2xx|$.EndpointConfigs[*].EndpointConfigName
Issue-Key: sagemaker|DeleteEndpointConfig|2xx->4xx|$
Issue-Key: sagemaker|DeleteEndpointConfig|2xx->4xx|status
Issue-Key: sagemaker|CreateEndpointConfig|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7e67b7ac2fa5b6f453c5fb5adb482c63b01b4263

# SageMaker CreateEndpointConfig refuses valid endpoint configurations, breaking list and delete

> _Note: this issue was identified against the code base at commit `7e67b7ac2fa5b6f453c5fb5adb482c63b01b4263`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpointConfig

## Description
5 net-new causes under the `sagemaker` service heading, all rooted in CreateEndpointConfig's input validation: a ProductionVariants list AWS accepts is refused 400, so the configuration never enters state and every later read/delete of it diverges too; and when a refusal IS correct, the emulator picks the wrong rule and so the wrong message.

Cause 1 of 5 — CreateEndpointConfig refuses a configuration AWS creates (fixture sagemaker-endpoint-config-listing-by-name, step task#4).
AWS:      Smithy: CreateEndpointConfig takes EndpointConfigName (@required, @length 0..63, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) and ProductionVariants (@required, @length 1..10); its only modeled error is ResourceLimitExceeded (400). A well-formed variant list naming an existing model is accepted with HTTP 200 and output EndpointConfigArn (@required, pattern ^arn:aws[a-z\-]*:sagemaker:<region>:<account>:endpoint-config/). The recorded response is HTTP 200 carrying the endpoint-config ARN for the created name.
Emulator: HTTP 400, and no EndpointConfigArn in the body, for a request AWS answered 200.
Hypothesis: the same over-eager instance-type rule seen in Cause 5 fires here — the emulator rejects a ProductionVariant that states an InstanceType it classifies as unsupported for an "inference component supported endpoint", rather than storing the configuration.
Why:      a client cannot create an endpoint configuration at all, so no endpoint can be deployed from it; every downstream call (list, describe, delete, CreateEndpoint) then operates on a configuration that does not exist.
Fix:      CreateEndpointConfig's validation in the sagemaker operation handler — the accept/refuse decision for ProductionVariants, which must accept the modeled, well-formed variant list and then persist the configuration under its own name.
Traces:   sagemaker-endpoint-config-listing-by-name#task#4.

Cause 2 of 5 — ListEndpointConfigs reports only the one configuration that was stored (fixture sagemaker-endpoint-config-listing-by-name, step task#6).
AWS:      Smithy: ListEndpointConfigs returns EndpointConfigs (@required list of EndpointConfigSummary{EndpointConfigName, EndpointConfigArn, CreationTime}) with SortBy/SortOrder/NameContains filtering. With both configurations created, the recorded response lists two summaries, in the requested sort order (the '-alpha' name first, '-beta' second), each with its own name and ARN.
Emulator: one summary only: EndpointConfigs[0] is the '-beta' configuration's name/ARN where the '-alpha' one is expected, and EndpointConfigs[1] is absent entirely.
Why:      a client enumerating its configurations is told a configuration it created does not exist; any paging or sort assertion over the set is wrong, and tooling that reconciles desired vs actual state will re-create or skip resources.
Fix:      consequence of Cause 1 — the configuration was never stored; the ListEndpointConfigs handler/state must return every stored configuration in the requested order.
Traces:   sagemaker-endpoint-config-listing-by-name#task#6.

Cause 3 of 5 — ListEndpointConfigs under the second filter/order likewise returns a short list (fixture sagemaker-endpoint-config-listing-by-name, step task#7).
AWS:      as Cause 2: the recorded response carries two EndpointConfigSummary entries, the second being the configuration created at task#4 with its name, ARN and CreationTime.
Emulator: EndpointConfigs[1] missing — only one entry is returned.
Why:      same as Cause 2; the listing is incomplete under every filter/sort combination the fixture exercises.
Fix:      same component as Cause 2 (ListEndpointConfigs handler/state), gated on Cause 1's fix.
Traces:   sagemaker-endpoint-config-listing-by-name#task#7.

Cause 4 of 5 — DeleteEndpointConfig refuses an existing configuration (fixture sagemaker-endpoint-config-listing-by-name, step task#9).
AWS:      Smithy: DeleteEndpointConfig takes EndpointConfigName (@required) and returns Unit with no modeled errors; deleting an existing configuration answers HTTP 200 with an empty body (the recorded response is exactly {}).
Emulator: HTTP 400 with {"__type": "ValidationException", "message": "Could not find endpoint configuration \"<EndpointConfigName>\"."}. In that message the fixed text is 'Could not find endpoint configuration "' ... '".' and the variable part is the EndpointConfigName taken from the request; the name in the recording is one run's value, not part of the template. The refusal is correctly shaped — the defect is that it fires for a configuration the client created.
Why:      teardown and idempotent cleanup paths fail: a client that created a configuration cannot delete it, and sees a not-found error indistinguishable from naming the wrong resource.
Fix:      consequence of Cause 1 (the name is absent from state); DeleteEndpointConfig's lookup in the sagemaker state must resolve any configuration a successful create stored.
Traces:   sagemaker-endpoint-config-listing-by-name#task#9.

Cause 5 of 5 — CreateEndpointConfig's refusal for a nonexistent model carries the instance-type message instead of AWS's model-not-found message (fixture sagemaker-endpoint-model-and-config-ops-reject-invalid-input, step task#3).
AWS:      Smithy: CreateEndpointConfig models only ResourceLimitExceeded; a ProductionVariant naming a ModelName that does not exist is refused with HTTP 400 and message 'Could not find model "<ModelName>".' (recorded response). Fixed text: 'Could not find model "' ... '".'; the variable part is the ModelName taken from the request. AWS evaluates the referenced-model existence check before any instance-type suitability rule.
Emulator: HTTP 400 whose message is 'The instance type <InstanceType> is not supported for an inference component supported endpoint. Please disable the instance type specification.' — a different rule's message, applied to a request whose actual defect is the missing model.
Why:      the client is told to remove its InstanceType when the real problem is a dangling ModelName; error-message matching and remediation logic both take the wrong branch, and a correct configuration can be refused outright (Cause 1).
Fix:      CreateEndpointConfig's validation ordering in the sagemaker operation handler: resolve each ProductionVariant's ModelName first and refuse with the model-not-found message, and only then apply instance-type rules (and only in the inference-component case they belong to).
Traces:   sagemaker-endpoint-model-and-config-ops-reject-invalid-input#task#3.

Related open issue (does NOT cover these clusters; the replay reports them as neither already filed nor owned): 20261210T034307Z-sagemaker-create-time-refusal-messages-use-emulator-wording.md covers other create-time wording divergences.

## Evidence
Cause 1 — sagemaker-endpoint-config-listing-by-name#task#4, CreateEndpointConfig: status expected 200, got 400; $.EndpointConfigArn missing (expected the endpoint-config ARN 'arn:aws:sagemaker:<region>:<account>:endpoint-config/<name>', got None).
Cause 2 — sagemaker-endpoint-config-listing-by-name#task#6, ListEndpointConfigs: $.EndpointConfigs[0].EndpointConfigName value_mismatch (expected the '-alpha' config, got the '-beta' config); $.EndpointConfigs[0].EndpointConfigArn likewise; $.EndpointConfigs[1] missing (expected a summary with CreationTime, EndpointConfigArn, EndpointConfigName).
Cause 3 — sagemaker-endpoint-config-listing-by-name#task#7, ListEndpointConfigs: $.EndpointConfigs[1] missing (expected the '-alpha' summary, got None).
Cause 4 — sagemaker-endpoint-config-listing-by-name#task#9, DeleteEndpointConfig: status expected 200, got 400; body expected {}, got {'__type': 'ValidationException', 'message': 'Could not find endpoint configuration "<EndpointConfigName>".'}.
Cause 5 — sagemaker-endpoint-model-and-config-ops-reject-invalid-input#task#3, CreateEndpointConfig: both sides 400; $.message value_mismatch — expected 'Could not find model "<ModelName>".', got 'The instance type <InstanceType> is not supported for an inference component supported endpoint. Please disable the instance type specification.'

## Steps to Reproduce
1. CreateModel for a model the configurations will reference.
2. CreateEndpointConfig(EndpointConfigName='<name>-alpha', ProductionVariants=[one well-formed variant naming that model]) — expect HTTP 200 with EndpointConfigArn. Observed: HTTP 400, no ARN (Cause 1).
3. CreateEndpointConfig(EndpointConfigName='<name>-beta', ...) — accepted.
4. ListEndpointConfigs(NameContains='<name>', SortBy/SortOrder as recorded) — expect two EndpointConfigSummary entries in sort order. Observed: one entry, the '-beta' config, with EndpointConfigs[1] absent (Causes 2 and 3 for the two filter/order variants).
5. DeleteEndpointConfig(EndpointConfigName='<name>-alpha') — expect HTTP 200 and an empty body. Observed: HTTP 400 ValidationException 'Could not find endpoint configuration "<name>-alpha".' (Cause 4).
6. CreateEndpointConfig with a ProductionVariant whose ModelName does not exist — expect HTTP 400 'Could not find model "<ModelName>".'. Observed: HTTP 400 with the 'instance type ... is not supported for an inference component supported endpoint' message (Cause 5).
