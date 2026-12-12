Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__elbv2__logs.alb-health-check-reflects-ecs-task-health cloudwatch__ecs__elbv2__logs.alb-request-count-metric-in-cloudwatch cloudwatch__ecs__elbv2__logs.alb-routes-traffic-only-to-healthy-ecs-targets cloudwatch__ecs__elbv2__logs.alb-security-group-mismatch-blocks-health-checks cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch cloudwatch__ecs__elbv2__logs.deploy-ecs-alb-service-stack-routes-traffic
Issue-Key: cloudwatch__ecs__elbv2__logs.alb-health-check-reflects-ecs-task-health|_http_get#22|PublishedUrlRejected|target, route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ecs__elbv2__logs.alb-request-count-metric-in-cloudwatch|_generate_http_traffic#13|PublishedUrlRejected|_url, _route = ctx.endpoint_route(f"http://{dns_name}/")
Issue-Key: cloudwatch__ecs__elbv2__logs.alb-routes-traffic-only-to-healthy-ecs-targets|_http_get#28|PublishedUrlRejected|target, route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ecs__elbv2__logs.alb-security-group-mismatch-blocks-health-checks|_http_get#19|PublishedUrlRejected|target, route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch|_generate_http_traffic_with_latency#14|PublishedUrlRejected|target, route = ctx.endpoint_route(f"http://{dns_name}/")
Issue-Key: cloudwatch__ecs__elbv2__logs.deploy-ecs-alb-service-stack-routes-traffic|_http_probe#16|PublishedUrlRejected|target, route = ctx.endpoint_route(f"http://{alb_dns}/")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# cloudwatch__ecs__elbv2__logs: REOPENS — CreateLoadBalancer still publishes DNSName on the unserved <name>-<id>.<region>.elb.localhost:<port> authority, so no ALB-fronted ECS data-plane or metric scenario is reachable

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T172155Z-cloudwatch-ecs-elbv2-logs-createloadbalancer-publishes-dnsname-on.md: its fix left the call refused.

Cause 1 of 1: the ALB's published endpoint names a host the emulator does not serve and carries a port inside the authority, so every ALB-fronted ECS scenario — health reflecting task health, routing only to healthy targets, the security-group-blocked health path, RequestCount and TargetResponseTime metrics, and the deployed ECS+ALB stack serving traffic — is refused before a request is sent. Failing checks: the six cloudwatch__ecs__elbv2__logs checks listed under Traces.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name that resolves to the load balancer's node addresses, with the listener answering on that host at the listener's Port and forwarding only to healthy registered targets; served traffic is what produces AWS/ApplicationELB RequestCount and TargetResponseTime. In an emulator the published authority must be one the emulator is actually reached on (its own host/port or a per-resource listener on an own host).
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> and the request is refused: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; the names, ids and ports are per-run values.
Why: a client cannot reach an ALB-fronted ECS service, so health-driven routing, the security-group effect on health checks, and the ALB request/latency metrics are all unobservable even though ECS, CloudWatch and Logs calls succeed.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name on the listener's Port.
Traces: cloudwatch__ecs__elbv2__logs.alb-health-check-reflects-ecs-task-health, cloudwatch__ecs__elbv2__logs.alb-request-count-metric-in-cloudwatch, cloudwatch__ecs__elbv2__logs.alb-routes-traffic-only-to-healthy-ecs-targets, cloudwatch__ecs__elbv2__logs.alb-security-group-mismatch-blocks-health-checks, cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch, cloudwatch__ecs__elbv2__logs.deploy-ecs-alb-service-stack-routes-traffic.

## Evidence
All six checks fail on the published endpoint, e.g.
[mismatch] cloudwatch__ecs__elbv2__logs.alb-health-check-reflects-ecs-task-health
Actual: simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-alb-1e04fccd-5180990699.us-west-2.elb.localhost:46309/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:46127/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
Other instances: http://sim2real-alb-4ace334536df-1771001307.us-west-2.elb.localhost:45217/, http://sim2real-alb-dcac3ab9-8973816079.us-west-2.elb.localhost:37793/, http://sim2real-alb-602655c0-6265935052.us-west-2.elb.localhost:34199/, http://sim2real-alb-ceafb3a90965-1539573594.us-west-2.elb.localhost:46139/, http://sim2real-xsvc-s-alb-0f5aa096a968-6597450888.us-west-2.elb.localhost:39607/.
Expected (AWS): GET http://<DNSName>/ reaches the listener and returns the healthy task's body (200), after which DescribeTargetHealth and the AWS/ApplicationELB metrics reflect that traffic.
Names, ids and ports are per-run values; the requirement is a port-less host the emulator serves.

## Steps to Reproduce
1. ecs: create a cluster and a Fargate service whose container serves HTTP; wait for RUNNING.
2. elbv2.CreateTargetGroup(TargetType=ip), CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<two subnets>), CreateListener(Protocol=HTTP, Port=80, DefaultActions=[forward -> <tg>]).
3. Read LoadBalancer.DNSName and GET http://<DNSName>/ . Observed: DNSName is <name>-<id>.<region>.elb.localhost:<port>, an authority the emulator is not reached on, so no request is sent.
4. Intended continuation: assert the body comes only from healthy targets, that a security group blocking the LB makes health checks fail, and that AWS/ApplicationELB RequestCount and TargetResponseTime datapoints appear for the load balancer.
