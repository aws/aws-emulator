Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 50f39976aca78df1598cba954673cd19b31f932e

# apigateway execute-api: the authorizer-configuration-error gateway-response body is served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `50f39976aca78df1598cba954673cd19b31f932e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane)

## Description
Cause 1 of 1: when a REQUEST/TOKEN Lambda authorizer fails because its execution role may not read the secret it needs, the stage correctly refuses the caller with the authorizer-configuration-error gateway response, but the body carries an extra trailing newline.

AWS: recorded behavior only — the execute-api data plane is not a modeled operation, so the Smithy model states nothing about this body; the requirement is API Gateway REST's default AUTHORIZER_CONFIGURATION_ERROR gateway response, body `{"message":$context.error.messageString}` rendered with no trailing whitespace, which for this class is exactly `{"message":null}` ($context.error.messageString is null here, so the whole document is fixed text with no part taken from the request or from state).

Emulator: the refusal class, the status and the JSON text are right, but the body served is `{"message":null}\n` — one `\n` appended after the closing brace.

Why: a gateway response's body is a requirement. A client comparing the refusal byte-for-byte, hashing it, or relying on Content-Length sees one byte more than AWS sends and judges a correct refusal as wrong. The same extra byte appears on other gateway-response classes filed under other service headings (companion issues for apigateway__lambda and apigateway__dynamodb__lambda), so one serializer is responsible for all of them.

Fix: the execute-api (REST data-plane) front door's gateway-response serializer — write the rendered gateway-response template verbatim, appending no line terminator. Distinct from open issue 20261208T053524Z-apigateway-lambda-secretsmanager-apigateway-request-authorizer-denial-body-omits-in-an.md (that one is about missing message TEXT on a 403 denial, not about an extra newline on an otherwise correct body).

Traces: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `apigateway__lambda__secretsmanager`; emulator serving (bootstrap_signal false).

[mismatch] apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission
  check asserts `text == '{"message":null}'`
  AssertionError: expected the default authorizer-configuration-error body '{"message":null}', got '{"message":null}\n'

The refusal status and the document matched; the only divergence is the appended newline (expected body = the document exactly; actual = document + "\n").

## Steps to Reproduce
1. Create a secret in Secrets Manager and a Lambda authorizer function that reads it to decide admission; give the function's execution role NO secretsmanager:GetSecretValue permission on that secret.
2. Create a REGIONAL REST API whose method is guarded by that authorizer (CUSTOM), and deploy it to a stage.
3. Invoke the method with the identity source present. Expect the authorizer-configuration-error gateway response with body exactly `{"message":null}`; observe the same document followed by a newline (compare byte-for-byte / check Content-Length).
