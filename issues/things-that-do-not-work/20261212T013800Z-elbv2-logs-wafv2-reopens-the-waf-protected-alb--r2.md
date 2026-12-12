Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__logs__wafv2.log-edge-producers-waf-log-records-rule-group-blocked-and-default-allowed-requests
Issue-Key: elbv2__logs__wafv2.log-edge-producers-waf-log-records-rule-group-blocked-and-default-allowed-requests|_raw_get#41|PublishedUrlRejected|with socket.create_connection(ctx.endpoint_host(host, 80), timeout=20) as sock:
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# elbv2__logs__wafv2: REOPENS — the WAF-protected ALB's endpoint host is still published as <name>-<id>.<region>.elb.localhost:<port>, an address the emulator is not reached on, so no WAF log record can be produced

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T164821Z-elbv2-logs-wafv2-reopens-the-waf-protected-alb.md: its fix left the call refused.

Cause 1 of 1: the ALB a WebACL is associated with publishes its endpoint host as <name>-<id>.<region>.elb.localhost with a port appended, which is not one of the emulator's own hosts, so no request can be driven through WAF at the edge and neither the rule-group-blocked nor the default-allowed WAF log record is ever written. Failing check: elbv2__logs__wafv2.log-edge-producers-waf-log-records-rule-group-blocked-and-default-allowed-requests.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the load balancer's node addresses; requests to that host traverse the associated WAF web ACL, which writes one log record per inspected request (terminatingRuleId / action BLOCK for a rule-group match, ALLOW with the default action otherwise) to the configured logging destination. In an emulator the announced host must be one the emulator is actually reached on.
Emulator: the endpoint host published for the load balancer is refused: `simparity.published.PublishedUrlRejected: endpoint_host was given <name>-<id>.us-west-2.elb.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address`. The refusal sentence is fixed text; the generated name, id and port are per-run values.
Why: WAF-at-the-edge over an ALB is unusable — a client cannot send the request that would be blocked or allowed, so the logging configuration, the recorded rule attribution and the allow/block split cannot be exercised at all.
Fix: the DNSName/endpoint-host publishing in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that host, so WAF inspection and log delivery run on real traffic.
Traces: elbv2__logs__wafv2.log-edge-producers-waf-log-records-rule-group-blocked-and-default-allowed-requests.

## Evidence
[mismatch] elbv2__logs__wafv2.log-edge-producers-waf-log-records-rule-group-blocked-and-default-allowed-requests
Expected (AWS): the ALB's published host is connectable; a request matching the referenced rule group is answered 403 and logged with action BLOCK and the terminating rule's attribution, while a non-matching request is served and logged with the web ACL's default ALLOW.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-lel-8cbc000afc62-2629222177.us-west-2.elb.localhost:42391 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
The name, id and port are per-run values; the defect is the unserved .elb.localhost authority.

## Steps to Reproduce
1. elbv2: CreateTargetGroup, CreateLoadBalancer(Type=application, Scheme=internet-facing), CreateListener(HTTP:80) with a reachable target.
2. wafv2: CreateWebACL (REGIONAL) with a rule-group reference whose rule blocks a marked request, PutLoggingConfiguration to a log destination, AssociateWebACL with the load balancer ARN.
3. Read LoadBalancer.DNSName and send the marked (blocked) and unmarked (allowed) requests to it. Observed: the published host is <name>-<id>.<region>.elb.localhost:<port>, not one of the emulator's own hosts, so neither request can be sent and no WAF log record is produced.
