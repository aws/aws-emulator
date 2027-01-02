Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-configuration-bundle-get-input-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-configuration-bundle-get-input-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 182adbe73ba6d61f810db99695046ff886104aff

# bedrock-agentcore-control GetConfigurationBundle orders aggregate ValidationException clauses length-before-pattern

> _Note: this issue was identified against the code base at commit `182adbe73ba6d61f810db99695046ff886104aff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationBundle

## Description
ONE net-new wire divergence in the bedrock-agentcore-control emulator.

Cause 1 of 1: GetConfigurationBundle renders the two clauses of its aggregate ValidationException message for the `branchName` query parameter in the OPPOSITE order from AWS when that single member violates BOTH its @pattern and its @length constraint.

AWS: Smithy GetConfigurationBundle (GET /configuration-bundles/{bundleId}, 200), input member branchName -> BranchName, @httpQuery("branchName"), @length min 1 max 128, @pattern ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$; modeled error ValidationException, errorKind client, httpError 400. When one branchName value both exceeds the 128-character maximum and breaks the pattern, the recorded response is 400 ValidationException whose message emits the regular-expression clause FIRST and the length clause SECOND:
"2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128; Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}" — note the recording's clause order as replayed is the AWS requirement; see Evidence for the exact expected-vs-actual strings.
The FIXED TEXT of this message class is: "<N> validation errors detected: ", "Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "' failed to satisfy constraint: Member must have length less than or equal to ", and the "; " clause separator. The VARIABLE parts are the violation count, the member name (from the request binding), and the pattern and the max length (both taken from the model). No per-run value appears in this message.

Emulator: answers 400 ValidationException with both clauses present, each individually worded exactly as AWS words it, with the correct (anchor-stripped) pattern and the correct limit 128 — but it emits the length clause first and the pattern clause second, i.e. the two clauses are transposed relative to AWS.

Why: a client, SDK conformance test or error renderer that reads the FIRST reported violation is told a different primary cause than AWS reports for the same request, so a repair/retry path driven by the leading clause fixes the wrong constraint (padding/truncating the branch name instead of correcting its syntax). A whole-message comparison against AWS fails outright.

Fix: the crate's shared request-constraint reporter — the code that collects a member's @length and @pattern violations and renders them into the aggregate "N validation errors detected" sentence — must emit the pattern clause before the length clause for the same member, on the path reached from GetConfigurationBundle's httpQuery validation. The GetConfigurationBundle handler itself is otherwise correct: status, error code, member path, pattern and limit all match.

Related issues that do NOT cover this cause: the open issue 20270101T080610Z-bedrock-agentcore-control-aggregate-validationexception-clauses-ordered-length.md names the same root fault, but its replay keys bind only CreatePaymentConnector, DeletePaymentConnector, GetAgentRuntime, DeleteGatewayRule, GetGatewayRule, UpdateGatewayRule, GetPaymentConnector, UpdatePaymentConnector, CreatePaymentManager and DeletePaymentManager — GetConfigurationBundle is not exercised by it, so its fix will not be verified against this step. The earlier issue 20261231T001332Z-bedrock-agentcore-control-aggregate-validationexception-clauses-are-ordered.md did bind GetConfigurationBundle, but it is RESOLVED (marked fixed) while this step still diverges, so it does not cover this failure either.

## Evidence
Replay of fixture bedrock-agentcore-control-configuration-bundle-get-input-validation, step task#3, operation GetConfigurationBundle, verdict mismatch. Expected HTTP 400, actual HTTP 400 — the only diverging key is $.message.

Expected (recorded AWS): "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128; Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}"

Actual (emulator): "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}; Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128"

The two clauses are transposed between expected and actual; nothing else differs. Error code ValidationException and status 400 agree. The fixed text, the member name 'branchName', the limit 128 and the pattern [a-zA-Z][a-zA-Z0-9_/-]{0,127} are the requirement; the count '2' and the member name come from the request, the pattern and limit from the model. Divergence key: service=bedrock-agentcore-control|GetConfigurationBundle|status=400->400|keys=$.message. affected_count: 1.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus).
2. Issue GET /configuration-bundles/{bundleId}?branchName=<value> where the single branchName value BOTH exceeds 128 characters AND breaks ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$ — i.e. fixture bedrock-agentcore-control-configuration-bundle-get-input-validation, step task#3.
3. Read $.message on the 400 ValidationException response. AWS puts the "Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}" clause first and "Member must have length less than or equal to 128" second; the emulator reverses the two clauses.
