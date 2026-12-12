Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals|_settled#18|Timeout|time.sleep(1 if streak else 2)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 94ad06908f2f3ac86485eac00dd8841e3fe7505a

# apigateway: customized THROTTLED and QUOTA_EXCEEDED gateway responses are still never served — the 0/0 method throttle and the exhausted DAY quota produce no refusal, so the check reaches no verdict

> _Note: this issue was identified against the code base at commit `94ad06908f2f3ac86485eac00dd8841e3fe7505a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
This issue carries 1 root cause for the apigateway group, grounded in 1 failing behavioral check the replay report marked neither ALREADY FILED nor OWNED, so no open issue carries its current replay key.

Relationship to an open issue: issues/things-that-do-not-work/20261211T192847Z-apigateway-customized-throttled-and-quota-exceeded-gateway-responses.md is grounded in this same check and describes this same surface, but it is keyed on a DIFFERENT stall point (its replay key is '...|_settled#18|Timeout|last = _call(ctx, url, key)'), and the suite does not report this failure as owned by it. The failure reproduces today with the same outcome, so the behaviour it describes has not changed; a fixer should treat the two as one work item and close them together. It is filed here because the check surfaces again, unowned, in this replay. The trailing-newline issues on gateway-response bodies (20261211T214813Z-apigateway-2-causes-every-execute-api-gateway-response.md and siblings) are a different defect: they concern the bytes of a refusal that IS served, whereas here no refusal is served at all.

Cause 1 of 1: the execute-api invoke path produces neither a THROTTLED nor a QUOTA_EXCEEDED refusal, so the gateway responses customized for those two types are never rendered.
Failing check ids for this cause: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals.

AWS: Smithy com.amazonaws.apigateway — PutGatewayResponse (PUT /restapis/{restApiId}/gatewayresponses/{responseType}, success 201) takes responseType from the GatewayResponseType enum (which includes THROTTLED and QUOTA_EXCEEDED), statusCode (StatusCode, @pattern ^[1-5]\d\d$), responseParameters and responseTemplates (MapOfStringToString); GetGatewayResponse (GET, 200) returns the stored statusCode plus defaultResponse, which is false once a type has been customized. UpdateStage (PATCH /restapis/{restApiId}/stages/{stageName}, 200) accepts patchOperations on /<resource-path>/<method>/throttling/rateLimit and /throttling/burstLimit (ThrottleSettings); CreateUsagePlan (POST /usageplans, 201) accepts quota = QuotaSettings{limit, period DAY|WEEK|MONTH}. The invoke path itself is recorded behavior only: a method whose stage method-settings throttle is rateLimit=0 and burstLimit=0 sheds every request as the THROTTLED class (uncustomized: HTTP 429, body {"message":"Too Many Requests"}); a keyed request past its usage plan's quota for the period is refused as the QUOTA_EXCEEDED class (uncustomized: HTTP 429, body {"message":"Limit Exceeded"}) — those two message strings are fixed text and are what distinguishes a spent quota from a rate/burst throttle. When a type is customized, the stored statusCode replaces the status, each responseParameters entry 'gatewayresponse.header.<name>' = "'<literal>'" is emitted as that response header, and responseTemplates is rendered with $context.error.responseType bound to the type name (THROTTLED / QUOTA_EXCEEDED, fixed text) and $context.error.messageString bound to that class's default message ("Too Many Requests" / "Limit Exceeded"). A type that was NOT customized keeps its default answer and does not carry the custom header — an unmapped path stays HTTP 403 with body {"message":"Missing Authentication Token"} (fixed text).

Emulator: no graded step is ever produced. The suite reports the check as a mismatch whose entire detail is 'Check timed out after 60.0s', with no assertion message. The check's polling helper only loops while the answer differs from the expected one (its own deadline is 240 s, past the 60 s per-check budget), so the loop can only spin if neither refusal class is raised: the throttled method keeps answering something other than (503, x-refusal: throttled, the rendered THROTTLED body), and/or the keyed path keeps answering something other than (402, x-refusal: quota_exceeded, the rendered QUOTA_EXCEEDED body) after the single request of the DAY quota is spent. Hypothesis: per-method stage throttling (including the shed-everything 0/0 case) and usage-plan quota accounting are not enforced on the invoke path, so the two classes never arise and the customization layer is never reached; the alternative with the same evidence — the classes arise but the stored statusCode/responseParameters/responseTemplates are ignored — has the same fix surface.

Why: a client that shapes its refusals cannot tell 'rate limited, retry' from 'quota spent for the period, stop'. Requests AWS refuses are served here, so load tests and quota-enforcement tests pass wrongly; the customized status (503/402) and the mapped header are never emitted, and the $context.error.responseType / messageString distinction a client branches on is never produced. Every negative test built on this inverts between the emulator and AWS.

Fix: the execute-api invoke path's throttle/quota enforcement plus the gateway-response rendering layer — (a) apply the stage's per-method throttling settings (rateLimit/burstLimit, 0/0 shedding everything) and the usage plan's QuotaSettings per period to keyed requests, raising the THROTTLED and QUOTA_EXCEEDED classes; (b) when rendering a gateway response, override the status with the stored statusCode, emit each 'gatewayresponse.header.<name>' responseParameter as a response header, and render responseTemplates with $context.error.responseType and $context.error.messageString bound to the type name and that class's default message; (c) leave uncustomized types on their default status/body with no custom header; (d) have GetGatewayResponse report the stored statusCode with defaultResponse=false for a customized type.

Traces: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals (mismatch, 'Check timed out after 60.0s').

## Evidence
Behavioral suite, check listed under '### apigateway', verdict [mismatch], marked neither ALREADY FILED nor OWNED. Suite detail verbatim:

  Error: Check timed out after 60.0s

No assertion message was produced, so no response was ever graded; the run died inside a polling loop whose only exit is the expected answer (the helper requires four consecutive matching answers and otherwise loops to its own 240 s deadline).

Expected (AWS), on a REGIONAL REST API with three MOCK GET methods (/open, /shed, /metered with apiKeyRequired=true), PutGatewayResponse(THROTTLED, statusCode '503', responseParameters {'gatewayresponse.header.x-refusal': "'throttled'"}, responseTemplates {'application/json': '{"refusal":"throttled","type":"$context.error.responseType","detail":$context.error.messageString}'}) and PutGatewayResponse(QUOTA_EXCEEDED, statusCode '402', header literal 'quota_exceeded', same template), a deployment to a stage, UpdateStage setting /~1shed/GET/throttling/rateLimit=0 and burstLimit=0, and an enabled API key in a usage plan with quota {limit:1, period:DAY} bound to {apiId, stage}:
  1. GET <invoke-url>/<stage>/open -> 200, no x-refusal, body {"at":"open"}.
  2. GET .../shed -> 503 (the customized status, NOT the default 429), header x-refusal: throttled, body exactly {"refusal":"throttled","type":"THROTTLED","detail":"Too Many Requests"}.
  3. First keyed GET .../metered (x-api-key: <key value>) -> 200, body {"at":"metered"}.
  4. Next keyed GET .../metered -> 402, header x-refusal: quota_exceeded, body exactly {"refusal":"quota_exceeded","type":"QUOTA_EXCEEDED","detail":"Limit Exceeded"} — "Limit Exceeded", not "Too Many Requests".
  5. GET .../nowhere (uncustomized type) -> 403, body {"message":"Missing Authentication Token"}, no x-refusal.
  6. GetGatewayResponse(responseType=THROTTLED) -> statusCode '503', defaultResponse false.

Actual (emulator): none of (1)-(6) is observed; the check is cut off at the 60 s budget with no response graded, which means the expected refusal tuples for /shed and/or /metered never arrive.

Not requirements (per-run values): the REST API id, the invoke host/port, the stage and resource names, the API key id and value, the usage plan id, request ids and timestamps. The requirements are the customized statuses (503 / 402), the mapped x-refusal header, the rendered bodies with $context.error.responseType and $context.error.messageString bound to the type name and that class's fixed default message, the untouched 403 {"message":"Missing Authentication Token"} for an uncustomized type, and GetGatewayResponse reporting statusCode '503' with defaultResponse=false.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals.
2. CreateRestApi(endpointConfiguration={types:[REGIONAL]}); under the root create resources 'open', 'shed' and 'metered'; on each PutMethod(GET, authorizationType=NONE) — apiKeyRequired=true for 'metered' only — PutIntegration(type=MOCK, requestTemplates {application/json: '{"statusCode": 200}'}), PutMethodResponse(200), PutIntegrationResponse(200, responseTemplates {application/json: '{"at":"<part>"}'}).
3. PutGatewayResponse(responseType=THROTTLED, statusCode='503', responseParameters={'gatewayresponse.header.x-refusal': "'throttled'"}, responseTemplates={'application/json': '{"refusal":"throttled","type":"$context.error.responseType","detail":$context.error.messageString}'}); the same for QUOTA_EXCEEDED with statusCode='402' and the literal 'quota_exceeded'.
4. CreateDeployment(stageName=<stage>); UpdateStage(patchOperations=[replace /~1shed/GET/throttling/rateLimit = 0, replace /~1shed/GET/throttling/burstLimit = 0]).
5. CreateApiKey(enabled=true); CreateUsagePlan(quota={limit:1, period:DAY}, apiStages=[{apiId, stage}]); CreateUsagePlanKey(keyType=API_KEY).
6. GET <invoke-url>/<stage>/open — expect 200, body {"at":"open"}, no x-refusal header.
7. GET <invoke-url>/<stage>/shed — expect 503 with x-refusal: throttled and body {"refusal":"throttled","type":"THROTTLED","detail":"Too Many Requests"}. Observed: the expected answer never arrives (any 2xx means the 0/0 throttle is inert; a 429 {"message":"Too Many Requests"} would mean the customization is ignored).
8. GET <invoke-url>/<stage>/metered with x-api-key: <key value> once — expect 200 {"at":"metered"} — then again — expect 402 with x-refusal: quota_exceeded and body {"refusal":"quota_exceeded","type":"QUOTA_EXCEEDED","detail":"Limit Exceeded"}. Observed: never served (a repeated 200 means the DAY quota of 1 is not enforced).
9. GET <invoke-url>/<stage>/nowhere — expect 403 {"message":"Missing Authentication Token"} with no x-refusal header.
10. GetGatewayResponse(responseType=THROTTLED) — expect statusCode '503', defaultResponse false.
Observed today: no step is graded and the check is cut off at the 60 s budget.
