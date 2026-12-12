Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__s3.alb-access-log-lines-are-delivered-to-s3-with-the-documented-fields elbv2__s3.log-edge-producers-alb-access-log-502-record-differs-from-target-status elbv2__s3.log-edge-producers-alb-https-access-log-records-negotiated-tls-and-sni
Issue-Key: elbv2__s3.alb-access-log-lines-are-delivered-to-s3-with-the-documented-fields|_http#45|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: elbv2__s3.log-edge-producers-alb-access-log-502-record-differs-from-target-status|_raw_get#34|PublishedUrlRejected|with socket.create_connection(ctx.endpoint_host(host, 80), timeout=20) as sock:
Issue-Key: elbv2__s3.log-edge-producers-alb-https-access-log-records-negotiated-tls-and-sni|_get#29|PublishedUrlRejected|ip = socket.gethostbyname(ctx.endpoint_host(dns, 443)[0])
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 0be4c3e7246bf5894539aac34ea6ee55369edb4e

# elbv2__s3: the ALB publishes DNSName as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so no access-log data-plane scenario (fields, 502-vs-target status, HTTPS TLS/SNI) can be driven

> _Note: this issue was identified against the code base at commit `0be4c3e7246bf5894539aac34ea6ee55369edb4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: an Application Load Balancer's published DNS name is neither a DNS host nor an address the emulator answers on, so every check that must send an HTTP/HTTPS request through the load balancer is refused before a single request is made.

AWS: ELBv2 CreateLoadBalancer and DescribeLoadBalancers return LoadBalancer$DNSName — Smithy: LoadBalancer member DNSName, documented "The public DNS name of the load balancer." AWS returns a bare DNS host, of the general form <name>-<id>.<region>.elb.amazonaws.com, with NO port component; the load balancer then answers at that name on each listener's own Port (80 for HTTP, 443 for HTTPS). A client builds http(s)://<DNSName><path>, resolves the name, connects, and the ALB serves the request, publishes AWS/ApplicationELB metrics for it and (when access_logs.s3.enabled=true) writes an access-log line for it. This is recorded behavior for the three checks below: each reads DNSName from the load balancer it just created and issues a plain request against it.

Emulator: DNSName is published as a host:port authority whose host sits in a .elb.localhost domain — the general form is <load-balancer-name>-<generated-id>.<region>.elb.localhost:<port> — and that host is not one of the emulator's own hosts. The emulator is reachable only on its own host/loopback address (a 127.0.0.1:<port> endpoint, or an own host[:port] per-resource listener). Driving the published address therefore never reaches the ALB at all; the attempt is rejected with "its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (recorded behavior only — there is no AWS status or error code here, because no HTTP request is ever sent). Two defects are bundled in the one value: the extra ":<port>" authority component AWS never puts in DNSName, and a host the emulator does not serve.

Why: a client that follows DNSName — which is the only address ELBv2 gives it, and the value every AWS SDK, CLI script, CDK construct and Route 53 alias consumes — cannot reach the load balancer. Nothing behind the ALB is observable: access-log delivery to S3, the documented access-log field layout, the 502-vs-target-status record, and the negotiated TLS protocol/cipher/SNI fields of an HTTPS listener are all unreachable, and so is every AWS/ApplicationELB metric derived from served traffic.

Fix: the ELBv2 load-balancer handler and its serializer that mint DNSName, together with the per-load-balancer data-plane listener registration. DNSName must be a bare host (no port) that the emulator actually answers on — its own endpoint host or a documented own host / loopback address — and the HTTP and HTTPS listeners must be bound to that host on their declared listener ports so a request sent to http(s)://<DNSName><path> is served and logged.

Not covered by an existing issue: the suite marks none of these three checks as owned. Related open issues describe the same minting defect under other service groups (20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md, 20261206T170621Z-cloudfront-ec2-elbv2-iam-lambda-logs-sqs-the--r2.md, 20261206T204249Z-ec2-elbv2-the-alb-publishes-dnsname-as-an.md), and issues filed for still other groups were closed as fixed (20261206T151758Z-cognito-idp-elbv2-createloadbalancer-publishes-dnsname-as-an.md, 20261206T172155Z-ecs-elbv2-logs-the-alb-s-published-dnsname.md) while these checks still see the unserved authority; none of them carries these replay keys.

Traces: the three failing checks listed in trace_ids, all stopping at the same published-address rejection.

## Evidence
Expected (AWS): DescribeLoadBalancers/CreateLoadBalancer publish DNSName as a bare host with no port (<name>-<id>.<region>.elb.amazonaws.com); GET http://<DNSName>/<path> is answered by the ALB on listener port 80 and HTTPS on 443, and the request appears in the bucket's access log.

Actual (emulator), from the replay output:
- elbv2__s3.alb-access-log-lines-are-delivered-to-s3-with-the-documented-fields: endpoint_url was given http://sim2real-behav-lb-b8145ae54ade-7084371662.us-west-2.elb.localhost:43011/mk0a134df68ff4/logged (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:34247/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener (simparity.published.PublishedUrlRejected, raised in context.py endpoint_route -> _published_target).
- elbv2__s3.log-edge-producers-alb-access-log-502-record-differs-from-target-status: endpoint_host was given sim2real-lel-8d08e4d64605-8904137652.us-west-2.elb.localhost:33751 ... needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address.
- elbv2__s3.log-edge-producers-alb-https-access-log-records-negotiated-tls-and-sni: endpoint_host was given sim2real-lel-c72c780154bb-5653108564.us-west-2.elb.localhost:34941 ... same rejection.

The load-balancer names, generated ids and ports above are per-run values filling the template <name>-<id>.<region>.elb.localhost:<port>; the requirement is the shape of the value (bare DNS host, no port, on an address the emulator serves), not any one recorded host.

## Steps to Reproduce
1. CreateLoadBalancer for an internet-facing application load balancer with a listener on port 80 (and, for the HTTPS case, a 443 listener with an ACM certificate), plus a target group with a reachable target.
2. Read LoadBalancer.DNSName from the CreateLoadBalancer / DescribeLoadBalancers response. Observe it is <name>-<id>.<region>.elb.localhost:<port> — a host:port authority on a host the emulator does not serve — instead of a bare DNS host the emulator answers on.
3. Enable access logs (ModifyLoadBalancerAttributes access_logs.s3.enabled=true, access_logs.s3.bucket=<bucket>) and send GET http://<DNSName>/<path>.
4. The request never reaches the load balancer: the published host does not resolve to an address the emulator is reached on, so no response is served, no access-log object is written to the bucket and no AWS/ApplicationELB datapoint is published.
5. Replay the checks in trace_ids to confirm.
