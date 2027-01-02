Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.license-endpoint-lists-while-ready-and-is-gone-after-delete
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline.license-endpoint-lists-while-ready-and-is-gone-after-delete|run#34|AssertionError|assert isinstance(got.get("dnsName"), str) and dns_shape.match(got["dnsName"]), (
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# deadline GetLicenseEndpoint reports the emulator's own host:port as dnsName instead of a VPC endpoint DNS name for the endpoint's Region

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicenseEndpoint

## Description
Cause 1 of 1: a READY license endpoint's `dnsName` is not a VPC endpoint DNS name. Failing check id: deadline.license-endpoint-lists-while-ready-and-is-gone-after-delete.

AWS: `GetLicenseEndpoint` (Smithy: GET /2023-10-12/license-endpoints/{licenseEndpointId}, 200; output member `dnsName` -> shape `DnsName`, documented only as "The DNS name.", with no length or pattern constraint). A Deadline Cloud license endpoint is an interface VPC endpoint provisioned into the caller's `vpcId`/`subnetIds`/`securityGroupIds`, and the `dnsName` a READY endpoint reports is that interface endpoint's regional DNS name. Recorded behavior only for the exact form: the recording shows a name of the shape `vpce-<hex>-<suffix>.vpce-svc-<hex>.<region>.vpce.<domain-suffix>` — fixed structure is the `vpce-` label, the `.vpce-svc-` label, the endpoint's own Region as the third label, and the literal `vpce.` label before the partition's DNS suffix; the hex ids and the per-AZ/per-endpoint suffix are values generated from state (the VPC endpoint id and the endpoint service id this service created for the license endpoint), and `<region>` is the Region the request was signed for — the same Region the endpoint's ARN names.

Emulator: for a license endpoint that reached READY and echoes back the requested `vpcId`, `subnetIds` and `securityGroupIds` correctly, `GetLicenseEndpoint` returns `dnsName` present but set to the emulator's own front-door authority (`host[:port]` of the address the process is served at, e.g. the loopback zone with the listener's port). `services/service-com-amazonaws-deadline-deadline/src/state/license_endpoint_dns.rs` `license_endpoint_dns_name()` returns `addressing::announced_dialable_authority(served_endpoint_authority(base))` — a bare served authority — and `services/service-com-amazonaws-deadline-deadline/src/ops/get_license_endpoint.rs:187-189` puts that value straight into the `dns_name` member. The value carries no `vpce-`/`vpce-svc-` labels, no Region label and no `vpce.` label, and it is not derived from the endpoint's own identity at all: it is identical for every license endpoint of the deployment and in every Region.

Why: a client relying on AWS's behavior parses or keys off this name. Anything that (a) checks the value is an interface-VPC-endpoint name before handing it to a licence client, (b) derives the Region or the endpoint-service id from its labels, or (c) distinguishes two license endpoints by their announced names, gets the wrong answer: all endpoints of the deployment collapse onto one address, and the Region the endpoint lives in is unrecoverable from the value. CloudFormation's `LicenseEndpointDnsName` attribute propagates the same value, so a template that feeds it into a renderer configuration or a DNS/record resource also receives a non-AWS-shaped name.

Fix: the license-endpoint state that mints the announced name — `license_endpoint_dns_name` in `state/license_endpoint_dns.rs` — and its consumers in the `GetLicenseEndpoint` (and `ListLicenseEndpoints`/CloudFormation `LicenseEndpointDnsName`) handlers. The name must be built from the endpoint's own stored identity and the request's Region in the documented label structure, rather than from the process's served address; the module's current RULE ("the announced value is the ADDRESS THIS PROCESS IS REACHED AT") is what produces the divergence and is the thing to revisit. No open issue covers this — the nearest open deadline issues (20261218T051530Z-deadline-getsessionaction-serializes-date-time-timestamps-without-the.md, 20261230T122420Z-deadline-sts-deadline-updatequeue-accepts-a-rolearn-whose-trust-policy.md) are unrelated operations.

Traces: deadline.license-endpoint-lists-while-ready-and-is-gone-after-delete, which asserts at check line 200 `isinstance(got.get("dnsName"), str) and dns_shape.match(got["dnsName"])`.

## Evidence
Check: deadline.license-endpoint-lists-while-ready-and-is-gone-after-delete [mismatch]

Expected (AWS): after CreateLicenseEndpoint(vpcId, subnetIds=[subnet], securityGroupIds=[sg]) settles to status READY, GetLicenseEndpoint returns a dnsName matching
  ^vpce-[0-9a-f]+-[a-z0-9]+\.vpce-svc-[0-9a-f]+\.<region>\.vpce\..+$
where <region> is the Region the call was signed for. Fixed text: the `vpce-` label, the `vpce-svc-` label, the `vpce.` label; variable parts: the VPC-endpoint hex id and AZ suffix, the endpoint-service hex id, the Region, and the partition DNS suffix.

Actual (emulator): dnsName is present but is the emulator's served authority (host[:port] of this process, e.g. the loopback zone plus the listener port), so the regex does not match. All other assertions of the check up to that point pass (le-<32 hex> id, READY status, vpcId/subnetIds/securityGroupIds echoed).

Failure:
  File "check_deadline_license_endpoint_lists_while_ready_and_is_gone_after_delete.py", line 200, in run
    assert isinstance(got.get("dnsName"), str) and dns_shape.match(got["dnsName"]), (
  AssertionError: a READY license endpoint's dnsName is not a VPC endpoint DNS name in its Region: present

Source of the value:
  services/service-com-amazonaws-deadline-deadline/src/ops/get_license_endpoint.rs:187-189 -> dns_name: Some(crate::state::license_endpoint_dns_name(ctx.endpoint().as_str()))
  services/service-com-amazonaws-deadline-deadline/src/state/license_endpoint_dns.rs:55-67 -> returns the served/announced authority verbatim (unit tests there assert values such as "localhost:9297" and "emulator.test:39355").

Model: smithy_query(operation="GetLicenseEndpoint") -> output member dnsName -> DnsName; doc(GetLicenseEndpointResponse.dnsName) = "The DNS name." (no pattern/length constraint, so the member accepts the AWS-shaped name whole).

## Steps to Reproduce
1. Create a VPC (10.91.0.0/24) with DNS support and hostnames enabled, a subnet in an available AZ, and a security group in that VPC.
2. deadline.CreateLicenseEndpoint(clientToken=<uuid>, vpcId=<vpc>, subnetIds=[<subnet>], securityGroupIds=[<sg>], tags={...}) and note licenseEndpointId (le-<32 hex>).
3. Poll deadline.GetLicenseEndpoint(licenseEndpointId=<id>) until status leaves CREATE_IN_PROGRESS; it settles at READY.
4. Inspect the returned dnsName. Expected: a name matching ^vpce-[0-9a-f]+-[a-z0-9]+\.vpce-svc-[0-9a-f]+\.<signing-region>\.vpce\..+$. Observed: the emulator's own host[:port] authority, which matches none of those labels and is the same string for every license endpoint and every Region of the deployment.
5. Create a second license endpoint and compare: both report the identical dnsName, confirming the value is not derived from the endpoint.
