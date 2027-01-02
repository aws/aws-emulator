Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response
Issue-Key: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version|_create_gateway#7|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target|_create_gateway#11|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response|_create_gateway#8|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291

# bedrock-agentcore: CreateGateway publishes gatewayUrl as a path-routed URL on the emulator's own listener instead of an https endpoint whose host names the gateway

> _Note: this issue was identified against the code base at commit `51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGateway

## Description
Cause 1 of 1.

AWS: Smithy (com.amazonaws.bedrockagentcorecontrol): CreateGateway (POST /gateways/, success code 202) returns required gatewayId matching ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$ and gatewayUrl (GatewayUrl, @length min 1 max 1024) — the gateway's MCP endpoint. AWS publishes that endpoint as an https URL whose AUTHORITY names the gateway: the gateway id appears in the host (https://<gatewayId>.gateway.bedrock-agentcore.<region>.amazonaws.com/mcp), with the protocol path after it. The model itself only constrains the string's length, so the host-names-the-gateway rule is recorded behavior: every replayed check asserts that the published URL's scheme is https and that the returned gatewayId is a substring of the URL's hostname.

Emulator: CreateGateway returns a path-routed URL on the emulator's own listener — 'https://<listener-host>:<listener-port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp'. The hostname is the listener address only; the gateway id has been moved out of the authority and into the path, so no part of the host names the gateway.

Why: an MCP client derives the gateway's host from gatewayUrl and uses it for the SigV4 Host header, for TLS SNI and for Host-based routing. Against the emulator every gateway in the account shares one authority, so host-scoped credential signing, host-based routing and any per-gateway isolation keyed on the authority collapse, and a client that asserts the gateway's own identity in the endpoint it was handed rejects the endpoint outright — the gateway data plane is unreachable before any tools/call is attempted. All three replayed gateway checks abort inside CreateGateway, so nothing downstream of gateway creation in bedrock-agentcore is exercised at all.

Fix: the gatewayUrl construction (the published-address builder) in the CreateGateway/GetGateway handler of bedrock-agentcore-control, plus the gateway data-plane router that must accept requests on a host-addressed endpoint rather than only on the /_aws/... path prefix. Note the open issue 20261102T055559Z-bedrock-agentcore-control-creategateway-and-getgateway-gateway-representation-diverges-gatewayurl-carries.md, which covers the trailing /mcp path and workloadIdentityDetails in the gateway representation; it does not cover the host/authority of the published URL and the replay report does not list these checks as owned by it.

Traces: the three failing checks below, all of which fail on the same assertion inside their _create_gateway helper.

## Evidence
Expected: CreateGateway's gatewayUrl is an https URL whose hostname contains the returned gatewayId (AWS form: https://<gatewayId>.gateway.bedrock-agentcore.<region>.amazonaws.com/mcp).

Actual (three independent runs, each with its own gateway id and listener port — the host:port values are per-environment and are not the requirement; the SHAPE is):
  AssertionError: CreateGateway returned gatewayUrl 'https://127.0.0.1:32949/_aws/bedrock-agentcore-gateway/ctxgwde9ee4eaf664-itefz6zwq5/mcp', expected an https URL whose host names gateway 'ctxgwde9ee4eaf664-itefz6zwq5'
  AssertionError: CreateGateway returned gatewayUrl 'https://127.0.0.1:43405/_aws/bedrock-agentcore-gateway/reqgw2552529c85fb-8cs4e1dcfu/mcp', expected an https URL whose host names gateway 'reqgw2552529c85fb-8cs4e1dcfu'
  AssertionError: CreateGateway returned gatewayUrl 'https://127.0.0.1:40381/_aws/bedrock-agentcore-gateway/respgw8593f30ab2b7-ubzodaqr9g/mcp', expected an https URL whose host names gateway 'respgw8593f30ab2b7-ubzodaqr9g'

In every case the gateway id is present in the URL PATH and absent from the URL HOST.

## Steps to Reproduce
1. Create an IAM role the gateway can assume.
2. Call bedrock-agentcore-control CreateGateway with a name, roleArn, protocolType MCP and an authorizerType/authorizerConfiguration.
3. Read gatewayId and gatewayUrl from the 202 response and split the URL.
4. Observe that urlsplit(gatewayUrl).hostname is the emulator's listener address and does not contain gatewayId, while gatewayId appears under the path prefix /_aws/bedrock-agentcore-gateway/. Repeat with interceptorConfigurations set to reach the same failure in the request/response interceptor checks.
