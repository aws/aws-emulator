Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 50f39976aca78df1598cba954673cd19b31f932e

# apigateway execute-api: the default 401 Unauthorized gateway-response body is served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `50f39976aca78df1598cba954673cd19b31f932e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane)

## Description
Cause 1 of 1: a TOKEN authorizer whose identityValidationExpression rejects the incoming token is correctly refused 401 without invoking the authorizer function, but the gateway-response body carries an extra trailing newline.

AWS: recorded behavior only — the execute-api data plane is not a modeled operation, so the Smithy model says nothing about this body; the requirement is API Gateway REST's default UNAUTHORIZED gateway response, body `{"message":$context.error.messageString}` rendered with no trailing whitespace, which for this refusal class is exactly `{"message":"Unauthorized"}` (the whole document is fixed text — there is no value taken from the request or from state).

Emulator: the status (401) and the suppression of the authorizer invocation are right, and the JSON text is right, but the body served is `{"message":"Unauthorized"}\n` — one `\n` appended after the closing brace.

Why: the body of a gateway response is a requirement. A client that compares the refusal byte-for-byte, hashes it, or trusts Content-Length sees one byte more than AWS sends and judges a correct 401 as wrong. The same extra byte appears on other gateway-response classes under other service headings (companion issues filed for apigateway__lambda — AUTHORIZER_CONFIGURATION_ERROR/DEFAULT_5XX/missing-method 404 — and for apigateway__lambda__secretsmanager), so one serializer is responsible for all of them.

Fix: the execute-api (REST data-plane) front door's gateway-response serializer — write the rendered gateway-response template verbatim, appending no line terminator. Related but distinct open issue: 20261209T095639Z-apigateway-lambda-logs-api-gateway-gateway-response-refusals-carry-the-wrong.md covers gateway responses whose body/error type is wrong; it does not cover a trailing newline on an otherwise correct body.

Traces: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `apigateway__dynamodb__lambda`; emulator serving (bootstrap_signal false).

[mismatch] apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking
  check asserts `text == '{"message":"Unauthorized"}'`
  AssertionError: expected the default 401 body '{"message":"Unauthorized"}', got '{"message":"Unauthorized"}\n'

Status 401 matched and the authorizer function was correctly not invoked; the only divergence is the appended newline (expected body = the document exactly; actual = document + "\n").

## Steps to Reproduce
1. Create a REGIONAL REST API, a resource with a method whose authorization is a CUSTOM TOKEN authorizer, and give the authorizer an identityValidationExpression that the probe token does not match; deploy to a stage.
2. Invoke the method with an Authorization header value that fails the expression.
3. Expect 401 with body exactly `{"message":"Unauthorized"}` and no authorizer invocation; observe 401 with body `{"message":"Unauthorized"}\n` (compare byte-for-byte / check Content-Length).
