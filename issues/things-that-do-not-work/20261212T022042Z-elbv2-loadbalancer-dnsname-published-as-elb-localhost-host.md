Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-load-balancer-created-time-iso8601-utc-millis
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-load-balancer-created-time-iso8601-utc-millis
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2|CreateLoadBalancer|2xx->2xx|$.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName
Issue-Key: elbv2|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName
Issue-Related: 20261210T211237Z-elbv2-loadbalancer-createdtime-is-serialized-with-sub-millisecond.md
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: a2f70973c340706c63ac8b0bcf1819db3ad85de5

# elbv2 LoadBalancer DNSName published as elb.localhost host:port authority

> _Note: this issue was identified against the code base at commit `a2f70973c340706c63ac8b0bcf1819db3ad85de5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
2 causes, one mechanism: on both the create and the describe projection of LoadBalancer, the emulator serializes DNSName as a '<host>:<port>' authority in a private '.elb.localhost' zone instead of the port-less ELB hostname AWS returns. Each projection is its own code path, so each must be re-replayed separately.

AWS (both causes): Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer$DNSName -> DNSName, documented as "The public DNS name of the load balancer"; LoadBalancer$Scheme documents that the DNS name of an internet-facing load balancer is publicly resolvable to the nodes' addresses. The member is always a bare dotted hostname with no scheme and no port, under the ELB parent zone: '<lb-name>-<id>.<region>.elb.amazonaws.com', or 'internal-<lb-name>-<id>.<region>.elb.amazonaws.com' when Scheme=internal. The requirement is that shape; the name, the generated id and the region are per-environment values and are not asserted.
Emulator (both causes): answers HTTP 200 as expected, but renders DNSName as '<name>-<id>.<region>.elb.localhost:<port>' -- the recording shows 'internal-sim2real-probe-elbv2-dec934bb-6299837960.us-west-2.elb.localhost:34891' where AWS recorded 'internal-sim2real-probe-elbv2-dec934bb-1259688946.us-west-2.elb.amazonaws.com'. The divergences are the '.elb.localhost' parent zone and the appended ':<port>'; the differing id digits and the port number are per-run values and are not the finding.
Why: DNSName is the only address a client has for the load balancer. Clients resolve it, concatenate it into 'http://{DNSName}/path', or install it as a Route 53 alias AliasTarget.DNSName / a CloudFormation output. A colon-and-port authority is not a legal hostname, so resolution and alias validation fail outright and concatenated URLs gain a second port; a '.elb.localhost' name is also outside the ELB hosted zone, so any check against CanonicalHostedZoneId fails too.
Fix: the ELBv2 LoadBalancer response projection for DNSName (the member's serializer / the state field it reads), in both the CreateLoadBalancer and the DescribeLoadBalancers path -- synthesise a port-less hostname from the load balancer's name, generated id, scheme and region under the ELB parent zone and keep the reachable data-listener host:port out of this member.

Cause 1 of 2: CreateLoadBalancer response -- $.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName.
Traces: elbv2-load-balancer-created-time-iso8601-utc-millis#task#10.

Cause 2 of 2: DescribeLoadBalancers response -- $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName, the same member read back off the describe projection.
Traces: elbv2-load-balancer-created-time-iso8601-utc-millis#task#11.

Note on the same two steps: their CreatedTime member also diverges (sub-millisecond fractional seconds) and that is already filed as the open issue 20261210T211237Z-elbv2-loadbalancer-createdtime-is-serialized-with-sub-millisecond.md, which carries these same replay keys for that member. This issue is only about DNSName, which that issue does not cover; both members must be correct for these steps to pass.

## Evidence
Cause 1 -- elbv2-load-balancer-created-time-iso8601-utc-millis#task#10 (CreateLoadBalancer), HTTP 200 expected and 200 received; verdict mismatch on $.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName, detail 'host_not_own':
  expected (AWS, recorded) 'internal-sim2real-probe-elbv2-dec934bb-1259688946.us-west-2.elb.amazonaws.com'
  actual   (emulator)      'internal-sim2real-probe-elbv2-dec934bb-6299837960.us-west-2.elb.localhost:34891'
Cause 2 -- elbv2-load-balancer-created-time-iso8601-utc-millis#task#11 (DescribeLoadBalancers), HTTP 200 expected and 200 received; same mismatch on $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName with the same expected and actual values.
Fixed vs variable: the required value's fixed text is the template '[internal-]<lb-name>-<id>.<region>.elb.amazonaws.com'; '<lb-name>' is taken from the request's Name, '<id>' from the emulator's generated state and '<region>' from the endpoint. The asserted divergences are the '.localhost' parent zone and the ':<port>' authority suffix, not the id digits or the port number.
The CreatedTime member on both steps also mismatched ('<shaped-not-asserted>' vs '2026-12-12T02:17:21.45715Z'); that member is owned by an existing open issue and is not re-filed here.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST ELBv2 awsQuery Action=CreateLoadBalancer&Version=2015-12-01&Name=<name>&Type=application&Scheme=internal with Subnets.member.N and read LoadBalancers.member.DNSName -> it is '<name>-<id>.<region>.elb.localhost:<port>'.
3. POST Action=DescribeLoadBalancers&Version=2015-12-01 for that load balancer and read the same member -> the same host:port '.elb.localhost' authority.
4. Re-replay both fixture steps: elbv2-load-balancer-created-time-iso8601-utc-millis#task#10 (Issue-Trace / Issue-Step) and elbv2-load-balancer-created-time-iso8601-utc-millis#task#11 (Issue-Trace-Ids), and confirm DNSName is a port-less hostname under the ELB parent zone on both.
