Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service
Issue-Key: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service|run#43|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 952972311ee4ece8444867b62c36534a2092d826

# autoscaling__lambda: an EC2_INSTANCE_LAUNCHING hook's HeartbeatTimeout never expires, so an uncompleted launch action holds the instance at Pending:Wait forever instead of timing out to its DefaultResult=CONTINUE

> _Note: this issue was identified against the code base at commit `952972311ee4ece8444867b62c36534a2092d826`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleHook

## Description
One net-new root cause in the Auto Scaling lifecycle-hook engine, grounded in one failing behavioral check of this suite.

Cause 1 of 1: the heartbeat timeout of a launching lifecycle hook never fires — an instance held at Pending:Wait with nothing completing its action never times out to the hook's DefaultResult, so it never reaches InService.

  AWS: PutLifecycleHook.HeartbeatTimeout is the number of seconds Auto Scaling waits for a CompleteLifecycleAction or a RecordLifecycleActionHeartbeat for the action it created (modelled range 30-7200). When that window elapses with no heartbeat and no completion, Auto Scaling applies the hook's DefaultResult: for DefaultResult='CONTINUE' on an autoscaling:EC2_INSTANCE_LAUNCHING hook the held instance is admitted — DescribeAutoScalingGroups moves its LifecycleState off 'Pending:Wait' and to 'InService' (never to any Terminating* state, which is what ABANDON would produce), the instance's launch entry in DescribeScalingActivities ends with StatusCode 'Successful', EC2 reports the instance 'running', and the action's LifecycleActionToken is no longer active, so a subsequent CompleteLifecycleAction carrying that token is refused with HTTP 400 ValidationError and the message 'No active Lifecycle Action found with token <token>' (fixed text 'No active Lifecycle Action found with token ', variable part the token value taken from the request) while leaving group membership unchanged. Note on sourcing: the on-disk Smithy model for the autoscaling crate was not reachable in this finder checkout — no services/service-com-amazonaws-autoscaling-*/smithy-model/*.json path resolved — so the AWS side is cited from the Auto Scaling API Reference (API_PutLifecycleHook) and the lifecycle-hook user guide pages the check references (adding-lifecycle-hooks, completing-lifecycle-hooks), plus the recorded behavior this check asserts; it is not quoted from the model.

  Emulator: with a hook installed as LifecycleTransition='autoscaling:EC2_INSTANCE_LAUNCHING', HeartbeatTimeout=30, DefaultResult='CONTINUE' and a Lambda NotificationTargetARN whose handler only logs the event (it never calls CompleteLifecycleAction or RecordLifecycleActionHeartbeat), SetDesiredCapacity(1) correctly parks the new member at 'Pending:Wait' — and it stays there. After 600 s of polling DescribeAutoScalingGroups the member is still reported as {'i-023e1de7036b1643e': 'Pending:Wait'}, i.e. roughly twenty times the configured 30 s heartbeat timeout with no transition at all. The hook's timeout clock is therefore not running: the emulator creates the held state but never ages the pending action out of it, so DefaultResult is never applied in either direction (the instance is neither continued nor abandoned).

  Why: a client that models the documented hook contract — install a hook with a finite HeartbeatTimeout and a DefaultResult so that a target which crashes, is throttled or is mis-permissioned cannot wedge a scale-out — gets exactly the wedge the timeout exists to prevent: the group never converges to its desired capacity, every waiter on InService hangs, and the whole distinction between DefaultResult='CONTINUE' and 'ABANDON' is unobservable because neither branch is ever taken. Everything downstream of the expiry is unreachable too: the launch activity never settles 'Successful', EC2 never reports the member running under the group, and the token-expiry refusal (ValidationError 'No active Lifecycle Action found with token <token>') can never be exercised, so error handling built around an expired token cannot be tested at all.

  Fix: the autoscaling lifecycle-hook component — the state that records a pending lifecycle action per (group, hook, instance) together with the driver that advances instance lifecycle states — must give each pending action a deadline of the hook's HeartbeatTimeout (reset by RecordLifecycleActionHeartbeat), and on expiry apply the hook's DefaultResult: CONTINUE releases a launching instance from Pending:Wait through to InService and marks its launch activity Successful, ABANDON terminates it; the action must then be deactivated so CompleteLifecycleAction for its token is refused with ValidationError and AWS's 'No active Lifecycle Action found with token <token>' wording. Related open issues touch the same subsystem but not this cause: 20261215T173520Z-autoscaling-a-launch-held-by-two-ec2-instance.md and 20261226T171119Z-autoscaling-a-launch-gated-by-two-ec2-instance--r2.md cover a two-hook launch never becoming observably held, and cause 2 of 20261223T034536Z-autoscaling-3-net-new-causes-an-instance-refresh--r2.md covers a Pending:Wait member carrying no active action at all; none of them covers the expiry of the heartbeat timeout.

  Traces: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service.

