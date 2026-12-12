Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-create-load-balancer-tag-limit
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-create-load-balancer-tag-limit elbv2-load-balancer-explicit-ipv4-and-default-attributes-sent-read-back-and-not-found elbv2-load-balancer-tag-change-and-remove-last-then-not-found elbv2-nlb-subnet-mapping-private-ip-outside-subnet-cidr elbv2env-alb-create-provisioning-and-subnet-reconfig elbv2err-create-load-balancer-input-rejections elbv2err-nlb-elastic-ip-rejections
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|CreateLoadBalancer|2xx->2xx|$.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: a2f70973c340706c63ac8b0bcf1819db3ad85de5

# elasticloadbalancing CreateLoadBalancer DNSName published as elb.localhost host:port authority

> _Note: this issue was identified against the code base at commit `a2f70973c340706c63ac8b0bcf1819db3ad85de5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
1 cause: the DNSName the emulator returns from CreateLoadBalancer is not a DNS hostname at all -- it is a '<host>:<port>' authority in a private '.elb.localhost' suffix.

Cause 1 of 1: CreateLoadBalancer response projection of LoadBalancer.DNSName.
AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer$DNSName -> DNSName, documented as "The public DNS name of the load balancer"; LoadBalancer$Scheme documents that an internet-facing load balancer's DNS name is publicly resolvable. On the wire this member is always a bare, port-less, dotted hostname under the ELB zone -- '<lb-name>-<id>.<region>.elb.amazonaws.com' for Scheme=internet-facing and 'internal-<lb-name>-<id>.<region>.elb.amazonaws.com' for Scheme=internal. The requirement is the SHAPE: no scheme, no ':<port>', and the real ELB parent zone '<region>.elb.amazonaws.com'. The load-balancer name, the generated numeric id and the region are per-environment values and are NOT part of the requirement.
Emulator: CreateLoadBalancer answers HTTP 200 (status matches) but serializes CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName as '<name>-<id>.<region>.elb.localhost:<port>' -- the recorded step shows 'internal-sim2real-probe-elbv2-lb-f1186712-8079897707.us-west-2.elb.localhost:33289' where the recording's AWS value was 'internal-sim2real-probe-elbv2-lb-f1186712-1246550207.us-west-2.elb.amazonaws.com'. Two things diverge from the AWS shape: the parent zone is '.elb.localhost' instead of '.<region>.elb.amazonaws.com', and a ':<port>' is appended so the value is an authority rather than a hostname. The differing id digits are a per-run value and are not the finding.
Why: every client treats DNSName as a hostname -- it feeds it to a DNS lookup, concatenates it into 'http://{DNSName}/path', writes it into a Route 53 alias AliasTarget.DNSName, or publishes it as a CloudFormation output. A value carrying a colon and a port is not a legal hostname: the resolution and the alias target are rejected, and a URL built by concatenation gets a port appended twice. The '.elb.localhost' suffix additionally means the name is not in the ELB zone, so alias/zone validation against the canonical hosted zone fails.
Fix: the ELBv2 CreateLoadBalancer response projection for LoadBalancer.DNSName -- synthesise a port-less hostname from the load balancer's name, generated id, scheme ('internal-' prefix when Scheme=internal) and region under the ELB parent zone, and keep the reachable host:port of the data listener out of this member.
Traces: elbv2-create-load-balancer-tag-limit#task#1, plus the cluster members elbv2-load-balancer-explicit-ipv4-and-default-attributes-sent-read-back-and-not-found#task#4, elbv2-load-balancer-tag-change-and-remove-last-then-not-found#task#4, elbv2-nlb-subnet-mapping-private-ip-outside-subnet-cidr#task#1, elbv2env-alb-create-provisioning-and-subnet-reconfig#task#5, elbv2err-create-load-balancer-input-rejections#task#9, elbv2err-nlb-elastic-ip-rejections#task#6.

Related open issues that do NOT cover this step: 20261210T211237Z-elasticloadbalancing-describeloadbalancers-dnsname-is-a-host-port-pair.md carries the DescribeLoadBalancers projection of the same member (and its replay key is a DescribeLoadBalancers step); the CreateLoadBalancer projection here is a separate code path and is not bound to any open issue's replay key.

## Evidence
elbv2-create-load-balancer-tag-limit#task#1 (CreateLoadBalancer), HTTP 200 expected and 200 received -- only one member diverges.
verdict: mismatch, keys=$.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName, detail 'host_not_own'.
Expected (AWS, recorded): 'internal-sim2real-probe-elbv2-lb-f1186712-1246550207.us-west-2.elb.amazonaws.com' -- a port-less dotted hostname whose parent zone is '<region>.elb.amazonaws.com', carrying the 'internal-' prefix for the internal scheme.
Actual (emulator): 'internal-sim2real-probe-elbv2-lb-f1186712-8079897707.us-west-2.elb.localhost:33289' -- parent zone '.elb.localhost' and a ':<port>' suffix.
Fixed vs variable: the fixed text of the required value is the structural template '[internal-]<lb-name>-<id>.<region>.elb.amazonaws.com'; '<lb-name>' comes from the request's Name, '<id>' is emulator-generated state and '<region>' from the endpoint -- those are variable and are not asserted. The divergences asserted are the '.localhost' parent zone and the presence of ':<port>'.
The same divergence_key clusters 7 steps in total (affected_count 7): elbv2-create-load-balancer-tag-limit#task#1, elbv2-load-balancer-explicit-ipv4-and-default-attributes-sent-read-back-and-not-found#task#4, elbv2-load-balancer-tag-change-and-remove-last-then-not-found#task#4, elbv2-nlb-subnet-mapping-private-ip-outside-subnet-cidr#task#1, elbv2env-alb-create-provisioning-and-subnet-reconfig#task#5, elbv2err-create-load-balancer-input-rejections#task#9, elbv2err-nlb-elastic-ip-rejections#task#6.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST the ELBv2 awsQuery endpoint with Action=CreateLoadBalancer&Version=2015-12-01&Name=<name>&Type=application&Scheme=internal plus Subnets.member.N.
3. Read CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName: it is '<name>-<id>.<region>.elb.localhost:<port>' instead of a port-less 'internal-<name>-<id>.<region>.elb.amazonaws.com'.
4. Re-replay the fixture step named in Issue-Trace / Issue-Step (elbv2-create-load-balancer-tag-limit#task#1) and confirm the DNSName member no longer carries a ':<port>' or a '.localhost' parent zone.
