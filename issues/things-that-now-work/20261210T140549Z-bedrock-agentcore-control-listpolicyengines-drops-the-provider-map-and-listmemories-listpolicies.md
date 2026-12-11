Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_578f6492e0"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_d825792d7c"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem9023d607-kbcx7zq3g5"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem9023d607-kbcx7zq3g5"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspolb0999ea7"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspolb0999ea7"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# ListPolicyEngines drops the provider map and ListMemories/ListPolicies emit non-AWS timestamp forms (3 causes)

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
3 causes, all in bedrock-agentcore-control list-operation response projections. Each list encoder assembles its element objects straight from emulator state instead of projecting the modeled shape, so one modeled member is dropped entirely and two timestamp members are written in a wire form AWS never emits. All three clusters answered 200 where 200 was expected, so only the response BODY diverges.

OVERLAP WITH OPEN ISSUES (none of them owns these steps): the replay reports all three clusters with owned_by = [] because the open issues describing the same faults carry replay keys built from a previous run's generated resource names/ARNs (policy-engine name suffix, memory ARN suffix, policy name), which do not join to this run's steps. Read alongside, but they do NOT cover these causes: 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md, 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md, 20261209T100707Z-bedrock-agentcore-control-timestamps-modeled-timestampformat-date-time-are-emitted-as.md, 20261209T203305Z-bedrock-agentcore-control-listmemories-and-listpolicies-serialize-summary-timestamps-in-the.md, 20261210T003726Z-bedrock-agentcore-control-list-path-projections-diverge-listpolicyengines-drops-the-provider.md and 20261210T063843Z-bedrock-agentcore-control-list-response-projections-diverge-from-the-model-omitted.md.

Cause 1 of 3: ListPolicyEngines omits policyInformationProviderConfiguration on every element of a name-keyed multi-engine page.
AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json): ListPolicyEnginesResponse.policyEngines is @required and targets PolicyEngines, a list (@length 0..100) whose member is the FULL PolicyEngine structure (not PolicyEngineSummary); PolicyEngine.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map with @length(min 0, max 7), documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." The recording shows AWS returning the built-in BedrockGuardrails entry on EACH listed engine, carrying credentialProvider, url, settings and a providerCapabilities map (BedrockGuardrails::PromptAttack, ::ContentFilter, ::SensitiveInformation, each with argumentTypes, outputType and availableMethods). The provider url and the windowSize value in the recording are environment values and are not requirements; the requirement is that the member is present on every element with the built-in provider and its capability catalogue.
Emulator: 200 with the member absent entirely on both engines of the page — reported `missing (expected {'BedrockGuardrails': {...}}, got None)`.
Why: a client that enumerates registered guardrail providers and their callable capabilities before authoring a Cedar/Dogwood policy sees none on any listed engine, so it cannot discover which provider methods it may reference; a list-then-use flow breaks even though the status is 200.
Fix: the ListPolicyEngines response projection, plus the policy-engine state it reads from (the state must hold the default PIP configuration for the projection to have anything to emit).
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2 of 3: ListMemories serializes element timestamps with sub-millisecond precision.
AWS: Smithy: MemorySummary.createdAt and MemorySummary.updatedAt are @required and target smithy.api#Timestamp with NO @timestampFormat, so under restJson1 they are epoch-seconds JSON numbers. Recorded behavior only for the digit count: the recording shows AWS emitting at most millisecond precision (three fractional digits), which is exactly the contract the fixture is named for (memory-timestamps-epoch-seconds-millisecond-precision).
Emulator: 200 with $.memories[*].createdAt and .updatedAt as epoch-seconds floats carrying seven fractional digits (a value of the form <epoch>.<7 digits>), which fails the timestamp shape assertion. The absolute instant is a per-run clock value and is NOT the finding; the number of fractional digits is.
Why: a client that round-trips, hashes or compares the value, or parses it into a millisecond-precision date type, sees a number AWS would never emit, so equality against a stored copy of the same timestamp fails.
Fix: the shared epoch-seconds timestamp encoder used by the bedrock-agentcore-control response serializers, reached through the ListMemories response projection — truncate to millisecond precision before writing the number.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3 of 3: ListPolicies writes date-time timestamps as epoch-seconds numbers instead of ISO-8601 strings.
AWS: Smithy: ListPoliciesResponse.policies is @required and targets Policies (list, @length 0..100) whose member is Policy; Policy.createdAt and Policy.updatedAt are @required and target com.amazonaws.bedrockagentcorecontrol#DateTimestamp, which carries @timestampFormat("date-time"). Under restJson1 a date-time timestamp is serialized as an RFC 3339 / ISO-8601 UTC STRING (of the form YYYY-MM-DDTHH:MM:SS.sssZ), never as a number — the contract the fixture is named for (policy-engine-and-policy-timestamps-iso8601-utc). PolicySummary.createdAt/.updatedAt, PolicyEngine.createdAt/.updatedAt and PolicyEngineSummary.createdAt/.updatedAt all target the same DateTimestamp, so every policy-shaped projection owes the same form.
Emulator: 200 with $.policies[*].createdAt and .updatedAt emitted as bare epoch-seconds JSON numbers (a value of the form <epoch>.<fraction>) — the wrong JSON TYPE for the member, not merely the wrong precision.
Why: a generated AWS SDK client deserializing a date-time member expects a string and fails to parse a JSON number, so ListPolicies is unusable from a real client despite the 200; any consumer that sorts or displays the timestamp gets no value at all.
Fix: the ListPolicies response serializer must honour @timestampFormat("date-time") on DateTimestamp members, routing them through the date-time encoder rather than the default epoch-seconds encoder.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout. All three clusters are verdict: mismatch with expected status == actual status (200), so only the body diverges. All three report stub_path = "" and owned_by = [], i.e. no open issue carries their replay key.

