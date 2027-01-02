Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.describe-images-platform-windows-filter-keeps-only-windows-images ec2.describe-images-scan-result-severity-filter-excludes-an-unscanned-image ec2.describe-dhcp-options-unissued-next-token-rejected ec2.describe-internet-gateways-unissued-next-token-rejected ec2.describe-vpn-concentrators-unissued-next-token-rejected ec2.capacity-manager-metric-data-unissued-next-token-rejected ec2.describe-tags-denied-role-still-reads-tags-through-describe-vpcs ec2.delete-transit-gateway-policy-table-without-the-action-rejected ec2.delete-security-group-malformed-id-rejected-and-group-survives ec2.authorize-ingress-malformed-group-id-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeImages|InvalidParameterValue
Issue-Key: ec2.describe-dhcp-options-unissued-next-token-rejected|run#14|AssertionError|assert (code, message) == ("InvalidParameterValue", expected), (
Issue-Key: ec2.describe-internet-gateways-unissued-next-token-rejected|run#14|AssertionError|assert (code, message) == ("InvalidParameterValue", expected), (
Issue-Key: ec2.describe-vpn-concentrators-unissued-next-token-rejected|run#20|AssertionError|assert (code, message) == ("InvalidPaginationToken", "The provided NextToken is invalid"), (
Issue-Key: ec2.capacity-manager-metric-data-unissued-next-token-rejected|run#9|AssertionError|assert code == "DryRunOperation", (
Issue-Key: ec2.describe-tags-denied-role-still-reads-tags-through-describe-vpcs|run#36|AssertionError|assert sep and ids and ids.group(1) == ids.group(2), (
Issue-Key: ec2.delete-transit-gateway-policy-table-without-the-action-rejected|run#33|AssertionError|assert details is not None, f"the delete without the action answered {code!r}: {message[:600]!r}"
Issue-Key: ec2.delete-security-group-malformed-id-rejected-and-group-survives|run#9|AssertionError|assert (got_code, got_msg) == (
Issue-Key: ec2.authorize-ingress-malformed-group-id-rejected|run#11|AssertionError|assert got == want, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 Describe* filters, pagination-token refusals and UnauthorizedOperation details diverge (8 causes)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
Eight net-new root causes in the ec2 service on the read/refusal surface.

Cause 1 of 8: DescribeImages refuses the 'platform-details' filter.
AWS: recorded behavior only — DescribeImages accepts Filters[].Name='platform-details' and returns only the matching images.
Emulator: HTTP 400, code InvalidParameterValue, message "The filter 'platform-details' is invalid".
Why: a client filtering AMIs by platform details cannot list images at all.
Fix: the DescribeImages handler's filter table.
Traces: ec2.describe-images-platform-windows-filter-keeps-only-windows-images.

Cause 2 of 8: DescribeImages refuses the 'scan-result.highest-finding-severity-label' filter.
AWS: recorded behavior only — the filter is accepted and excludes unscanned images.
Emulator: HTTP 400, InvalidParameterValue, "The filter 'scan-result.highest-finding-severity-label' is invalid".
Why: as cause 1, for image-scan filtering.
Fix: the DescribeImages handler's filter table.
Traces: ec2.describe-images-scan-result-severity-filter-excludes-an-unscanned-image.

Cause 3 of 8: an unissued NextToken is refused with the wrong code and message on DescribeDhcpOptions.
AWS: code InvalidParameterValue, message 'Value ( <token> ) for parameter NextToken is invalid. The token is invalid.' — fixed text with the forged token echoed between spaces.
Emulator: code InvalidPaginationToken, message 'The passed pagination token is invalid'.
Why: a paginating client that distinguishes a bad token (bad request) from a throttling/other failure branches on an error code EC2 does not use here; botocore's error classes do not match either.
Fix: the pagination-token validation shared by the Describe* handlers (DescribeDhcpOptions path).
Traces: ec2.describe-dhcp-options-unissued-next-token-rejected.

Cause 4 of 8: the same wrong code/message on DescribeInternetGateways.
AWS: as cause 3.
Emulator: InvalidPaginationToken / 'The passed pagination token is invalid'.
Why: as cause 3.
Fix: pagination-token validation, DescribeInternetGateways path.
Traces: ec2.describe-internet-gateways-unissued-next-token-rejected.

Cause 5 of 8: the same wrong code/message on DescribeVpnConcentrators.
AWS: as cause 3.
Emulator: InvalidPaginationToken / 'The passed pagination token is invalid'.
Why: as cause 3.
Fix: pagination-token validation, DescribeVpnConcentrators path.
Traces: ec2.describe-vpn-concentrators-unissued-next-token-rejected.

