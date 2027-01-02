Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.nodegroup-update-serialization eks.concurrent-nodegroup-update-conflict eks.nodegroup-full-lifecycle eks.addon-schema-invalid-configuration-rejected-before-conflict eks.insights-refresh-cooldown-throttle
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.nodegroup-update-serialization|run#7|AssertionError|assert status == "CREATING", f"expected CREATING right after CreateNodegroup, got {status}"
Issue-Key: eks.concurrent-nodegroup-update-conflict|run#12|AssertionError|assert successes == 1, (
Issue-Key: eks|DescribeNodegroup|ResourceNotFoundException
Issue-Key: eks.addon-schema-invalid-configuration-rejected-before-conflict|_error_code#15|AssertionError|raise AssertionError("the call succeeded; real AWS rejects it, so there is no error code")
Issue-Key: eks.insights-refresh-cooldown-throttle|run#7|AssertionError|assert before["status"] == "IN_PROGRESS", f"the held refresh window closed before the second call: {before}"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# eks: 5 net-new causes — node group, add-on and insights-refresh state transitions are instantaneous and ungated

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Five net-new root causes on the node group, add-on and insights surfaces. Like the cluster update family, these resources are mutated at request time, so their transitional states (CREATING, DELETING, IN_PROGRESS) are never observable and the state gates that depend on them never fire. None of these checks is marked ALREADY FILED or OWNED in the suite report; the open issue 20261029T175608Z-eks-3-net-new-root-causes-startinsightsrefresh-response.md covers the StartInsightsRefresh response body, not the refresh window in Cause 5.

Cause 1 of 5: a managed node group is ACTIVE immediately after CreateNodegroup.
AWS: Smithy models CreateNodegroup POST /clusters/{clusterName}/node-groups returning a Nodegroup; a managed node group is an Auto Scaling group of real EC2 instances, so it starts in status CREATING and only reaches ACTIVE once a node joins.
Emulator: DescribeNodegroup right after CreateNodegroup reports status 'ACTIVE'.
Why: clients never see CREATING, so waiters, CloudFormation/CDK handlers and any logic that gates on nodes actually joining pass instantly against the emulator and hang or fail on AWS.
Fix: the CreateNodegroup handler's state — a CREATING phase that settles asynchronously.
Traces: eks.nodegroup-update-serialization.

Cause 2 of 5: concurrent UpdateNodegroupConfig calls are all admitted.
AWS: Smithy models ResourceInUseException (409) on UpdateNodegroupConfig; EKS admits exactly one node group update at a time and refuses the rest with ResourceInUseException naming the open update.
Emulator: four simultaneous UpdateNodegroupConfig calls all returned 200 ("got 4 (codes=[])").
Why: concurrent writers silently overwrite each other's scalingConfig/labels instead of one winning and the others getting a retryable 409.
Fix: the UpdateNodegroupConfig handler's validation plus per-node-group open-update state.
Traces: eks.concurrent-nodegroup-update-conflict.

Cause 3 of 5: the node group disappears from DescribeNodegroup mid-lifecycle.
AWS: the documented lifecycle is CREATING -> ACTIVE -> DELETING -> gone, and DescribeNodegroup answers for the node group at every step before it is gone (only after removal does it return ResourceNotFoundException "The requested resource does not exist.", fixed text with no variable part).
Emulator: DescribeNodegroup raises ResourceNotFoundException "The requested resource does not exist." while the check is still walking the lifecycle, i.e. the node group ceases to be describable before the lifecycle completes. Hypothesis: DeleteNodegroup removes the record inline, so the DELETING read that must follow the delete 404s.
Why: a client cannot poll a deletion to completion — its first poll after DeleteNodegroup fails instead of reporting DELETING.
Fix: the DeleteNodegroup handler's state — keep the node group describable in DELETING until removal completes.
Traces: eks.nodegroup-full-lifecycle.