Cause 1 — ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6, expected 200 / actual 200:
  $.policyEngines[name="<engine-a>"].policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {'credentialProvider': {'iam': {}}, 'url': 'https://bedrock-runtime.<region>.amazonaws.com', 'settings': {'windowSize': 1024}, 'providerCapabilities': {'BedrockGuardrails::ContentFilter': {...}, 'BedrockGuardrails::SensitiveInformation': {...}, 'BedrockGuardrails::PromptAttack': {...}}}}, got None)
  $.policyEngines[name="<engine-b>"].policyInformationProviderConfiguration: missing, same expectation.
  (The two engine names are per-run generated values; the requirement is that the member is present on EVERY element.)

Cause 2 — ListMemories, fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3, expected 200 / actual 200:
  $.memories[arn="arn:aws:bedrock-agentcore:<region>:<account>:memory/<memory-id>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796911318.2143712)
  $.memories[arn=...].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796911318.2143712)
  The assertion is on the timestamp SHAPE, not the instant: expected epoch seconds with at most 3 fractional digits, got 7. The recorded instant and the memory ARN suffix are per-run values.

Cause 3 — ListPolicies, fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6, expected 200 / actual 200:
  $.policies[name="<policy-name>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796911377.8933544)
  $.policies[name="<policy-name>"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796911377.8933544)
  Expected an ISO-8601 UTC date-time string (Policy.createdAt/.updatedAt -> DateTimestamp, @timestampFormat "date-time"); got a JSON number.

Model evidence (smithy_query, model_path services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  - ListPolicyEngines: GET /policy-engines, output policyEngines @required -> PolicyEngines = list<PolicyEngine>; PolicyEngine.policyInformationProviderConfiguration -> PolicyInformationProviderConfigurations (map, @length 0..7).
  - ListMemories: POST /memories/, output memories @required -> MemorySummaryList; MemorySummary.createdAt/.updatedAt @required -> smithy.api#Timestamp, no @timestampFormat (=> epoch seconds).
  - ListPolicies: GET /policy-engines/{policyEngineId}/policies, output policies @required -> Policies = list<Policy>; Policy.createdAt/.updatedAt @required -> DateTimestamp, @timestampFormat "date-time".

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6 (ListPolicyEngines over a page containing two engines) and inspect each element of $.policyEngines — policyInformationProviderConfiguration is absent on both; AWS returns the built-in BedrockGuardrails entry with its providerCapabilities catalogue on each element.
3. Cause 2: replay fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3 (ListMemories) and inspect $.memories[*].createdAt / .updatedAt — each is an epoch-seconds float with 7 fractional digits; AWS emits at most 3.
4. Cause 3: replay fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6 (ListPolicies) and inspect $.policies[*].createdAt / .updatedAt — each is a JSON number; AWS emits an ISO-8601 UTC date-time string because the members target DateTimestamp (@timestampFormat "date-time").
5. Compare each body against the recorded AWS response in the same fixture step. Statuses already match (200), so only the bodies need fixing; re-replay all three fixture steps to confirm.
