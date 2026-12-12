Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ecs__elbv2.alb-listener-forwards-request-to-ecs-task-ip
Issue-Key: autoscaling__ecs__elbv2.alb-listener-forwards-request-to-ecs-task-ip|_http_get_status#4|PublishedUrlRejected|target, route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# autoscaling__ecs__elbv2: REOPENS — the ALB in front of an ECS ip target still publishes DNSName on an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T202659Z-autoscaling-ecs-elbv2-the-alb-in-front-of.md: its fix left the call refused.

Cause 1 of 1: the ALB's published endpoint names a host the emulator does not serve and carries a port inside the authority, so the listener's default forward to the ECS task's ip target is never exercised. Failing check: autoscaling__ecs__elbv2.alb-listener-forwards-request-to-ecs-task-ip.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A bare host name with NO port that resolves to the load balancer's node addresses; the listener answers on that host at the listener's Port and forwards the request to the registered healthy ip target (the running task's container), returning the container's body. In an emulator the published authority must be one the emulator is actually reached on (its own host/port, or a per-resource listener on an own host).
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port>. The endpoint is refused before any byte is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; the name, id and ports are per-run values.
Why: a client cannot reach an ALB-fronted ECS service at all — the announced address is not the one the emulator answers on — so ECS ip-target routing through a listener is unusable even though RunTask/RegisterTargets succeed.
Fix: the DNSName synthesis in the CreateLoadBalancer handler plus the elbv2 data-plane listener binding that must serve that name on the listener's own Port.
Traces: autoscaling__ecs__elbv2.alb-listener-forwards-request-to-ecs-task-ip.

## Evidence
[mismatch] autoscaling__ecs__elbv2.alb-listener-forwards-request-to-ecs-task-ip
Expected (AWS): GET http://<DNSName>/ on the listener port is forwarded to the running task's container and returns its body with HTTP 200.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-alb-a3a0120dfb61-6909252772.us-west-2.elb.localhost:36367/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:44601/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The generated name, id and ports are per-run values; the defect is the unserved .elb.localhost authority with an embedded port.

## Steps to Reproduce
1. ecs: create a cluster and run a Fargate (awsvpc) service whose container serves HTTP on its container port; wait for the task RUNNING.
2. elbv2.CreateTargetGroup(TargetType=ip, Protocol=HTTP, VpcId=<vpc>); elbv2.CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<two subnets>); CreateListener(Protocol=HTTP, Port=80, DefaultActions=[forward -> <tg>]).
3. Let the service register the task's ip; poll DescribeTargetHealth until "healthy".
4. Read LoadBalancer.DNSName and GET http://<DNSName>/ . Expected the container's body; observed DNSName is <name>-<id>.<region>.elb.localhost:<port>, an authority the emulator is not reached on.
