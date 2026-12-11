Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-policy-engine-and-policy-updates
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-policy-engine-and-policy-updates bedrock-agentcore-control-policy-engine-lifecycle bedrock-agentcore-control-list-policies-pages-and-drops-deleted bedrock-agentcore-control-policy-summaries-metadata-listing bedrock-agentcore-control-policy-lifecycle
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeletePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration.BedrockGuardrails.url
Issue-Related: 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md
Issue-Related: 20261211T173629Z-bedrock-agentcore-control-policyengine-providercapabilities-entity-lists-are-sorted-alphabetically-instead.md
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# PolicyEngine writes never settle to ACTIVE, lose the description, and announce a non-own provider url

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePolicyEngine

## Description
6 causes in the policy-engine representation. Three distinct faults in the policy-engine state and its projections: the update path does not transition the engine's lifecycle status, it does not persist the description it was handed, and the seeded policy-information-provider (PIP) entry carries a hardcoded real-AWS bedrock-runtime url that the emulator both invents where AWS returns none and announces where it should announce its own endpoint.

Cause 1 of 6: UpdatePolicyEngine reports the engine as UPDATING instead of ACTIVE.
AWS: Smithy: UpdatePolicyEngineResponse.status targets PolicyEngineStatus @enum [CREATING, ACTIVE, UPDATING, DELETING, CREATE_FAILED, UPDATE_FAILED, DELETE_FAILED], required; http code 202. The recording shows AWS answering the update with status 'ACTIVE' — a description/PIP-only update settles immediately and the answer already reports the settled state.
Emulator: 202 with $.status 'UPDATING'.
Why: a client that polls until status leaves UPDATING never sees it leave, because nothing in the emulator drives the transition. Waiters built on the modelled status loop until their own timeout and the caller treats a successful update as a stuck one.
Fix: the UpdatePolicyEngine handler and the policy-engine state — settle the engine to ACTIVE for an update that needs no asynchronous work, and project the settled status.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#3.

Cause 2 of 6: GetPolicyEngine announces a provider url that is not the emulator's own address.
AWS: recorded behavior only — the model declares policyInformationProviderConfiguration as a PolicyInformationProviderConfigurations map (@length 0..7) but says nothing about the url's host. In a recording the BedrockGuardrails entry's url is the real regional bedrock-runtime endpoint, i.e. the address of the service the policy engine will actually call.
Emulator: 200 with $.policyInformationProviderConfiguration.BedrockGuardrails.url = 'https://bedrock-runtime.<region>.amazonaws.com' — a host the emulator does not serve and is not reached on.
Why: the url is handed to the caller precisely so it can be dialled. A client that follows it leaves the emulator for real AWS and its request is refused, so the guardrails provider configured on the engine is unusable even though the engine reads back as correctly configured. Every other endpoint the emulator hands out (compare the gateway url) points at the emulator's own listener; this one does not.
Fix: the policy-engine state and the GetPolicyEngine projection — the provider url must be rewritten to the emulator's own bedrock-runtime endpoint (the address the request arrived on) rather than emitted as a real-AWS host.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#4 (also bedrock-agentcore-control-policy-engine-lifecycle#task#2).

Cause 3 of 6: UpdatePolicyEngine does not return the description it was just given.
AWS: Smithy: UpdatePolicyEngineRequest.description targets UpdatedDescription and UpdatePolicyEngineResponse.description targets Description @length(1,4096), @sensitive. The recording shows the update answer echoing the description supplied in the request.
Emulator: 202 with $.description absent (and $.status 'UPDATING', cause 1).
Why: the caller cannot confirm the description was accepted; combined with cause 4 the value is lost outright.
Fix: the UpdatePolicyEngine handler must write description into policy-engine state and the response builder must project it.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#5.

Cause 4 of 6: GetPolicyEngine does not return the description set by a prior successful update.
AWS: Smithy: GetPolicyEngineResponse.description targets Description @length(1,4096), @sensitive; a read after a successful update returns the updated value.
Emulator: 200 with $.description absent after an UpdatePolicyEngine that carried one.
Why: the update is silently discarded — the write reports success (202) and the value never becomes readable, so a read-after-write shows an engine with no description at all. This is state loss, not just a projection gap.
Fix: policy-engine state (description must survive the update) plus the GetPolicyEngine projection.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#6.

Cause 5 of 6: CreatePolicyEngine invents a BedrockGuardrails.url where AWS returns none.
AWS: recorded behavior only — when the caller does not supply a provider url, the recording's creation answer carries the default BedrockGuardrails entry WITHOUT a url member at all (credentialProvider, settings and providerCapabilities only).
Emulator: 202 with $.policyInformationProviderConfiguration.BedrockGuardrails.url present and set to a real-AWS bedrock-runtime host.
Why: the response declares a provider endpoint the engine was never configured with, and the host is one the emulator does not serve (cause 2). A client that reads the url to decide whether the provider needs configuring concludes it is already configured, and then dials off-sandbox.
Fix: the CreatePolicyEngine handler and the seeded default PIP entry — omit url unless the request supplied one, and derive it from the emulator's own endpoint when it is emitted.
Traces: bedrock-agentcore-control-list-policies-pages-and-drops-deleted#setup#1 (also bedrock-agentcore-control-policy-engine-and-policy-updates#setup#1, bedrock-agentcore-control-policy-engine-lifecycle#setup#1, bedrock-agentcore-control-policy-summaries-metadata-listing#setup#4).

