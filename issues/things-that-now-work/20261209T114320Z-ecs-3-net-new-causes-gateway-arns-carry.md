Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.describe-gateway-resources-rejects-invalid-identifier-and-token ecs.gateway-cluster-associations-filter-by-cluster-and-status ecs.gateway-routes-page-one-route-at-a-time ecs.list-gateway-cluster-associations-pages-by-max-results-with-next-token ecs.list-gateway-cluster-associations-rejects-malformed-inputs ecs.list-gateways-pages-by-max-results-with-next-token ecs.update-gateway-rejects-zero-alb-ceiling ecs.update-gateway-rejects-propagate-tags-outside-enum ecs.list-services-by-namespace-token-for-another-namespace-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.describe-gateway-resources-rejects-invalid-identifier-and-token|_make_gateway#5|AssertionError|assert re.match(_GATEWAY_ARN.format(partition=re.escape(role_arn.split(":")[1]), region=ctx.region, account=ctx.account, name=re.escape(name)), arn), (
Issue-Key: ecs.gateway-cluster-associations-filter-by-cluster-and-status|_make_gateway#6|AssertionError|assert re.match(_GATEWAY_ARN.format(partition=re.escape(role_arn.split(":")[1]), region=ctx.region, account=ctx.account, name=re.escape(name)), arn), (
Issue-Key: ecs.gateway-routes-page-one-route-at-a-time|run#28|AssertionError|assert re.fullmatch(
Issue-Key: ecs.list-gateway-cluster-associations-pages-by-max-results-with-next-token|_make_gateway#6|AssertionError|assert re.match(_GATEWAY_ARN.format(partition=re.escape(role_arn.split(":")[1]), region=ctx.region, account=ctx.account, name=re.escape(name)), arn), (
Issue-Key: ecs.list-gateway-cluster-associations-rejects-malformed-inputs|_make_gateway#6|AssertionError|assert re.match(_GATEWAY_ARN.format(partition=re.escape(role_arn.split(":")[1]), region=ctx.region, account=ctx.account, name=re.escape(name)), arn), (
Issue-Key: ecs.list-gateways-pages-by-max-results-with-next-token|_make_gateway#5|AssertionError|assert re.match(_GATEWAY_ARN.format(partition=re.escape(role_arn.split(":")[1]), region=ctx.region, account=ctx.account, name=re.escape(name)), arn), (
Issue-Key: ecs.update-gateway-rejects-zero-alb-ceiling|run#19|AssertionError|assert re.fullmatch(
Issue-Key: ecs.update-gateway-rejects-propagate-tags-outside-enum|run#9|AssertionError|assert got == expected, f"propagateTags={value!r}: expected {expected!r}, got {(status, code, message)!r}"
Issue-Key: ecs.list-services-by-namespace-token-for-another-namespace-rejected|run#30|AssertionError|assert got == ("InvalidParameterException", _FILTER_CHANGED), (
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecs: 3 net-new causes — gateway ARNs carry no gateway id, the propagateTags refusal message is emulator-authored, and a namespace-switched nextToken is refused with the wrong message

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGateway

## Description
Three net-new ECS control-plane causes found by the behavioral replay of this checkout. They are bundled because they are all in the ecs service crate's gateway/pagination surface, but they are THREE independent root causes and all three must be closed before this issue is submitted. Neighbouring open issues 20261029T175650Z-ecs-7-net-new-root-causes-in-state.md, 20261208T075404Z-ecs-refusals-carry-the-wrong-exception-type-and.md and 20261208T152337Z-ecs-2-net-new-causes-an-ec2-launch.md touch the same crate but carry none of these checks' replay keys and none of these behaviours.

