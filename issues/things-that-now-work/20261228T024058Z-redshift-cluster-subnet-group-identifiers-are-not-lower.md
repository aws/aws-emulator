Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-rshealth-describe-identifier-mistakes
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-rshealth-describe-identifier-mistakes
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeClusterSubnetGroups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 9cdff1841d45176534e92011aeaee8334495ddec

# redshift: cluster subnet group identifiers are not lower-cased, so ClusterSubnetGroupNotFoundFault echoes the caller's mixed case

> _Note: this issue was identified against the code base at commit `9cdff1841d45176534e92011aeaee8334495ddec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterSubnetGroups

## Description
Cause 1 of 1: Amazon Redshift normalises cluster subnet group names to lower case, and the ClusterSubnetGroupNotFoundFault message echoes the NORMALISED name, not the string the caller typed. The emulator echoes the caller's string verbatim.

AWS: Smithy: DescribeClusterSubnetGroups.ClusterSubnetGroupName (target String) -> error ClusterSubnetGroupNotFoundFault, errorKind client, httpError 400, awsQueryError code ClusterSubnetGroupNotFoundFault / httpResponseCode 400. Redshift stores cluster subnet group names lower-cased (the same identifier rule it applies to cluster identifiers and other Redshift group identifiers), so a lookup for a mixed-case spelling is performed against, and reported with, the lower-cased form. Recorded behavior (fixture redshift-rshealth-describe-identifier-mistakes, step task#10): HTTP 400, ErrorResponse.Error.Message = "Cluster Subnet group 'sim2real_probe_rshealth_b76fbc' not found." for a request whose ClusterSubnetGroupName was spelled with mixed case. Message template: the fixed text is "Cluster Subnet group '" + <name> + "' not found."; the only variable part is <name>, which is the requested ClusterSubnetGroupName AFTER lower-casing. The concrete token sim2real_probe_rshealth_b76fbc is this recording's value filling that slot, not part of the requirement.

Emulator: same status (400) and same fixed text, but the variable part is the raw request value: "Cluster Subnet group 'Sim2real_Probe_RSHealth_b76fbc' not found." The emulator therefore does not apply Redshift's lower-casing rule to the cluster subnet group identifier before matching it against state or before rendering it into the refusal.

Why: a client that creates a subnet group as "My_Group" and later describes it as "my_group" (or vice versa) is handled inconsistently — on AWS both spellings address the same stored group, on the emulator they address two different keys, so a group that exists is reported not found (and, symmetrically, a create of the same group under different case is not reported as already existing). Clients and tests that parse or assert on the refusal message, or that round-trip the echoed name back into a follow-up call, read back a name that Redshift would never return, so retries built from the message target a nonexistent identifier.

Fix: redshift's cluster-subnet-group identifier normalisation — lower-case ClusterSubnetGroupName on the way into state (CreateClusterSubnetGroup) and on the way into every lookup (DescribeClusterSubnetGroups, ModifyClusterSubnetGroup, DeleteClusterSubnetGroup), and render the normalised name into the ClusterSubnetGroupNotFoundFault message in the operation's validation/error path rather than the raw input string.

Traces: redshift-rshealth-describe-identifier-mistakes#task#10 (DescribeClusterSubnetGroups, expected 400 / ClusterSubnetGroupNotFoundFault with the lower-cased name, got 400 with the caller's mixed-case name).

## Evidence
Fixture redshift-rshealth-describe-identifier-mistakes, step task#10, operation DescribeClusterSubnetGroups.
Expected status 400, actual status 400 (status matches).
$.ErrorResponse.Error.Message: value_mismatch
  expected: "Cluster Subnet group 'sim2real_probe_rshealth_b76fbc' not found."
  actual:   "Cluster Subnet group 'Sim2real_Probe_RSHealth_b76fbc' not found."
The fixed text "Cluster Subnet group '...' not found." agrees; the divergence is entirely in the variable <name> slot, which AWS fills with the lower-cased ClusterSubnetGroupName and the emulator fills with the raw request value. This is not a per-run value (no request id, timestamp or generated id is involved) — it is a deterministic function of the request.
Smithy (services/service-com-amazonaws-redshift-redshiftserviceversion20121201): DescribeClusterSubnetGroups errors = [ClusterSubnetGroupNotFoundFault (client, httpError 400, awsQueryError ClusterSubnetGroupNotFoundFault/400), InvalidTagFault]; CreateClusterSubnetGroup.ClusterSubnetGroupName is a required String.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS SDK/CLI redshift client at its data listener.
2. Call DescribeClusterSubnetGroups with ClusterSubnetGroupName set to a name that does not exist and that contains upper-case characters, e.g. ClusterSubnetGroupName=Sim2real_Probe_RSHealth_b76fbc.
3. Observe the 400 ErrorResponse: Error.Code is ClusterSubnetGroupNotFoundFault and Error.Message is "Cluster Subnet group 'Sim2real_Probe_RSHealth_b76fbc' not found." — the name is echoed with the caller's casing. AWS answers "Cluster Subnet group 'sim2real_probe_rshealth_b76fbc' not found.", with the name lower-cased.
4. Round-trip check: call CreateClusterSubnetGroup with ClusterSubnetGroupName=Mixed_Case_Group, then DescribeClusterSubnetGroups with ClusterSubnetGroupName=mixed_case_group. AWS returns the group; the emulator raises ClusterSubnetGroupNotFoundFault.
5. Replay fixture redshift-rshealth-describe-identifier-mistakes step task#10 to confirm.
