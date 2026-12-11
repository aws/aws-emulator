Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 50f39976aca78df1598cba954673cd19b31f932e

# apigateway execute-api: every default gateway-response body is served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `50f39976aca78df1598cba954673cd19b31f932e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane)

## Description
Cause 1 of 1: the REST execute-api front door appends a newline to the default gateway-response body, so the bytes a refusal carries differ from AWS's in every refusal class the stage produces (authorizer configuration error, default 5xx, and missing-method 404).

AWS: recorded behavior only — the execute-api data plane is not a modeled operation, so the Smithy model states nothing about these bodies; the requirement is the default gateway-response body template API Gateway REST renders, `{"message":$context.error.messageString}`, serialized with NO trailing whitespace. The recordings show the exact bytes for three classes: (a) an authorizer that raises, and an authorizer that returns a malformed policy, are both answered 500 with the body `{"message":null}` (AUTHORIZER_CONFIGURATION_ERROR / DEFAULT_5XX — $context.error.messageString is null, so the fixed text is the whole document and there are no variable parts); (b) a REQUEST authorizer whose context holds a nested map value is answered 500 `{"message":null}`; (c) a GET on a resource that has no matching method is answered 404 `{"message":"No method found matching route <route> for http method <VERB>."}` — the fixed text is `No method found matching route ` … ` for http method ` … `.` and the only variable parts are the route (the request path with no leading slash) and the request's HTTP verb, both taken from the request.

Emulator: the status and the JSON text are right, but a single `\n` is appended after the closing brace in every one of those classes — the stage serves `{"message":null}\n` where AWS serves `{"message":null}`, and `{"message":"No method found matching route library for http method GET."}\n` where AWS serves the same document without the newline. The same extra byte shows up under other service headings for the same reason (see the two companion issues filed for apigateway__dynamodb__lambda's 401 `{"message":"Unauthorized"}` body and for apigateway__lambda__secretsmanager's authorizer-configuration-error body) — one serializer is responsible for all of them.

Why: the response body of a gateway response is a requirement, not a formatting choice. A client that compares the refusal body byte-for-byte (SDK/integration tests, API contract checks), hashes it, or reads Content-Length sees one byte more than AWS sends and judges a correct refusal as wrong; a consumer that concatenates or re-signs the payload sees a different document than production returns.

Fix: the execute-api (REST data-plane) front door's gateway-response serializer — the place where the rendered gateway-response template is written to the HTTP body. It must emit the rendered template verbatim with no line terminator appended (the same code path renders the customizable per-response-type templates, so every DEFAULT_4XX/DEFAULT_5XX/AUTHORIZER_CONFIGURATION_ERROR/MISSING_AUTHENTICATION_TOKEN body is affected, not only the three observed here). Related but distinct open issue: 20261209T095639Z-apigateway-lambda-logs-api-gateway-gateway-response-refusals-carry-the-wrong.md covers WRONG gateway-response bodies/error types; it does not cover the trailing newline on bodies that are otherwise correct.

Traces: apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error, apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500, apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `apigateway__lambda`; emulator serving (3321/3955 checks passed, bootstrap_signal false).

[mismatch] apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error
  AssertionError: expected the exact default AUTHORIZER_CONFIGURATION_ERROR body for the raising authorizer, got '{"message":null}\n'
  (check asserts `text == '{"message":null}'`; status matched)

[mismatch] apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500
  AssertionError: expected the default 500 body '{"message":null}', got '{"message":null}\n'

[mismatch] apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function
  AssertionError: GET on the method-less parent /library answered 404 '{"message":"No method found matching route library for http method GET."}\n'
  (check asserts `(status, text) == (404, '{"message":"No method found matching route library for http method GET."}')` — the status and the message text matched; only the trailing newline diverges. The three greedy-proxy 200 probes that precede it all passed, so routing itself is correct.)

Expected vs actual, generally: expected body = the rendered gateway-response template, exactly; actual body = that template + "\n".

## Steps to Reproduce
Cause 1 (any of the three classes reproduces it):
1. Create a REGIONAL REST API with a resource /library and a child greedy resource /library/{proxy+}; put an ANY method with an AWS_PROXY integration to a Lambda function, grant apigateway.amazonaws.com lambda:InvokeFunction, and create a deployment on a stage.
2. Send a signed GET to <stage-url>/library (the parent has no method). Expect exactly 404 with body `{"message":"No method found matching route library for http method GET."}`; observe the same document followed by a newline.
3. For the 500 classes: put a method with a CUSTOM (TOKEN or REQUEST) Lambda authorizer whose function raises an exception (or returns a policy the gateway cannot use, or a context map with a nested map value) and invoke the method with a token that passes the identity-validation expression. Expect exactly 500 with body `{"message":null}`; observe `{"message":null}\n`.
4. Compare the response body byte-for-byte (and its Content-Length) with the expected document.