Cause 4 of 5: UpdateAddon is not gated on an add-on that is still CREATING.
AWS: Smithy models ResourceInUseException (409) on UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update. Re-configuring an add-on that has not finished installing is refused ResourceInUseException "Addon <addonName> cannot be updated as it is currently in CREATING state" — fixed text "Addon " / " cannot be updated as it is currently in " / " state", with the add-on name from the request and the state from the add-on.
Emulator: the UpdateAddon succeeds ("the call succeeded; real AWS rejects it, so there is no error code"). Note the schema-validation assertions earlier in the same check passed, so this is specifically the missing state gate.
Why: a client that re-configures an installing add-on gets a success and a configuration that may be lost when the install finishes, instead of a retryable 409.
Fix: the UpdateAddon handler's validation — reject unless the add-on is ACTIVE/DEGRADED.
Traces: eks.addon-schema-invalid-configuration-rejected-before-conflict.

Cause 5 of 5: StartInsightsRefresh completes within the same request, so there is no window to throttle.
AWS: a refresh starts IN_PROGRESS and stays so while it runs; a second StartInsightsRefresh inside that window is throttled/blocked rather than starting a new refresh.
Emulator: the first refresh already reads {'message': 'The cluster insights refresh completed.', 'status': 'COMPLETED'} with startedAt == endedAt, so the held window has closed before the caller's second call.
Why: the cooldown/throttle contract cannot be observed; a client cannot tell whether its refresh is still running and never sees the refusal AWS gives for a refresh requested too soon.
Fix: the StartInsightsRefresh handler's state — an IN_PROGRESS refresh with a distinct endedAt, and the cooldown gate on top of it.
Traces: eks.insights-refresh-cooldown-throttle.

## Evidence
Cause 1 — eks.nodegroup-update-serialization: "AssertionError: expected CREATING right after CreateNodegroup, got ACTIVE".
Cause 2 — eks.concurrent-nodegroup-update-conflict: "AssertionError: exactly one concurrent UpdateNodegroupConfig may be accepted, got 4 (codes=[])".
Cause 3 — eks.nodegroup-full-lifecycle: "botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DescribeNodegroup operation: The requested resource does not exist." raised mid-lifecycle.
Cause 4 — eks.addon-schema-invalid-configuration-rejected-before-conflict: "AssertionError: the call succeeded; real AWS rejects it, so there is no error code" at the UpdateAddon against the CREATING add-on; expected ("ResourceInUseException", "Addon aws-efs-csi-driver cannot be updated as it is currently in CREATING state").
Cause 5 — eks.insights-refresh-cooldown-throttle: "AssertionError: the held refresh window closed before the second call: {... 'message': 'The cluster insights refresh completed.', 'status': 'COMPLETED', 'startedAt': <t>, 'endedAt': <t> ...}" (the equal timestamps are per-run values; the requirement is that a refresh is observable as IN_PROGRESS).

## Steps to Reproduce
1. CreateCluster, wait ACTIVE; CreateNodegroup(clusterName, nodegroupName, subnets, nodeRole) then DescribeNodegroup → status ACTIVE instead of CREATING (Cause 1).
2. Fire four UpdateNodegroupConfig calls at once on that node group → all four return 200 instead of one accepted and the rest ResourceInUseException (Cause 2).
3. DeleteNodegroup then DescribeNodegroup → ResourceNotFoundException "The requested resource does not exist." instead of a DELETING read (Cause 3).
4. CreateAddon(clusterName, addonName='aws-efs-csi-driver', configurationValues='{"useFIPS": true}') and, while it is CREATING, UpdateAddon with a new configurationValues → accepted instead of ResourceInUseException "Addon aws-efs-csi-driver cannot be updated as it is currently in CREATING state" (Cause 4).
5. StartInsightsRefresh(clusterName) and read the response → status COMPLETED with startedAt == endedAt; a second call inside the cooldown is not throttled (Cause 5).
