Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dlm__iam__sts.create-policy-execution-role-without-pass-role-rejected dlm__iam__sts.update-policy-execution-role-without-pass-role-rejected
Issue-Key: dlm__iam__sts.create-policy-execution-role-without-pass-role-rejected|_refused#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {out!r}")
Issue-Key: dlm__iam__sts.update-policy-execution-role-without-pass-role-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {out!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.dlm#dlm_20180112 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# dlm: CreateLifecyclePolicy and UpdateLifecyclePolicy accept an ExecutionRoleArn without iam:PassRole

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLifecyclePolicy

## Description
2 causes.

Cause 1 of 2: CreateLifecyclePolicy does not authorize iam:PassRole on ExecutionRoleArn.
AWS: handing a service a role requires the caller to hold iam:PassRole on that role. A caller holding every dlm permission it uses but no iam:PassRole on the execution role is refused with HTTP 403 AccessDeniedException: "User: <session-arn> is not authorized to perform: iam:PassRole on resource: <execution-role-arn> because no identity-based policy allows the iam:PassRole action" — fixed text as quoted, with the caller's session ARN and the ExecutionRoleArn from the request. No policy is created by the refused call; once iam:PassRole on that role is granted, the identical request creates the policy (PolicyId matching policy-[a-f0-9]+). Reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/id_roles_use_passrole.html.
Emulator: the create succeeds with HTTP 200 and returns a PolicyId ('policy-0000000000000001'), so the policy exists with an execution role the caller may not pass.
Why: the PassRole guard is the control that stops a caller from escalating privilege through a service role; with it absent, a least-privilege caller can attach any execution role to a lifecycle policy, and a client cannot verify its PassRole scoping.
Fix: the CreateLifecyclePolicy handler's authorization step in the dlm service.
Traces: dlm__iam__sts.create-policy-execution-role-without-pass-role-rejected

Cause 2 of 2: UpdateLifecyclePolicy does not authorize iam:PassRole on a new ExecutionRoleArn.
AWS: changing a policy's ExecutionRoleArn re-checks iam:PassRole on the NEW role and is refused with the same AccessDeniedException message shape, naming the new role ARN; the stored policy keeps its previous execution role.
Emulator: the update succeeds with HTTP 200 (empty body) and the policy's execution role is replaced.
Why: the Create-time guard can be bypassed by creating with a passable role and updating to any other role.
Fix: the UpdateLifecyclePolicy handler's authorization step in the dlm service.
Traces: dlm__iam__sts.update-policy-execution-role-without-pass-role-rejected

## Evidence
CreateLifecyclePolicy — expected ('AccessDeniedException', 'User: arn:<partition>:sts::<account>:assumed-role/<caller-role>/<session> is not authorized to perform: iam:PassRole on resource: <execution-role-arn> because no identity-based policy allows the iam:PassRole action'); got HTTP 200 {'PolicyId': 'policy-0000000000000001'}.
UpdateLifecyclePolicy — expected the same refusal naming the second execution role; got HTTP 200 with an empty body.

## Steps to Reproduce
1. Create an execution role for DLM and a caller role trusted by the account root whose inline policy allows the dlm actions on * but NOT iam:PassRole.
2. AssumeRole the caller and call CreateLifecyclePolicy with ExecutionRoleArn = the execution role -> expect AccessDeniedException naming iam:PassRole; observe a PolicyId.
3. Grant iam:PassRole on that role, create a policy, then call UpdateLifecyclePolicy with a SECOND execution role the caller cannot pass -> expect the same refusal; observe HTTP 200.
