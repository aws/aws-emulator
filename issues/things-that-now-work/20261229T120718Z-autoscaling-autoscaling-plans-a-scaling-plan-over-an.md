Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__autoscaling-plans.custom-cpu-target-reaches-the-group-policy autoscaling__autoscaling-plans.plan-reusing-an-application-source-rejected
Issue-Key: autoscaling__autoscaling-plans.custom-cpu-target-reaches-the-group-policy|_settled#9|AssertionError|raise AssertionError(f"plan never settled; last read {last!r}")
Issue-Key: autoscaling__autoscaling-plans.plan-reusing-an-application-source-rejected|_settled#10|AssertionError|raise AssertionError(f"plan never settled; last read {last!r}")
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling__autoscaling-plans: a scaling plan over an Auto Scaling group never becomes readable, and no target-tracking policy ever reaches the group

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScalingPlan

## Description
Two root causes on the same scenario family: a scaling plan whose instruction names an Amazon EC2 Auto Scaling group. This bundle has 2 causes; BOTH must be closed before submitting.

Cause 1 of 2: CreateScalingPlan over an Auto Scaling group is accepted, but the plan is never read back — the DescribeScalingPlans poll returns no plan at all for the whole remaining budget.
AWS: CreateScalingPlan with ApplicationSource TagFilters and one instruction (ServiceNamespace 'autoscaling', ResourceId 'autoScalingGroup/<group>', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity') is accepted as ScalingPlanVersion 1, and DescribeScalingPlans(ScalingPlanNames=[plan]) then reports the plan, which settles StatusCode 'Active' within seconds (Smithy: ScalingPlan declares the required StatusCode; ScalingPlanStatusCode includes Active, CreationInProgress; ServiceNamespace includes autoscaling and ScalableDimension includes autoscaling:autoScalingGroup:DesiredCapacity).
Emulator: the create returns, but the poll never reads the plan at all — it ends having read nothing (last read None), in both checks, so no assertion past the setup is ever reached. The identical create-then-poll sequence converges for an instruction in the dynamodb namespace (the autoscaling-plans-only checks observe their plans), so what distinguishes this one is the Auto Scaling group instruction. Hypothesis: the create's in-process install path for a namespace it does not own (src/state/application_auto_scaling.rs, whose OWNED_NAMESPACES is ["dynamodb","ecs","ec2","rds"] and excludes 'autoscaling') either stalls the call or leaves the plan unreportable. The same symptom is filed for service autoscaling-plans__iam (check resource-tag-grant-on-a-scaling-plan-denied) and should be fixed once.
Why: Auto Scaling groups are the canonical scaling-plan target. A client that creates such a plan can never read it back, so it cannot wait for Active, cannot inspect what the plan applied, and cannot drive any further step.
Fix: the CreateScalingPlan handler plus the plan store and the cross-service install path in the autoscaling-plans crate must make an autoscaling-namespace plan settle and be reported by DescribeScalingPlans exactly as a dynamodb-namespace plan is.
Traces: autoscaling__autoscaling-plans.custom-cpu-target-reaches-the-group-policy, autoscaling__autoscaling-plans.plan-reusing-an-application-source-rejected.

Cause 2 of 2: an instruction in the 'autoscaling' namespace installs NOTHING — the Auto Scaling group never carries the plan's target-tracking policy, so the plan has no effect on the group and deleting the plan has nothing to remove.
AWS: ScalingInstruction is documented "AWS Auto Scaling creates target tracking scaling policies based on the scaling instructions", and for the autoscaling namespace that policy is an Amazon EC2 Auto Scaling policy: recorded behavior is that once the plan is Active, autoscaling DescribePolicies(AutoScalingGroupName=<group>) reports one PolicyType 'TargetTrackingScaling' policy whose name is derived from the plan (recorded names begin 'AutoScaling-<plan>-' followed by a generated id — only the derivation is a requirement), Enabled true, with TargetTrackingConfiguration.PredefinedMetricSpecification.PredefinedMetricType 'ASGAverageCPUUtilization', DisableScaleIn false and TargetValue equal to the instruction's; an UpdateScalingPlan that moves the TargetValue retargets that same policy, and DeleteScalingPlan removes it while leaving the group itself in place.
Emulator: the crate installs policies only for the namespaces it treats as Application Auto Scaling's (src/state/application_auto_scaling.rs: OWNED_NAMESPACES = ["dynamodb","ecs","ec2","rds"], and install() filters on `owned(instruction)`), and its own module doc states that an instruction naming the autoscaling namespace "installs nothing here". No EC2 Auto Scaling policy is written anywhere, so the group carries no 'AutoScaling-<plan>-*' policy at any point of the plan's life.
Why: the whole purpose of a scaling plan over an Auto Scaling group is the target-tracking policy it installs on that group. A client that creates the plan and then reads or drives the group through EC2 Auto Scaling sees an unmanaged group, and the plan's TargetValue, its update and its deletion are all unobservable there.
Fix: the plan-application path (src/state/application_auto_scaling.rs::install and the Create/Update/DeleteScalingPlan handlers that call it) must project an 'autoscaling'-namespace instruction into the Amazon EC2 Auto Scaling service's own scaling-policy state — PutScalingPolicy of a TargetTrackingScaling policy named by the plan's own derivation on the instruction's group, retargeted on update and deleted when the plan stops covering the group — rather than skipping the namespace.
Traces: autoscaling__autoscaling-plans.custom-cpu-target-reaches-the-group-policy, autoscaling__autoscaling-plans.plan-reusing-an-application-source-rejected.

## Evidence
Suite simparity-behavioral-aws-v1, service autoscaling__autoscaling-plans: 0/2 passed, 2 failed (both [mismatch]).

check autoscaling__autoscaling-plans.custom-cpu-target-reaches-the-group-policy:
  AssertionError: plan never settled; last read None (check_...py line 48, _settled, reached from run line 188)
  Expected: after CreateScalingPlan with one instruction on 'autoScalingGroup/<group>' at TargetValue 40.0, DescribeScalingPlans reports the plan Active; DescribeScalingPlanResources reports [('autoScalingGroup/<group>', 'Active')]; autoscaling DescribePolicies(AutoScalingGroupName=<group>) reports exactly one 'AutoScaling-<plan>-*' TargetTrackingScaling policy, Enabled, ASGAverageCPUUtilization, DisableScaleIn false, TargetValue 40.0; UpdateScalingPlan to 70.0 retargets it; DeleteScalingPlan removes it and leaves the group.
  Actual: the DescribeScalingPlans poll reads no plan at all, so none of the group-side assertions is reached. Independently, the crate installs nothing for the 'autoscaling' namespace (OWNED_NAMESPACES excludes it), so the group could not have carried the policy either.

check autoscaling__autoscaling-plans.plan-reusing-an-application-source-rejected:
  AssertionError: plan never settled; last read None (check_...py line 48, _settled, reached from run line 197)
  Expected: the first plan over the group's tag-filter application source settles Active (and carries its policy on the group) before a second plan reusing that same application source is refused.
  Actual: the holder plan is never read back, so the reuse refusal is never exercised.

Source evidence: services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/src/state/application_auto_scaling.rs — `const OWNED_NAMESPACES: &[&str] = &["dynamodb", "ecs", "ec2", "rds"];` and `install()` iterating `current.iter().filter(|instruction| owned(instruction))`.

## Steps to Reproduce
1. Point the behavioral harness at the emulator and run the autoscaling__autoscaling-plans checks.
2. Create a VPC, a subnet, a launch template and an Auto Scaling group (MinSize 0, MaxSize 1, DesiredCapacity 0) tagged {sim2real: <label>}.
3. CreateScalingPlan(ScalingPlanName=<plan>, ApplicationSource={'TagFilters': [{'Key': 'sim2real', 'Values': [<label>]}]}, ScalingInstructions=[{ServiceNamespace 'autoscaling', ResourceId 'autoScalingGroup/<group>', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity', MinCapacity 0, MaxCapacity 1, TargetTrackingConfigurations=[{PredefinedScalingMetricSpecification ASGAverageCPUUtilization, TargetValue 40.0}]}]).
4. Poll DescribeScalingPlans(ScalingPlanNames=[<plan>]) -> the plan is never returned (Cause 1).
5. Independently of the poll, call autoscaling DescribePolicies(AutoScalingGroupName=<group>) -> no 'AutoScaling-<plan>-*' TargetTrackingScaling policy exists at any time (Cause 2); UpdateScalingPlan to TargetValue 70.0 and DeleteScalingPlan change nothing on the group.
