Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__wafv2.associated-web-acl-blocks-the-request-before-the-alb-reaches-the-target
Issue-Key: elbv2__wafv2.associated-web-acl-blocks-the-request-before-the-alb-reaches-the-target|_http#23|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# elbv2__wafv2: REOPENS — the ALB's published DNSName is still a host the emulator does not serve (<name>-<id>.<region>.elb.localhost:<port>), so an associated WebACL never blocks a request before the target

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261109T153103Z-elbv2-wafv2-the-alb-s-published-dnsname-is.md: its fix left the call refused.

Cause 1 of 1: the ALB publishes DNSName on a `.elb.localhost` host with a port glued into the authority, which is not one of the emulator's own hosts, so the request that an associated WebACL should block before it reaches the target cannot be sent. Failing check: elbv2__wafv2.associated-web-acl-blocks-the-request-before-the-alb-reaches-the-target.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the load balancer's node addresses; a request to that host is inspected by the associated web ACL first, so a Block rule answers the client (HTTP 403) and the target is never invoked, while a request the web ACL allows reaches the target and gets the target's response. In an emulator the published authority must be one the emulator is actually reached on.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> and the probe is refused before being sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/<path> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; the name, id, path and ports are per-run values.
Why: WAF protection of an ALB is unverifiable on this emulator — a client cannot tell a blocked request from an allowed one, and cannot confirm that the target was not invoked, so AssociateWebACL appears to work while enforcing nothing observable.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name on the listener's Port (with WAF inspection ahead of the target).
Traces: elbv2__wafv2.associated-web-acl-blocks-the-request-before-the-alb-reaches-the-target.

## Evidence
[mismatch] elbv2__wafv2.associated-web-acl-blocks-the-request-before-the-alb-reaches-the-target
Expected (AWS): GET http://<DNSName>/<probe path> is answered 403 by WAF with the target never invoked while the WebACL is associated, and served by the target once it is removed.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-behav-lb-57b539fe550d-4493220046.us-west-2.elb.localhost:34975/mk8f664f5b8608/probe (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:35995/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
The name, id, probe path and ports are per-run values; the defect is the unserved .elb.localhost authority with an embedded port.

## Steps to Reproduce
1. elbv2: CreateTargetGroup (lambda or ip target that records invocations), CreateLoadBalancer(Type=application, Scheme=internet-facing), CreateListener(HTTP:80 forward -> tg).
2. wafv2: CreateWebACL (REGIONAL) with a Block rule matching the probe request; AssociateWebACL with the load balancer ARN.
3. Read LoadBalancer.DNSName and GET http://<DNSName>/<probe path>. Observed: the published value is <name>-<id>.<region>.elb.localhost:<port>, an authority the emulator is not reached on, so the probe cannot be sent and neither the 403 nor the absence of a target invocation can be checked.
