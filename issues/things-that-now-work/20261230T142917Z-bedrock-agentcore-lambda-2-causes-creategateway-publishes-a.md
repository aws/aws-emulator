Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response bedrock-agentcore__lambda.gateway-interceptor-authorization-header-reaches-lambda-target
Issue-Key: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version|_create_gateway#7|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target|_create_gateway#11|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response|_create_gateway#8|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-interceptor-authorization-header-reaches-lambda-target|run#44|AssertionError|assert got.get("authorization") == f"Bearer {seed[::-1]}", (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: fafbb986658609baf3362f3425358b05882afecc

# bedrock-agentcore__lambda: 2 causes — CreateGateway publishes a gatewayUrl whose host does not name the gateway, and interceptor-set headers never reach the Lambda target's client context

> _Note: this issue was identified against the code base at commit `fafbb986658609baf3362f3425358b05882afecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution (partial: Cause 2 fixed, Cause 1 declined as a platform constraint)

* **Cause 2 — FIXED.** A gateway now hands a target reached by an INVOCATION the headers it
  propagates to it in the one field the model names,
  `clientContext.custom.bedrockAgentCorePropagatedHeaders`, encoded as the target states
  (`propagatedHeadersEncoding`: a nested object by default, the serialized JSON text for
  `JSON_STRING`). The propagated set is the credential the call carries for the target plus the
  headers the target's `metadataConfiguration.allowedRequestHeaders` admits, matched
  case-insensitively, and nothing else — the caller's own credential is never part of it, because
  this surface withholds it from everything configuration-named code is handed. One reading in
  `src/service/mcp/propagated_headers.rs`, covered by
  `tests/all/gateway_lambda_propagated_headers.rs` and
  `tests/all/gateway_interceptor_target_headers.rs`. The replay reports the key
  `gateway-interceptor-authorization-header-reaches-lambda-target` `fixed` and its whole unit
  passing.
* **Cause 1 — DECLINED, as in the resolved
  20261224T024835Z-bedrock-agentcore-lambda-3-net-new-gateway-representation.md.** A published
  `gatewayUrl` keeps the emulator's own address with the gateway named in the path. The host form
  was implemented there and the replay harness refused the published URL before the gateway was
  reached, on every unit: `PublishedUrlRejected: … its host is not one of the emulator's own hosts;
  a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>`. A host minted in
  front of that address resolves nowhere on the machine the emulator runs on, and the only other
  spelling that names the gateway in the host sits in the zone AWS publishes its own endpoints in,
  which resolves away from this process — so publishing either would announce an endpoint no client
  here can reach. What the emulator does serve is the data plane's half: a gateway's own endpoint
  host is ANSWERED in both zones such a host leads back to this process in
  (`state::gateway_endpoint_identity`, `state::serves_gateway_endpoint_zone`). The three keys of
  this cause remain failing.

## Operation
CreateGateway

## Description
Two independent net-new root causes in the AgentCore gateway / Lambda-target surface. The open issue 20261102T055559Z-bedrock-agentcore-control-creategateway-and-getgateway-gateway-representation-diverges-gatewayurl-carries.md describes other gatewayUrl representation defects (a trailing /mcp path, workloadIdentityDetails) but not the host form cause 1 reports; it is named so the two can be reconciled.

Cause 1 of 2: CreateGateway publishes a gatewayUrl whose authority is the bare listener authority and whose path carries the gateway id, so nothing about the URL identifies the gateway by host.
AWS: Smithy — CreateGateway's output member gatewayUrl is documented "The URL endpoint for the created gateway". Recorded behavior: the published URL is an https URL whose HOST names the gateway — the gatewayId appears as the leading label of the host name (the MCP endpoint of gateway <gatewayId>), with the MCP transport reached under the URL's path. The requirement is structural: scheme https and the gatewayId present in the host component, not only in the path. The host:port literal of a particular run is not part of the requirement; that the gateway id appears in the host is.
Emulator: gatewayUrl is published as https://<listener-host>:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp — the host is the shared listener authority and the gateway id lives in a path prefix.
Why: a client that derives anything from the gateway's host (per-gateway DNS, TLS/SNI selection, host-based routing or allow-lists, or simply splitting the id back out of the endpoint it was handed) resolves the wrong thing, and every gateway in the emulator shares one host so they are indistinguishable at the transport layer. In practice the entire gateway data plane is unreachable for such a client: three checks abort at gateway creation and never exercise the MCP path at all.
Fix: the CreateGateway handler / the gateway endpoint publisher that renders gatewayUrl (and the matching GetGateway read), so the served address carries the gateway id in its host component and is the address the emulator actually answers on.
Traces: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version, bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target, bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response.

Cause 2 of 2: headers an interceptor adds to the transformed gateway request are not propagated to the Lambda target.
AWS: recorded behavior only (the Smithy model describes the gateway control plane, not the interceptor payload contract). A request interceptor returning {"interceptorOutputVersion": "1.0", "mcp": {"transformedGatewayRequest": {"body": ..., "headers": {"Authorization": ..., "x-listed-probe": ..., "x-unlisted-probe": ...}}}} has those headers carried forward by the gateway to the Lambda target, which reads them from its invocation's client context under custom.bedrockAgentCorePropagatedHeaders (header names case-insensitive); for a tools/call the target therefore sees the Authorization value the interceptor set.
Emulator: the target's client context carries no such header — the probe reads Authorization as None — so the interceptor's header mutation is dropped between the interceptor's response and the target invocation.
Why: the whole point of a request interceptor is to inject or rewrite credentials and routing headers before the target runs. A client that relies on an interceptor to mint a bearer token for its target sees the target invoked unauthenticated, with no error anywhere; header-driven behaviour in the target is silently unreachable.
Fix: the gateway's MCP tools/call path — the stage that applies mcp.transformedGatewayRequest.headers from the interceptor's output and passes them into the target invocation's client context as bedrockAgentCorePropagatedHeaders.
Traces: bedrock-agentcore__lambda.gateway-interceptor-authorization-header-reaches-lambda-target.

## Evidence
Cause 1 — checks gateway-lambda-target-context-carries-message-version, gateway-request-interceptor-short-circuit-never-reaches-lambda-target and gateway-response-interceptor-receives-request-and-target-response all abort at the same assertion right after CreateGateway: "AssertionError: CreateGateway returned gatewayUrl 'https://<host>:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp', expected an https URL whose host names gateway '<gatewayId>'" (assert published.scheme == 'https' and gateway_id in published.hostname). Expected: an https gatewayUrl whose host component contains the gatewayId.

Cause 2 — check gateway-interceptor-authorization-header-reaches-lambda-target: "AssertionError: the target saw Authorization None, expected the interceptor's 'Bearer <derived-value>'". The interceptor returned mcp.transformedGatewayRequest.headers with Authorization plus two custom probes; the target read context.client_context.custom['bedrockAgentCorePropagatedHeaders'] and found no authorization entry.

## Steps to Reproduce
1. Cause 1: CreateGateway (protocol MCP) with a gateway role, then read the returned gatewayUrl. Expect scheme https and the returned gatewayId present in the URL's host component; observe 'https://<listener-host>:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp', whose host is the shared listener authority.
2. Cause 2: create a Lambda request interceptor that, for a tools/call, returns {'interceptorOutputVersion': '1.0', 'mcp': {'transformedGatewayRequest': {'body': <body>, 'headers': {'Authorization': 'Bearer <value>', 'x-listed-probe': ..., 'x-unlisted-probe': ...}}}}; create a gateway with that interceptor and a Lambda target that echoes context.client_context.custom['bedrockAgentCorePropagatedHeaders']; issue an MCP tools/call that triggers the injection. Expect the target to report authorization == 'Bearer <value>'; observe no authorization header at all.
