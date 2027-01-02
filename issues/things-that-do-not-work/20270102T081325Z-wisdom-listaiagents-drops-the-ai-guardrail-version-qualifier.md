Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-ai-agent-guardrail-identifier-grammar
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-ai-agent-guardrail-identifier-grammar
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*].aiAgentArn
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*].aiAgentId
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*].configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*]
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: ace92cf2c615882e3be4f59eeceae57d3baaaa83

# wisdom: ListAIAgents drops the AI Guardrail version qualifier and projects an agent AWS refused to create

> _Note: this issue was identified against the code base at commit `ace92cf2c615882e3be4f59eeceae57d3baaaa83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAIAgents

## Description
Two causes in the AI-Agent list projection of the qconnect/wisdom emulator: the qualifier part of a UuidWithQualifier reference is lost on the way through state, and the collection contains a summary for an AI Agent AWS never created. Both surface on ListAIAgents (GET /assistants/{assistantId}/aiagents). Severity HIGH: the first silently un-pins a guardrail version, the second makes a read-only collection disagree with AWS's about which resources exist.

Cause 1 of 2: ListAIAgents reports answerGenerationAIGuardrailId with its ':<QUALIFIER>' suffix stripped (fixture qconnect-ai-agent-guardrail-identifier-grammar, step task#8).
  AWS: Smithy model ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId targets UuidWithQualifier, whose pattern is ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(:[A-Z0-9_$]+){0,1}$ — the ':<QUALIFIER>' suffix is PART of the value, not a decoration parsed off it; the sibling answerGenerationAIPromptId targets the same shape. AIAgentSummary.configuration targets AIAgentConfiguration, so the list projection carries that same member. The model states no normalization, so this is recorded behavior: the value supplied to CreateAIAgent round-trips verbatim, qualifier included, into the summary's configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId.
  Emulator: HTTP 200, but the member comes back as the bare UUID with the ':<QUALIFIER>' suffix removed (in this run '965bca83-7e00-c28f-7d09-4cf15739f37a' where the recording has '965bca83-7e00-c28f-7d09-4cf15739f37a:1'; the UUID and the '1' are this run's values — the requirement is that whatever qualifier the request carried is still present).
  Why: the qualifier is how a client pins an AI Guardrail to a specific published version. Reading the reference back without it makes the agent look bound to an unqualified (latest-tracking) guardrail, so read-after-write comparison fails, config-diff and idempotent re-apply loops see a spurious change, and a caller cannot tell a pinned agent from an unpinned one.
  Fix: the AI-Agent configuration state plus the AIAgentSummary/AIAgentData serializer — persist UuidWithQualifier members exactly as supplied and project them unmodified; do not canonicalise the identifier by splitting on ':'.
  Traces: qconnect-ai-agent-guardrail-identifier-grammar#task#8.

Cause 2 of 2: ListAIAgents returns a summary for an AI Agent whose creation AWS refused (fixture qconnect-ai-agent-guardrail-identifier-grammar, step task#6).
  AWS: Smithy model ListAIAgents -> GET /assistants/{assistantId}/aiagents, output aiAgentSummaries is a @required AIAgentSummaryList. Recorded behavior: the preceding CreateAIAgent — whose manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId is a bare UUID with no version qualifier — is refused 400 ('Referenced AIGuardrail must have a version qualifier.'), so no agent resource exists and the list at this point has no element for it.
  Emulator: HTTP 200 with an extra element 0 — a complete AIAgentSummary (name, assistantId/assistantArn, aiAgentId/aiAgentArn, type MANUAL_SEARCH, visibilityStatus SAVED, the manual-search configuration, origin CUSTOMER, status ACTIVE) for the agent AWS never created.
  Why: a read-only collection disagrees with AWS about which resources exist. Counts, pagination and every index-based read shift by one: at step task#8 the same list is read again and element 0 is this phantom agent, so aiAgentId/aiAgentArn do not match the agent the client actually created (the fixture's bound {{agent_id}}).
  Fix: this is the list-visible consequence of the missing post-shape guardrail-qualifier check in the CreateAIAgent handler — once the create is refused, nothing is committed to AI-Agent state and the list must hold no summary for it. Open issue 20261229T145751Z-wisdom-six-requests-are-graded-against-the-wrong.md owns the create step (task#5) of this same fixture, but its replay key does not cover task#6 or task#8, so those steps are tracked here; a fix is only complete when the create refuses AND the list reports no such agent.
  Traces: qconnect-ai-agent-guardrail-identifier-grammar#task#6, qconnect-ai-agent-guardrail-identifier-grammar#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200, 302 steps, score 84.8%). Two net-new mismatch clusters, both service 'wisdom', operation ListAIAgents, neither carrying stub_path or owned_by:

Cause 1 — qconnect-ai-agent-guardrail-identifier-grammar#task#8, ListAIAgents, expected_status 200 / actual_status 200:
  $.aiAgentSummaries[0].configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId: value_mismatch — expected '965bca83-7e00-c28f-7d09-4cf15739f37a:1', got '965bca83-7e00-c28f-7d09-4cf15739f37a'
  $.aiAgentSummaries[0].aiAgentId: value_mismatch — expected '{{agent_id}}' (the fixture's bound id of the agent the client created), got '2c397ffc-ac03-89b7-bb65-a96791803c61'
  $.aiAgentSummaries[0].aiAgentArn: value_mismatch — expected 'arn:aws:wisdom:us-west-2:000000000000:ai-agent/<assistantId>/{{agent_id}}', got the phantom agent's ARN
  (the UUIDs and the qualifier value '1' are this run's values; the requirement is that the qualifier supplied in the request is preserved and that element 0 is the agent AWS actually created)

Cause 2 — qconnect-ai-agent-guardrail-identifier-grammar#task#6, ListAIAgents, expected_status 200 / actual_status 200:
  $.aiAgentSummaries[0]: extra — expected None, got a full AIAgentSummary {'name': 'sim2real-probe-qconnect-agent-...', 'assistantId': ..., 'assistantArn': ..., 'aiAgentId': ..., 'type': 'MANUAL_SEARCH', 'aiAgentArn': ..., 'visibilityStatus': 'SAVED', 'configuration': {'manualSearchAIAgentConfiguration': {'answerGenerationAIGuardrailId': '965bca83-7e00-c28f-7d09-4cf15739f37a'}}, 'origin': 'CUSTOMER', 'status': 'ACTIVE', 'tags': {}}

Model evidence (smithy_query, services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json):
  ListAIAgents -> GET /assistants/{assistantId}/aiagents, output aiAgentSummaries @required AIAgentSummaryList, paginated on nextToken/maxResults.
  AIAgentSummary.configuration targets AIAgentConfiguration; aiAgentId/assistantId target Uuid, aiAgentArn/assistantArn target Arn.
  ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId and .answerGenerationAIPromptId both target UuidWithQualifier, pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(:[A-Z0-9_$]+){0,1}$ — the qualifier suffix is part of the string value.
  CreateAIAgent -> POST /assistants/{assistantId}/aiagents models ValidationException at 400.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the emulator built from that checkout.
2. Cause 2: fixture qconnect-ai-agent-guardrail-identifier-grammar step task#6 — after a CreateAIAgent whose manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId is a bare UUID with no ':<QUALIFIER>' suffix (AWS refuses it 400), issue GET /assistants/{assistantId}/aiagents; the emulator returns an aiAgentSummaries element for that agent where the recording has none.
3. Cause 1: fixture qconnect-ai-agent-guardrail-identifier-grammar step task#8 — create a MANUAL_SEARCH AI Agent whose answerGenerationAIGuardrailId carries a version qualifier ('<uuid>:<QUALIFIER>'), then GET /assistants/{assistantId}/aiagents and read aiAgentSummaries[].configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId: the emulator returns the bare UUID instead of the qualified value that was supplied.
4. Compare each against the recorded response for the same step.
