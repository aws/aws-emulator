Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected
Issue-Key: iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected|run#29|AssertionError|assert bad_inv.get("StatusDetails") == _NO_PASS_ROLE, f"the withheld invocation: {detail!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: f0a72d6b990e3e8c880c3d766ef2b57848cfddbb

# SSM maintenance window AUTOMATION task invocation reports the raw SDK AccessDeniedException text instead of AWS's iam:PassRole StatusDetails

> _Note: this issue was identified against the code base at commit `f0a72d6b990e3e8c880c3d766ef2b57848cfddbb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutionTaskInvocations

## Description
Cause 1 of 1: the StatusDetails recorded for a maintenance window AUTOMATION task invocation that was withheld for a missing iam:PassRole grant is the emulator's internal SDK error string, not the fixed sentence AWS records.

AWS: a maintenance window task registered with TaskType=AUTOMATION and an Automation AutomationAssumeRole that the task's ServiceRoleArn is not permitted to pass is refused before any Automation run is started. The window execution, its task and its one invocation all end Status=FAILED, the invocation carries no ExecutionId, and DescribeMaintenanceWindowExecutionTaskInvocations reports the invocation's StatusDetails as the fixed sentence "The provided role does not contain the iam:PassRole permission, which is required when providing a role as a task parameter." That sentence has no variable parts — it names neither the principal, the role nor the operation. Smithy (com.amazonaws.ssm): MaintenanceWindowExecutionTaskInvocationIdentity.StatusDetails targets MaintenanceWindowExecutionStatusDetails, @length min 0 max 250, documented as "The details explaining the status of the task invocation"; Status targets MaintenanceWindowExecutionStatus; ExecutionId is "the ID of the action performed in the service that actually handled the task invocation" and is absent when nothing was started. The exact sentence is recorded behavior (the model does not enumerate status-detail strings); reference: https://docs.aws.amazon.com/systems-manager/latest/userguide/sysman-maintenance-assign-tasks.html

Emulator: every other part of the refusal is right — the window execution, the task and the invocation are FAILED and ExecutionId is absent — but StatusDetails is the verbatim botocore-style exception text the emulator caught while calling StartAutomationExecution on the task's behalf: 'An error occurred (AccessDeniedException) when calling the StartAutomationExecution operation: User: <assumed-role ARN of the task service role>/SSM-MaintenanceWindow is not authorized to perform: iam:PassRole on resource:'. It leaks the internal caller identity and the internal operation name, ends in a dangling "on resource:" with no resource, and is not the sentence AWS records for this class.

Why: a client that reads the invocation's StatusDetails to classify why a window task was withheld (operators and runbooks match on the documented PassRole sentence) sees an unrelated string and cannot distinguish a PassRole refusal from any other AccessDeniedException; the text also exposes an internal principal and, being near the 250-character cap for this member, risks truncation on longer role names.

Fix: the SSM maintenance-window task-execution state/handler that records an AUTOMATION invocation's outcome (the path that maps a refused StartAutomationExecution into the recorded invocation) must write the fixed PassRole sentence into StatusDetails rather than propagating the underlying call's error text.

Traces: iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected.

## Evidence
Check iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected, assertion at line 193 (`assert bad_inv.get("StatusDetails") == _NO_PASS_ROLE`).

Expected (AWS) invocation record for the withheld leg:
  Status='FAILED', ExecutionId absent, StatusDetails='The provided role does not contain the iam:PassRole permission, which is required when providing a role as a task parameter.' (fixed text, no variable parts)

Actual (emulator):
  {'Status': 'FAILED', 'StatusDetails': 'An error occurred (AccessDeniedException) when calling the StartAutomationExecution operation: User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-mwsvc-61d0bcdd9846/SSM-MaintenanceWindow is not authorized to perform: iam:PassRole on resource:', 'ExecutionId': None}

In the actual string, 'An error occurred (AccessDeniedException) when calling the StartAutomationExecution operation: User: ... is not authorized to perform: iam:PassRole on resource:' is the emulator's fixed framing; the ARN 'arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-mwsvc-61d0bcdd9846/SSM-MaintenanceWindow' is per-run state (the account id, the generated service-role name) and is not part of any requirement — AWS's sentence contains no identity at all. Status, the absent ExecutionId and the FAILED window/task statuses all matched; only StatusDetails diverged.

## Steps to Reproduce
1. Create three IAM roles trusting ssm.amazonaws.com: a task service role, a passable Automation role, and a withheld Automation role.
2. Attach to the service role an inline policy allowing ssm:StartAutomationExecution/GetAutomationExecution/DescribeAutomationStepExecutions/StopAutomationExecution on * and iam:PassRole ONLY on the passable role's ARN.
3. Create two Automation documents (schemaVersion 0.3, assumeRole '{{ AutomationAssumeRole }}', one aws:executeAwsApi sts:GetCallerIdentity step).
4. Create a one-shot maintenance window (at(...) schedule, Duration=1, Cutoff=0, AllowUnassociatedTargets=true) and RegisterTaskWithMaintenanceWindow twice with TaskType='AUTOMATION', ServiceRoleArn=<service role>, and TaskInvocationParameters.Automation.Parameters.AutomationAssumeRole = the passable role for one task and the withheld role for the other.
5. Wait for the window execution to end, then DescribeMaintenanceWindowExecutionTasks and DescribeMaintenanceWindowExecutionTaskInvocations for the withheld task.
6. Observe the invocation's StatusDetails: the emulator returns the raw StartAutomationExecution AccessDeniedException text; AWS returns 'The provided role does not contain the iam:PassRole permission, which is required when providing a role as a task parameter.'
