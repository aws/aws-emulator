Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking
Issue-Key: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking|run#27|AssertionError|assert text == '{"message":"Unauthorized"}', (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51d0a12fae73f776edc0331cd07250156965c4f2

# apigateway + dynamodb + lambda: the 401 UNAUTHORIZED gateway-response body from an identitySource validation-expression refusal is served with a trailing newline

> _Note: this issue was identified against the code base at commit `51d0a12fae73f776edc0331cd07250156965c4f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the default UNAUTHORIZED gateway response a deployed REST stage serves when a TOKEN authorizer's identityValidationExpression does not match the incoming token is written with a trailing newline (LF) appended after the JSON object. The check is listed under '### apigateway__dynamodb__lambda' and is marked neither ALREADY FILED nor OWNED; it fails on nothing else — the status and the JSON text are already right.

AWS: recorded behavior only — the apigateway Smithy model (com.amazonaws.apigateway#BackplaneControlService) models the control plane (Authorizer.identitySource, Authorizer.identityValidationExpression) and com.amazonaws.apigateway#GatewayResponseType names the UNAUTHORIZED class the data plane renders. A token that fails the authorizer's identityValidationExpression is refused WITHOUT invoking the authorizer function, with HTTP 401 and the body exactly `{"message":"Unauthorized"}` — one compact JSON object, entirely fixed text, with no trailing newline or whitespace and nothing taken from the request.
Emulator: HTTP 401 with `{"message":"Unauthorized"}\n` — the same JSON plus one extra 0x0A byte.
Why: the refusal body is a byte-exact contract. A client that byte-compares the body, hashes it or reads Content-Length sees a body one byte longer than AWS's and does not recognise the refusal; a strict JSON reader that forbids trailing data fails. Authorizer-negative tests written against AWS break on the emulator and vice versa.
Fix: the execute-api data plane's gateway-response serializer (the writer that renders a gateway-response body into the HTTP response) — emit the body with no appended line terminator.
Traces: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking. The same single serializer defect shows up under four other service headings and is filed once per heading: '### apigateway' (INVALID_API_KEY 403 / THROTTLED 429 / UNAUTHORIZED 401, bundled with the resource-policy deny's missing x-amzn-ErrorType), '### apigateway__lambda' (AUTHORIZER_CONFIGURATION_ERROR and the RESOURCE_NOT_FOUND 404), '### apigateway__lambda__secretsmanager' and '### apigateway__cloudformation__wafv2' (WAF_FILTERED 403).

## Evidence
Suite detail, verbatim:
[mismatch] apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking — `AssertionError: expected the default 401 body '{"message":"Unauthorized"}', got '{"message":"Unauthorized"}\n'` (check line 152 asserts `text == '{"message":"Unauthorized"}'`).
Expected (AWS): body bytes exactly `{"message":"Unauthorized"}`, 26 bytes, with HTTP 401.
Actual (emulator): 27 bytes — the same text with 0x0A appended. The status agrees, so the divergence is isolated to body framing.
Not requirements (per-run values): the REST API id, invoke host/port, stage name, authorizer and function names/ARNs, the token value used, request ids and timestamps.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking.
2. CreateRestApi(endpointConfiguration={types:[REGIONAL]}); create a resource, PutMethod with authorizationType=CUSTOM, PutIntegration(type=AWS_PROXY) to a Lambda function; CreateAuthorizer(type=TOKEN, identitySource='method.request.header.Authorization', identityValidationExpression=<a regex the probe token does not match>, authorizerUri=<the authorizer function>); CreateDeployment(stageName=<stage>).
3. GET <invoke-url>/<stage>/<path> with an Authorization header whose value does not match identityValidationExpression.
4. Expect HTTP 401 and body bytes exactly `{"message":"Unauthorized"}` (and no authorizer invocation). Observed: 401 with `{"message":"Unauthorized"}\n`.
5. Compare the response body BYTES (e.g. `curl -s ... | xxd | tail -1`), not a parsed JSON value.