Cause 6 of 8: DryRun is not evaluated before the pagination token on the capacity-manager metric-data read.
AWS: recorded behavior only — a DryRun request answers the permission verdict (DryRunOperation / UnauthorizedOperation) regardless of a bad NextToken, because DryRun short-circuits the call.
Emulator: answers 'InvalidPaginationToken' instead of the permission answer.
Why: a client probing permissions with DryRun gets a parameter error and cannot tell whether it is allowed to make the call.
Fix: the operation handler's ordering — DryRun must be handled ahead of token validation.
Traces: ec2.capacity-manager-metric-data-unissued-next-token-rejected.

Cause 7 of 8: UnauthorizedOperation refusals carry no authorization details.
AWS: recorded behavior only — EC2's UnauthorizedOperation message ends with the authorization details suffix naming the principal and the action it is not allowed to perform (and, when requested, the encoded authorization message).
Emulator: "the refusal's authorization-details suffix was ''" — the suffix is empty on DescribeTags read through a denied role, and the DeleteTransitGatewayPolicyTable refusal carries only the bare 'You are not authorized to perform this operation. User: ... is not authorized to perform: ec2:DeleteTransitGatewayPolicyTable because no identity-based policy allows the ec2:DeleteTransitGatewayPolicyTable action' form the check does not accept.
Why: tooling that decodes the authorization details to tell the user which policy to fix has nothing to decode.
Fix: the shared authorization-refusal serializer for ec2 operations.
Traces: ec2.describe-tags-denied-role-still-reads-tags-through-describe-vpcs, ec2.delete-transit-gateway-policy-table-without-the-action-rejected.

Cause 8 of 8: a malformed security-group id is classified as NotFound instead of Malformed.
AWS: recorded behavior only — a syntactically invalid group id ('sg-zzzzzzzzzzzzzzzzz', 'sg-qqqqqqqqqqqqqqqqq') is refused as a malformed id, not as a group that does not exist.
Emulator: code InvalidGroup.NotFound, message "The security group '<sg-id>' does not exist" on both DeleteSecurityGroup and AuthorizeSecurityGroupIngress.
Why: a client that retries or creates on NotFound will loop on an id it can never create, instead of reporting a malformed request.
Fix: the security-group id parser shared by the DeleteSecurityGroup and AuthorizeSecurityGroupIngress handlers.
Traces: ec2.delete-security-group-malformed-id-rejected-and-group-survives, ec2.authorize-ingress-malformed-group-id-rejected.

## Evidence
Replayed assertions:
- ClientError (InvalidParameterValue) DescribeImages: "The filter 'platform-details' is invalid" and "The filter 'scan-result.highest-finding-severity-label' is invalid".
- "a never-issued NextToken gave 'InvalidPaginationToken': 'The passed pagination token is invalid'" while the check asserts ('InvalidParameterValue', 'Value ( <token> ) for parameter NextToken is invalid. The token is invalid.') — same assertion on DescribeInternetGateways and DescribeVpnConcentrators.
- "a DryRun carrying an unissued NextToken answered 'InvalidPaginationToken', not the permission answer".
- "the refusal's authorization-details suffix was ''"; "the delete without the action answered 'UnauthorizedOperation': 'You are not authorized to perform this operation. User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ec2:DeleteTransitGatewayPolicyTable ...'".
- "deleting a malformed group id answered ('InvalidGroup.NotFound', \"The security group 'sg-zzzzzzzzzzzzzzzzz' does not exist\")"; "a GroupId of the wrong shape gave ('InvalidGroup.NotFound', \"The security group 'sg-qqqqqqqqqqqqqqqqq' does not exist\")".

## Steps to Reproduce
1. DescribeImages(Filters=[{'Name':'platform-details','Values':['Windows']}]) and DescribeImages(Filters=[{'Name':'scan-result.highest-finding-severity-label','Values':['HIGH']}]) — both refused.
2. DescribeDhcpOptions / DescribeInternetGateways / DescribeVpnConcentrators with MaxResults and a forged NextToken — refused as InvalidPaginationToken instead of InvalidParameterValue with AWS's NextToken message.
3. The capacity-manager metric-data read with DryRun=True plus a forged NextToken — answers the token error, not the permission verdict.
4. Call DescribeTags under a role denied ec2:DescribeTags, and DeleteTransitGatewayPolicyTable under a role without that action — the UnauthorizedOperation message carries no authorization-details suffix.
5. DeleteSecurityGroup(GroupId='sg-zzzzzzzzzzzzzzzzz') and AuthorizeSecurityGroupIngress(GroupId='sg-qqqqqqqqqqqqqqqqq') — answered InvalidGroup.NotFound instead of a malformed-id refusal.
