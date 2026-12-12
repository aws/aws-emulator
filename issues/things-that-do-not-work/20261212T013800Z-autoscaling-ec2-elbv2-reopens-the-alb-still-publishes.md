Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health
Issue-Key: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance|_fetch_body_with_retry#13|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health|_http_get#24|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# autoscaling__ec2__elbv2: REOPENS — the ALB still publishes DNSName as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so no ASG/EC2-behind-ALB data-plane request is reachable

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T202659Z-autoscaling-ec2-elbv2-the-alb-publishes-dnsname-as.md: its fix left the call refused.

Cause 1 of 1: the load balancer's published endpoint still names a host the emulator does not serve, and still carries a port inside the authority, so every request to an ALB listener in front of ASG/EC2 instance targets is refused before it is sent. Failing checks: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance, autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." The value is a bare DNS host name with NO port (shape <lb-name>-<id>.<region>.elb.amazonaws.com for an ALB) that resolves to the load balancer nodes' interface addresses, and the listener created by CreateListener answers on that host at the listener's Port, so a client that composes http://<DNSName>:<listener Port><path> reaches the listener and is forwarded to a registered healthy target, which returns that target's body. The emulator-equivalent requirement is that the announced authority be one the emulator is actually reached on: its own host/port, or a per-resource listener on one of its own hosts.
Emulator: CreateLoadBalancer/DescribeLoadBalancers publish DNSName on a `.elb.localhost` host the emulator does not serve, with the listener port glued into the authority. The published endpoint is refused: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<lb-name>-<id>.us-west-2.elb.localhost:<port>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. Fixed text is that refusal sentence; the generated load-balancer name, id and the two ports are per-run values. Neither the listener forward to a registered EC2 instance target nor the health feedback that follows served traffic is exercised at all.
Why: a client that reads DNSName and connects to it cannot reach the load balancer on this emulator — the announced address is not the one the emulator answers on, and a client parsing DNSName as a host name gets a value containing a colon and a port. The whole ASG + EC2 + ALB data path (listener forwarding, registration, traffic-driven health transitions) is unusable although the control-plane calls succeed.
Fix: the DNSName synthesis in the CreateLoadBalancer handler (and the DescribeLoadBalancers serializer that echoes it) together with the elbv2 data-plane listener binding that must serve that name: DNSName must be a port-less host the emulator is reached on, and the listener's Port must come from the listener.
Traces: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance, autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health.

## Evidence
[mismatch] autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance
Expected (AWS): DNSName is a connectable, port-less host; GET http://<DNSName>/ on the listener's port returns the registered healthy instance target's marker body with HTTP 200.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-albtraf-lb-336e1ab2e192-3168979473.us-west-2.elb.localhost:33399/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:34661/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health
Expected (AWS): the ALB serves HTTP at its DNSName for the ASG-registered instance target and DescribeTargetHealth then reflects that served traffic.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-xsvc-lb-1857a583a6be-9142709662.us-west-2.elb.localhost:37309/ ... its host is not one of the emulator's own hosts

The host labels, ids and ports above are per-run values; the requirement is the shape — a port-less host the emulator serves.

## Steps to Reproduce
1. ec2: pick VPC subnets in two AZs, create an HTTP security group, launch (or let an ASG launch) an instance serving a marker body on port 80.
2. elbv2.CreateTargetGroup(Protocol=HTTP, Port=80, TargetType=instance, VpcId=<vpc>); elbv2.CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<two subnets>, SecurityGroups=[<sg>]).
3. elbv2.CreateListener(Protocol=HTTP, Port=80, DefaultActions=[forward -> <tg>]); RegisterTargets with the instance id; poll DescribeTargetHealth until "healthy".
4. Read LoadBalancer.DNSName and GET http://<DNSName>/ on the listener port. Expected HTTP 200 with the marker body; observed the published value is <name>-<id>.<region>.elb.localhost:<port>, a host:port authority the emulator is not reached on, so the request cannot be made.
5. Repeat with the ASG variant (ASG created with TargetGroupARNs=[<tg>]) and re-read DescribeTargetHealth after the request.
