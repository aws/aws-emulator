Issue-Source: trace-sweep-divergence
Issue-Trace: bacc-payment-connector-create-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bacc-payment-connector-create-length-bounds bacc-payment-connector-delete-id-length-bounds bedrock-agentcore-control-agentcore-traj-runtime-lookup-from-log-group-name bedrock-agentcore-control-delete-gateway-rule-rule-id-length-edge bedrock-agentcore-control-get-gateway-rule-rule-id-length-edge bedrock-agentcore-control-payment-connector-get-id-length-edge bedrock-agentcore-control-payment-connector-update-id-length-edge bedrock-agentcore-control-payment-error-paths payment-manager-create-authorizer-type-enum-edge bedrock-agentcore-control-update-gateway-rule-rule-id-and-priority-edges payment-manager-delete-id-and-token-length-edge
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeletePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetAgentRuntime|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteGatewayRule|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetGatewayRule|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetPaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdatePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentManager|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateGatewayRule|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeletePaymentManager|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: fab85612ca9c90684859394b59d3ec37d18f426e

# bedrock-agentcore-control aggregate ValidationException clauses ordered length-before-pattern on ten more operations

> _Note: this issue was identified against the code base at commit `fab85612ca9c90684859394b59d3ec37d18f426e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePaymentConnector

## Description
TEN net-new wire divergences in the bedrock-agentcore-control emulator, all of the same fault: when ONE request member violates BOTH its @pattern and its @length constraint, the emulator renders the two clauses of the aggregate "N validation errors detected: " message in the OPPOSITE order from AWS. AWS emits the regular-expression clause FIRST and the length clause SECOND; the emulator emits length first, pattern second. Status (400), error code (ValidationException), the clause wording, the echoed value, the member path, the quoted (anchor-stripped) pattern and the quoted limit all match AWS - only the order of the two clauses differs.

The fixed text of this message class is: "<N> validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "' failed to satisfy constraint: Member must have length less than or equal to ", and the "; " clause separator. The variable parts are the violation count, the rejected value (taken from the request), the member name, and the pattern and max length (taken from the model). The long 'mmm-m-m-...' / 'Connxxxx...' / UUID-ish values quoted in the traces below are just the fixture's probe values filling that template; they are NOT part of the requirement.

Related open issue that does NOT cover these ten causes: 20261231T001332Z-bedrock-agentcore-control-aggregate-validationexception-clauses-are-ordered.md names the same root fault but its replay keys bind only DeleteGatewayRateLimit, GetGatewayRateLimit, UpdateGatewayRateLimit, GetConfigurationBundle and a DeleteBrowserProfile state cause. None of the ten operations below is exercised by it, so its fix will not be verified against them. All 10 causes here must be fixed before this issue is closed.

Cause 1 of 10: CreatePaymentConnector orders the `name` pattern and length clauses inversely.
AWS: Smithy CreatePaymentConnector (POST /payments/managers/{paymentManagerId}/connectors, 202), input member name -> PaymentConnectorName, required, @length min 1 max 48, @pattern ^[a-zA-Z][a-zA-Z0-9_]{0,47}$; modeled error ValidationException, errorKind client, httpError 400. For a name that is longer than 48 characters AND breaks the pattern, the recording shows 400 ValidationException whose message puts the "Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}" clause FIRST and "Member must have length less than or equal to 48" SECOND.
Emulator: 400 ValidationException, both clauses correct and correctly worded, but length first and pattern second.
Why: a client, SDK conformance test or error renderer that reads the FIRST reported violation is told a different primary cause than AWS reports for the same request, so a repair/retry path driven by the leading clause repairs the wrong constraint; a whole-message comparison against AWS fails outright.
Fix: the crate's shared request-constraint reporter - the code that collects a member's @length and @pattern violations and renders them into the aggregate "N validation errors detected" sentence - must emit the pattern clause before the length clause for the same member. The per-operation handlers are correct.
Traces: bacc-payment-connector-create-length-bounds#task#1 (also #task#3).

Cause 2 of 10: DeletePaymentConnector orders the `paymentManagerId` clauses inversely.
AWS: Smithy DeletePaymentConnector (DELETE /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}), paymentManagerId -> PaymentManagerId, @httpLabel, required, @length min 12 max 211, @pattern ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$; ValidationException 400. Recording: pattern clause first ("Member must satisfy regular expression pattern: ([0-9a-z][-]?){1,100}-[0-9a-z]{10}"), length clause second ("Member must have length less than or equal to 211").
Emulator: same two clauses, reversed.
Why: same as cause 1, on the connector delete path.
Fix: same shared constraint reporter, reached from DeletePaymentConnector's httpLabel validation.
Traces: bacc-payment-connector-delete-id-length-bounds#task#1 (also #task#2).

Cause 3 of 10: GetAgentRuntime orders the `agentRuntimeVersion` clauses inversely.
AWS: Smithy GetAgentRuntime (GET /runtimes/{agentRuntimeId}/), input member agentRuntimeVersion -> AgentRuntimeVersion, @httpQuery("version"), @length min 1 max 5, @pattern ^([1-9][0-9]{0,4})$; ValidationException 400. For a version value that is both over 5 characters and non-numeric, the recording shows the pattern clause first ("Member must satisfy regular expression pattern: ([1-9][0-9]{0,4})") then the length clause ("Member must have length less than or equal to 5").
Emulator: same two clauses, reversed.
Why: same as cause 1, on a query-parameter member - a caller passing a symbolic version string is told the length is the primary problem rather than the syntax.
Fix: same shared constraint reporter, reached from GetAgentRuntime's query-parameter validation.
Traces: bedrock-agentcore-control-agentcore-traj-runtime-lookup-from-log-group-name#task#6.

Cause 4 of 10: DeleteGatewayRule orders the `ruleId` clauses inversely.
AWS: Smithy DeleteGatewayRule (DELETE /gateways/{gatewayIdentifier}/rules/{ruleId}), ruleId -> GatewayRuleId, @httpLabel, required, @length min 36 max 36, @pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$; ValidationException 400. For a 37-character near-UUID the recording puts the pattern clause first and "Member must have length less than or equal to 36" second.
Emulator: same two clauses, reversed.
Why: same as cause 1, on the gateway-rule delete path.
Fix: same shared constraint reporter, reached from DeleteGatewayRule's httpLabel validation.
Traces: bedrock-agentcore-control-delete-gateway-rule-rule-id-length-edge#task#1.

Cause 5 of 10: GetGatewayRule orders the same `ruleId` clauses inversely.
AWS: Smithy GetGatewayRule (GET /gateways/{gatewayIdentifier}/rules/{ruleId}), ruleId -> GatewayRuleId, @httpLabel, required, @length min 36 max 36, same @pattern; ValidationException 400. Recording: pattern clause first, length clause second.
Emulator: reversed.
Why: same as cause 1, on the gateway-rule read path.
Fix: same shared constraint reporter, reached from GetGatewayRule's httpLabel validation.
Traces: bedrock-agentcore-control-get-gateway-rule-rule-id-length-edge#task#1.

Cause 6 of 10: UpdateGatewayRule orders the same `ruleId` clauses inversely.
AWS: Smithy UpdateGatewayRule (PATCH /gateways/{gatewayIdentifier}/rules/{ruleId}), ruleId -> GatewayRuleId, @httpLabel, required, @length min 36 max 36, same @pattern; ValidationException 400. Recording: pattern clause first, length clause second.
Emulator: reversed.
Why: same as cause 1, on the gateway-rule update path.
Fix: same shared constraint reporter, reached from UpdateGatewayRule's httpLabel validation.
Traces: bedrock-agentcore-control-update-gateway-rule-rule-id-and-priority-edges#task#1.

Cause 7 of 10: GetPaymentConnector orders the `paymentManagerId` clauses inversely.
AWS: Smithy GetPaymentConnector (GET /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}), paymentManagerId -> PaymentManagerId, @httpLabel, required, @length min 12 max 211, @pattern ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$; ValidationException 400. Recording: pattern clause first, length clause second.
Emulator: reversed.
Why: same as cause 1, on the connector read path.
Fix: same shared constraint reporter, reached from GetPaymentConnector's httpLabel validation.
Traces: bedrock-agentcore-control-payment-connector-get-id-length-edge#task#1 (also #task#3).

Cause 8 of 10: UpdatePaymentConnector orders the `paymentManagerId` clauses inversely.
AWS: Smithy UpdatePaymentConnector (PATCH /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}), paymentManagerId -> PaymentManagerId, @httpLabel, required, @length min 12 max 211, same @pattern; ValidationException 400. Recording: pattern clause first, length clause second.
Emulator: reversed.
Why: same as cause 1, on the connector update path.
Fix: same shared constraint reporter, reached from UpdatePaymentConnector's httpLabel validation.
Traces: bedrock-agentcore-control-payment-connector-update-id-length-edge#task#1 (also #task#3).

Cause 9 of 10: CreatePaymentManager orders the `name` clauses inversely.
AWS: Smithy CreatePaymentManager (POST /payments/managers, 202), input member name -> PaymentManagerName, required, @length min 1 max 48, @pattern ^[a-zA-Z][a-zA-Z0-9]{0,47}$; ValidationException 400. For a 48+-character name that also starts with a digit (breaking the pattern), the recording puts "Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9]{0,47}" first and "Member must have length less than or equal to 48" second.
Emulator: reversed.
Why: same as cause 1, on the payment-manager create path; this cluster spans three recorded steps, so it is the most frequently hit instance.
Fix: same shared constraint reporter, reached from CreatePaymentManager's input validation.
Traces: bedrock-agentcore-control-payment-error-paths#task#1 (also payment-manager-create-authorizer-type-enum-edge#task#2 and #task#3).

Cause 10 of 10: DeletePaymentManager orders the `paymentManagerId` clauses inversely.
AWS: Smithy DeletePaymentManager (DELETE /payments/managers/{paymentManagerId}), paymentManagerId -> PaymentManagerId, @httpLabel, required, @length min 12 max 211, @pattern ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$; ValidationException 400. Recording: pattern clause first, length clause second.
Emulator: reversed.
Why: same as cause 1, on the payment-manager delete path.
Fix: same shared constraint reporter, reached from DeletePaymentManager's httpLabel validation.
Traces: payment-manager-delete-id-and-token-length-edge#task#1.

## Evidence
All ten clusters: expected HTTP 400 / actual HTTP 400, error code ValidationException in both, single diverging key $.message, verdict mismatch.

Cause 1 - fixture bacc-payment-connector-create-length-bounds, step task#1, CreatePaymentConnector. Replay detail: expected "2 validation errors detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 48; Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}"... NOTE the recorded AWS message is the one with the PATTERN clause first; the emulator served the LENGTH clause first. Verbatim from replay: expected "...at 'name' failed to satisfy constraint: Member must have length less than or equal to 48; ... Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}" vs got "... Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}; ... Member must have length less than or equal to 48" - i.e. the two clauses appear in swapped order between expected and actual. <name> is the over-long probe name from the request and is not part of the requirement.

Cause 2 - fixture bacc-payment-connector-delete-id-length-bounds, step task#1, DeletePaymentConnector, 400/400: the same two clauses on 'paymentManagerId' (limit 211, pattern ([0-9a-z][-]?){1,100}-[0-9a-z]{10}) appear in swapped order between expected and actual.

Cause 3 - fixture bedrock-agentcore-control-agentcore-traj-runtime-lookup-from-log-group-name, step task#6, GetAgentRuntime, 400/400: expected "2 validation errors detected: Value 'DEFAULT' at 'agentRuntimeVersion' failed to satisfy constraint: Member must have length less than or equal to 5; Value 'DEFAULT' at 'agentRuntimeVersion' failed to satisfy constraint: Member must satisfy regular expression pattern: ([1-9][0-9]{0,4})", got the same two clauses in the other order.

Cause 4 - fixture bedrock-agentcore-control-delete-gateway-rule-rule-id-length-edge, step task#1, DeleteGatewayRule, 400/400: the 'ruleId' length-36 clause and the UUID-pattern clause appear in swapped order.

Cause 5 - fixture bedrock-agentcore-control-get-gateway-rule-rule-id-length-edge, step task#1, GetGatewayRule, 400/400: byte-identical divergence to cause 4.

Cause 6 - fixture bedrock-agentcore-control-update-gateway-rule-rule-id-and-priority-edges, step task#1, UpdateGatewayRule, 400/400: byte-identical divergence to cause 4.

Cause 7 - fixture bedrock-agentcore-control-payment-connector-get-id-length-edge, step task#1, GetPaymentConnector, 400/400: 'paymentManagerId' length-211 and pattern clauses swapped.

Cause 8 - fixture bedrock-agentcore-control-payment-connector-update-id-length-edge, step task#1, UpdatePaymentConnector, 400/400: same as cause 7.

Cause 9 - fixture bedrock-agentcore-control-payment-error-paths, step task#1, CreatePaymentManager, 400/400: 'name' length-48 and pattern ([a-zA-Z][a-zA-Z0-9]{0,47}) clauses swapped; affected also covers payment-manager-create-authorizer-type-enum-edge#task#2 and #task#3.

Cause 10 - fixture payment-manager-delete-id-and-token-length-edge, step task#1, DeletePaymentManager, 400/400: 'paymentManagerId' length-211 and pattern clauses swapped.

In every cluster the only difference is the order of the two clauses inside the "2 validation errors detected: " sentence; both clauses individually match AWS's fixed text and the model-derived pattern/limit.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus).
2. For each cause, send a request in which ONE member breaks both its @length maximum and its @pattern, then compare the order of the two clauses inside $.message:
   - Cause 1: POST /payments/managers/{paymentManagerId}/connectors with a `name` longer than 48 characters that also breaks ^[a-zA-Z][a-zA-Z0-9_]{0,47}$ (fixture bacc-payment-connector-create-length-bounds, step task#1).
   - Cause 2: DELETE /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId} with a paymentManagerId longer than 211 characters that also breaks ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$ (fixture bacc-payment-connector-delete-id-length-bounds, step task#1).
   - Cause 3: GET /runtimes/{agentRuntimeId}/?version=DEFAULT (fixture bedrock-agentcore-control-agentcore-traj-runtime-lookup-from-log-group-name, step task#6).
   - Cause 4: DELETE /gateways/{gatewayIdentifier}/rules/{ruleId} with a 37-character near-UUID ruleId (fixture bedrock-agentcore-control-delete-gateway-rule-rule-id-length-edge, step task#1).
   - Cause 5: the same ruleId via GET on that URI (fixture bedrock-agentcore-control-get-gateway-rule-rule-id-length-edge, step task#1).
   - Cause 6: the same ruleId via PATCH on that URI (fixture bedrock-agentcore-control-update-gateway-rule-rule-id-and-priority-edges, step task#1).
   - Cause 7: GET /payments/managers/{over-211-char bad paymentManagerId}/connectors/{paymentConnectorId} (fixture bedrock-agentcore-control-payment-connector-get-id-length-edge, step task#1).
   - Cause 8: the same via PATCH (fixture bedrock-agentcore-control-payment-connector-update-id-length-edge, step task#1).
   - Cause 9: POST /payments/managers with a 48+-character `name` beginning with a digit (fixture bedrock-agentcore-control-payment-error-paths, step task#1).
   - Cause 10: DELETE /payments/managers/{over-211-char bad paymentManagerId} (fixture payment-manager-delete-id-and-token-length-edge, step task#1).
3. In each case AWS's message puts the "Member must satisfy regular expression pattern: ..." clause first and "Member must have length less than or equal to <max>" second; the emulator reverses them.
