Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_26125fd173"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_26125fd173"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_4e2e11acfe"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_4e2e11acfe"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Related: 20261211T173629Z-bedrock-agentcore-control-policyengine-providercapabilities-entity-lists-are-sorted-alphabetically-instead.md
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: cd23bf97d4bb6d62aff62758d8c06f403b7babe9

# ListPolicyEngines page projection sorts providerCapabilities entity lists and announces a foreign BedrockGuardrails url

> _Note: this issue was identified against the code base at commit `cd23bf97d4bb6d62aff62758d8c06f403b7babe9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
2 causes, both in the ListPolicyEngines multi-engine page projection of the policy-information-provider (PIP) configuration. The replayed step is a 200/200 status match, so both divergences are in the response body, and both appear on EVERY element of the page (policyEngines[0] and policyEngines[1], i.e. both named engines).

Cause 1 of 2: the BedrockGuardrails capability catalogue's outputType.required entity lists are emitted in ascending lexicographic order where AWS returns the provider's declared order.
AWS: Smithy (com.amazonaws.bedrockagentcorecontrol): ListPolicyEngines GET /policy-engines, code 200, output.policyEngines targets PolicyEngines (@length 0..100) whose member is the FULL PolicyEngine shape; PolicyEngine.policyInformationProviderConfiguration carries PolicyInformationProviderConfiguration, whose providerCapabilities is PolicyInformationProviderCapabilities (map @length 0..20) onto PolicyInformationProviderCapability; capability.outputType targets PolicyInformationProviderParameterType, whose `required` member targets PolicyInformationProviderRequiredFields - a LIST (@length 0..35), not a set, so element position is part of the wire value. The model declares the structure but not the catalogue's contents, so the ordering itself is recorded behavior only: the recording returns BedrockGuardrails::ContentFilter.outputType.required as [VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS] and BedrockGuardrails::SensitiveInformation.outputType.required as a provider-declared sequence continuing [..., CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME, ...] - a fixed order, not a sorted one.
Emulator: 200 with the same element SET but sorted alphabetically - ContentFilter becomes [HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE] (indices 0..4 all differ) and SensitiveInformation becomes [..., AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER, ...] (roughly indices 2..30 differ), on both engines of the page.
Why: a client that reads the catalogue to learn which entity types a guardrails check can return gets positions that do not match AWS. Anything positional - required[0] taken as the check's primary output type, a generated schema, a recorded index, a diff of two accounts' catalogues - reads the wrong entity type, and a byte comparison against a real-AWS capture never matches.
Fix: the policy-engine state's seeded PIP capability catalogue and the ListPolicyEngines response serializer - hold outputType.required as an ordered sequence in the provider's declared order and do not sort it on the way out (the list path must not re-order what the state holds).
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2 of 2: the same page projection diverges on the BedrockGuardrails provider url.
AWS: Smithy: PolicyInformationProviderConfiguration.url targets PolicyInformationProviderUrl, @required, @length(1,2048), pattern ^https://(?:[A-Za-z0-9.-]+|\[[0-9A-Fa-f:.]+\])(?::[0-9]+)?(?:[/?#]\S*)?$, documented as "The URL through which the policy engine calls the provider. If you didn't specify a URL, the policy engine uses the provider's default URL." The url is handed to the caller so the provider endpoint can be identified and dialled; what it must NOT be is an address that is neither what the request configured nor an address the responder serves.
Emulator: 200, and the replay records $.policyEngines[0].policyInformationProviderConfiguration.BedrockGuardrails.url and $.policyEngines[1]...BedrockGuardrails.url as diverging keys on this step (the per-key expected/actual text was cut off by the replay detail's truncation; the two keys are carried in the cluster's divergence_key). Hypothesis, from the sibling open issue 20261211T173629Z-bedrock-agentcore-control-policyengine-writes-never-settle-to-active-lose-the.md observing the SAME member on the create/get/update/delete paths of this emulator: the list path emits the hardcoded real-AWS host https://bedrock-runtime.<region>.amazonaws.com, which the emulator does not serve and is not reached on, where the recording either omits the member or carries the provider endpoint of the environment under test.
Why: a client that follows the announced url leaves the emulator for real AWS and its call is refused, so a guardrails provider that reads back as correctly configured is unusable. Every other endpoint this emulator hands out (compare the gateway url) points at its own listener; this one does not.
Fix: the policy-engine state's seeded PIP entry plus the ListPolicyEngines projection - derive url from the emulator's own endpoint (the address the request arrived on) rather than emitting a fixed real-AWS host, and keep the member's presence consistent with what the create/get paths return.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Related, and NOT carrying this step: the open issue 20261211T173629Z-bedrock-agentcore-control-policyengine-providercapabilities-entity-lists-are-sorted-alphabetically-instead.md describes the same alphabetical-sort fault, and the open issue 20261211T173629Z-bedrock-agentcore-control-policyengine-writes-never-settle-to-active-lose-the.md describes the same url fault, but their replay keys pin name-scoped JSONPaths that embed per-run generated engine names (sim2real_pgsize_a_5014ce0522 / sim2real_pgsize_b_01e15fee45), so they do not join this run's page (sim2real_pgsize_a_26125fd173 / sim2real_pgsize_b_4e2e11acfe) and the replay reports this cluster as unowned. A fixer must close it against the fixture and step named here. The open issues 20261209T203305Z-bedrock-agentcore-control-listpolicyengines-omits-the-modeled-policyinformationproviderconfiguration-map-from-every.md and 20261210T003726Z-bedrock-agentcore-control-list-path-projections-diverge-listpolicyengines-drops-the-provider.md cover the map being ABSENT from the list path; the map is present here, so neither covers these two causes.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Cluster: service=bedrock-agentcore-control | ListPolicyEngines | status=200->200 | verdict=mismatch | affected_count=1 (bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6). Status matched (200 expected, 200 actual), so every difference is in the body.

Cause 1 - ordering, reported per named engine on the page (both sim2real_pgsize_a_* and sim2real_pgsize_b_*):
  $.policyEngines[name="sim2real_pgsize_a_26125fd173"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.'BedrockGuardrails::ContentFilter'.outputType.required[0]: expected 'VIOLENCE', got 'HATE'
  [1]: expected 'HATE', got 'INSULTS'
  [2]: expected 'SEXUAL', got 'MISCONDUCT'
  [3]: expected 'MISCONDUCT', got 'SEXUAL'
  [4]: expected 'INSULTS', got 'VIOLENCE'
  ...'BedrockGuardrails::SensitiveInformation'.outputType.required[2]: expected 'CREDIT_DEBIT_CARD_NUMBER', got 'AWS_ACCESS_KEY'
  [3]: expected 'EMAIL', got 'AWS_SECRET_KEY'
  [4]: expected 'NAME', got 'CA_HEALTH_NUMBER'
  ... diverging through index 30, with the same shifts repeated for sim2real_pgsize_b_4e2e11acfe.
The actual sequence is exactly the expected element set in ascending lexicographic order, which identifies the fault as a sort applied where AWS preserves a declared order.

Cause 2 - provider url, recorded in the cluster's divergence_key for this step:
  $.policyEngines[0].policyInformationProviderConfiguration.BedrockGuardrails.url
  $.policyEngines[1].policyInformationProviderConfiguration.BedrockGuardrails.url
The replay's detail string was truncated before these two keys, so their expected/actual values are not quoted here; the keys are nonetheless part of this step's mismatch set. url is @required with @length(1,2048) and the https pattern above, so the member is always on the wire and its value is a requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds up to step task#6 (ListPolicyEngines returning a two-engine page; the two engines are created by the fixture's setup steps).
3. Read $.policyEngines[*].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.'BedrockGuardrails::ContentFilter'.outputType.required - it reads [HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE]; AWS returns [VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS].
4. Compare 'BedrockGuardrails::SensitiveInformation'.outputType.required element by element on each page element: the element sets are equal, but from index 2 onwards every position differs, and the emulator's sequence is the sorted one.
5. Read $.policyEngines[0].policyInformationProviderConfiguration.BedrockGuardrails.url and $.policyEngines[1]...url and compare them with the recorded page: the member diverges on both elements. Try to dial the announced host - it is not the address the emulator is reached on, so the configured guardrails provider cannot be called from inside the sandbox.
6. Re-replay that one step after the fix; both the ordering and the url must match without re-sorting the catalogue or emitting a foreign host.
