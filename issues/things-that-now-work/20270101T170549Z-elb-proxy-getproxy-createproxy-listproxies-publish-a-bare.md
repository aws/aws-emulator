Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete|run#59|AssertionError|assert labels and labels[0] == f"internal-{name}-{proxy_id}", (
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# elb-proxy GetProxy/CreateProxy/ListProxies publish a bare host address as dnsName instead of an internal-<name>-<proxyId>.<region>.elb.amazonaws.com DNS name

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProxy

## Description
Cause 1 of 1: the proxy `dnsName` the service publishes is not a DNS name at all — it is the host/IP the emulator process happens to be reached at, so it carries neither the proxy's identity labels nor the region label. Failing check ids: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete.

AWS: Smithy models `GetProxyResponse.dnsName` / `CreateProxyResponse.dnsName` / the `ProxySummary` item as `String` with the documentation "The DNS name of the proxy." — the model states no further structure, so the shape is recorded behavior only. The recording shows that a proxy whose `networkConfiguration.ipConfiguration.ipAddressingConfiguration` is internal (`ipv4Addressability: internal`, `ipv6Addressability: off`) publishes a multi-label DNS host name whose FIRST label is the fixed text `internal-` followed by the proxy's own `name` and the id half of its ARN (the segment after the final `:` of `arn:<partition>:elasticloadbalancing:<region>:<account>:proxy/<name>:<proxyId>`), i.e. the template `internal-<name>-<proxyId>`, and whose remaining labels include the request's region as its own label (the ELB-style `…​.<region>.elb.amazonaws.com` suffix). Only the first label's prefix word (`internal-`) and the region label are fixed text; `<name>`, `<proxyId>` and the region itself are taken from the request and from the minted ARN, never from any one recording. For a proxy addressable from the internet the `internal-` prefix is absent.

Emulator: `GetProxy` (and, by the same value, `CreateProxy` and the `ListProxies` item, which are rendered from the same per-reply host) returns `dnsName: '127.0.0.1'` — a single-label bare address with no `internal-<name>-<proxyId>` label and no region label. The check fails with `AssertionError: an internal proxy's DNS name should start with internal-<name>-<id>, got '127.0.0.1'`. The handler does this deliberately: `services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs` line 376 sets `let dns_name = crate::state::announced_proxy_host(ctx);`, documented at lines 8-10 as "the `dnsName` it publishes is the host this emulator is reached at". The defect is not the particular host value (which is environment-specific and not a requirement) but that the published value has none of the structure of an AWS proxy DNS name, so its addressability scheme, proxy identity and region cannot be read off it.

Why: clients and tooling parse this value. Anything that derives the proxy's scheme from the `internal-` prefix, keys a Route 53 alias/CNAME or a health-check target off the name, asserts the region label, or simply distinguishes "a DNS name to resolve" from "a literal address" sees the wrong thing; a single-label value also cannot be used as a hostname in a zone, and `ListProxies`/`GetProxy` agree with each other only because both report the same wrong value.

Fix: the proxy-identity/DNS-name derivation in this service's state (`crate::state::announced_proxy_host` and the `to_create_output`/read renderers that consume it) must compose the name from the stored proxy — its `name`, the id half of its ARN, its region, and its IPv4/IPv6 addressability — rather than returning the transport host the request arrived on. If the emulator must also remain dialable, that is a separate concern from the value this member reports.

Traces: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete (assertion at check line 357; see also the dnsName `'127.0.0.1'` visible in the CreateProxy body quoted by ec2__elb-proxy.create-proxy-mixed-addressability-schemes-rejected, which is filed separately for its own cause). Handler citation: services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs:376.

## Evidence
Expected (recorded AWS, internal proxy): dnsName is a multi-label DNS name whose first label is `internal-<name>-<proxyId>` (`<name>` from the CreateProxy request, `<proxyId>` the segment after the final ':' of the proxy ARN) and whose labels include the request region, e.g. `internal-<name>-<proxyId>.<region>.elb.amazonaws.com`.
Actual (emulator): dnsName == '127.0.0.1' — one label, no `internal-` prefix, no name, no proxy id, no region label. HTTP 200, no error.
Assertion: `AssertionError: an internal proxy's DNS name should start with internal-<name>-<id>, got '127.0.0.1'` (check_elb_proxy_internal_proxy_lifecycle_lists_while_active_and_reads_gone_after_delete.py line 357). The same check then requires `ctx.region in labels`, which the single-label value also fails.
Smithy: GetProxyResponse.dnsName / CreateProxyResponse.dnsName = String, doc "The DNS name of the proxy." — no pattern modeled; the structure above is recorded behavior only.

## Steps to Reproduce
1. Create a dual-stack-capable VPC with two subnets in two AZs and a security group (EC2).
2. CreateProxy with type=envoy, a configurationFile, and networkConfiguration.ipConfiguration.ipAddressingConfiguration = {ipv4Addressability: internal, ipv6Addressability: off}, placed in those two subnets.
3. Wait for status.code == active, then call GetProxy(proxyIdentifier=<arn>).
4. Read dnsName and split it on '.': the emulator yields ['127.0.0.1'] instead of a first label `internal-<name>-<proxyId>` followed by labels that include the region.
5. Call ListProxies and read the item's dnsName: it reports the same bare address.
