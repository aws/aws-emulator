Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.capacity-manager-metric-data-unissued-next-token-rejected ec2.placement-partition-number-above-the-group-count-rejected ec2.prefix-list-ipv6-entry-added-to-an-ipv4-list-rejected ec2.dual-stack-public-hostname-answers-private-addresses-in-vpc-and-public-addresses-outside ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.capacity-manager-metric-data-unissued-next-token-rejected|run#11|AssertionError|assert message == _BAD_TOKEN_MESSAGE, f"{label} NextToken's refusal said {message!r}"
Issue-Key: ec2.placement-partition-number-above-the-group-count-rejected|run#19|AssertionError|assert (code, message) == expected, (
Issue-Key: ec2.prefix-list-ipv6-entry-added-to-an-ipv4-list-rejected|run#8|AssertionError|assert got == (
Issue-Key: ec2.dual-stack-public-hostname-answers-private-addresses-in-vpc-and-public-addresses-outside|_until#34|AssertionError|raise AssertionError(f"timed out waiting for {about}; last read {seen!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 29c5ade93056e2e6bb48d1f499d885ecdd37e258

# ec2: 5 net-new causes — three refusal messages/codes are emulator-authored (GetCapacityManagerMetricData pagination token, RunInstances PartitionNumber, ModifyManagedPrefixList family mismatch), the VPC resolver serves no AAAA for a dual-stack public hostname, and the transit-gateway attachment/route chain never settles

> _Note: this issue was identified against the code base at commit `29c5ade93056e2e6bb48d1f499d885ecdd37e258`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCapacityManagerMetricData

## Description
Five net-new root causes in the EC2 emulator, all grounded in failing behavioral checks that the replay report does NOT mark ALREADY FILED or OWNED. Each cause is independent and must be closed separately.

Cause 1 of 5: GetCapacityManagerMetricData refuses an unissued/empty NextToken with its own sentence.
AWS: Smithy (com-amazonaws-ec2-amazonec2) models GetCapacityManagerMetricData with `NextToken` (target NextToken) and a @paginated trait (inputToken/outputToken NextToken, items MetricDataResults, pageSize MaxResults); the ec2Query protocol declares no operation-specific errors, so the refusal is recorded behavior only. AWS answers HTTP 400 with error code `InvalidPaginationToken` and the message `The pagination token isn't valid.` — that sentence is entirely fixed text, it carries no value from the request. DryRun's permission answer (`DryRunOperation` / `Request would have succeeded, but DryRun flag is set.`) is evaluated before the token, and the same query without a NextToken is never refused for a token.
Emulator: the error code `InvalidPaginationToken` and HTTP 400 are right, but the message is `The passed pagination token is invalid` — different wording and no trailing period.
Why: a client (or a CLI/SDK retry layer, or a test suite) that matches AWS's documented pagination-token sentence, or that surfaces it to an operator, sees text AWS never emits; any string comparison against the real message fails even though the code is correct.
Fix: the refusal message in the GetCapacityManagerMetricData handler's pagination-token validation (the shared NextToken decoder that EC2 operations call), not in the serializer — the code and status are already correct.
Traces: ec2.capacity-manager-metric-data-unissued-next-token-rejected.

Cause 2 of 5: RunInstances answers the out-of-range Placement.PartitionNumber with the wrong error code AND the wrong message.
AWS: recorded behavior only (the ec2Query model declares no errors for RunInstances). Launching into a partition number above the partition count of a `partition`-strategy placement group is refused with code `InvalidParameterValue` and the message `Value '<PartitionNumber>' is not a valid value for PartitionNumber. Use a value between 1 and <group partition count>.` Fixed text: "Value '", "' is not a valid value for PartitionNumber. Use a value between 1 and ", "."; the variable parts are the PartitionNumber taken from the request's Placement and the partition count taken from the named placement group in the emulator's own state.
Emulator: code `InvalidRequest` with the message `Invalid value '3' for partition-number, the value must be between 1 and 2.` — both the code and the sentence are emulator-authored, and the member is named in wire-parameter form (`partition-number`) rather than as the modeled member `PartitionNumber`.
Why: `InvalidRequest` and `InvalidParameterValue` are different classes; SDK/retry and error-handling code that branches on the code takes the wrong branch, and any operator-facing text differs from AWS's.
Fix: the PartitionNumber range validation in the RunInstances handler (placement validation) — it must raise InvalidParameterValue and build AWS's sentence from the request's PartitionNumber and the group's partition count.
Traces: ec2.placement-partition-number-above-the-group-count-rejected.

