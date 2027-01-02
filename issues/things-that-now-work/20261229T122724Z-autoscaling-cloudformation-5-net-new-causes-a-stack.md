Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__cloudformation.deploy-asg-rolling-update-placement-group-removal-replaces-instance-outside-the-group autoscaling__cloudformation.deploy-instance-refresh-skip-matching-keeps-matching-instance autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy autoscaling__cloudformation.deploy-rolling-update-completes-when-the-minimum-successful-share-signals-in-time autoscaling__cloudformation.deploy-scheduled-action-policy-keeps-out-of-band-group-size-on-update
Issue-Key: ec2|DescribePlacementGroups|InvalidPlacementGroup.Unknown
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-skip-matching-keeps-matching-instance|run#13|AssertionError|assert got == [("Successful", True)], f"refreshes after the subnet update: {got!r}"
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy|run#19|AssertionError|assert overlaps, (
Issue-Key: autoscaling__cloudformation.deploy-rolling-update-completes-when-the-minimum-successful-share-signals-in-time|run#21|AssertionError|assert elapsed >= _PAUSE_S - 5, (
Issue-Key: autoscaling__cloudformation.deploy-scheduled-action-policy-keeps-out-of-band-group-size-on-update|run#17|AssertionError|assert kept == {"MinSize": 0, "MaxSize": 2, "DesiredCapacity": 0, "DefaultCooldown": 301}, (
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling__cloudformation: 5 net-new causes — a stack-created placement group is unknown to DescribePlacementGroups, instance-refresh updates record no refresh and never overlap old/new instances, a rolling update ignores PauseTime, and AutoScalingScheduledAction's IgnoreUnmodifiedGroupSizeProperties is not honoured

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Five further independent defects reached by CloudFormation-driven Auto Scaling checks, distinct from the UpdatePolicy preference-validation family filed separately. Each must be closed before this issue is submitted.

