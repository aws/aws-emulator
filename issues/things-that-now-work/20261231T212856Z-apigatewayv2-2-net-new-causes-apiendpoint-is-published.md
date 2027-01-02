Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin apigatewayv2.http-api-disable-schema-validation-rejected
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a|run#26|AssertionError|assert parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not|socket_api#5|AssertionError|assert parts.scheme == "wss" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host|run#11|AssertionError|assert parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin|run#7|AssertionError|assert published.scheme == "https" and (published.hostname or "").startswith(f"{api_id}."), (
Issue-Key: apigatewayv2.http-api-disable-schema-validation-rejected|run#33|AssertionError|assert got == (ws_name, "WEBSOCKET", None, None), f"the WebSocket API reads back as {got!r}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 314c15b7ad3b9bdd9a386774f6e6108b64f12ff9

# apigatewayv2: 2 net-new causes — ApiEndpoint is published as the bare listener authority instead of a {api-id}.execute-api.{region} host, and DisableSchemaValidation is echoed back on a WEBSOCKET API

> _Note: this issue was identified against the code base at commit `314c15b7ad3b9bdd9a386774f6e6108b64f12ff9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
Two distinct root causes in the apigatewayv2 Api control plane, both grounded in failing behavioral checks. Each must be closed before this issue is submitted.

=== Cause 1 of 2: Api$ApiEndpoint carries no {api-id}.execute-api.{region} host — it is the bare listener authority ===
Failing check ids: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a, apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not, apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host, apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin

AWS: Smithy model com-amazonaws-apigatewayv2-apigatewayv2, member GetApiResponse$ApiEndpoint (jsonName apiEndpoint, also present on CreateApiResponse, UpdateApiResponse and ImportApiResponse) is documented verbatim as: "The URI of the API, of the form {api-id}.execute-api.{region}.amazonaws.com. The stage name is typically appended to this URI to form a complete path to a deployed API stage." So the published value is a URL whose authority is a DNS name whose FIRST label is the API id returned in the same response (ApiId, ten lower-case letters/digits per the Id shape), followed by the `execute-api` label and the region. Scheme is `https` for ProtocolType=HTTP and `wss` for ProtocolType=WEBSOCKET, and the URL has an empty path.

Emulator: every Api-returning operation publishes the listener's own host:port authority with no API-id label and no execute-api/region labels. Replay output, verbatim:
  - GetApi (dualstack HTTP api): "GetApi for the dual API answered ApiEndpoint 'https://127.0.0.1:43165'"
  - CreateApi ProtocolType=WEBSOCKET: "CreateApi answered ApiEndpoint 'wss://127.0.0.1:32791'"
  - CreateApi ProtocolType=HTTP: "CreateApi answered ApiEndpoint 'https://127.0.0.1:45117'"
  - ImportApi: "the API endpoint 'https://127.0.0.1:36491' is not an https host under the API id"
The loopback address and the port are per-run values and are NOT the requirement; the requirement the emulator breaks is structural — the authority is an IP:port literal, so it has no first label equal to ApiId, no `execute-api` label and no region label, and thus cannot be resolved or matched as a DNS name.

Why: a client cannot derive anything from the published endpoint. Resolving the published host for A/AAAA records (which is how a caller observes IpAddressType=dualstack vs ipv4 on an API) is impossible because an IP literal is not a name to resolve; this alone stops all three ip-address-type checks before they reach any of their DNS assertions, so CreateApi/UpdateApi(IpAddressType) is wholly unobservable. A caller that uses ApiEndpoint to build an invoke URL, to name a CORS origin, or to feed IntegrationUri gets a value carrying no API identity, so two different APIs publish the same endpoint and nothing can distinguish them.

Fix: the Api projection/serializer that fills ApiEndpoint for CreateApi, GetApi, GetApis, UpdateApi and ImportApi — it must render `<scheme>://<api-id>.execute-api.<region>.<suffix>` from the API's own id, its ProtocolType (https vs wss) and the request's region, rather than echoing the bound listener authority. The same projection must keep the value stable across GetApi/GetApis and after UpdateApi.

Related open issues that describe the same member on OTHER service tokens and do NOT own these checks: 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md (apigatewayv2__iam__lambda), 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md (apigatewayv2__cloudcontrol__cloudformation), 20261220T040007Z-apigatewayv2-cloudformation-api-apiendpoint-getapi-and-fn-getatt.md (apigatewayv2__cloudformation). Note that the form reported there (a path-style `https://<host>:<port>/_aws/execute-api/<api-id>` URL) is NOT what these checks saw: here the value carries no API id at all.

=== Cause 2 of 2: CreateApi and GetApi return DisableSchemaValidation on a WEBSOCKET API, which AWS omits ===
Failing check id: apigatewayv2.http-api-disable-schema-validation-rejected