Cause 3 of 5: ModifyManagedPrefixList's address-family refusal is re-worded.
AWS: Smithy models ModifyManagedPrefixList with `AddEntries` (AddPrefixListEntries, @length 0..100) and no operation-specific errors, so the refusal is recorded behavior only. Adding a CIDR whose family differs from the list's AddressFamily is refused with code `InvalidParameterValue` and the message `The specified CIDR (<cidr>) is not valid. The prefix list can only contain (<AddressFamily>) CIDRs.` Fixed text: "The specified CIDR (", ") is not valid. The prefix list can only contain (", ") CIDRs."; the variables are the offending CIDR from AddEntries and the list's AddressFamily from the emulator's state. The list must keep its version and entries after the refusal.
Emulator: the code `InvalidParameterValue` is right, but the message is `An (IPv4) prefix list cannot contain an (2001:db8:70::/48) CIDR.` — a different sentence that also reverses which value is named first.
Why: callers that surface or match AWS's wording (and the documented managed-prefix-list guidance) get text AWS never emits.
Fix: the address-family check in the ModifyManagedPrefixList handler's entry validation.
Traces: ec2.prefix-list-ipv6-entry-added-to-an-ipv4-list-rejected.

Cause 4 of 5: the VPC resolver answers a dual-stack interface's public hostname with NOERROR and no AAAA record.
AWS: recorded behavior only. For an instance/ENI in a dual-stack subnet (IPv4 + IPv6 CIDR), the VPC-provided resolver answers the interface's AWS-assigned hostname with AAAA records holding the interface's IPv6 address(es); queried from inside the VPC the A answer is the private IPv4 address, and from outside the public IPv4 address. The answer must contain at least one record of the requested type, not an empty answer section.
Emulator: every AAAA (qtype 28) query for the interface hostname returns rcode 0 (NOERROR) with an empty record set — the check polls to its deadline and last reads `{'id': 23831, 'qr': True, 'rcode': 0, 'records': []}` for the dual-stack ENI hostname. The A/AAAA split-horizon behavior can therefore never be observed.
Why: a dual-stack workload that resolves a peer by its AWS hostname gets no IPv6 address and silently falls back to IPv4 or fails; an IPv6-only client cannot reach the peer at all. A NOERROR/empty answer is also cached as a negative answer by resolvers, so the failure persists.
Fix: the emulator's VPC DNS resolver — the AAAA record set it publishes for an interface/instance hostname must be derived from the interface's assigned IPv6 addresses (EC2 network-interface state), alongside the existing A records.
Traces: ec2.dual-stack-public-hostname-answers-private-addresses-in-vpc-and-public-addresses-outside.

Cause 5 of 5: the transit-gateway attachment/route-table chain does not settle, so the derivation flow is killed at its replay budget with nothing graded.
AWS: recorded behavior only. After AssociateTransitGatewayRouteTable the attachment's `Association.State` reaches `associated`, and a route created by CreateTransitGatewayRoute is reported `active` by SearchTransitGatewayRoutes with `route-search.exact-match`. On real AWS these settle in seconds to a couple of minutes; the emulator has no propagation delay to model and should report them immediately.
Emulator: the whole chain (DescribeInstances visibility -> route table -> DescribeTransitGatewayAttachments with Association.State == 'associated' -> SearchTransitGatewayRoutes exact-match 0.0.0.0/0 active) never completes: the check process outlives its 60 s budget and is killed, so no hop of the derivation is ever graded. Hypothesis: one of the polled states (the attachment's Association.State, or the TGW route's state) never leaves its transient value, since the rest of the calls are plain reads.
Why: any client that waits for a transit-gateway attachment association or a TGW route to become active — the normal pattern for every TGW-based topology — waits forever.
Fix: the transit-gateway attachment and route state machines in EC2's state/handlers (AssociateTransitGatewayRouteTable, CreateTransitGatewayRoute, DescribeTransitGatewayAttachments, SearchTransitGatewayRoutes) must reach their settled states.
Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

