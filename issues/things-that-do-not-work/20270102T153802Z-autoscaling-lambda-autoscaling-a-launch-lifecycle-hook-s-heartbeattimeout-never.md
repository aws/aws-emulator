Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service
Issue-Key: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service|run#43|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291

# autoscaling: a launch lifecycle hook's HeartbeatTimeout never elapses, so its DefaultResult CONTINUE is never applied and the held instance stays in Pending:Wait forever

> _Note: this issue was identified against the code base at commit `51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleHook

## Description
Cause 1 of 1.

AWS: PutLifecycleHook with LifecycleTransition 'autoscaling:EC2_INSTANCE_LAUNCHING', HeartbeatTimeout set (30 s here) and DefaultResult 'CONTINUE' creates a hook that holds each launching instance at lifecycle state 'Pending:Wait' and delivers the lifecycle action (EC2InstanceId, AutoScalingGroupName, LifecycleHookName and a UUID LifecycleActionToken) to the hook's notification target. When nothing calls CompleteLifecycleAction or RecordLifecycleActionHeartbeat, AWS lets the heartbeat timeout elapse and then applies the hook's DefaultResult. With DefaultResult=CONTINUE the instance LEAVES Pending:Wait and proceeds to 'InService' (it is not terminated — terminating would be the ABANDON result), its launch activity in DescribeScalingActivities ends StatusCode 'Successful', EC2 reports the instance 'running', and a later CompleteLifecycleAction carrying the now-expired token is refused ValidationError with message "No active Lifecycle Action found with token <token>" — fixed text plus the token value taken from the request.

Emulator: the instance is correctly placed into 'Pending:Wait', and then stays there indefinitely. DescribeAutoScalingGroups still reports the single member as 'Pending:Wait' after the check's full 600 s wait. The hook's HeartbeatTimeout never elapses in the emulator, so DefaultResult is never applied, no instance ever reaches InService, and everything the hook gates — the delivered lifecycle action's fields and token, the Successful launch activity, the EC2 'running' state and the expired-token CompleteLifecycleAction refusal — is unreachable.

Why: a client that models a launch hook with a bounded heartbeat and a CONTINUE default relies on the group self-healing when the hook's consumer is silent. Against the emulator capacity never converges: DesiredCapacity=1 never yields an InService instance, scaling activities never complete, and any wait_for-style poll on group membership hangs until its own timeout. The same stall makes the group's whole launch path untestable.

Fix: the lifecycle-hook timeout driver in autoscaling's group state — an instance parked in Pending:Wait must have its hook's HeartbeatTimeout armed, and on expiry the group must apply the hook's DefaultResult (CONTINUE -> advance to InService, ABANDON -> terminate) and invalidate the action's token so CompleteLifecycleAction with it is refused ValidationError. Related but non-covering open issue: 20261215T173520Z-autoscaling-a-launch-held-by-two-ec2-instance.md (a launch held by TWO EC2_INSTANCE_LAUNCHING hooks); the replay report does not list this check as owned by it.

Traces: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service

## Evidence
Expected: with a single EC2_INSTANCE_LAUNCHING hook read back as (DefaultResult 'CONTINUE', HeartbeatTimeout 30) and nothing completing the action, the held instance leaves Pending:Wait when the 30 s heartbeat elapses and every group member reads 'InService'; it must NOT enter any Terminating state (that would mean ABANDON was applied).

Actual: AssertionError: no instance reached InService within 600s; states {'i-03285fe8708edc066': 'Pending:Wait'}

The instance id shown is a per-run value; the requirement is the state transition, not the id. The instance never terminated either, so the timeout applied neither CONTINUE nor ABANDON — it simply never fired.

## Steps to Reproduce
1. Create a launch template and an Auto Scaling group with MinSize 0, MaxSize 1, DesiredCapacity 0 in a subnet.
2. PutLifecycleHook on the group with LifecycleTransition 'autoscaling:EC2_INSTANCE_LAUNCHING', DefaultResult 'CONTINUE' and HeartbeatTimeout 30, targeting any notification target.
3. Confirm DescribeLifecycleHooks reads back ('CONTINUE', 30).
4. SetDesiredCapacity to 1 and poll DescribeAutoScalingGroups instance lifecycle states. The instance reaches 'Pending:Wait'.
5. Call nothing — no CompleteLifecycleAction, no RecordLifecycleActionHeartbeat — and keep polling. Observe the member stays 'Pending:Wait' well past the 30 s HeartbeatTimeout (600 s in the replay) instead of advancing to 'InService'.
