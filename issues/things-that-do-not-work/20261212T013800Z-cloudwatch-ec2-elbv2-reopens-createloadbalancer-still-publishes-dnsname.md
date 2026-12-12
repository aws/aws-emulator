Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-failing-health-endpoint-flips-healthy-and-unhealthy-host-count cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-request-metrics-exact-counts-code-split-and-literal-dimensions cloudwatch__ec2__elbv2.obs-elbv2-1-alb-rejects-malformed-requests-elb-504-and-keepalive-connection-metrics
Issue-Key: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-failing-health-endpoint-flips-healthy-and-unhealthy-host-count|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-request-metrics-exact-counts-code-split-and-literal-dimensions|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ec2__elbv2.obs-elbv2-1-alb-rejects-malformed-requests-elb-504-and-keepalive-connection-metrics|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# cloudwatch__ec2__elbv2: REOPENS — CreateLoadBalancer still publishes DNSName as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so no AWS/ApplicationELB request metric can be driven

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T173848Z-cloudwatch-ec2-elbv2-createloadbalancer-publishes-dnsname-as-an.md: its fix left the call refused.

Cause 1 of 1: the ALB's published endpoint names a host the emulator does not serve and carries a port inside the authority, so no traffic can be sent through the listener and none of the AWS/ApplicationELB metric behaviours (ELB-vs-target 5xx split, healthy/unhealthy host count, exact request counts and dimensions, 504/keep-alive connection metrics) is observable. Failing checks: the four cloudwatch__ec2__elbv2 metrics checks listed under Traces.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the node addresses, with the listener answering on that host at the listener's Port; driving requests through it is what causes AWS/ApplicationELB RequestCount, HTTPCode_ELB_5XX_Count, HTTPCode_Target_*_Count, HealthyHostCount/UnHealthyHostCount and the connection metrics to be published. In an emulator the published authority must be one the emulator is actually reached on.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> and the warm-up request is refused before it is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/warm/ok (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; names, ids and ports are per-run values.
Why: a client cannot generate any load-balancer traffic, so every ALB observability workflow — counting 5xx by origin, watching host counts flip on a failing health endpoint, asserting request counts per status class and per dimension — is impossible even though PutMetricData/GetMetricStatistics themselves work.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name, so requests reach the listener and the ALB metric emission path runs.
Traces: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx, cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-failing-health-endpoint-flips-healthy-and-unhealthy-host-count, cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-request-metrics-exact-counts-code-split-and-literal-dimensions, cloudwatch__ec2__elbv2.obs-elbv2-1-alb-rejects-malformed-requests-elb-504-and-keepalive-connection-metrics.

## Evidence
All four checks fail identically on the published endpoint, e.g.
[mismatch] cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx
Actual: simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-mlb-18a0d69cc391-4153224322.us-west-2.elb.localhost:34423/warm/ok (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:43307/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
Other instances: http://sim2real-mlb-b822351bc18e-9916808133.us-west-2.elb.localhost:39759/warm/ok, http://sim2real-mlb-762b2a2e4771-4378573583.us-west-2.elb.localhost:42889/warm/ok, http://sim2real-olb-7c494d590ac2-5846943096.us-west-2.elb.localhost:41247/warm/ok.
Expected (AWS): the GET reaches the listener (200 from the target, or the ALB's own 503/504), after which AWS/ApplicationELB datapoints for that load balancer are retrievable.
Host labels, ids and ports are per-run values; the requirement is a port-less host the emulator serves.

## Steps to Reproduce
1. elbv2.CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<two subnets>), CreateTargetGroup, CreateListener(Protocol=HTTP, Port=80).
2. Read LoadBalancer.DNSName and send GET http://<DNSName>/warm/ok. Observed: the published value is <name>-<id>.<region>.elb.localhost:<port>, a host:port authority the emulator is not reached on, so the warm-up request cannot be made and the check stops here.
3. Intended continuation: with an empty target group expect a 503 counted in HTTPCode_ELB_5XX_Count (not Target_5XX); with a failing health endpoint expect HealthyHostCount/UnHealthyHostCount to flip; with a mix of statuses expect exact RequestCount and per-code splits on the literal LoadBalancer/TargetGroup dimensions; with malformed/keep-alive traffic expect the ELB 504 and connection metrics.
