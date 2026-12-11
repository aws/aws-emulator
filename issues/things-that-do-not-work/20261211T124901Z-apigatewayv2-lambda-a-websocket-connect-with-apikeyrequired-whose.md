Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected
Issue-Key: apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected|run#29|Timeout|status = _handshake_status(ctx, f"{url}?who=member")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5acf20c3a6298d9d1b8bd60187d7be0cf34c826

# apigatewayv2__lambda: a WEBSOCKET $connect with ApiKeyRequired whose key is taken from the authorizer's usageIdentifierKey is never admitted, so the API-key metering contract reaches no verdict

> _Note: this issue was identified against the code base at commit `c5acf20c3a6298d9d1b8bd60187d7be0cf34c826`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
$connect WebSocket handshake (execute-api data plane; config via CreateApi ApiKeySelectionExpression + CreateRoute ApiKeyRequired)

## Description
One net-new root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: the open apigatewayv2__lambda WebSocket issues 20261023T223918Z-apigatewayv2-lambda-all-three-websocket-authorizer-routing-checks.md, 20261025T030504Z-apigatewayv2-lambda-both-websocket-aws-integration-request-template.md, 20261029T192401Z-apigatewayv2-lambda-three-more-websocket-checks-cannot-run.md, 20261029T194243Z-apigatewayv2-lambda-2-net-new-root-causes-the.md and 20261107T193731Z-apigatewayv2-lambda-3-net-new-root-causes-the.md all describe the WEBSOCKET data plane not completing an RFC 6455 upgrade at all; that surface now works on this checkout (apigatewayv2__lambda__logs is 26/26 and 27 of 35 apigatewayv2__lambda checks pass, including $connect authorizer and disconnect checks), and none of them carries this check's replay key, so each would close without this check being replayed. Open issue 20261209T133528Z-apigateway-usage-plans-and-api-keys-5-causes.md covers apigateway (v1) usage-plan/API-key control-plane validation, not the apigatewayv2 WEBSOCKET data plane's key selection, and is filed under a different service.

Cause 1 of 1: a WEBSOCKET route with ApiKeyRequired=true is never admitted when the API key is supplied by the request authorizer rather than by an x-api-key header, so the whole metering scenario is ungraded.
AWS: recorded behavior only for the data-plane decision - the apigatewayv2 Smithy model describes only the configuration, and it does describe this knob: CreateApi member ApiKeySelectionExpression (target SelectionExpression, jsonName apiKeySelectionExpression) documented as "An API key selection expression. Supported only for WebSocket APIs", and CreateRoute member ApiKeyRequired (target __boolean, jsonName apiKeyRequired). AWS behaves as follows for a WEBSOCKET API created with ApiKeySelectionExpression=$context.authorizer.usageIdentifierKey and a $connect route with AuthorizationType=CUSTOM, a REQUEST authorizer and ApiKeyRequired=true: (a) the $connect handshake carries NO x-api-key header; the key is read out of the authorizer response's usageIdentifierKey member; (b) when that value equals the value of an API key that is enabled and attached, through a usage-plan key, to a usage plan whose apiStages include this api/stage, the handshake is admitted with HTTP 101 and the connection is metered under that key; the connection then serves the API's other routes, so a frame {"action":"me"} on a route whose RouteResponseSelectionExpression is $default is answered with the integration's reply; (c) when the authorizer names a key value the account never issued, the handshake is REFUSED with HTTP 403 - the upgrade does not complete; (d) the refusal is per-request: a following handshake that again names the issued key is admitted 101, i.e. an unknown key neither disables the route nor poisons the authorizer cache.
Emulator: the check never observes even the first admitted handshake. It polls the stage for three consecutive HTTP 101 responses under the issued key (its own budget is 180 s, interval 2 s) and never reaches a streak, so the run is killed by the replay harness with `Check timed out after 60.0s`; not one of the scenario's assertions is evaluated, so the emulator produces no 101, no 403, no metered reply and no refusal that can be compared. Hypothesis: the WEBSOCKET front door enforces ApiKeyRequired by looking only for an x-api-key header on the handshake and ignores the API's ApiKeySelectionExpression, so a keyless-but-authorized $connect is never admitted and the loop can never leave its first round.
Why: WebSocket API-key metering through an authorizer - the documented way to meter a WebSocket connection, since a browser handshake cannot carry an x-api-key header - does not work at all. A client cannot connect to a metered WebSocket API, cannot verify that an unissued key is refused 403 rather than admitted, and cannot verify that the refusal is scoped to that one handshake. Everything downstream of $connect on such an API is unreachable.
Fix: the apigatewayv2 WEBSOCKET data-plane $connect handling - evaluate the API's ApiKeySelectionExpression against the authorizer response (resolve $context.authorizer.usageIdentifierKey), match the resolved value against the issued API keys attached to a usage plan carrying this api/stage, admit with 101 and meter the connection on a match, and refuse the handshake 403 on a value that was never issued - together with the ApiKeyRequired gate on the route that currently consults only the request headers.
Traces: apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3302/3955 checks passed (83.5%); 476 mismatched, 177 errored. Of the 628 failures listed, 625 are marked OWNED by an open issue; this is one of the three that are not, and the only one of those three attributable to the emulator's own behavior.

