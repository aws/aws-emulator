Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500 apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function
Issue-Key: apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error|run#20|AssertionError|assert text == '{"message":null}', (
Issue-Key: apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500|run#13|AssertionError|assert text == '{"message":null}', f'expected the default 500 body \'{{"message":null}}\', got {text[:300]!r}'
Issue-Key: apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function|run#22|AssertionError|assert (status, text) == want, (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51d0a12fae73f776edc0331cd07250156965c4f2

# apigateway + lambda: REST gateway-response bodies are served with a trailing newline — AUTHORIZER_CONFIGURATION_ERROR, the authorizer 500 and the RESOURCE_NOT_FOUND 404 all carry one extra byte

> _Note: this issue was identified against the code base at commit `51d0a12fae73f776edc0331cd07250156965c4f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: every default gateway-response body a deployed REST stage serves is written with a trailing newline (LF) appended after the JSON object. Three checks under '### apigateway__lambda' fail on nothing else — status, headers and JSON text all agree, only the extra byte differs. None of them is marked ALREADY FILED or OWNED.

AWS: recorded behavior only — the apigateway Smithy model (com.amazonaws.apigateway#BackplaneControlService) models the control plane; the refusal classes the data plane renders are com.amazonaws.apigateway#GatewayResponseType (…AUTHORIZER_CONFIGURATION_ERROR, AUTHORIZER_FAILURE, RESOURCE_NOT_FOUND, DEFAULT_5XX…). A default gateway-response body is exactly one compact JSON object with no trailing newline or whitespace. Recorded, byte for byte: an authorizer that raises, and an authorizer that returns a policy the stage cannot use, are both refused with the AUTHORIZER_CONFIGURATION_ERROR body `{"message":null}` (fixed text, a JSON null, no values from the request); a REQUEST authorizer that returns a nested map as a context value is refused 500 with the same `{"message":null}`; a request to a path whose resource exists but carries no method for that verb is refused HTTP 404 with `{"message":"No method found matching route <route> for http method <VERB>."}` — the sentence is fixed text and `<route>` / `<VERB>` are taken from the request (here route `library`, verb `GET`), with the trailing period part of the fixed text.
Emulator: the same status and the same JSON, plus a trailing LF: `{"message":null}\n` and `{"message":"No method found matching route library for http method GET."}\n`.
Why: the refusal body is a byte-exact contract. A client that byte-compares the body, hashes it, or reads Content-Length sees a body one byte longer than AWS's and fails to recognise the refusal; a strict JSON reader that rejects trailing data errors out. A greedy {proxy+} routing test that distinguishes 'no method on the parent' from a served response by body text diverges.
Fix: the execute-api data plane's gateway-response serializer (the writer that renders a gateway-response body into the HTTP response) — do not append a line terminator. One writer explains all three, and the same extra byte is reported under other service headings (see Traces).
Traces: the three checks in trace_ids. The identical serializer defect is filed separately for the headings it appears under: '### apigateway' (INVALID_API_KEY/THROTTLED/UNAUTHORIZED, bundled with the missing x-amzn-ErrorType on the resource-policy deny), '### apigateway__dynamodb__lambda', '### apigateway__lambda__secretsmanager' and '### apigateway__cloudformation__wafv2'.
Related but NOT covering: open 20261209T095639Z-apigateway-lambda-logs-api-gateway-gateway-response-refusals-carry-the-wrong.md argues the AUTHORIZER_CONFIGURATION_ERROR body text itself should not be a null and carries apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals; it says nothing about the appended newline and carries none of these checks. Open 20261209T095639Z-apigateway-lambda-api-gateway-rest-6-net-new-causes-buffered.md covers other apigateway__lambda causes (buffered/streamed proxy, imported authorizers, proxy-response validation) and owns other checks.

## Evidence
Suite details, verbatim:
- [mismatch] apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error: `AssertionError: expected the exact default AUTHORIZER_CONFIGURATION_ERROR body for the raising authorizer, got '{"message":null}\n'` (check asserts `text == '{"message":null}'`).
- [mismatch] apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500: `AssertionError: expected the default 500 body '{"message":null}', got '{"message":null}\n'`.
- [mismatch] apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function: `AssertionError: GET on the method-less parent /library answered 404 '{"message":"No method found matching route library for http method GET."}\n'` — the check asserts `(status, text) == (404, '{"message":"No method found matching route library for http method GET."}')`.
In the third check every earlier assertion passed: GET/PUT/DELETE at three depths under /library/{proxy+} reached the function with the expected resource/path/proxy fields, so routing is right and only the parent's 404 body framing diverges.
Expected (AWS): body bytes exactly `{"message":null}` (16 bytes) and `{"message":"No method found matching route library for http method GET."}` (72 bytes).
Actual (emulator): one byte longer, the extra byte 0x0A at the end.
Not requirements (per-run values): function names and ARNs, role names, REST API id, invoke host/port, stage name ('edge' here), request ids, timestamps. The route token and HTTP verb inside the 404 message ARE request values and must be rendered from the request.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay the three checks in trace_ids.
2. RESOURCE_NOT_FOUND shape: CreateRestApi(REGIONAL); CreateResource(pathPart='library') under the root; CreateResource(pathPart='{proxy+}') under it; PutMethod(ANY, authorizationType=AWS_IAM) + PutIntegration(type=AWS_PROXY, integrationHttpMethod=POST, uri=<a Lambda function's invoke ARN>); lambda AddPermission for apigateway.amazonaws.com; CreateDeployment(stageName=<stage>).
3. SigV4-signed GET <invoke-url>/<stage>/library (the method-less parent). Expect exactly 404 with body `{"message":"No method found matching route library for http method GET."}`; observed the same text with a trailing \n.
4. AUTHORIZER_CONFIGURATION_ERROR shape: put a TOKEN authorizer whose function raises (and one that returns a policy the stage cannot use) on a method, then call it. Expect exactly `{"message":null}`; observed a trailing \n.
5. REQUEST-authorizer 500 shape: have a REQUEST authorizer return a context map containing a nested map value, then call the method. Expect 500 with exactly `{"message":null}`; observed a trailing \n.
6. Compare response body BYTES (e.g. `curl -s ... | xxd | tail -1`), not a parsed JSON value.
