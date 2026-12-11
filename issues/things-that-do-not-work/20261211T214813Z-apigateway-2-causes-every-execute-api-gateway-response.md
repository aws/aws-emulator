Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests apigateway.e2e-custom-authorizer-protected-method-flow apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key|run#22|AssertionError|assert keyless == (403, _FORBIDDEN), f"with no x-api-key the method answered {keyless!r}"
Issue-Key: apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests|run#23|AssertionError|assert rej_text == '{"message":"Too Many Requests"}', (
Issue-Key: apigateway.e2e-custom-authorizer-protected-method-flow|run#46|AssertionError|assert denied_body.decode("utf-8", "replace") == '{"message":"Unauthorized"}', (
Issue-Key: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke|run#31|AssertionError|assert headers.get("x-amzn-ErrorType") == "AccessDeniedException", (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 51d0a12fae73f776edc0331cd07250156965c4f2

# apigateway: 2 causes — every execute-api gateway-response body is served with a trailing newline, and the resource-policy implicit-deny 403 omits x-amzn-ErrorType

> _Note: this issue was identified against the code base at commit `51d0a12fae73f776edc0331cd07250156965c4f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Two independent net-new root causes on the REST execute-api data plane of a deployed stage. Both are listed by the suite under '### apigateway' and neither check is marked ALREADY FILED or OWNED.

Cause 1 of 2: every default gateway-response body the stage serves carries an extra trailing newline (LF) after the JSON object.
AWS: recorded behavior only — the apigateway Smithy model (com.amazonaws.apigateway#BackplaneControlService) models only the control plane; the refusal classes the data plane renders are the GatewayResponseType enum (com.amazonaws.apigateway#GatewayResponseType: DEFAULT_4XX, DEFAULT_5XX, RESOURCE_NOT_FOUND, UNAUTHORIZED, INVALID_API_KEY, ACCESS_DENIED, AUTHORIZER_FAILURE, AUTHORIZER_CONFIGURATION_ERROR, …, THROTTLED, QUOTA_EXCEEDED, WAF_FILTERED). A default gateway-response body is exactly one compact JSON object and nothing else — no trailing newline and no trailing whitespace. The recorded bodies are entirely fixed text per class, with no request or state values in them: INVALID_API_KEY → HTTP 403 `{"message":"Forbidden"}`; THROTTLED → HTTP 429 `{"message":"Too Many Requests"}`; UNAUTHORIZED → HTTP 401 `{"message":"Unauthorized"}`.
Emulator: the status and the JSON text are right, but a trailing LF is appended to each: `{"message":"Forbidden"}\n` (403 for a key-required method called with no x-api-key, and for the same method once apiKeySource is patched to AUTHORIZER), `{"message":"Too Many Requests"}\n` (429 from a stage method-settings throttle), `{"message":"Unauthorized"}\n` (401 from a token authorizer refusal).
Why: the refusal body is a documented, byte-exact contract. A client that byte-compares the body, hashes it, or asserts on it (SDK error mappers, API-fuzzers, contract tests, anything reading Content-Length) sees a body one byte longer than AWS's and does not recognise the refusal; a strict JSON reader that forbids trailing data fails outright. Tests that pass against the emulator break against AWS.
Fix: the execute-api data plane's gateway-response serializer (the component that renders a gateway-response body and writes it to the HTTP response) — emit the rendered body with no appended line terminator. The defect is in the writer, not in any single response type: four distinct types (INVALID_API_KEY, THROTTLED, UNAUTHORIZED, and in sibling issues AUTHORIZER_CONFIGURATION_ERROR / RESOURCE_NOT_FOUND / WAF_FILTERED) all show the same extra byte.
Traces: apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key, apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests, apigateway.e2e-custom-authorizer-protected-method-flow. The same serializer defect is reported for other service headings as separate issues (apigateway__lambda, apigateway__dynamodb__lambda, apigateway__lambda__secretsmanager, apigateway__cloudformation__wafv2).

Cause 2 of 2: the resource-policy implicit-deny 403 is served without the x-amzn-ErrorType header.
AWS: recorded behavior only (the policy itself is modeled: CreateRestApi accepts `policy` and GetRestApi returns RestApi.policy; UpdateRestApi patches /policy). An anonymous GET to a NONE-auth method on a deployed stage whose REST API carries a resource policy that only Allows the account principal is refused with HTTP 403, the response header `x-amzn-ErrorType: AccessDeniedException`, and a body whose only key is `Message`: `User: anonymous is not authorized to perform: execute-api:Invoke on resource: <method ARN> because no resource-based policy allows the execute-api:Invoke action`. The two sentence fragments around the ARN are fixed text; the ARN is taken from the request and state — `arn:aws:execute-api:<region>:<account, masked to ******** plus its last four digits>:<rest-api-id>/<stage>/<HTTP method>/<path>`.
Emulator: the status (403), the single-key `Message` body and the masked method ARN all match; the response carries NO x-amzn-ErrorType header at all (the check reads None).
Why: a client that classifies a refusal from x-amzn-ErrorType — every AWS SDK error mapper, and any gateway/WAF front end that routes on the header — sees an untyped 403 and cannot tell an authorization refusal from any other 403, so retry/认 escalation logic diverges from AWS.
Fix: the execute-api gateway-response serializer for the ACCESS_DENIED class — set `x-amzn-ErrorType: AccessDeniedException` on the refusal alongside the body it already renders.
Related but NOT covering: open 20261127T214652Z-apigateway-7-net-new-execute-api-causes-sigv4.md Cause 4 is the inverse defect on the explicit-deny path (a Deny statement applied to the admitted signed caller) and carries apigateway.none-auth-method-anonymous-call-refused-by-resource-policy, not this check; it says nothing about the missing header on the 'no resource-based policy allows' refusal.
Traces: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke.

## Evidence
Cause 1 — suite details, verbatim:
- [mismatch] apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key: `AssertionError: with no x-api-key the method answered (403, '{"message":"Forbidden"}\n')` — the check asserts `keyless == (403, '{"message":"Forbidden"}')`.
- [mismatch] apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests: `AssertionError: expected the exact default THROTTLED body, got '{"message":"Too Many Requests"}\n'` — the check asserts `rej_text == '{"message":"Too Many Requests"}'`.
- [mismatch] apigateway.e2e-custom-authorizer-protected-method-flow: `AssertionError: expected the default 401 Unauthorized body, got status=401 body=b'{"message":"Unauthorized"}\n'` — the check asserts the body equals `{"message":"Unauthorized"}`.
Expected (AWS): the body bytes are exactly the JSON object, length 23 for `{"message":"Forbidden"}`, 31 for `{"message":"Too Many Requests"}`, 26 for `{"message":"Unauthorized"}`.
Actual (emulator): each is one byte longer, the extra byte being 0x0A at the end. Status codes agree in all three cases, so the divergence is isolated to the body framing.
Not requirements (per-run values): the REST API id, invoke host/port, stage and resource names, API key id/value, usage plan id, request ids, timestamps.

Cause 2 — suite detail, verbatim:
- [mismatch] apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke: `AssertionError: refusal x-amzn-ErrorType was None`.
The assertions BEFORE it all passed, so the emulator already serves 403 with a body carrying only `Message`, beginning `User: anonymous is not authorized to perform: execute-api:Invoke on resource: `, ending ` because no resource-based policy allows the execute-api:Invoke action`, and naming `arn:aws:execute-api:<region>:********<last4>:<api-id>/live/GET/probe`.
Expected (AWS): the same 403 plus the response header `x-amzn-ErrorType: AccessDeniedException`.
Actual (emulator): no x-amzn-ErrorType header on the response.
Not requirements (per-run values): the api id, the account digits, the region, the stage/resource names.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay the four checks listed in trace_ids.
2. Cause 1 (any of the three shapes):
   a. CreateRestApi(endpointConfiguration={types:[REGIONAL]}); create a resource, PutMethod(GET, authorizationType=NONE, apiKeyRequired=true), PutIntegration(type=MOCK, requestTemplates {application/json: '{"statusCode": 200}'}), PutMethodResponse(200), PutIntegrationResponse(200); CreateDeployment + CreateStage; CreateUsagePlan over {apiId, stage} with an enabled API key. GET the stage path with NO x-api-key — expect exactly 403 `{"message":"Forbidden"}`; observed `{"message":"Forbidden"}\n`.
   b. UpdateStage(patchOperations=[replace /<resource>/<METHOD>/throttling/rateLimit, /throttling/burstLimit]) low enough to shed, then GET until refused — expect exactly 429 `{"message":"Too Many Requests"}`; observed a trailing \n.
   c. Put a TOKEN Lambda authorizer on a method and call it with a token the authorizer denies — expect exactly 401 `{"message":"Unauthorized"}`; observed a trailing \n.
   Compare the response body BYTES (e.g. `curl -s ... | xxd | tail -1`), not a parsed JSON value.
3. Cause 2: CreateRestApi(..., policy=<a document whose single statement is Allow Principal {"AWS":"arn:aws:iam::<account>:root"}, Action execute-api:Invoke, Resource "execute-api:/*">); create a resource 'probe' with PutMethod(GET, authorizationType=NONE) + MOCK integration; CreateDeployment(stageName=live).
4. GET https://<invoke-url>/live/probe anonymously. Expect 403, header `x-amzn-ErrorType: AccessDeniedException`, body `{"Message":"User: anonymous is not authorized to perform: execute-api:Invoke on resource: arn:aws:execute-api:<region>:********<last4>:<api-id>/live/GET/probe because no resource-based policy allows the execute-api:Invoke action"}`.
5. Observed: the status and body are correct, but the response has no x-amzn-ErrorType header.