## Evidence
Cause 1 — check autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service:
  Expected: after PutLifecycleHook(LifecycleTransition='autoscaling:EC2_INSTANCE_LAUNCHING', HeartbeatTimeout=30, DefaultResult='CONTINUE', NotificationTargetARN=<lambda>) and SetDesiredCapacity(1), the member is held at 'Pending:Wait', then — with nothing completing or heart-beating the action — the 30 s timeout applies CONTINUE and DescribeAutoScalingGroups reports the member 'InService'; its launch activity ends StatusCode 'Successful'; EC2 reports it 'running'; CompleteLifecycleAction with the notified LifecycleActionToken and LifecycleActionResult='ABANDON' is then refused with ('ValidationError', 'No active Lifecycle Action found with token <token>') and group membership is unchanged.
  Actual: AssertionError: no instance reached InService within 600s; states {'i-023e1de7036b1643e': 'Pending:Wait'} — raised at check line 304 after the member was correctly parked at Pending:Wait. No Terminating* state was seen either, so the timeout applied neither CONTINUE nor ABANDON: it never fired. Every later assertion (launch activity Successful, EC2 'running', the expired-token ValidationError and its message) was never reached.

## Steps to Reproduce
1. Create a VPC + subnet in a zone offering t3.micro and an EC2 launch template for an Amazon Linux 2023 AMI, t3.micro.
2. Create a Lambda function (python3.13) whose handler only prints the event and returns, with an execution role trusting lambda.amazonaws.com; wait for it to become Active; AddPermission(Action='lambda:InvokeFunction', Principal='arn:aws:iam::<account>:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling').
3. CreateAutoScalingGroup(MinSize=0, MaxSize=1, DesiredCapacity=0, VPCZoneIdentifier=<subnet>, LaunchTemplate=<template>/$Latest).
4. PutLifecycleHook(AutoScalingGroupName=<group>, LifecycleHookName=<hook>, LifecycleTransition='autoscaling:EC2_INSTANCE_LAUNCHING', NotificationTargetARN=<function arn>, HeartbeatTimeout=30, DefaultResult='CONTINUE'); confirm DescribeLifecycleHooks reads back ('CONTINUE', 30).
5. SetDesiredCapacity(AutoScalingGroupName=<group>, DesiredCapacity=1) and poll DescribeAutoScalingGroups until the new member shows LifecycleState 'Pending:Wait' (it does).
6. Call nothing else — no CompleteLifecycleAction, no RecordLifecycleActionHeartbeat — and keep polling DescribeAutoScalingGroups: the member stays 'Pending:Wait' indefinitely (observed for 600 s against a 30 s HeartbeatTimeout) instead of going InService via the hook's CONTINUE default.

## Resolution

The cause as stated is NOT a defect of this code base, and the rule it states is now pinned by a
test of the owning crate
(`tests/all/a_quiet_notified_hook_times_out_to_its_default_result.rs`): a launching hook whose
notification target is a function that is really invoked with the hold and never calls back is
ended by the hook's own heartbeat — `DefaultResult=CONTINUE` admits that same instance to
`InService` and settles its launch activity `Successful`, `ABANDON` gives it back — and the token
that run was handed then names no active action, so a `CompleteLifecycleAction` carrying it is
refused `ValidationError` "No active Lifecycle Action found with token <token>" without moving the
group's membership.

The same scenario was driven three further ways, each reaching `InService` about thirty seconds
after the hold: on a router assembled in the test process, on the WHOLE mounted service set the
binary assembles, and on the STARTED binary over TLS with signed calls (a VPC, a subnet in a zone
offering the instance type, a launch template, the group placed by `VPCZoneIdentifier`, and a hook
standing with a deployed function target).

Why the recorded check still diverges here: its 600 s budget is spent before the emulator it talks
to exists. With the store's own view instrumented temporarily and read back through the check's own
assertion text, the held instance carries exactly one pending action whose deadline is 23 s away and
which was taken 6 s earlier, it is the first instance the store ever launched, the store's due pass
has run eleven times in the whole process, the first Auto Scaling call of that process was 6 s
earlier, every other service (EC2, IAM, Lambda, CloudWatch Logs, Systems Manager) was first called
within the same couple of seconds, and the emulator PROCESS is nine seconds old at the instant the
check's deadline expires. So the whole recorded scenario ran against a nine-second-old emulator
whose clock had had no 30 s window to cross; the heartbeat it is about had 23 s still to run. The
instrumentation was removed and is not part of this change.