Cause 6 of 6: DeletePolicyEngine likewise invents a BedrockGuardrails.url where AWS returns none.
AWS: recorded behavior only — the delete answer (http code 202) echoes the engine representation, and in the recording the BedrockGuardrails entry carries no url.
Emulator: 202 with the same invented real-AWS host.
Why: as cause 5, on the teardown path, so the last representation a caller sees of the engine is wrong too.
Fix: the same seeded PIP entry, projected by the DeletePolicyEngine response builder.
Traces: bedrock-agentcore-control-policy-engine-lifecycle#teardown#3 (also bedrock-agentcore-control-policy-lifecycle#teardown#7).

Related: the open issue 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md describes the PIP map and the description being absent, and names an UpdatePolicyEngine $.status key. Its replay keys no longer match these steps (the PIP map is now emitted), so it does not carry the causes above; a fixer must close these against the fixtures and steps named here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. All statuses matched (202 on create/update/delete, 200 on get), so every divergence is in the body.

Cause 1 — UpdatePolicyEngine 202, bedrock-agentcore-control-policy-engine-and-policy-updates#task#3:
  $.status: expected 'ACTIVE', got 'UPDATING'
  $.policyInformationProviderConfiguration.BedrockGuardrails.url: host_not_own ('https://bedrock-runtime.us-west-2.amazonaws.com')

Cause 2 — GetPolicyEngine 200, ...#task#4 (cluster also covers bedrock-agentcore-control-policy-engine-lifecycle#task#2):
  $.policyInformationProviderConfiguration.BedrockGuardrails.url: host_not_own ('https://bedrock-runtime.us-west-2.amazonaws.com') — the host is not the address the emulator is reached on

Cause 3 — UpdatePolicyEngine 202, ...#task#5:
  $.description: missing (expected the description carried by the request, got None)
  $.status: expected 'ACTIVE', got 'UPDATING'
  $.policyInformationProviderConfiguration.BedrockGuardrails.url: host_not_own

Cause 4 — GetPolicyEngine 200, ...#task#6:
  $.description: missing (expected the description set by task#5's UpdatePolicyEngine, got None)
  $.policyInformationProviderConfiguration.BedrockGuardrails.url: host_not_own

Cause 5 — CreatePolicyEngine 202, bedrock-agentcore-control-list-policies-pages-and-drops-deleted#setup#1 (+3 further fixtures in the cluster):
  $.policyInformationProviderConfiguration.BedrockGuardrails.url: expected None (member absent), got 'https://bedrock-runtime.us-west-2.amazonaws.com'

Cause 6 — DeletePolicyEngine 202, bedrock-agentcore-control-policy-engine-lifecycle#teardown#3 (+bedrock-agentcore-control-policy-lifecycle#teardown#7):
  $.policyInformationProviderConfiguration.BedrockGuardrails.url: expected None (member absent), got 'https://bedrock-runtime.us-west-2.amazonaws.com'

Model: PolicyEngineStatus is an enum [CREATING, ACTIVE, UPDATING, DELETING, CREATE_FAILED, UPDATE_FAILED, DELETE_FAILED] and status is required on the Create/Update/Get/Delete PolicyEngine outputs; description targets Description @length(1,4096) @sensitive on all four outputs and UpdatedDescription on the update input; policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map @length(0,7).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture bedrock-agentcore-control-policy-engine-and-policy-updates step task#3 (UpdatePolicyEngine): the 202 answer reports $.status 'UPDATING'; AWS reports 'ACTIVE'. Poll GetPolicyEngine — the status never settles.
3. Replay step task#4 (GetPolicyEngine) and read $.policyInformationProviderConfiguration.BedrockGuardrails.url — it is https://bedrock-runtime.<region>.amazonaws.com, a host the emulator does not serve; dialling it leaves the sandbox instead of reaching the emulator's own endpoint.
4. Replay step task#5 (UpdatePolicyEngine carrying a description): the 202 answer has no $.description.
5. Replay step task#6 (GetPolicyEngine): $.description is still absent, so the description written in step 4 was lost rather than merely unprojected.
6. Replay fixture bedrock-agentcore-control-list-policies-pages-and-drops-deleted step setup#1 (CreatePolicyEngine without a provider url) and bedrock-agentcore-control-policy-engine-lifecycle step teardown#3 (DeletePolicyEngine): both answers carry a BedrockGuardrails.url member that AWS does not return at all.