Cause 1 of 5 — a placement group that a stack created is not resolvable through DescribePlacementGroups.
AWS: recorded behavior only. An AWS::EC2::PlacementGroup created as part of a stack exists as a real EC2 placement group, so ec2 DescribePlacementGroups(GroupNames=[<the stack's placement group name>]) returns it; it only answers InvalidPlacementGroup.Unknown once the group has actually been deleted.
Emulator: DescribePlacementGroups raises HTTP 400 with Error.Code "InvalidPlacementGroup.Unknown" and message "The Placement Group '<name>' is unknown." for a placement group the stack has just created — fixed text "The Placement Group '" ... "' is unknown." with the name taken from the request.
Why: the stack reports the resource as created while EC2 denies it exists, so any client that resolves a stack's placement group (to assert placement, to attach an ASG, to clean up) fails on a resource CloudFormation says it owns. The scenario — removing the placement group from an ASG via a rolling update and proving the replacement instance lands outside it — cannot be run at all.
Fix: the AWS::EC2::PlacementGroup resource handler must create the group in EC2's state, and/or DescribePlacementGroups' handler must read stack-created placement groups by name.
Traces: autoscaling__cloudformation.deploy-asg-rolling-update-placement-group-removal-replaces-instance-outside-the-group

Cause 2 of 5 — a stack update that changes the group under a SkipMatching instance-refresh policy records no instance refresh at all.
AWS: recorded behavior only. With UpdatePolicy.AutoScalingInstanceRefresh Preferences {MinHealthyPercentage: 100, MaxHealthyPercentage: 200, InstanceWarmup: 0, SkipMatching: true}, a stack update that changes the group's subnets starts a refresh that completes: DescribeInstanceRefreshes reports exactly one refresh with Status "Successful" and Preferences.SkipMatching true, and the already-matching instance is kept rather than replaced.
Emulator: after the subnet update DescribeInstanceRefreshes returns no refresh at all (the check reads []), so the group is changed without any refresh being recorded.
Why: a client cannot observe or audit the refresh a deployment performed; SkipMatching semantics are unverifiable and the group is mutated with no refresh history.
Fix: the AutoScalingGroup resource handler's update path must start an instance refresh under the UpdatePolicy and record it in the group's instance-refresh state.
Traces: autoscaling__cloudformation.deploy-instance-refresh-skip-matching-keeps-matching-instance

Cause 3 of 5 — a rolling instance refresh never shows the original instance InService beside its replacement.
AWS: recorded behavior only. A Rolling refresh with MinHealthyPercentage 100 and MaxHealthyPercentage 200 surges: it launches the successor and brings it up before terminating the original, so at least one read during the refresh sees the original instance InService/Healthy alongside a new instance id.
Emulator: no read taken during the refresh ever shows the original instance InService and Healthy beside a successor — the replacement is not performed as a surge, so the overlap window AWS guarantees does not exist.
Why: the whole point of MaxHealthyPercentage 200 is zero-capacity-loss replacement; a client that relies on the group never dropping below desired capacity during a refresh sees the emulator remove the original before (or without) a healthy successor, which is the behavior MinHealthyPercentage 100 forbids.
Fix: the instance-refresh engine's replacement loop must honour MaxHealthyPercentage by launching and health-checking the successor before terminating the instance it replaces.
Traces: autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy

Cause 4 of 5 — an AutoScalingRollingUpdate stack update completes without waiting out the PauseTime of a replacement that never signals.
AWS: recorded behavior only. Under an AutoScalingRollingUpdate with a ResourceSignal PauseTime and MinSuccessfulInstancesPercent, CloudFormation holds each batch until either every replacement signals or the PauseTime elapses; when a replacement in the batch never signals, the update cannot go terminal before that PauseTime has run out, so the elapsed time from UpdateStack to the terminal status is at least the PauseTime.
Emulator: the update reached its terminal status 14 s after it was requested, far inside the 120 s PauseTime of an unsignalled replacement.
Why: the signal-based gate is not enforced — a client's deployment is reported complete while an instance that never reported success was counted, so a failing rollout looks like a succeeding one. The 14 s and 120 s are this run's values; the requirement is that the terminal status is not reached before the configured PauseTime when a replacement has not signalled.
Fix: the AutoScalingRollingUpdate path of CloudFormation's AutoScalingGroup update must wait for the ResourceSignal PauseTime per batch before evaluating MinSuccessfulInstancesPercent.
Traces: autoscaling__cloudformation.deploy-rolling-update-completes-when-the-minimum-successful-share-signals-in-time

Cause 5 of 5 — UpdatePolicy.AutoScalingScheduledAction IgnoreUnmodifiedGroupSizeProperties is ignored, so a stack update overwrites an out-of-band group size.
AWS: recorded behavior only (reference https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-attribute-updatepolicy.html). With UpdatePolicy.AutoScalingScheduledAction.IgnoreUnmodifiedGroupSizeProperties set to true, a stack update that does not change MinSize/MaxSize/DesiredCapacity in the template leaves the group's current sizes alone — a MaxSize raised outside the template (as a scheduled action would raise it) survives the update, while other changed properties (e.g. Cooldown) are applied. A later update that does change a size property applies that new size.
Emulator: after an update that changes only Cooldown, the group reads MaxSize back at the template's unchanged value instead of keeping the out-of-band value — the cooldown change is applied but the untouched MaxSize is also reapplied.
Why: scheduled scaling is silently undone by any unrelated stack update. A client that scales a group on a schedule and then deploys a cooldown or launch-template change has its capacity reset, which is exactly what this UpdatePolicy exists to prevent.
Fix: the AutoScalingGroup resource handler must, when AutoScalingScheduledAction.IgnoreUnmodifiedGroupSizeProperties is true, omit MinSize/MaxSize/DesiredCapacity from the UpdateAutoScalingGroup it issues unless the template's value for that property changed in this update.
Traces: autoscaling__cloudformation.deploy-scheduled-action-policy-keeps-out-of-band-group-size-on-update

## Evidence
Cause 1: botocore.exceptions.ClientError: An error occurred (InvalidPlacementGroup.Unknown) when calling the DescribePlacementGroups operation: The Placement Group '<stack-created placement group name>' is unknown. — expected the stack-created group to be described.
Cause 2: AssertionError: refreshes after the subnet update: [] — expected [("Successful", True)] i.e. one Successful refresh with Preferences.SkipMatching true.
Cause 3: AssertionError: no read during the refresh found the original ['i-<hex>'] InService and Healthy beside a successor — expected at least one overlapping read under MinHealthyPercentage 100 / MaxHealthyPercentage 200.
Cause 4: AssertionError: the update completed 14s after it was requested, before the 120s PauseTime of the unsignalled replacement ran out — expected elapsed >= the configured PauseTime.
Cause 5: AssertionError: after a cooldown-only update the group reads {'MinSize': 0, 'MaxSize': 1, 'DesiredCapacity': 0, 'DefaultCooldown': 301} — expected {'MinSize': 0, 'MaxSize': 2, 'DesiredCapacity': 0, 'DefaultCooldown': 301}, i.e. the out-of-band MaxSize kept while the changed cooldown is applied.

## Steps to Reproduce
Cause 1: deploy a stack with an AWS::EC2::PlacementGroup plus an ASG placed in it; after CREATE_COMPLETE call ec2 DescribePlacementGroups(GroupNames=[<the stack's placement group>]).
Cause 2: deploy an ASG whose UpdatePolicy.AutoScalingInstanceRefresh Preferences are {MinHealthyPercentage:100, MaxHealthyPercentage:200, InstanceWarmup:0, SkipMatching:true}; UpdateStack changing only the group's VPCZoneIdentifier; then DescribeInstanceRefreshes(AutoScalingGroupName=<group>).
Cause 3: deploy an ASG with one instance and UpdatePolicy.AutoScalingInstanceRefresh Preferences {MinHealthyPercentage:100, MaxHealthyPercentage:200, InstanceWarmup:<n>}; UpdateStack to a new launch template version and poll DescribeAutoScalingGroups throughout the refresh looking for the original instance InService/Healthy next to a new instance id.
Cause 4: deploy an ASG with UpdatePolicy.AutoScalingRollingUpdate carrying a ResourceSignal PauseTime and MinSuccessfulInstancesPercent; UpdateStack so instances are replaced and let one replacement never signal; time UpdateStack to the terminal stack status.
Cause 5: deploy an ASG with UpdatePolicy.AutoScalingScheduledAction.IgnoreUnmodifiedGroupSizeProperties=true and MaxSize 1; call UpdateAutoScalingGroup(MaxSize=2) out of band; UpdateStack changing only Cooldown; read DescribeAutoScalingGroups and observe MaxSize reset to 1.