Cause 1 of 3: CreateGateway returns a gatewayArn whose resource segment is gateway/<name>, with the gateway's own id segment missing.
AWS: Smithy com.amazonaws.ecs#CreateGateway -> CreateGatewayResponse.gatewayArn, documented only as "The Amazon Resource Name (ARN) of the gateway" — the model puts no pattern on it, so recorded behavior only: a gateway ARN has the form arn:<partition>:ecs:<region>:<account>:gateway/<gateway-name>/<gateway-id>, where <gateway-id> is a 36-character id of lowercase hex and dashes (a UUID) that the service mints per gateway; the name alone is not the resource identifier. The partition, region, account, name and id are all values of the request/state, not fixed text.
Emulator: CreateGateway answers 200 with gatewayArn 'arn:aws:ecs:<region>:<account>:gateway/<name>' — the trailing /<gateway-id> segment is simply absent (the recorded example from this run was .../gateway/sim2real-ecsgw-dr-196ec1b4e9ec, whose last segment is the check's generated NAME, not an id). The ARN is minted by crate::state::gateway_arn(&region, &input.name), called from services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/create_gateway.rs:293, and stored on GatewayRecord.arn, so every gateway read echoes the same short form.
Why: the ARN is the only handle a client has on the gateway; anything that parses it for the gateway id (or just round-trips it into DescribeGateways / ListGateways / the gateway-cluster-association and gateway-route calls, or into IAM resource policies and CloudFormation references) is handed a value of the wrong shape. In this run the bad ARN is the FIRST assertion of seven gateway checks, so none of the gateway describe/list/pagination/refusal behaviour behind it is exercised at all.
Fix: gateway ARN minting in the ecs crate's state (crate::state::gateway_arn and the GatewayRecord it fills) — generate and persist a per-gateway id, append it as the last ARN segment, and have every gateway reader serialize the stored ARN.
Traces: ecs.describe-gateway-resources-rejects-invalid-identifier-and-token, ecs.gateway-cluster-associations-filter-by-cluster-and-status, ecs.gateway-routes-page-one-route-at-a-time, ecs.list-gateway-cluster-associations-pages-by-max-results-with-next-token, ecs.list-gateway-cluster-associations-rejects-malformed-inputs, ecs.list-gateways-pages-by-max-results-with-next-token, ecs.update-gateway-rejects-zero-alb-ceiling.

Cause 2 of 3: UpdateGateway refuses an out-of-enum propagateTags with an emulator-authored message.
AWS: Smithy com.amazonaws.ecs#UpdateGateway.propagateTags targets PropagateGatewayTags, whose value set is [NONE, GATEWAY]; the operation models InvalidParameterException (HTTP 400). The recorded refusal is HTTP 400, code InvalidParameterException, message "Invalid propagateTags 'SERVICE'. Valid values are: [GATEWAY, NONE]". Fixed text: "Invalid propagateTags '", then "'. Valid values are: [" ... "]"; the quoted value ('SERVICE' here) is the value from the request, and the bracketed list is the enum's values (the check normalises their order, so the set — not the order — is the requirement).
Emulator: HTTP 400 InvalidParameterException with message 'propagate tags should be one of [GATEWAY,NONE]' — a sentence AWS never emits, naming neither the offending value nor the member in AWS's wording.
Why: the status and code are right, so the message is the only thing distinguishing which member was wrong; operators and log-matching clients that key on AWS's text get no match, and the rejected value is not echoed, so a caller cannot tell which of several enum members it got wrong.
Fix: the UpdateGateway handler's propagateTags validation in the ecs crate (the shared enum-refusal message helper in state.rs that composes this text) — emit AWS's wording with the request's value interpolated and the enum's values listed.
Traces: ecs.update-gateway-rejects-propagate-tags-outside-enum.

Cause 3 of 3: ListServicesByNamespace refuses a nextToken replayed with a different namespace as a malformed token instead of as a changed filter.
AWS: Smithy com.amazonaws.ecs#ListServicesByNamespace is @paginated (inputToken/outputToken nextToken, items serviceArns, pageSize maxResults) with required namespace, and models InvalidParameterException (HTTP 400). A token minted for one namespace and sent back with another namespace is refused HTTP 400 InvalidParameterException with message "Pagination token exception in operation 'ListEcsServices': filter parameters changed in the request" — the whole sentence is fixed text (the operation name AWS names in it is its own internal name, ListEcsServices); it is a changed-filter refusal, not a bad-token refusal.
Emulator: HTTP 400 InvalidParameterException 'Invalid nextToken.' — the token is treated as malformed/unknown rather than as a valid token used with a changed filter.
Why: the two refusals mean opposite things to a paginating client. 'Invalid nextToken.' tells a caller its cursor is corrupt (so it restarts the whole walk or reports a bug), while AWS tells it the REQUEST's filter changed mid-walk (so it must re-issue consistent parameters). A client's pagination error handling therefore takes the wrong branch.
Fix: the ListServicesByNamespace handler's pagination-token validation in the ecs crate — bind the minted token to the namespace it was produced for and, when a presented token's bound filter does not match the request, refuse with AWS's changed-filter message instead of the generic invalid-token one.
Traces: ecs.list-services-by-namespace-token-for-another-namespace-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 827/941 passed; the nine checks below failed and are neither blocked by an unimplemented-operation stub nor owned by an open issue's replay key.

Cause 1 (seven checks, all stopping at their first gateway assertion):
  ecs.describe-gateway-resources-rejects-invalid-identifier-and-token — AssertionError: "CreateGateway returned an ARN of unexpected shape: 'arn:aws:ecs:us-west-2:000000000000:gateway/sim2real-ecsgw-dr-196ec1b4e9ec'"; the expected shape is ^arn:<partition>:ecs:<region>:<account>:gateway/<name>/[0-9a-f-]{36}$.
  ecs.gateway-cluster-associations-filter-by-cluster-and-status — same assertion ('.../gateway/sim2real-ecsgw-fl-05865dfe00cb').
  ecs.list-gateway-cluster-associations-pages-by-max-results-with-next-token — same ('.../gateway/sim2real-ecsgw-pg-e6830631980a').
  ecs.list-gateway-cluster-associations-rejects-malformed-inputs — same ('.../gateway/sim2real-ecsgw-rj-fdc8b628da7b').
  ecs.list-gateways-pages-by-max-results-with-next-token — same ('.../gateway/sim2real-ecsgw-lg-24a8a5e8d5b5').
  ecs.gateway-routes-page-one-route-at-a-time — AssertionError: 'gateway ARN is not gateway/<name>/<uuid>'.
  ecs.update-gateway-rejects-zero-alb-ceiling — AssertionError: 'CreateGateway returned a gateway ARN of an unexpected shape'.
  (The gateway names and the hex suffixes inside them are this run's generated names; the requirement is the extra /<gateway-id> segment.)

Cause 2: ecs.update-gateway-rejects-propagate-tags-outside-enum —
  Expected (AWS): (400, 'InvalidParameterException', "Invalid propagateTags 'SERVICE'. Valid values are: [GATEWAY, NONE]").
  Actual (emulator): (400, 'InvalidParameterException', 'propagate tags should be one of [GATEWAY,NONE]').

Cause 3: ecs.list-services-by-namespace-token-for-another-namespace-rejected —
  Expected (AWS): ('InvalidParameterException', "Pagination token exception in operation 'ListEcsServices': filter parameters changed in the request").
  Actual (emulator): ('InvalidParameterException', 'Invalid nextToken.').

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1.
2. Cause 1: create an IAM role ECS can assume and call ecs CreateGateway(name=<name>, infrastructureRoleArn=<role>, configuration={hostSharedAlb:{...subnets...}}). Read gatewayArn: the emulator answers arn:aws:ecs:<region>:<account>:gateway/<name>, while AWS answers arn:aws:ecs:<region>:<account>:gateway/<name>/<36-char id>. Re-replay any of the seven checks named in Traces to confirm.
3. Cause 2: call ecs UpdateGateway(gateway=<name or ARN>, propagateTags='SERVICE'). The emulator answers 400 InvalidParameterException 'propagate tags should be one of [GATEWAY,NONE]'; AWS answers 400 InvalidParameterException "Invalid propagateTags 'SERVICE'. Valid values are: [GATEWAY, NONE]".
4. Cause 3: create a Cloud Map namespace with more services than one page, call ListServicesByNamespace(namespace=A, maxResults=1), take the returned nextToken and call ListServicesByNamespace(namespace=B, nextToken=<that token>). The emulator answers 400 InvalidParameterException 'Invalid nextToken.'; AWS answers 400 InvalidParameterException "Pagination token exception in operation 'ListEcsServices': filter parameters changed in the request".
