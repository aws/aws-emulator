Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.firewall-policy-update-adding-or-removing-tls-inspection-configuration-rejected network-firewall.tls-inspection-configuration-without-exactly-one-server-certificate-configuration-rejected
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall.firewall-policy-update-adding-or-removing-tls-inspection-configuration-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: network-firewall.tls-inspection-configuration-without-exactly-one-server-certificate-configuration-rejected|run#17|AssertionError|assert got == ("InvalidRequestException", _EXACTLY_ONE), (
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 01694057e1812fd4d9ab46284594fadb73db20bf

# network-firewall: TLS inspection invariants not enforced — UpdateFirewallPolicy lets a policy gain/lose TLSInspectionConfigurationArn, and CreateTLSInspectionConfiguration's exactly-one refusal carries the wrong message

> _Note: this issue was identified against the code base at commit `01694057e1812fd4d9ab46284594fadb73db20bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFirewallPolicy

## Description
Two distinct root causes in the network-firewall emulator's TLS-inspection surface, both grounded in failing behavioral checks of the `tls-inspection` group.

Cause 1 of 2: UpdateFirewallPolicy accepts adding or removing a TLS inspection configuration on an existing firewall policy.
Failing check: network-firewall.firewall-policy-update-adding-or-removing-tls-inspection-configuration-rejected
AWS: a firewall policy's TLS inspection configuration may only be SWAPPED for another one; it can neither be introduced on a policy that has none nor stripped from a policy that has one. AWS refuses both shapes of update with HTTP 400 InvalidRequestException and the message "TLS inspection configuration can't be added or removed when updating your firewall policy" (fixed text, no variable parts), and the refusal is inert — the policy's FirewallPolicy keeps (or keeps lacking) TLSInspectionConfigurationArn and its UpdateToken does not advance. Smithy: UpdateFirewallPolicy declares InvalidRequestException (client, httpError 400) among its errors; input members FirewallPolicy (required) and UpdateToken (required). The exact message text is recorded behavior only (the model documents no message), but the add/remove prohibition itself is the documented AWS rule for FirewallPolicy.TLSInspectionConfigurationArn.
Emulator: both updates SUCCEED with HTTP 200. Calling UpdateFirewallPolicy on a policy created with no TLSInspectionConfigurationArn, passing a FirewallPolicy that now carries one, returns 200 with a fresh UpdateToken and a full FirewallPolicyResponse (FirewallPolicyStatus ACTIVE) instead of the InvalidRequestException; the symmetric removal (updating an inspecting policy with a FirewallPolicy that omits TLSInspectionConfigurationArn) likewise returns 200. The check fails at its first assertion with "expected a refusal, but the call succeeded".
Why: a client that relies on AWS rejecting these transitions sees the emulator silently mutate the policy's inspection binding. Code written against AWS must recreate the policy (or route around the restriction); against the emulator it appears to work, so the client ships an update path AWS will reject at runtime, and the emulator's own NumberOfAssociations/association accounting for the TLS inspection configurations drifts from what AWS would report.
Fix: UpdateFirewallPolicy's handler/validation must compare the stored policy's TLSInspectionConfigurationArn presence with the incoming FirewallPolicy's and refuse with InvalidRequestException when presence changes (absent->present or present->absent), leaving state and UpdateToken untouched; only an arn-for-arn swap proceeds.

Cause 2 of 2: CreateTLSInspectionConfiguration's exactly-one-server-certificate-configuration refusal uses the wrong message text.
Failing check: network-firewall.tls-inspection-configuration-without-exactly-one-server-certificate-configuration-rejected
AWS: CreateTLSInspectionConfiguration requires exactly one entry in TLSInspectionConfiguration.ServerCertificateConfigurations. Zero entries (and likewise two) are refused with HTTP 400 InvalidRequestException and the message "Exactly one ServerCertificateConfiguration must be set" — entirely fixed text naming the member, with no values drawn from the request — and nothing is created (a subsequent DescribeTLSInspectionConfiguration for that name answers ResourceNotFoundException "No object with the provided name or resource identifier was found"). Smithy: CreateTLSInspectionConfiguration declares InvalidRequestException (client, httpError 400); TLSInspectionConfiguration.ServerCertificateConfigurations carries no length constraint in the model, so the count rule is enforced by the service, and the message text is recorded behavior only.
Emulator: the error code and status are right, but the message is "TLS inspection configuration must have exactly one server certificate configuration" instead of "Exactly one ServerCertificateConfiguration must be set". The check fails with: a create with 0 server certificate configurations answered ('InvalidRequestException', 'TLS inspection configuration must have exactly one server certificate configuration'). Because the check stops at the zero-entry case, the two-entry case was never reached and should be verified by the same fix.
Why: the message is part of the contract for this error class. Clients, SDK retry/branching helpers and operator tooling that match on the wording (or surface it to users) misclassify the failure, and a diff against AWS shows a spurious divergence on every refused create.
Fix: the message string emitted by CreateTLSInspectionConfiguration's validation of ServerCertificateConfigurations (and the matching path in UpdateTLSInspectionConfiguration) must be AWS's fixed text "Exactly one ServerCertificateConfiguration must be set"; the 400/InvalidRequestException classification and the create-nothing behavior already match and must be preserved.

Traces: network-firewall.firewall-policy-update-adding-or-removing-tls-inspection-configuration-rejected (Cause 1); network-firewall.tls-inspection-configuration-without-exactly-one-server-certificate-configuration-rejected (Cause 2). Neither is covered by an open issue — the nearest network-firewall issues (20261201T171133Z-network-firewall-a-stateful-drop-rule-is-never.md, 20261218T142323Z-network-firewall-the-last-subnet-disassociatesubnets-scenario-never-8e647e.md, 20261229T121439Z-kms-network-firewall-updaterulegroup-accepts-an-encryptionconfiguration-whose.md) concern the data plane, DisassociateSubnets and rule-group encryption respectively.

## Evidence
Cause 1 — expected (AWS): UpdateFirewallPolicy on a policy without a TLS inspection configuration, with FirewallPolicy.TLSInspectionConfigurationArn set, -> HTTP 400 InvalidRequestException, message "TLS inspection configuration can't be added or removed when updating your firewall policy"; DescribeFirewallPolicy afterwards still has no TLSInspectionConfigurationArn and the same UpdateToken. Removal (updating an inspecting policy with the arn omitted) -> the same refusal, arn retained.
Actual (emulator): HTTP 200. Response: {'UpdateToken': '<uuid>', 'FirewallPolicyResponse': {'FirewallPolicyName': '<policy>', 'FirewallPolicyArn': 'arn:aws:network-firewall:<region>:<account>:firewall-policy/<policy>', 'FirewallPolicyId': '<uuid>', 'FirewallPolicyStatus': 'ACTIVE', ... 'NumberOfAssociations': 0, 'EncryptionConfiguration': {'KeyId': 'AWS_OWNED_KMS_KEY', 'Type': 'AWS_OWNED_KMS_KEY'}, ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} (names/ids/timestamps are per-run values, not part of the requirement). Check assertion: AssertionError: expected a refusal, but the call succeeded.

Cause 2 — expected (AWS): CreateTLSInspectionConfiguration with ServerCertificateConfigurations: [] -> ('InvalidRequestException', 'Exactly one ServerCertificateConfiguration must be set'), HTTP 400, nothing created.
Actual (emulator): ('InvalidRequestException', 'TLS inspection configuration must have exactly one server certificate configuration'). Check assertion: AssertionError: a create with 0 server certificate configurations answered ('InvalidRequestException', 'TLS inspection configuration must have exactly one server certificate configuration').

## Steps to Reproduce
Cause 1:
1. acm.ImportCertificate a self-signed CA; CreateTLSInspectionConfiguration twice (configs A and B) referencing it via ServerCertificateConfigurations[0].CertificateAuthorityArn.
2. CreateFirewallPolicy "plain" with only StatelessDefaultActions/StatelessFragmentDefaultActions = [aws:forward_to_sfe]; CreateFirewallPolicy "inspecting" with the same plus TLSInspectionConfigurationArn = A.
3. Positive control: UpdateFirewallPolicy "inspecting" swapping A -> B. Expect 200 (this already works).
4. UpdateFirewallPolicy "plain" with UpdateToken from DescribeFirewallPolicy and FirewallPolicy including TLSInspectionConfigurationArn = A. Expect InvalidRequestException "TLS inspection configuration can't be added or removed when updating your firewall policy"; emulator returns 200.
5. UpdateFirewallPolicy "inspecting" with FirewallPolicy omitting TLSInspectionConfigurationArn. Expect the same refusal with the arn retained; emulator returns 200.
Replay: network-firewall.firewall-policy-update-adding-or-removing-tls-inspection-configuration-rejected

Cause 2:
1. acm.ImportCertificate a self-signed CA.
2. CreateTLSInspectionConfiguration with TLSInspectionConfiguration={'ServerCertificateConfigurations': []}.
3. Observe the error code and message: expected ('InvalidRequestException', 'Exactly one ServerCertificateConfiguration must be set'); emulator answers the same code with the message 'TLS inspection configuration must have exactly one server certificate configuration'.
4. Repeat with two identical entries — same expectation.
Replay: network-firewall.tls-inspection-configuration-without-exactly-one-server-certificate-configuration-rejected
