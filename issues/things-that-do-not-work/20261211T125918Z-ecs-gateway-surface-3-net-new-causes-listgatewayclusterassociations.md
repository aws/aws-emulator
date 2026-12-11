Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.list-gateway-cluster-associations-rejects-malformed-inputs ecs.update-gateway-rejects-propagate-tags-outside-enum ecs.update-gateway-rejects-zero-alb-ceiling
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.list-gateway-cluster-associations-rejects-malformed-inputs|_refusal#14|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.update-gateway-rejects-propagate-tags-outside-enum|run#10|AssertionError|assert got == expected, f"propagateTags={value!r}: expected {expected!r}, got {got}"
Issue-Key: ecs.update-gateway-rejects-zero-alb-ceiling|run#25|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 16f8a7c638580c83d2c1a6d5e56cebce400c5d0c

# ecs gateway surface: 3 net-new causes — ListGatewayClusterAssociations accepts a nameless gateway ARN, UpdateGateway answers AccessDeniedException for a gateway that does not exist, and its maxAlbCount floor refusal is misworded

> _Note: this issue was identified against the code base at commit `16f8a7c638580c83d2c1a6d5e56cebce400c5d0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGateway

## Description
Three distinct root causes in the ECS `gateway` operation family, all reached by behavioral checks that exercise the refusal paths of ListGatewayClusterAssociations and UpdateGateway. None of these checks is marked ALREADY FILED or OWNED in the suite report, and no open issue carries their replay keys (the open ECS gateway issues 20261029T175650Z-ecs-7-net-new-root-causes-in-state.md, the DescribeGatewayResources stub issue and the ListGatewayRoutes stub issue are about other operations).

Cause 1 of 3: ListGatewayClusterAssociations does not validate the RESOURCE part of a gateway identifier.
AWS: Smithy (com.amazonaws.ecs#ListGatewayClusterAssociations) models `gateway` as "The name or Amazon Resource Name (ARN) of a gateway to filter the results by" and declares InvalidParameterException (HTTP 400, "The specified parameter isn't valid"). Recorded behavior: a gateway ARN whose resource part carries no gateway name — `arn:<partition>:ecs:<region>:<account>:gateway/` — is refused 400 InvalidParameterException with the message `The gateway identifier is invalid` (the whole sentence is fixed text; it names no request value).
Emulator: the call is ACCEPTED and answers HTTP 200 with `{"gatewayClusterAssociations": []}` (content-type application/x-amz-json-1.1). The handler only checks the ARN's region/account segments via `crate::state::request_arn_violation`, then derives a gateway name from the reference, which for this ARN is the empty string, so the filter simply matches no gateway and an empty page is served.
Why: a client that spells an identifier wrongly is told, with a 200, that the gateway holds no cluster associations — indistinguishable from a real empty listing. Validation bugs in caller code become silent empty results instead of the 400 AWS raises, and nothing ever surfaces the malformed identifier.
Fix: the input validation of the ListGatewayClusterAssociations handler (the identifier gate that runs before the store is read) must reject a gateway/cluster reference whose resource part names nothing, not only one whose region/account diverge.
Traces: ecs.list-gateway-cluster-associations-rejects-malformed-inputs. Note this check stops at the FIRST refusal assertion, so its later assertions (truncated cluster ARN -> InvalidParameterException "The cluster identifier is invalid"; unissued nextToken -> ClientException "Invalid nextToken"; maxResults 101 -> ClientException "maxResults must be between 1 and 100"; status [PENDING] -> ClientException "Invalid status filter value: PENDING") were never reached and are not claimed here; re-replay the check after fixing cause 1 to see whether they also diverge (the handler currently answers the nextToken refusal as InvalidParameterException, not ClientException).

Cause 2 of 3: UpdateGateway refuses a gateway this account does not have with AccessDeniedException instead of GatewayNotFoundException.
AWS: Smithy models GatewayNotFoundException for UpdateGateway at HTTP 400 — "The specified gateway wasn't found. Check that the gateway name or ARN is correct and that the gateway exists in your account and Region." Recorded behavior: UpdateGateway on a well-formed gateway ARN that resolves no gateway answers HTTP 400, code `GatewayNotFoundException`, message `Gateway not found: <gatewayArn>` — fixed text `Gateway not found: ` followed by the gateway reference taken verbatim from the request.
Emulator: answers HTTP 400 with code `AccessDeniedException` and message `You are not authorized to perform this operation on the specified gateway, or it does not exist.` The handler maps an unresolved gateway to `crate::state::GatewayWireRefusal::reference_denied()` (see the `.ok_or_else(crate::state::GatewayWireRefusal::reference_denied)` on the `update_gateway` store call). The code is also served at a status the model does not give it: AccessDeniedException is modeled at HTTP 403, so no AWS response pairs that code with 400.
Why: a client cannot tell "this gateway does not exist" from "you may not touch it". Create-if-absent and idempotent-update flows that branch on GatewayNotFoundException take the authorization branch instead and surface a spurious permissions error; SDK/CLI retry and error-classification logic keyed on the modeled code/status pair also diverges.
Fix: the gateway-lookup failure path of the UpdateGateway handler (and the shared `GatewayWireRefusal::reference_denied` refusal it borrows) must answer the operation's modeled GatewayNotFoundException with the not-found sentence naming the requested gateway.
Traces: ecs.update-gateway-rejects-propagate-tags-outside-enum (its first loop — the propagateTags enum refusals for 'SERVICE', 'gateway', 'none' — passes; the failure is the GATEWAY/NONE leg that reaches the gateway lookup).

Cause 3 of 3: the UpdateGateway maxAlbCount floor refusal carries the wrong message text.
AWS: recorded behavior only (the model declares InvalidParameterException for UpdateGateway but states no range on maxAlbCount). A `configuration.hostSharedAlb.maxAlbCount` of 0 is refused 400 InvalidParameterException with message `maxAlbCount must be at least 1, got 0` — fixed text `maxAlbCount must be at least `, then the floor (1), then `, got `, then the value the request carried.
Emulator: the same call is refused with the right code but the message `maxAlbCount must be greater than 0`, produced by `crate::state::gateway_max_alb_count_violation` — it states neither the floor as a limit value nor the rejected value.
Why: the error message is part of the contract; a client or operator parsing or logging the refusal gets neither the limit nor the offending value, and message-matching assertions in caller code and tooling fail against the emulator.
Fix: the shared maxAlbCount validation helper's message (used by both the create and update of a gateway) must word the refusal as AWS does, interpolating the floor and the requested value.
Traces: ecs.update-gateway-rejects-zero-alb-ceiling. The check stops at this assertion, so its later assertions (that the refused update leaves status/deletionProtection/maxAlbCount/httpDesync untouched, and that the same update with a ceiling of 1 settles UPDATE_COMPLETE with maxAlbCount 1 and httpDesync strictest) were never reached and are not claimed here.

## Evidence
Cause 1 — ecs.list-gateway-cluster-associations-rejects-malformed-inputs:
  expected: ('InvalidParameterException', 'The gateway identifier is invalid', 400)
  actual:   AssertionError: expected the call to be refused, but it succeeded: {'gatewayClusterAssociations': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  request:  list_gateway_cluster_associations(gateway='arn:<partition>:ecs:<region>:<account>:gateway/')

Cause 2 — ecs.update-gateway-rejects-propagate-tags-outside-enum:
  expected: (400, 'GatewayNotFoundException', 'Gateway not found: <gateway-arn>')
  actual:   (400, 'AccessDeniedException', 'You are not authorized to perform this operation on the specified gateway, or it does not exist.')
  request:  update_gateway(gateway=<ARN of a gateway that does not exist>, infrastructureRoleArn=..., configuration={'hostSharedAlb': {'httpDesync': 'defensive'}}, propagateTags='GATEWAY' | 'NONE')
  model:    UpdateGateway errors include GatewayNotFoundException (400) and AccessDeniedException (403) — the emulator pairs the AccessDenied code with 400.

Cause 3 — ecs.update-gateway-rejects-zero-alb-ceiling:
  expected: ('InvalidParameterException', 'maxAlbCount must be at least 1, got 0')
  actual:   ('InvalidParameterException', 'maxAlbCount must be greater than 0')
  request:  update_gateway(gateway=<live gateway ARN>, infrastructureRoleArn=..., deletionProtection=False, configuration={'hostSharedAlb': {'maxAlbCount': 0, 'httpDesync': 'strictest'}})

Handler/validation sites observed in the checkout:
  services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/list_gateway_cluster_associations.rs:162-203 (region/account-only ARN gate, then name-derived filter)
  services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/update_gateway.rs:226-251 (maxAlbCount violation message; unresolved-gateway refusal via GatewayWireRefusal::reference_denied)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point an ECS client at it.
2. Cause 1: create a gateway and a cluster, associate them, then call ListGatewayClusterAssociations with gateway='arn:aws:ecs:<region>:<account>:gateway/' (ARN with an empty resource name). Observe HTTP 200 with an empty gatewayClusterAssociations list; AWS refuses 400 InvalidParameterException 'The gateway identifier is invalid'.
3. Cause 2: call UpdateGateway with gateway set to a well-formed gateway ARN for a gateway that was never created (same region/account as the caller), infrastructureRoleArn set, configuration={'hostSharedAlb': {'httpDesync': 'defensive'}} and propagateTags='GATEWAY'. Observe 400 AccessDeniedException with the 'not authorized ... or it does not exist' sentence; AWS answers 400 GatewayNotFoundException 'Gateway not found: <that ARN>'.
4. Cause 3: create a gateway with configuration.hostSharedAlb.maxAlbCount=4, then call UpdateGateway on it with configuration={'hostSharedAlb': {'maxAlbCount': 0, 'httpDesync': 'strictest'}}. Observe InvalidParameterException 'maxAlbCount must be greater than 0'; AWS answers InvalidParameterException 'maxAlbCount must be at least 1, got 0'.
5. Re-replay the three checks listed in trace_ids to confirm.
