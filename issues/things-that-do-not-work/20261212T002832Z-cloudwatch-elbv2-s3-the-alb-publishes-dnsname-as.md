Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__elbv2__s3.access-log-error-reason-names-the-lambda-target-failure-class cloudwatch__elbv2__s3.access-log-lambda-target-entries-carry-the-function-status-and-no-target-address cloudwatch__elbv2__s3.e2e-diagnose-alb-five-xx-errors-lifecycle cloudwatch__elbv2__s3.lambda-target-request-body-over-1-mb-answered-413-without-invoking-the-function cloudwatch__elbv2__s3.lambda-user-error-counts-crashed-and-malformed-invocations-not-target-500s cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts cloudwatch__elbv2__s3.target-500s-count-as-target-5xx-not-elb-5xx cloudwatch__elbv2__s3.target-5xx-metric-narrows-to-the-target-group-that-answered cloudwatch__elbv2__s3.target-5xx-rate-alarm-config-echoes-and-its-math-separates-a-low-error-rate-from-all-errors cloudwatch__elbv2__s3.target-5xx-rate-alarm-stays-ok-under-a-low-error-rate-that-fires-a-count-alarm
Issue-Key: cloudwatch__elbv2__s3.access-log-error-reason-names-the-lambda-target-failure-class|_call#9|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.access-log-lambda-target-entries-carry-the-function-status-and-no-target-address|_call#9|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.e2e-diagnose-alb-five-xx-errors-lifecycle|phase#9|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: cloudwatch__elbv2__s3.lambda-target-request-body-over-1-mb-answered-413-without-invoking-the-function|_call#7|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.lambda-user-error-counts-crashed-and-malformed-invocations-not-target-500s|_call#7|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts|_call#7|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.target-500s-count-as-target-5xx-not-elb-5xx|_call#7|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.target-5xx-metric-narrows-to-the-target-group-that-answered|_call#13|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.target-5xx-rate-alarm-config-echoes-and-its-math-separates-a-low-error-rate-from-all-errors|_call#7|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Key: cloudwatch__elbv2__s3.target-5xx-rate-alarm-stays-ok-under-a-low-error-rate-that-fires-a-count-alarm|_call#7|PublishedUrlRejected|url, route = ctx.endpoint_route(f"http://{alb['dns']}{path}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 0be4c3e7246bf5894539aac34ea6ee55369edb4e

# cloudwatch__elbv2__s3: the ALB publishes DNSName as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so no ApplicationELB metric, alarm or Lambda-target access-log scenario can be driven

