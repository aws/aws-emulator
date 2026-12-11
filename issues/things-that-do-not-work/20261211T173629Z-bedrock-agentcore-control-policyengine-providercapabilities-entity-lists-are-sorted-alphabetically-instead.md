Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds bedrock-agentcore-control-update-policy-engine-description-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|CreatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|CreatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.url
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[*].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[*].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[*].policyInformationProviderConfiguration.BedrockGuardrails.url
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_5014ce0522"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_5014ce0522"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_01e15fee45"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_01e15fee45"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|GetPolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|GetPolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|GetPolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.url
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.url
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# PolicyEngine providerCapabilities entity lists are sorted alphabetically instead of AWS's declared order

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePolicyEngine

## Description
5 causes, one shared fault. Every policy-engine response that carries policyInformationProviderConfiguration renders the BedrockGuardrails capability catalogue's outputType.required entity lists in alphabetical order, where AWS returns them in the provider's own declared order. The lists are ordered JSON arrays, so the positions are part of the wire value and every element from the first difference onwards mismatches. Because the same catalogue is projected by create, list, get and update, the single ordering fault surfaces on all four paths — the fix belongs once, in whatever seeds/serializes the PIP capability catalogue, not five times.

AWS: Smithy: policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map (@length 0..7) keyed by PolicyInformationProviderTemplateId onto PolicyInformationProviderConfiguration; the model declares the structure but not the catalogue's contents, so the ordering is recorded behavior only. The recording shows BedrockGuardrails::ContentFilter.outputType.required as [VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS] and BedrockGuardrails::SensitiveInformation.outputType.required continuing with [..., CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME, PHONE, US_SOCIAL_SECURITY_NUMBER, IP_ADDRESS, URL, PASSWORD, USERNAME, ...] — a fixed, provider-declared sequence, not a sorted one.
Emulator: emits the same element SET but sorted lexicographically — ContentFilter becomes [HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE], and SensitiveInformation becomes [..., AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER, CA_SOCIAL_INSURANCE_NUMBER, CREDIT_DEBIT_CARD_CVV, CREDIT_DEBIT_CARD_EXPIRY, CREDIT_DEBIT_CARD_NUMBER, DRIVER_ID, EMAIL, ...]. Indices 0..4 of ContentFilter and roughly indices 2..30 of SensitiveInformation all diverge.
Why: a client that reads the PIP catalogue to discover which entity types a guardrails capability can return gets a list whose positions do not match AWS. Anything that addresses the catalogue positionally (a generated schema, a fixture-recorded index, a diff of two accounts' catalogues, or a client that takes required[0] as the provider's primary output type) reads the wrong entity type, and a byte-comparison of the response against a real-AWS capture never matches.
Fix: the policy-engine state's seeded PIP capability catalogue and its serializer — store and emit outputType.required as an ordered sequence in the provider's declared order; do not sort it on the way out.

Cause 1 of 5: CreatePolicyEngine renders the sorted order on the creation answer. Emulator: 202 with ContentFilter.outputType.required[0] 'HATE' where AWS has 'VIOLENCE', and the SensitiveInformation list shifted from index 2 onwards.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#setup#1 (also bedrock-agentcore-control-list-policy-engines-page-size-bounds#setup#3 and bedrock-agentcore-control-update-policy-engine-description-bounds#setup#1).

Cause 2 of 5: ListPolicyEngines renders the sorted order on a single-element page, at $.policyEngines[0].policyInformationProviderConfiguration. Emulator: 200, same shifted lists.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#5.

Cause 3 of 5: ListPolicyEngines renders the sorted order on a multi-element page, on every named engine in the page. Emulator: 200, same shifted lists on both elements.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 4 of 5: GetPolicyEngine renders the sorted order on the read path. Emulator: 200, same shifted lists.
Traces: bedrock-agentcore-control-update-policy-engine-description-bounds#task#6 (also #task#8).

Cause 5 of 5: UpdatePolicyEngine renders the sorted order on the update answer. Emulator: 202, same shifted lists.
Traces: bedrock-agentcore-control-update-policy-engine-description-bounds#task#7.

Related: the open issue 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md covers the map being ABSENT altogether. The map is now present; this issue is about the order of the entity lists inside it and is not carried by that issue's replay keys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Statuses matched throughout (202 on create/update, 200 on get/list), so only the body diverges.

CreatePolicyEngine 202, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step setup#1:
  $.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[2]: expected 'CREDIT_DEBIT_CARD_NUMBER', got 'AWS_ACCESS_KEY'
  [3]: expected 'EMAIL', got 'AWS_SECRET_KEY'
  [4]: expected 'NAME', got 'CA_HEALTH_NUMBER'
  [5]: expected 'PHONE', got 'CA_SOCIAL_INSURANCE_NUMBER'
  [6]: expected 'US_SOCIAL_SECURITY_NUMBER', got 'CREDIT_DEBIT_CARD_CVV'
  [7]: expected 'IP_ADDRESS', got 'CREDIT_DEBIT_CARD_EXPIRY'
  [8]: expected 'URL', got 'CREDIT_DEBIT_CARD_NUMBER'
  [9]: expected 'PASSWORD', got 'DRIVER_ID'
  [10]: expected 'USERNAME', got 'EMAIL'
  ... through index 30, plus BedrockGuardrails::ContentFilter.outputType.required[0..4]

ListPolicyEngines 200 (task#5, single element) and 200 (task#6, two named elements):
  $.policyEngines[0]... / $.policyEngines[name=...]...BedrockGuardrails::ContentFilter.outputType.required[0]: expected 'VIOLENCE', got 'HATE'
  [1]: expected 'HATE', got 'INSULTS'
  [2]: expected 'SEXUAL', got 'MISCONDUCT'
  [3]: expected 'MISCONDUCT', got 'SEXUAL'
  [4]: expected 'INSULTS', got 'VIOLENCE'
  plus the SensitiveInformation list shifted identically.

GetPolicyEngine 200 (bedrock-agentcore-control-update-policy-engine-description-bounds task#6 and task#8) and UpdatePolicyEngine 202 (task#7): the same ContentFilter [0..4] and SensitiveInformation [2..30] shifts.

The emulator's sequence is exactly the expected element set in ascending lexicographic order, which identifies the fault as a sort applied where AWS preserves a declared order.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step setup#1 and read $.policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.'BedrockGuardrails::ContentFilter'.outputType.required — it reads [HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE]; AWS returns [VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS].
3. Replay the same fixture steps task#5 and task#6 and read the same path under $.policyEngines[*] — the lists are sorted there too, on every element of a multi-engine page.
4. Replay fixture bedrock-agentcore-control-update-policy-engine-description-bounds steps task#6/task#8 (GetPolicyEngine) and task#7 (UpdatePolicyEngine) — the read and update projections carry the same sorted lists.
5. Compare 'BedrockGuardrails::SensitiveInformation'.outputType.required element-by-element: from index 2 onwards every position differs, while the element sets are equal.
