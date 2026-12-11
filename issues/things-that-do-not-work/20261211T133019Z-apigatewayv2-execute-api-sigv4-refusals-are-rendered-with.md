Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-2-enforce-aws-iam-route-unsigned-forbidden-signed-served apigatewayv2.websocket-iam-connect-admits-only-a-valid-sigv4-presign
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-2-enforce-aws-iam-route-unsigned-forbidden-signed-served|run#35|AssertionError|assert _json_or_none(text) == {"message": "Forbidden"}, (
Issue-Key: apigatewayv2.websocket-iam-connect-admits-only-a-valid-sigv4-presign|run#29|AssertionError|assert (status, got_message) == (403, expected), (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 51f268db48b70ed5e2b737a3d749faad214797a8

# apigatewayv2 execute-api: SigV4 refusals are rendered with the wrong body — an HTTP API AWS_IAM route leaks the canonical-string diagnostic instead of {"message":"Forbidden"}, and a WebSocket $connect forged presign is refused with no message body at all (2 causes)

> _Note: this issue was identified against the code base at commit `51f268db48b70ed5e2b737a3d749faad214797a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteApi

## Description
Two net-new root causes in how the apigatewayv2 execute-api front door RENDERS a SigV4 authorization failure. Both refuse with the right status (403); both serve the wrong body, in opposite directions — the HTTP data plane emits the signing diagnostic AWS never returns there, and the WebSocket handshake omits the diagnostic AWS does return there. Related but NOT covering open issue: 20261211T001921Z-apigatewayv2-lambda-apigatewayv2-http-api-an-aws-iam-route-refuses.md (same rendering defect, filed under service apigatewayv2__lambda for a different check — the checks below are not owned by it).

Cause 1 of 2: an HTTP API route with AuthorizationType=AWS_IAM refuses a request carrying a BAD SIGNATURE with the generic SigV4 verifier's diagnostic body instead of the gateway's own Forbidden body. Failing check: apigatewayv2.deep-apigatewayv2-2-enforce-aws-iam-route-unsigned-forbidden-signed-served.
AWS: recorded behavior only for the data plane (execute-api is not in the apigatewayv2 Smithy model); the modeled part is the route — Smithy: apigatewayv2 CreateRoute member AuthorizationType (enum AuthorizationType, value AWS_IAM), which puts the route behind SigV4 authorization. An HTTP API answers both an unsigned request and a request whose SigV4 signature does not verify with HTTP 403 and the body exactly {"message": "Forbidden"}. That message is entirely fixed text with NO variable parts: an HTTP API deliberately discloses neither the canonical request it derived, nor the string-to-sign, nor the computed signature (the SigV4 mismatch prose is what REST APIs echo, not HTTP APIs).
Emulator: status 403 is right, body is the shared SigV4 verifier's debug envelope — fixed text "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details." followed by the "The Canonical String for this request should have been" and "The String-to-Sign should have been" blocks, whose variable parts (method, path, signed-header list, serving host:port, x-amz-date stamp, credential scope, SHA-256 hashes) are interpolated from the request and the emulator's own listener.
Why: a client or test that distinguishes a gateway authorization refusal from a backend error by the gateway's own {"message":"Forbidden"} body sees an unrecognized payload and cannot classify the refusal; the leaked canonical string and string-to-sign also expose signing internals AWS never returns on an HTTP API.
Fix: the execute-api front door's AWS_IAM authorization path for HTTP-protocol apigatewayv2 APIs — the component that maps a SigV4 verification failure to a response must render the gateway's own 403 Forbidden body, not pass through the shared control-plane SigV4 verifier's diagnostic.
Traces: apigatewayv2.deep-apigatewayv2-2-enforce-aws-iam-route-unsigned-forbidden-signed-served (the unsigned leg passes; the bad-signature leg fails on the body).

Cause 2 of 2: a WEBSOCKET API's $connect route with AuthorizationType=AWS_IAM refuses an upgrade whose presigned X-Amz-Signature was forged, but serves no refusal message at all. Failing check: apigatewayv2.websocket-iam-connect-admits-only-a-valid-sigv4-presign.
AWS: recorded behavior only (the WebSocket handshake plane is not modeled; the modeled part is again CreateRoute.AuthorizationType=AWS_IAM on $connect). AWS refuses the handshake with HTTP 403 and a JSON body of the form {"message": "<the SigV4 mismatch message>", "connectionId": "<id>", "requestId": "<id>"}. The mismatch message's FIXED text is the sentence "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details." followed by "\n\nThe Canonical String for this request should have been\n'<canonical request>'\n\nThe String-to-Sign should have been\n'<string to sign>'\n"; its VARIABLE parts are derived from the request per the SigV4 rules — the canonical request (GET, the stage/route path, the presign query parameters sorted with X-Amz-Signature removed, the host header as reached, the signed-header list, the empty-payload SHA-256) and the string-to-sign (AWS4-HMAC-SHA256, the X-Amz-Date stamp, the credential scope <date>/<region>/execute-api/aws4_request, the canonical-request hash). connectionId and requestId vary per call. Note the unsigned twin, which AWS refuses 403 with {"message": "Missing Authentication Token"}, is served correctly by the emulator — only this body diverges.
Emulator: 403 with a body that is not that JSON refusal at all; the check's extractor finds no message (got 403 None), i.e. the forged-presign refusal carries no gateway message document.
Why: a WebSocket client cannot tell a signature failure apart from any other 403 and gets no diagnosis of which canonical string the gateway signed over — the one case where AWS does disclose it — so presign/clock/scope bugs are undiagnosable against the emulator.
Fix: the WEBSOCKET execute-api handshake's AWS_IAM authorization path — the component that renders a refused upgrade must emit the SigV4 mismatch message document (message + connectionId + requestId) for a signature mismatch, as it already does for the missing-credential case.
Traces: apigatewayv2.websocket-iam-connect-admits-only-a-valid-sigv4-presign (the valid presign and the unsigned Missing Authentication Token leg pass; the forged-signature body fails).

## Evidence
Cause 1 — apigatewayv2.deep-apigatewayv2-2-enforce-aws-iam-route-unsigned-forbidden-signed-served:
Expected (AWS): bad-signature request to an AWS_IAM route => 403, body exactly {"message":"Forbidden"}.
Actual (emulator): 403 with body '{"message": "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details.\n\nThe Ca...' (truncated by the harness).
AssertionError: the bad-signature refusal must be {"message":"Forbidden"}.

Cause 2 — apigatewayv2.websocket-iam-connect-admits-only-a-valid-sigv4-presign:
Expected (AWS): the upgrade whose X-Amz-Signature hex was replaced with zeros => 403 with body {"message": "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details.\n\nThe Canonical String for this request should have been\n'<GET\n/<stage>\n<sorted presign query without X-Amz-Signature>\nhost:<host as reached>\n\nhost\n<sha256 of empty payload>>'\n\nThe String-to-Sign should have been\n'<AWS4-HMAC-SHA256\n<X-Amz-Date>\n<date>/<region>/execute-api/aws4_request\n<sha256 of canonical request>>'\n", "connectionId": "<per-call>", "requestId": "<per-call>"} — the quoted canonical string/string-to-sign and the two ids are values derived from the request and the connection, not fixed text.
Actual (emulator): status 403 with no such message document — the check reports 'got 403 None' (its extractor requires a body beginning '{"message": "' and containing '", "connectionId":').
The sibling assertions of the same check pass: a valid presign upgrades (101) and an unsigned upgrade is refused 403 {"message":"Missing Authentication Token"}.

## Steps to Reproduce
Cause 1:
1. Create a Lambda function returning 200 with a marker body and grant apigateway.amazonaws.com lambda:InvokeFunction for arn:aws:execute-api:<region>:<account>:<api-id>/*.
2. apigatewayv2 CreateApi(ProtocolType="HTTP"); CreateIntegration(IntegrationType="AWS_PROXY", PayloadFormatVersion="2.0"); CreateRoute(RouteKey="GET /iam", AuthorizationType="AWS_IAM", Target=integrations/<id>); CreateStage(StageName="$default", AutoDeploy=true).
3. SigV4-sign GET <stage url>/iam for service execute-api, then corrupt the Signature= hex in the Authorization header and send it.
4. Observe 403 (correct) with the SigV4 canonical-string diagnostic body instead of {"message":"Forbidden"}; the correctly signed request still serves 200, so only the refusal rendering diverges.

Cause 2:
1. apigatewayv2 CreateApi(ProtocolType="WEBSOCKET", RouteSelectionExpression="$request.body.action"); CreateRoute(RouteKey="$connect", AuthorizationType="AWS_IAM", Target=<AWS_PROXY integration>); an echo route; CreateDeployment + CreateStage(StageName="live").
2. Presign (SigV4 query auth, service execute-api) a GET of the stage's wss URL with an extra query parameter, then replace the X-Amz-Signature value with zeros of the same length.
3. Open a raw TCP/TLS socket, send the RFC 6455 upgrade request for that forged URL and read the response head and body.
4. Observe 403 whose body is not the gateway's {"message": "<SigV4 mismatch text>", "connectionId": ..., "requestId": ...} document; the unsigned twin correctly answers {"message":"Missing Authentication Token"}.
