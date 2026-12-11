Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting|_holds_for#18|Timeout|val = fn()
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 9258e57810ca05f8647820b0b8c3a408726d4eef

# autoscaling: launching lifecycle hooks never hold an instance at Pending:Wait, so CompleteLifecycleAction's consumed-action refusal and its hold/admit semantics reach no verdict

> _Note: this issue was identified against the code base at commit `9258e57810ca05f8647820b0b8c3a408726d4eef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteLifecycleAction

## Description
One net-new root cause under the `autoscaling` heading of the behavioral replay. The replay marked this check neither "ALREADY FILED" nor "OWNED by" any open issue; the nearest open neighbours carry other checks' replay keys and do not cover it: 20261211T004148Z-autoscaling-2-net-new-causes-a-group-s.md (capacity convergence to InService for SetDesiredCapacity/Suspend-Resume, no lifecycle hook involved), 20261210T013828Z-autoscaling-5-net-new-causes-putwarmpool-suspendprocesses-setdesiredcapacity.md (state guards/refusals for PutWarmPool/SuspendProcesses/SetDesiredCapacity/TerminateInstanceInAutoScalingGroup), and 20261209T103655Z-autoscaling-lifecycle-hook-setup-path-refuses-group-and-hook.md (name charset validation on the hook setup path, not hook execution).

Cause 1 of 1: with two EC2_INSTANCE_LAUNCHING lifecycle hooks installed on a group, raising DesiredCapacity never produces an instance whose DescribeAutoScalingGroups LifecycleState is "Pending:Wait", so every assertion that depends on a held instance — the refusal of a CompleteLifecycleAction that was already consumed, the absence-of-effect hold, and the positive control where the second hook's own CompleteLifecycleAction admits the SAME instance to InService — is never graded. Failing check id: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting.

AWS: Smithy (com.amazonaws.autoscaling, AutoScaling_2011_01_01) models PutLifecycleHook{LifecycleHookName @required @length 1..255 @pattern ^[A-Za-z0-9\\-_\\/]+$, AutoScalingGroupName @required @length 1..255, LifecycleTransition, HeartbeatTimeout, DefaultResult} -> PutLifecycleHookAnswer, errors LimitExceededFault (400, awsQueryError LimitExceeded) and ResourceContentionFault (500); and CompleteLifecycleAction{LifecycleHookName @required, AutoScalingGroupName @required, LifecycleActionResult @required, LifecycleActionToken @length 36..36, InstanceId @length 1..19} -> CompleteLifecycleActionAnswer, with only ResourceContentionFault (500) modeled. The hook-hold semantics and the consumed-action refusal are therefore recorded behavior only (and the EC2 Auto Scaling User Guide, "Amazon EC2 Auto Scaling lifecycle hooks"): while any EC2_INSTANCE_LAUNCHING hook is outstanding, DescribeAutoScalingGroups reports the launching instance under AutoScalingGroups[0].Instances[].LifecycleState == "Pending:Wait" for up to HeartbeatTimeout; CompleteLifecycleAction with LifecycleActionResult=CONTINUE addressed by InstanceId consumes exactly ONE hook's action and returns 200 while the instance stays at Pending:Wait when another hook is still outstanding; repeating that same call for the hook whose action was already consumed is refused with HTTP 400, Error.Code "ValidationError" and Error.Message "No active Lifecycle Action found with instance ID <instance-id> and HookName <hook-name>" — fixed text "No active Lifecycle Action found with instance ID " and " and HookName ", with the instance id and hook name taken verbatim from the request; the refused call has no effect (the instance remains Pending:Wait, still held by the other hook), and completing the remaining hook's action admits that same instance id to LifecycleState "InService" with EC2 State.Name "running" (no replacement instance).

Emulator: the check is killed at the replay's 60 s cap with no assertion verdict (reported detail: "Error: Check timed out after 60.0s"). Its pre-hold assertions passed, so PutLifecycleHook accepted both hooks and DescribeLifecycleHooks listed both. The first awaited state after SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false) is "exactly one instance at Pending:Wait" with the check's own 600 s budget; it is never observed, so nothing after it (the duplicate-completion refusal, the 120 s absence hold, the hook-B admission to InService, and the EC2 running check) is ever compared. Hypothesis: the group's capacity reconciliation does not create a launching instance at all, or creates one without evaluating the installed EC2_INSTANCE_LAUNCHING hooks, so no instance is ever parked in Pending:Wait and no lifecycle action exists to consume or to refuse on reuse.

Why: lifecycle hooks are the supported way to run bootstrap/registration work before an instance serves traffic. Against the emulator a client that installs a launching hook never sees the Pending:Wait state it is supposed to act on, its CompleteLifecycleAction calls cannot be distinguished from no-ops, and a duplicate completion is not refused — so a workflow that depends on "one hook satisfied, instance still held" (and on the ValidationError that catches a double-completion bug) cannot be developed or tested at all; such a client blocks until its own timeout instead of progressing.

Fix: the autoscaling group launch/reconciliation state that must evaluate installed EC2_INSTANCE_LAUNCHING hooks and park the launching instance at LifecycleState "Pending:Wait" (projected by DescribeAutoScalingGroups.Instances[].LifecycleState), plus the CompleteLifecycleAction handler and its validation: consume exactly one outstanding hook action per call, keep the instance held while any other hook is outstanding, advance it to InService (same instance id) when the last one is completed, and refuse a call naming a hook whose action is already consumed with the ValidationError above. Not the check.

Traces: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 485/507 checks passed (95.7%), 21 mismatched + 1 errored, bootstrap_signal false. The emulator is up and answering (the `autoscaling` heading scored 287/296), so this is a fidelity gap, not a bootstrap failure. Every other failure under this and the composite autoscaling headings is marked "OWNED by" an open issue and was skipped; this is the only surviving one.

[mismatch] autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Reported detail: "Error: Check timed out after 60.0s" — no assertion verdict reached.

Expected (AWS):
1. put-lifecycle-hook twice (hook A and hook B, LifecycleTransition autoscaling:EC2_INSTANCE_LAUNCHING, HeartbeatTimeout 3600, DefaultResult CONTINUE) -> 200, both listed by describe-lifecycle-hooks (the emulator does this correctly).
2. set-desired-capacity --desired-capacity 1 --no-honor-cooldown -> describe-auto-scaling-groups reports exactly one Instances[] entry at LifecycleState "Pending:Wait".
3. complete-lifecycle-action --lifecycle-hook-name <hookA> --lifecycle-action-result CONTINUE --instance-id <id> -> 200; that instance is still "Pending:Wait" because hook B is outstanding.
4. the SAME call repeated -> HTTP 400, Error.Code "ValidationError", Error.Message "No active Lifecycle Action found with instance ID <id> and HookName <hookA>" (the instance id and hook name are request values filling a fixed template; the surrounding text is fixed).
5. for the next 120 s that instance's LifecycleState stays exactly {"Pending:Wait"} — the refused call released nothing.
6. complete-lifecycle-action for hook B -> the SAME instance id reaches LifecycleState "InService" and ec2 describe-instances reports State.Name "running"; no replacement instance.

Actual (emulator): step 2 never becomes true — no instance is ever observed at "Pending:Wait" for the group (the check's own wait budget is 600 s) — and the run is cut off at the 60 s replay cap. Steps 3-6, including the ValidationError refusal of the consumed action, the 120 s absence hold and the admit-to-InService positive control, are never exercised.

## Steps to Reproduce
1. Build and boot the emulator.
2. ssm get-parameter --name /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 to resolve an AMI id; ec2 create-launch-template with that ImageId and InstanceType t3.micro.
3. autoscaling create-auto-scaling-group --min-size 0 --max-size 1 --desired-capacity 0 --launch-template LaunchTemplateName=<template>,Version='$Latest' --vpc-zone-identifier <two subnets of the shared VPC> --health-check-grace-period 0.
4. autoscaling put-lifecycle-hook --lifecycle-hook-name <hookA> --auto-scaling-group-name <group> --lifecycle-transition autoscaling:EC2_INSTANCE_LAUNCHING --heartbeat-timeout 3600 --default-result CONTINUE; repeat for <hookB>. Confirm both via autoscaling describe-lifecycle-hooks.
5. autoscaling set-desired-capacity --auto-scaling-group-name <group> --desired-capacity 1 --no-honor-cooldown.
6. Poll autoscaling describe-auto-scaling-groups for exactly one Instances[] entry with LifecycleState "Pending:Wait": AWS reaches it; the emulator never does (this is where the check dies).
7. autoscaling complete-lifecycle-action --lifecycle-hook-name <hookA> --auto-scaling-group-name <group> --lifecycle-action-result CONTINUE --instance-id <id>: 200, instance still "Pending:Wait".
8. Repeat the exact call in step 7: AWS answers HTTP 400 ValidationError "No active Lifecycle Action found with instance ID <id> and HookName <hookA>" and changes nothing — the instance remains "Pending:Wait" for at least 120 s.
9. autoscaling complete-lifecycle-action for <hookB> with the same instance id: the same instance reaches "InService" and ec2 describe-instances shows State.Name "running".