Verbatim from the replay:
  #### [mismatch] apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected
  Error: Check timed out after 60.0s
No assertion was evaluated, so there is no HTTP status, error code or message from the emulator to quote.

Expected (AWS), from the check body - the requirement is the statuses and the metered reply, not the per-run key/api/stage names:
  CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action', ApiKeySelectionExpression='$context.authorizer.usageIdentifierKey');
  CreateAuthorizer(AuthorizerType='REQUEST', IdentitySource=['route.request.querystring.who']) whose function returns {"principalId": <who>, "usageIdentifierKey": <the issued key value for 'member', an unissued value otherwise>, "policyDocument": Allow execute-api:Invoke on the methodArn};
  CreateRoute('$connect', AuthorizationType='CUSTOM', AuthorizerId=<authz>, ApiKeyRequired=True) and CreateRoute('me', RouteResponseSelectionExpression='$default');
  an API key created enabled with a known value, a usage plan whose apiStages include {apiId, stage}, and a usage-plan key binding the two;
  then: a handshake to <stage url>?who=member must be answered HTTP 101 (steadily - three in a row), a frame {"action":"me"} on that socket must be answered {"who": "member"}, a handshake to <stage url>?who=stranger must be answered HTTP 403, and a following handshake to ?who=member must again be answered HTTP 101.
Actual (emulator): none of it is reached; the handshake under the issued key never answers 101, the streak loop spins, and the run is killed at the harness's 60 s per-check cap.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. apigateway CreateApiKey(name=K, value=K, enabled=True) -> keyId.
3. Create an IAM role trusted by lambda.amazonaws.com and a python3.12 function whose handler, for event['type']=='REQUEST', returns {"principalId": event['queryStringParameters']['who'], "usageIdentifierKey": K if who=='member' else 'unissued-key-value-0123456789abcdef', "policyDocument": Allow execute-api:Invoke on event['methodArn']}, and for a MESSAGE requestContext returns {"statusCode": 200, "body": json({"who": requestContext['authorizer']['principalId']})}.
4. apigatewayv2 CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action', ApiKeySelectionExpression='$context.authorizer.usageIdentifierKey').
5. lambda AddPermission(Principal='apigateway.amazonaws.com', Action='lambda:InvokeFunction', SourceArn='arn:aws:execute-api:<region>:<account>:<apiId>/*').
6. apigatewayv2 CreateAuthorizer(AuthorizerType='REQUEST', AuthorizerUri=<the lambda path URI>, IdentitySource=['route.request.querystring.who']); CreateIntegration(IntegrationType='AWS_PROXY', IntegrationUri=<fn arn>); CreateRoute('$connect', Target=integrations/<id>, AuthorizationType='CUSTOM', AuthorizerId=<authz>, ApiKeyRequired=True); CreateRoute('me', Target=integrations/<id>, RouteResponseSelectionExpression='$default') and CreateRouteResponse('$default'); CreateDeployment; CreateStage(StageName='metered'); wait until GetDeployment leaves PENDING.
7. apigateway CreateUsagePlan(apiStages=[{apiId, stage:'metered'}]) and CreateUsagePlanKey(usagePlanId, keyId, keyType='API_KEY').
8. Open an RFC 6455 handshake to the stage URL with '?who=member' and NO x-api-key header, and record the HTTP status - AWS answers 101. Against the emulator this never becomes 101, so the three-in-a-row loop never completes and the check is cut off at the 60 s cap.
9. On the admitted socket send {"action":"me"} and read the reply - AWS answers {"who": "member"}.
10. Handshake with '?who=stranger' - AWS answers 403. Then handshake with '?who=member' again - AWS answers 101.
