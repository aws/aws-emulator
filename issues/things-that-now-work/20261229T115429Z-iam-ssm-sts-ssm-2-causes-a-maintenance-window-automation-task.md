Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected iam__ssm__sts.window-automation-task-without-an-assume-role-runs-as-the-window-service-role
Issue-Key: iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected|run#25|AssertionError|assert execution["Status"] == "FAILED", f"the window execution ended {execution['Status']!r}"
Issue-Key: iam__ssm__sts.window-automation-task-without-an-assume-role-runs-as-the-window-service-role|_role_of#23|AssertionError|assert len(parts) == 6 and parts[2] == "sts", f"not an STS ARN: {session_arn!r}"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# ssm: 2 causes — a maintenance-window automation task is not PassRole-checked and runs as the static caller instead of an assumed window service role

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskWithMaintenanceWindow

## Description
Two net-new causes in how a maintenance window's AUTOMATION task establishes its identity.

Cause 1 of 2: an AutomationAssumeRole the window's ServiceRoleArn cannot pass is not refused and the window execution still succeeds.
AWS: when a maintenance window runs an AUTOMATION task whose TaskInvocationParameters.Automation.Parameters.AutomationAssumeRole names a role the window's service role has no `iam:PassRole` for, the automation cannot start and the window execution ends with Status `FAILED` (GetMaintenanceWindowExecution). Recorded behavior only; the requirement here is the terminal window-execution status, not a message.
Emulator: the window execution ends `SUCCESS` — the PassRole relationship between the window service role and the task's assume-role is never evaluated.
Why: the window service role is the only thing standing between a scheduled task and an arbitrary role. A client validating that a window cannot escalate into a role it may not pass gets a green run, so the guardrail reads as effective when it is absent.
Fix: the maintenance-window task-execution path must resolve the Automation task's AutomationAssumeRole through an iam:PassRole evaluation against the window's ServiceRoleArn and fail the window execution when it is denied.
Traces: iam__ssm__sts.window-automation-task-assume-role-the-service-role-cannot-pass-rejected.

Cause 2 of 2: an automation task WITHOUT an AutomationAssumeRole does not run under the window's service role.
AWS: when the Automation task supplies no AutomationAssumeRole, the runbook runs as the maintenance window's ServiceRoleArn — a step calling sts:GetCallerIdentity reports an assumed-role session ARN of the form `arn:<partition>:sts::<account>:assumed-role/<windowServiceRoleName>/<sessionName>`, i.e. six colon-separated parts whose service field is `sts`. Recorded behavior only; the fixed part is the `arn:<partition>:sts::<account>:assumed-role/` shape, the role name and session name are taken from the window's service role and the run.
Emulator: the step's `whoami.Arn` output is `arn:aws:iam::<account>:user/emulator` — the static emulator principal, not an STS session of any role.
Why: every runbook step observes the wrong identity, so anything that authorizes on the window's service role (or that records who acted) is wrong, and a client cannot tell an explicit AutomationAssumeRole apart from the implicit service-role case.
Fix: the Automation execution engine's identity resolution for maintenance-window tasks — assume the window's ServiceRoleArn (or the task's AutomationAssumeRole) and surface that STS session to sts:GetCallerIdentity inside the run, instead of the fixed caller identity.
Traces: iam__ssm__sts.window-automation-task-without-an-assume-role-runs-as-the-window-service-role.

## Evidence
Cause 1: `the window execution ended 'SUCCESS'` — expected GetMaintenanceWindowExecution Status 'FAILED'.
Cause 2: `not an STS ARN: 'arn:aws:iam::000000000000:user/emulator'` — expected an ARN of the form arn:<partition>:sts::<account>:assumed-role/<windowServiceRole>/<session>.

## Steps to Reproduce
Cause 1: iam:CreateRole a window service role WITHOUT iam:PassRole for role X; iam:CreateRole X trusting ssm.amazonaws.com; ssm:CreateMaintenanceWindow and RegisterTaskWithMaintenanceWindow with TaskType AUTOMATION, ServiceRoleArn=<window role>, and TaskInvocationParameters.Automation.Parameters.AutomationAssumeRole=[X]; trigger the window and read GetMaintenanceWindowExecution — expect FAILED, got SUCCESS.
Cause 2: register the same AUTOMATION task with NO AutomationAssumeRole, using a runbook whose step calls sts:GetCallerIdentity and emits Arn as an output; trigger the window and read the step output — expect an arn:...:sts::<account>:assumed-role/<window service role>/... session, got arn:aws:iam::<account>:user/emulator.
