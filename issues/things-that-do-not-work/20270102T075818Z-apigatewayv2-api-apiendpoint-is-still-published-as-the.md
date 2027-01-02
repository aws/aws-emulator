Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a|run#26|AssertionError|assert parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not|socket_api#5|AssertionError|assert parts.scheme == "wss" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host|run#11|AssertionError|assert parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin|run#7|AssertionError|assert published.scheme == "https" and (published.hostname or "").startswith(f"{api_id}."), (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: e4da41f0ebf4e80957a3afaa73578519fb119f58

# apigatewayv2: Api$ApiEndpoint is still published as the bare listener authority (https://<ip>:<port>), carrying no {api-id}.execute-api.{region} host — a previously-fixed defect that replays identically (1 cause)

> _Note: this issue was identified against the code base at commit `e4da41f0ebf4e80957a3afaa73578519fb119f58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
One root cause, grounded in four failing behavioral checks of the apigatewayv2 Api control plane.

=== Cause 1 of 1: every Api-returning operation publishes ApiEndpoint as the bound listener's own authority instead of the {api-id}.execute-api.{region} host form ===
Failing check ids: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a, apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not, apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host, apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin

AWS: Smithy model services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json, member CreateApiResponse$ApiEndpoint (jsonName apiEndpoint; the same member is on GetApiResponse, GetApis' Api items, UpdateApiResponse and ImportApiResponse) is documented verbatim: "The URI of the API, of the form {api-id}.execute-api.{region}.amazonaws.com. The stage name is typically appended to this URI to form a complete path to a deployed API stage." So the value is a URL whose authority is a DNS NAME whose first label equals the ApiId returned in the same response (ten lower-case alphanumerics per the Id shape), followed by the literal label `execute-api`, then the request's region, then the partition's DNS suffix. The scheme is `https` for ProtocolType=HTTP and `wss` for ProtocolType=WEBSOCKET, and the URL's path is empty. The host, being a name, is resolvable: that is how a caller observes IpAddressType (a dualstack API's host answers both A and AAAA; an ipv4 API's host answers only A; UpdateApi back to ipv4 withdraws the AAAA records).

Emulator: CreateApi, GetApi and ImportApi all answer an IP:port authority with no labels at all — the listener the control plane happens to be bound on. From the replay, verbatim:
  - GetApi (HTTP API created with IpAddressType=dualstack): "GetApi for the dual API answered ApiEndpoint 'https://127.0.0.1:39547'"
  - CreateApi (ProtocolType=WEBSOCKET, IpAddressType=dualstack): "CreateApi answered ApiEndpoint 'wss://127.0.0.1:37561'"
  - CreateApi (ProtocolType=HTTP, IpAddressType=dualstack): "CreateApi answered ApiEndpoint 'https://127.0.0.1:33891'"
  - ImportApi (OpenAPI body with an x-amazon-apigateway-cors extension): "the API endpoint 'https://127.0.0.1:44233' is not an https host under the API id"
The loopback address and the port differ every run and are NOT the requirement. The requirement the emulator breaks is structural: the authority is an IP literal plus a port, so it has no first label equal to ApiId, no `execute-api` label, no region label, and no name to resolve. The scheme (https/wss) and the empty path are already correct.

Note on prior filings: two RESOLVED issues claimed this exact member — 20261229T231120Z-apigatewayv2-apiendpoint-is-published-as-a-bare-listener.md and 20261231T212856Z-apigatewayv2-2-net-new-causes-apiendpoint-is-published.md (whose Cause 1 lists these same four check ids). Those are marked fixed, yet all four checks replay with the identical assertion, so the behavior is unchanged and is re-filed here rather than treated as covered. Open issues describing the same member under OTHER service tokens, which do not own these checks, are 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md and 20261220T040007Z-apigatewayv2-cloudformation-api-apiendpoint-getapi-and-fn-getatt.md; the path-style form reported there (https://<host>:<port>/_aws/execute-api/<api-id>) is NOT what these checks saw — here the value carries no API id in any position.

Why: a client can derive nothing from the published endpoint. Two different APIs in the same emulator publish the SAME ApiEndpoint, so nothing distinguishes them, and a caller that builds an invoke URL, names a CORS origin, or feeds an IntegrationUri from ApiEndpoint addresses the control-plane listener rather than the API. Because an IP literal is not a name, the entire IpAddressType contract (dualstack answers AAAA, ipv4 does not, UpdateApi to ipv4 withdraws AAAA) is unobservable: all three ip-address-type checks stop on this first read, before reaching any DNS assertion, and the imported-CORS preflight check never gets an origin host to send.

Fix: the Api output projection/serializer shared by CreateApi, GetApi, GetApis, UpdateApi and ImportApi in the apigatewayv2 service crate. It must render `<scheme>://<api-id>.execute-api.<region>.<dns-suffix>` from the API's own id, its ProtocolType (https for HTTP, wss for WEBSOCKET) and the request's region — not echo the bound listener authority — and must publish the same value on every subsequent read of that API, including after UpdateApi. The host it publishes must also be one the emulator actually serves and resolves, so that A/AAAA answers track the API's IpAddressType.

Traces: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a (run, assertion on `parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc)` with host_shape = rf"{api['ApiId']}\.execute-api\.{ctx.region}\.[a-z0-9.-]+"), apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not (socket_api, same shape with scheme wss), apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host (run, same shape), apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin (run, assertion that the published hostname starts with f"{api_id}.").

## Evidence
Cause 1 — Expected (per CreateApiResponse$ApiEndpoint documentation): scheme `https` for an HTTP API / `wss` for a WEBSOCKET API, empty path, and an authority matching {ApiId}.execute-api.{region}.<dns-suffix> where {ApiId} is the id returned by the same call.
Actual (replay output, verbatim; host and port are per-run values and not part of the requirement):
  - apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a: AssertionError: GetApi for the dual API answered ApiEndpoint 'https://127.0.0.1:39547'
  - apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not: AssertionError: CreateApi answered ApiEndpoint 'wss://127.0.0.1:37561'
  - apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host: AssertionError: CreateApi answered ApiEndpoint 'https://127.0.0.1:33891'
  - apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin: AssertionError: the API endpoint 'https://127.0.0.1:44233' is not an https host under the API id
All four calls returned 2xx with a well-shaped ApiId (matching [a-z0-9]{10}) and, where requested, IpAddressType read back as 'dualstack'/'ipv4' correctly — the single divergence is the authority in ApiEndpoint, which carries no api-id label, no `execute-api` label and no region label, and is therefore not resolvable as a name.

## Steps to Reproduce
Cause 1:
1. CreateApi(Name=<name>, ProtocolType=HTTP, IpAddressType=dualstack); note ApiId from the response.
2. Read ApiEndpoint from that response and from GetApi(ApiId=<ApiId>). AWS returns https://<ApiId>.execute-api.<region>.<dns-suffix> with an empty path; the emulator returns the bare listener authority (e.g. https://127.0.0.1:39547) whose first label is not <ApiId>.
3. Repeat with ProtocolType=WEBSOCKET (AWS uses scheme wss on the same host form) and with ImportApi(Body=<an OpenAPI 3.0 document carrying x-amazon-apigateway-cors>) — both publish the same bare authority.
4. Attempt to resolve the published authority for A and AAAA records. It is an IP literal, so the IpAddressType observations (a dualstack API's host answers AAAA, an ipv4 API's does not, and UpdateApi(IpAddressType=ipv4) withdraws the AAAA records) can never be made, and a CORS preflight cannot be sent to an origin host under the API id.
Replay: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a, apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not, apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host, apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin
