Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.stack-nested-child-update-failure-reason-chain
Issue-Key: cloudformation__s3.stack-nested-child-update-failure-reason-chain|run#13|AssertionError|assert _settle(cfn, child, timeout_s=_cap(ctx, _DEADLINE_S)) == "UPDATE_ROLLBACK_COMPLETE", f"child ended {_stack(cfn, child)!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: 5c08733755d7b531b14958e89f03578d324f335b

# cloudformation__s3: after a parent stack's failed update, the nested child stack is left in UPDATE_COMPLETE instead of UPDATE_ROLLBACK_COMPLETE (and reports the pre-update outputs under that status)

> _Note: this issue was identified against the code base at commit `5c08733755d7b531b14958e89f03578d324f335b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
This issue carries 1 root cause.

Why this is not already covered: the OPEN issue 20261202T023459Z-cloudformation-s3-3-net-new-causes-a-template.md lists this same check id and its Cause 2 of 3 describes a LATER assertion of the same check (the status token inside the parent's 'Embedded stack ... Currently in <status> with reason: ...' sentence). Its replay key for this check is run#16 on `assert failed == [("Child", "UPDATE_FAILED", ...)]`; the check now fails EARLIER, at the child-status assertion, so the replay report marks it neither ALREADY FILED nor OWNED. The two should be closed together, but the cause below is a different defect: the child's own terminal StackStatus, not the wording of the parent's event.

Cause 1 of 1: when a nested AWS::CloudFormation::Stack child fails its update as part of a parent UpdateStack, the child stack's terminal StackStatus is reported as UPDATE_COMPLETE instead of UPDATE_ROLLBACK_COMPLETE, even though the parent itself does settle at UPDATE_ROLLBACK_COMPLETE and the child's Outputs are the pre-update ones. Failing check id for this cause: cloudformation__s3.stack-nested-child-update-failure-reason-chain.

AWS: Smithy com.amazonaws.cloudformation#StackStatus is an enum that carries both UPDATE_COMPLETE and UPDATE_ROLLBACK_COMPLETE as distinct terminal values, and DescribeStacks reports one of them per stack; the model states no coupling between a parent and a nested child. The transition itself is recorded behavior only (CloudFormation User Guide, using-cfn-nested-stacks): a nested child whose update fails (here the updated child template adds an AWS::CloudFormation::WaitCondition with Timeout 1 / Count 1, which times out with the child event reason 'WaitCondition timed out. Received 0 conditions when expecting 1') rolls its own update back and settles at StackStatus UPDATE_ROLLBACK_COMPLETE, while the parent settles at UPDATE_ROLLBACK_COMPLETE too, keeps only the resources of the pre-update child template, and resolves Fn::GetAtt <Child>.Outputs.<Key> to the rolled-back child's value. No call in this scenario is refused, so there is no error code or message in play; the stack ids, stack names and uuids in any one run are values minted by the service, not part of the requirement.

Emulator: DescribeStacks on the child answers StackStatus 'UPDATE_COMPLETE' (replay detail: "AssertionError: child ended {... 'StackStatus': 'UPDATE_COMPLETE', ... 'Outputs': [{'OutputKey': 'Version', 'OutputValue': 'v1'}], 'LastOperations': [{'OperationType': 'UPDATE_STACK', ...}] ...}"), while the parent did settle at UPDATE_ROLLBACK_COMPLETE (the preceding assertion passed). The child therefore announces a SUCCESSFUL update while serving the pre-update output value 'v1' that only a rolled-back child has. Hypothesis (neither the model nor the recording states which): either the child's rollback runs but its final status is written as UPDATE_COMPLETE, or the updated child template is never applied at all, so the child's update is a no-op success and nothing ever fails inside it.

Why: the documented way to follow a nested failure is to read the child's own status; a client that polls the child for a terminal state is told the child updated successfully, so it proceeds as if the new child template is live when the old one is. A waiter that treats UPDATE_COMPLETE as success and UPDATE_ROLLBACK_COMPLETE as failure inverts the verdict of the whole deployment, and a parent/child status pair that disagrees (parent rolled back, child 'updated') is a state no AWS response produces.

Fix: the CloudFormation nested-stack update path — the child stack's own status machine must drive a failed child update through UPDATE_ROLLBACK_IN_PROGRESS to the terminal UPDATE_ROLLBACK_COMPLETE (and the child's resources/outputs must be those of the pre-update template, which they already are), rather than recording UPDATE_COMPLETE on the child while the parent rolls back.

Traces: cloudformation__s3.stack-nested-child-update-failure-reason-chain (the child-status assertion is reached first; the parent's UPDATE_FAILED reason sentence and the child's own CREATE_FAILED event assertions behind it are unmeasured in this run).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### cloudformation__s3`. The check is marked neither ALREADY FILED nor OWNED by an open issue.

[mismatch] cloudformation__s3.stack-nested-child-update-failure-reason-chain
  File "check_cloudformation__s3_stack_nested_child_update_failure_reason_chain.py", line 39, in run
    assert _settle(cfn, child, timeout_s=...) == "UPDATE_ROLLBACK_COMPLETE", f"child ended {_stack(cfn, child)!r}"
  AssertionError: child ended {'StackId': 'arn:aws:cloudformation:<region>:<account>:stack/<parent>-Child-<suffix>/<uuid>', 'StackName': '<parent>-Child-<suffix>', 'StackStatus': 'UPDATE_COMPLETE', 'DisableRollback': False, 'Outputs': [{'OutputKey': 'Version', 'OutputValue': 'v1'}], 'ParentId': 'arn:...:stack/<parent>/<uuid>', 'RootId': 'arn:...:stack/<parent>/<uuid>', 'LastOperations': [{'OperationType': 'UPDATE_STACK', 'OperationId': '<uuid>'}]}

Expected (AWS):
  - parent: DescribeStacks StackStatus 'UPDATE_ROLLBACK_COMPLETE' (observed, this assertion passed).
  - child: DescribeStacks StackStatus 'UPDATE_ROLLBACK_COMPLETE', its resources reduced to the pre-update set (['Handle']), one child event ('Fast', 'CREATE_FAILED', 'WaitCondition timed out. Received 0 conditions when expecting 1'), and the parent's Outputs resolving Fn::GetAtt <Child>.Outputs.Version to the rolled-back 'v1'.
  - parent event for the child: ('Child', 'UPDATE_FAILED', 'Embedded stack <child stack arn> was not successfully updated. Currently in UPDATE_ROLLBACK_IN_PROGRESS with reason: The following resource(s) failed to create: [Fast]. ') — fixed text as quoted, with the child's stack ARN and the child's own reason taken from the request and the emulator's state.

Actual (emulator): the child settles at 'UPDATE_COMPLETE' while serving the pre-update output value, so the check stops before the event-chain assertions. The stack ARNs, names, suffixes, uuids and timestamps above are per-run values; the diverging requirement is the child's terminal status token.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout (cloudformation and s3 serving).
2. CreateBucket, then PutObject two child templates: child-v1.json = {"Resources": {"Handle": {"Type": "AWS::CloudFormation::WaitConditionHandle"}}, "Outputs": {"Version": {"Value": "v1"}}}; child-v2.json = the same plus {"Fast": {"Type": "AWS::CloudFormation::WaitCondition", "Properties": {"Handle": {"Ref": "Handle"}, "Timeout": "1", "Count": 1}}} and Outputs.Version = "v2".
3. CreateStack a parent whose only resource is an AWS::CloudFormation::Stack with TemplateURL = the regional path-style URL of child-v1.json, and whose Output Version is Fn::GetAtt [Child, Outputs.Version]; wait for CREATE_COMPLETE and read the child's stack id from DescribeStackResource(LogicalResourceId='Child').PhysicalResourceId.
4. UpdateStack the parent with the same template pointing at child-v2.json.
5. Poll DescribeStacks on the PARENT until it is not *_IN_PROGRESS: expect UPDATE_ROLLBACK_COMPLETE (observed).
6. Poll DescribeStacks on the CHILD stack id until it is not *_IN_PROGRESS: AWS answers UPDATE_ROLLBACK_COMPLETE; the emulator answers UPDATE_COMPLETE with Outputs Version='v1'. This is the divergence.
7. Also compare DescribeStackResources(child) == ['Handle'] and the child's ('Fast','CREATE_FAILED','WaitCondition timed out. Received 0 conditions when expecting 1') event, plus the parent's 'Child' UPDATE_FAILED reason sentence.
8. Re-replay cloudformation__s3.stack-nested-child-update-failure-reason-chain; it must pass before closing (close it together with Cause 2 of the open issue 20261202T023459Z-cloudformation-s3-3-net-new-causes-a-template.md, which grades the same check's later assertion).