> _Note: this issue was identified against the code base at commit `0be4c3e7246bf5894539aac34ea6ee55369edb4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: an Application Load Balancer's published DNS name is neither a DNS host nor an address the emulator answers on, so every check that must generate traffic through the load balancer before reading CloudWatch metrics, alarms or access logs is refused before a single request is made.

AWS: ELBv2 CreateLoadBalancer and DescribeLoadBalancers return LoadBalancer$DNSName — Smithy: LoadBalancer member DNSName, documented "The public DNS name of the load balancer." AWS returns a bare DNS host, of the general form <name>-<id>.<region>.elb.amazonaws.com, with NO port component; the load balancer answers at that name on each listener's own Port (80 for HTTP, 443 for HTTPS). A client builds http(s)://<DNSName><path>, resolves the name and connects; the ALB serves the request, publishes the AWS/ApplicationELB metrics for it (RequestCount, HTTPCode_Target_5XX_Count, HTTPCode_ELB_5XX_Count, LambdaUserError, …) which alarms and metric math then evaluate, and writes the matching access-log line when access logs are enabled. This is recorded behavior for the ten checks below: each creates the load balancer, reads DNSName, and warms it with a routed GET /health before asserting on CloudWatch or the log bucket.

Emulator: DNSName is published as a host:port authority whose host sits in a .elb.localhost domain — the general form is <load-balancer-name>-<generated-id>.<region>.elb.localhost:<port> — and that host is not one of the emulator's own hosts. The emulator is reachable only on its own host/loopback address (a 127.0.0.1:<port> endpoint, or an own host[:port] per-resource listener). Driving the published address never reaches the ALB; the attempt is rejected with "its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (recorded behavior only — there is no AWS status or error code here, because no HTTP request is ever sent). Two defects sit in the one value: the extra ":<port>" authority component AWS never puts in DNSName, and a host the emulator does not serve.

Why: a client that follows DNSName — the only address ELBv2 gives it — cannot reach the load balancer, so nothing downstream of served traffic exists: no AWS/ApplicationELB datapoints for RequestCount or the 5XX counters, no alarm ever leaves INSUFFICIENT_DATA, no metric-math rate can be computed, no Lambda target is ever invoked (so the 413 body-limit refusal and the LambdaUserError classification never occur), and no access-log record naming the Lambda target's status or error reason is ever written. Every observability workflow a customer builds on an ALB is unreachable.

Fix: the ELBv2 load-balancer handler and its serializer that mint DNSName, together with the per-load-balancer data-plane listener registration. DNSName must be a bare host (no port) that the emulator actually answers on — its own endpoint host or a documented own host / loopback address — and the listeners must be bound to that host on their declared ports so a request to http(s)://<DNSName><path> is served, metered into AWS/ApplicationELB and access-logged.

Not covered by an existing issue: the suite marks none of these ten checks as owned. The one open cloudwatch__elbv2__s3 issue, 20261210T023610Z-cloudwatch-elbv2-s3-getmetricdata-metric-math-arithmetic-invents-a-data-point.md, is a different cause (metric-math interpolation). Related open issues describe the same DNSName minting defect under other service groups (20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md, 20261206T204249Z-ec2-elbv2-the-alb-publishes-dnsname-as-an.md); issues filed for still other groups were closed as fixed (20261206T173848Z-cloudwatch-ec2-elbv2-createloadbalancer-publishes-dnsname-as-an.md, 20261206T172155Z-cloudwatch-ecs-elbv2-logs-createloadbalancer-publishes-dnsname-on.md) while these checks still see the unserved authority; none of them carries these replay keys.

Traces: the ten failing checks listed in trace_ids, all stopping at the same published-address rejection.

## Evidence
Expected (AWS): DescribeLoadBalancers/CreateLoadBalancer publish DNSName as a bare host with no port (<name>-<id>.<region>.elb.amazonaws.com); GET http://<DNSName>/health is answered 200 by the ALB on listener port 80, is counted in AWS/ApplicationELB RequestCount and appears in the access log.

Actual (emulator), from the replay output — the same simparity.published.PublishedUrlRejected raised in context.py endpoint_route/endpoint_host -> _published_target for all ten checks, e.g.:
- access-log-error-reason-names-the-lambda-target-failure-class: endpoint_url was given http://sim2real-alb-a69cb9290c63-4104975115.us-west-2.elb.localhost:46147/health ... its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:43971/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener.
- access-log-lambda-target-entries-carry-the-function-status-and-no-target-address: ... sim2real-alb-295db79ed2db-7147321157.us-west-2.elb.localhost:44691/health ... needs http(s)://127.0.0.1:39197/...
- e2e-diagnose-alb-five-xx-errors-lifecycle: AssertionError: [phase 1/5 deploy] endpoint_url was given http://sim2real-tig-9c12fdccd467-2245978372.us-west-2.elb.localhost:42365/health ... needs http(s)://127.0.0.1:34725/...
- lambda-target-request-body-over-1-mb-answered-413-without-invoking-the-function: ... elb.localhost:33225/health ... needs http(s)://127.0.0.1:32989/...
- lambda-user-error-counts-crashed-and-malformed-invocations-not-target-500s, metric-math-5xx-rate-derives-from-alb-target-counts, target-500s-count-as-target-5xx-not-elb-5xx, target-5xx-metric-narrows-to-the-target-group-that-answered, target-5xx-rate-alarm-config-echoes-..., target-5xx-rate-alarm-stays-ok-under-a-low-error-rate-...: identical rejection of http://<name>-<id>.us-west-2.elb.localhost:<port>/health.

The names, generated ids and ports are per-run values filling the template <name>-<id>.<region>.elb.localhost:<port>; the requirement is the shape of the value (bare DNS host, no port, on an address the emulator serves), not any one recorded host.

## Steps to Reproduce
1. CreateLoadBalancer for an internet-facing application load balancer, add a listener on port 80 and a target group (instance/ip target, or a Lambda target for the Lambda-target checks), and wait for State.Code=active.
2. Read LoadBalancer.DNSName. Observe it is <name>-<id>.<region>.elb.localhost:<port> — a host:port authority on a host the emulator does not serve — instead of a bare DNS host the emulator answers on.
3. Send GET http://<DNSName>/health. The request never reaches the load balancer: the published host is not an address the emulator is reached on, so nothing is served.
4. Consequently cloudwatch GetMetricStatistics/GetMetricData for AWS/ApplicationELB (RequestCount, HTTPCode_Target_5XX_Count, HTTPCode_ELB_5XX_Count, LambdaUserError) returns no datapoints, any alarm on them stays INSUFFICIENT_DATA, and no access-log object naming the target's status or error reason is written to the configured bucket.
5. Replay the ten checks in trace_ids to confirm.
