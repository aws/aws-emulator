Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-route-describe-for-connected-service
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-route-describe-for-connected-service
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeGatewayRoute|2xx->2xx|$.gatewayRoute.serviceUrl
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: bf5b60e1a6adf96ff51ac0ca85c39c8344e89688

# ecs: DescribeGatewayRoute publishes a serviceUrl host the emulator does not serve

> _Note: this issue was identified against the code base at commit `bf5b60e1a6adf96ff51ac0ca85c39c8344e89688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGatewayRoute

## Description
Cause 1 of 1: DescribeGatewayRoute reports GatewayRoute$serviceUrl as an https:// URL whose host is a synthesized Elastic Load Balancing DNS name under a .localhost suffix, which is not an address this emulator answers on.

AWS: Smithy: ECS GatewayRoute$serviceUrl (String) — "The URL for accessing the service, including the https:// scheme"; the member is returned by DescribeGatewayRoute (output GatewayRoute, 200). The URL AWS publishes is the address the gateway's shared Application Load Balancer actually serves the route's service at, so a client may open a connection to it. The fixture does not assert a literal URL (expected value is '<shaped-not-asserted>'); what it asserts is that the published host is an address the responder itself serves — recorded behavior only for the exact spelling of the host.

Emulator: the replayed step answered 200 with $.gatewayRoute.serviceUrl set to an 'https://internal-ecs-gw-<gateway-seq>-<digits>.<region>.elb.localhost' authority (verdict host_not_own: the emulator announced an address other than the one it is reached on — the recorded run shows 'https://internal-ecs-gw-00000001-7796352623.us-west-2.elb.localhost', in which 'internal-ecs-gw-', '.elb.localhost' and the 'https://' scheme are the fixed template text and the gateway sequence number, the random digit group and the region are values derived from the emulator's state; none of those per-run values are the requirement). The value comes from services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/state/gateways/route_resources.rs: provision_route_resources builds service_url as SERVICE_URL_SCHEME + PublishedLoadBalancer.dialled, and published_load_balancer_address prefers the Elastic Load Balancing record's dns_name over the authority this emulator actually listens on, so the route is published at a name no listener of this emulator answers.

Why: a client that reads serviceUrl and dials it — which is the only thing the member is for — gets a name-resolution/connection failure instead of reaching the service behind the gateway. The whole gateway ingress path is therefore unusable from the emulator even though every control-plane read looks correct, and a test that exercises ingress through a gateway route can never pass.

Fix: the gateway-route resource provisioning in the ECS state layer — the serviceUrl derivation in src/state/gateways/route_resources.rs (provision_route_resources / published_load_balancer_address), which must publish the host the emulator's data listener is reached on rather than the load balancer's synthesized .localhost DNS name. No open issue covers this step: the replay reports no owner for it (the neighbouring open ECS gateway issue 20261226T051024Z-ecs-listgatewayclusterassociations-refuses-a-status-filter-at-the.md concerns a ListGatewayClusterAssociations status filter, not serviceUrl).

Traces: ecs-gateway-route-describe-for-connected-service#task#12.

## Evidence
Replay cluster (service=ecs|DescribeGatewayRoute|status=200->200|keys=$.gatewayRoute.serviceUrl), fixture ecs-gateway-route-describe-for-connected-service step task#12, affected_count 1, stub_path empty, owned_by empty.
Expected: $.gatewayRoute.serviceUrl — '<shaped-not-asserted>', i.e. an https:// URL whose host is an address this responder serves.
Actual: $.gatewayRoute.serviceUrl = 'https://internal-ecs-gw-00000001-7796352623.us-west-2.elb.localhost' — verdict 'host_not_own' (expected_status 200, actual_status 200).
Source: services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/state/gateways/route_resources.rs lines 357-392 (service_url = SERVICE_URL_SCHEME + published.dialled) and lines 435-455 (published_load_balancer_address prefers held.dns_name).

## Steps to Reproduce
1. Replay fixture ecs-gateway-route-describe-for-connected-service against the emulator and stop at step task#12 (the DescribeGatewayRoute call for a service whose cluster is associated with a gateway and whose route has reached ACTIVE).
2. Read $.gatewayRoute.serviceUrl from the 200 response.
3. Observe the host is an 'internal-ecs-gw-*.<region>.elb.localhost' name; attempt to open a connection to that authority — nothing of this emulator answers it, whereas AWS publishes an address the gateway's load balancer serves.
