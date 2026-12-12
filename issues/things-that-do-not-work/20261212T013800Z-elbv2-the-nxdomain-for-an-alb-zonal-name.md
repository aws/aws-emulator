Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.alb-zonal-name-answers-its-node-zone-and-unenabled-zone-rejected-with-nxdomain
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.alb-zonal-name-answers-its-node-zone-and-unenabled-zone-rejected-with-nxdomain|run#26|AssertionError|assert soa == [region_zone], (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# elbv2: the NXDOMAIN for an ALB zonal name in a non-enabled AZ carries an SOA owner that is not the parent zone of the published DNSName (DNSName still embeds ":<port>")

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: the zonal-name refusal now answers NXDOMAIN, but the SOA record in its authority section does not name the parent zone of the load balancer's published DNSName, because DNSName is still published as an authority with a `:<port>` suffix — so the zone a client derives from DNSName (`<region>.elb.<domain>:<port>`) can never equal the SOA owner the resolver returns (`<region>.elb.<domain>.`). Failing check: elbv2.alb-zonal-name-answers-its-node-zone-and-unenabled-zone-rejected-with-nxdomain. NOTE: open issue 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md describes the neighbouring symptoms (the unserved DNSName authority, and this check answering rcode 0 instead of NXDOMAIN), but it does not carry this check's current replay key — the rcode is now 3 and the failure has moved to the SOA owner assertion.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer" — is a bare DNS host name with NO port, of the form <lb-name>-<id>.<region>.elb.amazonaws.com; everything after the first label is the parent zone. Recorded behavior only for the DNS layer: a query for <az>.<DNSName> where <az> is an AZ the load balancer has no node in is answered NXDOMAIN (RCODE 3) with no answer records and exactly one SOA record in the authority section, whose owner name is that parent zone (`<region>.elb.<domain>.`) — i.e. the name a client gets by stripping the first label of DNSName and appending the root dot.
Emulator: the NXDOMAIN's SOA owner is `us-west-2.elb.localhost.` while the parent zone derived from the published DNSName is `us-west-2.elb.localhost:<port>.`, because DNSName carries the listener port inside the name: `AssertionError: the NXDOMAIN for '<az>.<lb-name>-<id>.us-west-2.elb.localhost:<port>' carries SOA owners ['us-west-2.elb.localhost.'], expected 'us-west-2.elb.localhost:<port>.'`. The fixed text is the SOA-owner mismatch; the AZ label, the generated load-balancer name/id and the port are values from the request and the emulator's state.
Why: a client that resolves zonal names derives the zone apex from DNSName (strip the first label) and matches it against the SOA owner to confirm it is talking to the load balancer's own zone and to cache the negative answer for that zone. With a port embedded in DNSName the two can never agree: the negative answer is unattributable, zonal names built from DNSName are not legal DNS names, and negative caching keys off the wrong zone.
Fix: the DNSName synthesis in the CreateLoadBalancer handler (DNSName must be a port-less host name, the listener port coming from the listener) and the elbv2 zonal-name resolver's negative-answer path, whose SOA owner must be the parent zone of the published DNSName.
Traces: elbv2.alb-zonal-name-answers-its-node-zone-and-unenabled-zone-rejected-with-nxdomain.

## Evidence
[mismatch] elbv2.alb-zonal-name-answers-its-node-zone-and-unenabled-zone-rejected-with-nxdomain
Expected (AWS): for <az>.<DNSName> of an AZ the load balancer does not use — RCODE 3, no answer records, and one SOA record whose owner is the parent zone of DNSName (DNSName with its first label stripped, plus the root dot).
Actual (emulator): AssertionError: the NXDOMAIN for 'us-west-2c.sim2real-dz-46366b0825ca-4577929995.us-west-2.elb.localhost:42059' carries SOA owners ['us-west-2.elb.localhost.'], expected 'us-west-2.elb.localhost:42059.'
The AZ label, generated name/id and the port are per-run values; the requirement is that the SOA owner equal the parent zone of the published DNSName, which in turn requires DNSName to be a port-less host name.

## Steps to Reproduce
1. elbv2.CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<subnets in exactly two of three AZs>, SecurityGroups=[<sg>]); wait for state active.
2. Read LoadBalancer.DNSName. Observe it is <name>-<id>.<region>.elb.localhost:<port> — an authority with an embedded port rather than a DNS host name.
3. Resolve <az>.<DNSName> for an AZ that is NOT in the load balancer's AvailabilityZones.
   Expected: RCODE 3 (NXDOMAIN), no answers, one SOA whose owner is the parent zone of DNSName.
   Observed: RCODE 3 with an SOA owned by 'us-west-2.elb.localhost.', which does not match the parent zone derived from DNSName ('us-west-2.elb.localhost:<port>.').
