Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-rule-routing-workflow
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-rule-routing-workflow bedrock-agentcore-control-gateway-target-workflow
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteGatewayRule|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteGatewayRule|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|DeleteGatewayRule|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|DeleteGatewayTarget|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteGatewayTarget|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|DeleteGatewayTarget|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# Gateway sub-resource deletes ignore the parent gateway's state and answer 404 instead of 400

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGatewayRule

## Description
2 causes. Deleting a sub-resource of a gateway that is still being created must be refused for the PARENT's state, not for the child's existence. The emulator resolves the child first (and, while the gateway is still CREATING, the child is not in state at all), so both delete paths answer 404 ResourceNotFoundException where AWS answers 400 ValidationException naming the gateway's state. The shared fault is ordering: the parent-gateway state gate is missing from (or runs after) the child lookup in both handlers.

Cause 1 of 2: DeleteGatewayRule does not gate on the parent gateway's state.
AWS: Smithy: DeleteGatewayRule DELETE /gateways/{gatewayIdentifier}/rules/{ruleId}, http code 202, modelled errors include ValidationException (httpError 400, 'The input fails to satisfy the constraints specified by the service.') and ResourceNotFoundException (404). The recording shows AWS answering 400 with x-amzn-errortype 'ValidationException' and the message 'Gateway <gatewayIdentifier> is not in READY state. Current status: <GatewayStatus>'. Fixed text: 'Gateway ', ' is not in READY state. Current status: '; variable parts: the gatewayIdentifier taken from the request URI label and the gateway's current status taken from emulator state (the recording's instance reads 'Gateway sim2real-probe-gwrule-a479c794-jao8ba6gtg is not in READY state. Current status: Creating' — that name and that status are the recording's values, not the template).
Emulator: 404 with x-amzn-errortype 'ResourceNotFoundException' and the message "GatewayRule 00000000-0000-0000-0000-000000000000 not found" — it reports the rule as absent instead of reporting the gateway as not READY, and it echoes an all-zero rule id rather than the ruleId from the request.
Why: a client that creates a gateway and then tears a rule down while the gateway is still coming up sees a non-retryable 404 'not found' and concludes the rule was already deleted, when AWS is telling it to wait for the gateway to reach READY and retry. Retry logic keyed on ValidationException/'not in READY state' never fires, and 404-tolerant teardown code silently leaks the rule.
Fix: the DeleteGatewayRule handler — load the parent gateway by gatewayIdentifier and refuse with ValidationException when its status is not READY, before resolving ruleId.
Traces: bedrock-agentcore-control-gateway-rule-routing-workflow#task#4.

Cause 2 of 2: DeleteGatewayTarget does not gate on the parent gateway's state.
AWS: Smithy: DeleteGatewayTarget DELETE /gateways/{gatewayIdentifier}/targets/{targetId}/, http code 202, same modelled error set (ValidationException 400, ResourceNotFoundException 404). The recording shows AWS answering 400 with x-amzn-errortype 'ValidationException' and the message 'Cannot perform operation DeleteGatewayTarget when gateway is in <status> status'. Fixed text: 'Cannot perform operation ', ' when gateway is in ', ' status'; variable parts: the operation name and the parent gateway's current status from state (the recording's instance reads 'Cannot perform operation DeleteGatewayTarget when gateway is in CREATING status'). Note AWS words this refusal differently from the rule case even though both are the same ValidationException class, so the two messages are not interchangeable.
Emulator: 404 with x-amzn-errortype 'ResourceNotFoundException' and the message "Failed to retrieve target because it doesn't exist. Retry the request with a different resource identifier."
Why: same as cause 1 — the caller is told the target does not exist (and to use a different identifier) rather than that the gateway is not in a state that permits the delete, so it stops retrying and the target is never removed.
Fix: the DeleteGatewayTarget handler — the same parent-gateway state gate ahead of the targetId lookup.
Traces: bedrock-agentcore-control-gateway-target-workflow#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — DeleteGatewayRule, fixture bedrock-agentcore-control-gateway-rule-routing-workflow step task#4:
  status: expected 400, got 404
  $.message: expected 'Gateway sim2real-probe-gwrule-a479c794-jao8ba6gtg is not in READY state. Current status: Creating', got 'GatewayRule 00000000-0000-0000-0000-000000000000 not found'
  $headers.x-amzn-errortype: expected 'ValidationException', got 'ResourceNotFoundException'

Cause 2 — DeleteGatewayTarget, fixture bedrock-agentcore-control-gateway-target-workflow step task#4:
  status: expected 400, got 404
  $.message: expected 'Cannot perform operation DeleteGatewayTarget when gateway is in CREATING status', got "Failed to retrieve target because it doesn't exist. Retry the request with a different resource identifier."
  $headers.x-amzn-errortype: expected 'ValidationException', got 'ResourceNotFoundException'

Model: both operations declare ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); ValidationException carries required members message and reason plus an optional fieldList. GatewayRuleStatus = [CREATING, ACTIVE, UPDATING, DELETING]; TargetStatus includes CREATING and READY.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture bedrock-agentcore-control-gateway-rule-routing-workflow and stop at step task#4: a DeleteGatewayRule issued while the parent gateway is still coming up. Observe 404/ResourceNotFoundException instead of 400/ValidationException with the 'Gateway ... is not in READY state. Current status: ...' message.
3. Replay fixture bedrock-agentcore-control-gateway-target-workflow and stop at step task#4: a DeleteGatewayTarget issued while the parent gateway is CREATING. Observe 404/ResourceNotFoundException instead of 400/ValidationException with the 'Cannot perform operation DeleteGatewayTarget when gateway is in CREATING status' message.