AWS: Smithy model, CreateApiRequest$DisableSchemaValidation (target __boolean, jsonName disableSchemaValidation) is documented "Avoid validating models when creating a deployment. Supported only for WebSocket APIs." The member is accepted on a WEBSOCKET CreateApi, but recorded behavior shows AWS serialises NO disableSchemaValidation key in the CreateApi response or in the subsequent GetApi response for that API — the member is absent, so an SDK reads it as unset. (The refusal half of the contract — BadRequestException "HTTP APIs currently do not support schema validation" for ProtocolType=HTTP on CreateApi and UpdateApi, with no API left behind and no Description change — the emulator already gets right; this cause is only the WEBSOCKET read-back.)

Emulator: after `CreateApi(Name=<name>, ProtocolType=WEBSOCKET, RouteSelectionExpression="$request.body.action", DisableSchemaValidation=true)`, both the CreateApi response and the following GetApi echo the stored flag. The check reads (Name, ProtocolType, CreateApi.DisableSchemaValidation, GetApi.DisableSchemaValidation) and reports: "the WebSocket API reads back as ('sim2real-dsv-ws-8ee166488a0e', 'WEBSOCKET', True, True)" where AWS yields (<the same name>, 'WEBSOCKET', None, None). The API name there is the request's own value and is not part of the requirement; the requirement is that the third and fourth elements are absent.

Why: a client that round-trips an API description (read with GetApi, write back with UpdateApi, or diff against a template) sees a member AWS never sends. Because UpdateApi refuses DisableSchemaValidation on HTTP APIs, a read-modify-write that faithfully replays every member GetApi returned will carry the flag forward and can be refused or can silently change state, and any equality check against a real AWS response fails on an extra key.

Fix: the Api output projection/serializer shared by CreateApi, GetApi, GetApis, UpdateApi and ImportApi — DisableSchemaValidation must not be emitted (the state may still record it for WEBSOCKET APIs; only the wire projection changes).

## Evidence
Cause 1 — expected: ApiEndpoint is `https://<api-id>.execute-api.<region>.amazonaws.com` for an HTTP API and `wss://<api-id>.execute-api.<region>.amazonaws.com` for a WEBSOCKET API, scheme https/wss, empty path, first authority label == the response's own ApiId. Actual: an IP:port authority with no labels at all —
  GetApi (HTTP, dualstack): AssertionError: GetApi for the dual API answered ApiEndpoint 'https://127.0.0.1:43165'
  CreateApi (WEBSOCKET): AssertionError: CreateApi answered ApiEndpoint 'wss://127.0.0.1:32791'
  CreateApi (HTTP): AssertionError: CreateApi answered ApiEndpoint 'https://127.0.0.1:45117'
  ImportApi: AssertionError: the API endpoint 'https://127.0.0.1:36491' is not an https host under the API id
(The host and port shown are per-run values, not requirements; the divergence is the absent api-id/execute-api/region labels.)

Cause 2 — expected: (Name, ProtocolType, CreateApi.DisableSchemaValidation, GetApi.DisableSchemaValidation) == (<requested name>, 'WEBSOCKET', None, None) — i.e. the member is absent from both responses. Actual: AssertionError: the WebSocket API reads back as ('sim2real-dsv-ws-8ee166488a0e', 'WEBSOCKET', True, True). HTTP status 201/200 and the preceding BadRequestException/"HTTP APIs currently do not support schema validation" refusals matched AWS; only the WEBSOCKET read-back diverges.

## Steps to Reproduce
Cause 1:
1. CreateApi(Name=<n>, ProtocolType=HTTP, IpAddressType=dualstack) and note ApiId.
2. Read ApiEndpoint from the CreateApi response and from GetApi(ApiId). Expect `https://<ApiId>.execute-api.<region>.amazonaws.com`; the emulator returns the bare listener authority (e.g. `https://127.0.0.1:43165`) whose first label is not <ApiId>.
3. Repeat with ProtocolType=WEBSOCKET (expect scheme `wss` on the same host form) and with ImportApi(Body=<an OpenAPI 3.0 document>) — both publish the same bare authority.
4. Try to resolve the published authority for A and AAAA records: it is an IP literal, so the IpAddressType observation (dualstack answers AAAA, ipv4 does not; UpdateApi back to ipv4 withdraws the AAAA records) can never be made.
Replay: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a, apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not, apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host, apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin

Cause 2:
1. CreateApi(Name=<n>, ProtocolType=WEBSOCKET, RouteSelectionExpression="$request.body.action", DisableSchemaValidation=true).
2. Inspect the CreateApi response: AWS sends no disableSchemaValidation key; the emulator sends true.
3. GetApi(ApiId=<the new id>): AWS again sends no disableSchemaValidation key; the emulator sends true.
Replay: apigatewayv2.http-api-disable-schema-validation-rejected
