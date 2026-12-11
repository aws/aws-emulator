Issue-Source: trace-sweep-divergence
Issue-Trace: policy-engine-and-policy-timestamps-iso8601-utc
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: policy-engine-and-policy-timestamps-iso8601-utc bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspolc4a6101f"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspolc4a6101f"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_99152b0532"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_742158c36c"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem4eecac17-60femom6xj"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem4eecac17-60femom6xj"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# List response projections omit members and mis-serialize timestamps

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicies

## Description
3 causes, all in bedrock-agentcore-control list (collection) response projections. The shared fault is that the per-element projection used by the List* response encoders does not reproduce the modeled member set and member wire forms of the resource shape it lists: one modeled member is dropped entirely, and two timestamp members are written in a wire form the model does not specify. The singular Get*/Create* encoders for the same resources agree with AWS on these points in the same fixtures (e.g. CreatePolicy/GetPolicy timestamps pass in cause 3's fixture), so the defect lives in the listing projections rather than in the state.

Cause 1 of 3: ListPolicies serializes Policy.createdAt / Policy.updatedAt as epoch-seconds numbers instead of ISO-8601 date-time strings.
AWS: Smithy: Policy.createdAt and Policy.updatedAt are required, target DateTimestamp and carry @timestampFormat("date-time"), so restJson1 MUST serialize them as RFC 3339 / ISO-8601 UTC strings (e.g. "2024-10-22T00:00:00Z"), not as the protocol-default epoch-seconds number. The fixture is named for exactly that contract (policy-engine-and-policy-timestamps-iso8601-utc), and the recorded ListPolicies response carries the string form.
Emulator: 200, and each listed policy's $.policies[*].createdAt and $.policies[*].updatedAt is an epoch-seconds float (a value of the form 1796948695.0700626), which fails the shape assertion. Note that the same fixture's CreatePolicy/GetPolicy steps pass, so only the ListPolicies projection ignores the @timestampFormat override.
Why: the member's JSON TYPE changes from string to number. A generated AWS SDK client deserializing ListPolicies hits a type error or silently yields a wrong/zero instant, so a caller cannot read or sort policy creation/modification times at all — and the same policy read through GetPolicy and through ListPolicies deserializes to two different representations.
Fix: the ListPolicies response serializer for bedrock-agentcore-control (it must route Policy.createdAt/updatedAt through the date-time timestamp encoder that the Get/Create policy serializers already use, honouring @timestampFormat per member rather than applying the restJson1 epoch-seconds default).
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

Cause 2 of 3: ListPolicyEngines omits policyInformationProviderConfiguration on every element of a multi-engine page.
AWS: Smithy: PolicyEngine.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map with @length(min 0, max 7), documented as "the guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider". Recorded behavior: AWS returns the built-in BedrockGuardrails entry on every listed engine, carrying credentialProvider, url, settings and a providerCapabilities map (BedrockGuardrails::ContentFilter, ::PromptAttack, ::SensitiveInformation, each with argumentTypes, outputType and availableMethods).
Emulator: 200 with $.policyEngines[*].policyInformationProviderConfiguration absent on each engine in the page.
Why: a client that enumerates policy engines to discover which PIP provider methods a Cedar/Dogwood policy may reference sees no providers and no capabilities, so policy authoring and validation against the engine's capability catalogue is impossible.
Fix: the ListPolicyEngines per-element response projection, plus the policy-engine state that must hold the default PIP configuration so the projection can emit it.
Related open issue: 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md describes the same omission, but its replay keys name the previous run's generated engine names, so this multi-engine-page cluster replays as unowned and is filed here; closing it requires re-running this step too.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 3 of 3: ListMemories writes epoch-seconds timestamps with sub-millisecond precision.
AWS: Smithy: MemorySummary.createdAt and .updatedAt are required and target the prelude shape smithy.api#Timestamp with no @timestampFormat, so restJson1 serializes them as epoch-seconds numbers; recorded behavior only for the digit count — the recording shows at most millisecond precision (three fractional digits), and the fixture is named for that contract (memory-timestamps-epoch-seconds-millisecond-precision).
Emulator: 200 with $.memories[*].createdAt and .updatedAt as epoch-seconds floats carrying seven fractional digits (a value of the form 1796948632.0766113).
Why: a client that round-trips, hashes or equality-compares the timestamp, or parses it into a millisecond-precision date type, sees a value AWS would never emit, so comparisons against a stored copy of the same timestamp fail.
Fix: the ListMemories response projection, via the shared epoch-seconds timestamp encoder (truncate to millisecond precision before writing the number).
Related open issue: 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md covers this serializer, but its ListMemories replay key embeds the previous run's generated memory ARN, so this cluster replays as unowned and is filed here.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator up; bootstrap_signal false). All three clusters matched on HTTP status, so only the response body diverges.

Cause 1 — ListPolicies, expected 200 / got 200: `$.policies[name="..."].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796948695.0700626)` and the same for `.updatedAt`. Expected wire form: an ISO-8601 UTC date-time STRING (per @timestampFormat("date-time") on Policy.createdAt/updatedAt); actual: a JSON number. The epoch value itself is a per-run clock value and is not the requirement — the serialized TYPE/format is.

Cause 2 — ListPolicyEngines, expected 200 / got 200: `$.policyEngines[name="sim2real_pgsize_a_..."].policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {'credentialProvider': {'iam': {}}, 'url': 'https://bedrock-runtime.<region>.amazonaws.com', 'settings': {'windowSize': 1024}, 'providerCapabilities': {'BedrockGuardrails::ContentFilter': {...}, 'BedrockGuardrails::SensitiveInformation': {...}, 'BedrockGuardrails::PromptAttack': {...}}}}, got None)` — reported for both engines on the page. The engine names and the region in the url are per-run values; the required part is that the member is present and carries the built-in BedrockGuardrails provider with its capability catalogue.

Cause 3 — ListMemories, expected 200 / got 200: `$.memories[arn="arn:aws:bedrock-agentcore:<region>:<account>:memory/<id>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796948632.0766113)` and the same for `.updatedAt`. Expected shape: epoch seconds with at most 3 fractional digits; actual: 7 fractional digits.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay fixture policy-engine-and-policy-timestamps-iso8601-utc. Steps creating/reading a single policy pass; step task#6 (ListPolicies) returns 200 with $.policies[*].createdAt and $.policies[*].updatedAt as JSON numbers, where AWS returns ISO-8601 UTC date-time strings. (Cause 1)
3. Replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6 (ListPolicyEngines over a page holding two engines): every element lacks policyInformationProviderConfiguration. (Cause 2)
4. Replay fixture memory-timestamps-epoch-seconds-millisecond-precision, step task#3 (ListMemories): each memory summary's createdAt/updatedAt carries 7 fractional digits instead of at most 3. (Cause 3)
5. Compare each body against the recorded AWS response for the same step.
