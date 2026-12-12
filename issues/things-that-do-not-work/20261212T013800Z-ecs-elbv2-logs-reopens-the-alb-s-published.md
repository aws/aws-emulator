Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503 ecs__elbv2__logs.ecs-container-health-check-failure-makes-the-service-replace-the-task-and-the-alb-drop-the-old-target ecs__elbv2__logs.ecs-service-behind-alb-serves-http-request ecs__elbv2__logs.ecs-update-service-to-a-different-network-mode-rejected
Issue-Key: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503|_http_get#30|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: ecs__elbv2__logs.ecs-container-health-check-failure-makes-the-service-replace-the-task-and-the-alb-drop-the-old-target|_http_get#24|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: ecs__elbv2__logs.ecs-service-behind-alb-serves-http-request|_http_get#25|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: ecs__elbv2__logs.ecs-update-service-to-a-different-network-mode-rejected|_http_get#25|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# ecs__elbv2__logs: REOPENS — the ALB's published DNSName is still an unserved .elb.localhost host:port authority, so every ECS-behind-ALB data-plane scenario is unreachable

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T172155Z-ecs-elbv2-logs-the-alb-s-published-dnsname.md: its fix left the call refused.

Cause 1 of 1: the ALB in front of the ECS service publishes DNSName on a host the emulator does not serve, with a port glued into the authority, so the fail-open/empty-group 503 behaviour, the container-health-driven task replacement and target drop, the plain ECS-behind-ALB request, and the network-mode-change rejection scenario all stop at the published endpoint. Failing checks: the four ecs__elbv2__logs checks listed under Traces.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the load balancer's node addresses; the listener answers on that host at the listener's Port, forwards to healthy registered targets, answers its own HTTP 503 when the target group is empty, and stops routing to a target the service has replaced. In an emulator the published authority must be one the emulator is actually reached on.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> and the request is refused before being sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; names, ids and ports are per-run values.
Why: a client cannot reach an ALB-fronted ECS service at all, so none of the ALB's documented edge behaviours (fail-open to an unhealthy-only target, 503 for an empty group, dropping a replaced task's target) can be relied on or even seen.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name on the listener's Port.
Traces: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503, ecs__elbv2__logs.ecs-container-health-check-failure-makes-the-service-replace-the-task-and-the-alb-drop-the-old-target, ecs__elbv2__logs.ecs-service-behind-alb-serves-http-request, ecs__elbv2__logs.ecs-update-service-to-a-different-network-mode-rejected.

## Evidence
All four checks fail on the published endpoint, e.g.
[mismatch] ecs__elbv2__logs.ecs-service-behind-alb-serves-http-request
Actual: simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-xsvc-lb-39b6bbd3fdaa-1900259577.us-west-2.elb.localhost:37953/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:35355/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
Other instances: http://sim2real-xsvc-lb-4d88aeef88f2-1458546922.us-west-2.elb.localhost:33331/, http://sim2real-xsvc-lb-47a306d7fe60-3512256656.us-west-2.elb.localhost:45493/, http://sim2real-xsvc-lb-4688312e57dd-7460631925.us-west-2.elb.localhost:40021/.
Expected (AWS): GET http://<DNSName>/ returns 200 from the running task (and 503 from the ALB itself once the group is empty).
Names, ids and ports are per-run values; the requirement is a port-less host the emulator serves.

## Steps to Reproduce
1. ecs: create a cluster and a Fargate service whose container serves HTTP; elbv2: CreateTargetGroup(TargetType=ip), CreateLoadBalancer(Type=application, Scheme=internet-facing), CreateListener(HTTP:80 forward -> tg).
2. Read LoadBalancer.DNSName and GET http://<DNSName>/ . Observed: the published value is <name>-<id>.<region>.elb.localhost:<port>, an authority the emulator is not reached on, so no request is sent.
3. Intended continuation: deregister/empty the group and expect the ALB's own 503; make the container health check fail and expect the service to replace the task and the ALB to drop the old target; attempt UpdateService with a different network mode and expect the rejection.
