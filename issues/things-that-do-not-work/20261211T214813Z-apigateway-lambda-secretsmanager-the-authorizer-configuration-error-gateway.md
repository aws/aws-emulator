Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission
Issue-Key: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission|run#11|AssertionError|assert text == '{"message":null}', (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 51d0a12fae73f776edc0331cd07250156965c4f2

# apigateway + lambda + secretsmanager: the authorizer-configuration-error gateway-response body is served with a trailing newline

> _Note: this issue was identified against the code base at commit `51d0a12fae73f776edc0331cd07250156965c4f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the default AUTHORIZER_CONFIGURATION_ERROR gateway response a deployed REST stage serves when the authorizer function fails (here because its execution role lacks secretsmanager:GetSecretValue) is written with a trailing newline (LF) appended after the JSON object. The check is listed under '### apigateway__lambda__secretsmanager' and is marked neither ALREADY FILED nor OWNED; the status and the JSON text are already right, only the extra byte diverges.

AWS: recorded behavior only — the apigateway Smithy model covers the control plane, and com.amazonaws.apigateway#GatewayResponseType names the AUTHORIZER_CONFIGURATION_ERROR class the data plane renders. An authorizer whose invocation fails is refused with that gateway response, whose body is exactly `{"message":null}` — one compact JSON object, entirely fixed text (a JSON null, nothing from the request), with no trailing newline or whitespace.
Emulator: the same JSON plus one extra 0x0A byte: `{"message":null}\n`.
Why: the refusal body is a byte-exact contract. A client that byte-compares the body, hashes it or reads Content-Length sees a body one byte longer than AWS's and cannot recognise the refusal; a strict JSON reader that forbids trailing data fails. A negative test that asserts the authorizer was blocked by a missing IAM permission cannot match the body.
Fix: the execute-api data plane's gateway-response serializer (the writer that renders a gateway-response body into the HTTP response) — emit the body with no appended line terminator.
Traces: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission. The same single serializer defect appears under four other headings and is filed once per heading: '### apigateway', '### apigateway__lambda', '### apigateway__dynamodb__lambda', '### apigateway__cloudformation__wafv2'.
Related but NOT covering: open 20261208T053524Z-apigateway-lambda-secretsmanager-apigateway-request-authorizer-denial-body-omits-in-an.md covers the REQUEST-authorizer DENY body's missing ' in an identity-based policy' clause and owns two other checks in this heading; it says nothing about the appended newline on the authorizer-configuration-error body and does not carry this check.

## Evidence
Suite detail, verbatim:
[mismatch] apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission — `AssertionError: expected the default authorizer-configuration-error body '{"message":null}', got '{"message":null}\n'` (check line 81 asserts `text == '{"message":null}'`).
Expected (AWS): body bytes exactly `{"message":null}` (16 bytes).
Actual (emulator): 17 bytes — the same text with 0x0A appended.
Not requirements (per-run values): the secret name/ARN, the authorizer function name and role, the REST API id, invoke host/port, stage name, request ids, timestamps.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission.
2. CreateSecret with a key the authorizer must read; create a Lambda authorizer function whose execution role has NO secretsmanager:GetSecretValue grant, so the invocation fails.
3. CreateRestApi(REGIONAL); a resource with PutMethod(authorizationType=CUSTOM) behind that authorizer and a MOCK/AWS_PROXY integration; CreateDeployment(stageName=<stage>).
4. Call the protected method with a credential-bearing header.
5. Expect the AUTHORIZER_CONFIGURATION_ERROR gateway response with body bytes exactly `{"message":null}`. Observed: `{"message":null}\n`.
6. Compare the response body BYTES (e.g. `curl -s ... | xxd | tail -1`), not a parsed JSON value.