## Evidence
Cause 1 — ec2.capacity-manager-metric-data-unissued-next-token-rejected [mismatch]:
  AssertionError: an unissued NextToken's refusal said 'The passed pagination token is invalid'
  Expected message: "The pagination token isn't valid." (code InvalidPaginationToken, HTTP 400 — both matched).

Cause 2 — ec2.placement-partition-number-above-the-group-count-rejected [mismatch]:
  AssertionError: launching into partition 3 of a 2-partition group must be refused with ('InvalidParameterValue', "Value '3' is not a valid value for PartitionNumber. Use a value between 1 and 2."), got ('InvalidRequest', "Invalid value '3' for partition-number, the value must be between 1 and 2.")
  ('3' and '2' here are this run's request value and group partition count; the requirement is the template, not these numbers.)

Cause 3 — ec2.prefix-list-ipv6-entry-added-to-an-ipv4-list-rejected [mismatch]:
  AssertionError: adding an IPv6 CIDR to an IPv4 list was refused with ('InvalidParameterValue', 'An (IPv4) prefix list cannot contain an (2001:db8:70::/48) CIDR.')
  Expected: ('InvalidParameterValue', 'The specified CIDR (2001:db8:70::/48) is not valid. The prefix list can only contain (IPv4) CIDRs.')

Cause 4 — ec2.dual-stack-public-hostname-answers-private-addresses-in-vpc-and-public-addresses-outside [mismatch]:
  AssertionError: timed out waiting for type 28 records for <eni-id>.<region>.<resolver-suffix> (vpc); last read {'id': 23831, 'qr': True, 'rcode': 0, 'records': []}
  Expected: a non-empty AAAA answer carrying the interface's IPv6 address. Got: NOERROR with zero records, on every poll.

Cause 5 — ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed.
  The check's own waits are 600 s polls on (a) DescribeInstances visibility, (b) DescribeTransitGatewayAttachments Association.State == 'associated', (c) SearchTransitGatewayRoutes exact-match 0.0.0.0/0 in state 'active'; none of them completed, so no hop was graded.

## Steps to Reproduce
Replay these behavioral checks against the emulator:
1. ec2.capacity-manager-metric-data-unissued-next-token-rejected — call GetCapacityManagerMetricData with a NextToken the service never issued (and with an empty one) and read Error.Code/Error.Message/HTTP status.
2. ec2.placement-partition-number-above-the-group-count-rejected — CreatePlacementGroup(Strategy='partition', PartitionCount=2), then RunInstances with Placement={GroupName, PartitionNumber=3}; read Error.Code and Error.Message.
3. ec2.prefix-list-ipv6-entry-added-to-an-ipv4-list-rejected — CreateManagedPrefixList(AddressFamily='IPv4', MaxEntries=3, Entries=[one IPv4 CIDR]), wait for create-complete, then ModifyManagedPrefixList(CurrentVersion=1, AddEntries=[{Cidr: an IPv6 CIDR}]); read Error.Code and Error.Message.
4. ec2.dual-stack-public-hostname-answers-private-addresses-in-vpc-and-public-addresses-outside — create a VPC with an IPv4 and an IPv6 CIDR and dual-stack subnets, launch an instance, then query the interface's AWS hostname for AAAA (qtype 28) against the VPC resolver from inside the VPC; the answer section stays empty.
5. ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment — create two VPCs/subnets, a transit gateway and TGW route table, attach both VPCs, AssociateTransitGatewayRouteTable for both attachments, CreateTransitGatewayRoute for 0.0.0.0/0 and the two VPC CIDRs, then poll DescribeTransitGatewayAttachments for Association.State == 'associated' and SearchTransitGatewayRoutes (route-search.exact-match, 0.0.0.0/0) for state 'active'.
