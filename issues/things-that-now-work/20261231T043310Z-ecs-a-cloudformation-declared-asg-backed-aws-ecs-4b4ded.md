Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fd3d67240ef5f4da2458fb1826b6a8bf321f3702

# ecs: a CloudFormation-declared ASG-backed AWS::ECS::CapacityProvider still never becomes usable for RunTask — the deploy → container-instance-registration → RunTask(capacityProviderStrategy) → RUNNING chain never reaches an observable end state

## Resolution

The one cause this issue carries is ALREADY SERVED by the code base it was re-read against: the
check `ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task` replays PASSED. A stack holding an
ASG-backed capacity provider and its cluster association does reach `CREATE_COMPLETE`, the group's
machine does register as an `ACTIVE`, agent-connected container instance of the cluster, and
`RunTask` with that `capacityProviderStrategy` does place an `EC2` task on it that reaches
`RUNNING` with that instance's `containerInstanceArn`. The chain stays pinned by
`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs`
(the stack half, including the teardown to `DELETE_COMPLETE`),
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_backed_provider_capacity_runs_a_task.rs`
(what the group's launch says about the cluster, and the shape of the strategy) and
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_provider_capacity_on_a_busy_account.rs`
(the same estate while the account already runs other capacity).

Added with this resolution, spanning the pair none of those tables varied — how many machines the
associated group holds and how many tasks one run through the provider's strategy asks for:
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_provider_fleet_carries_its_run.rs`.

The second trace listed here, `ecs.e2e-daemon-instance-join-schedules-task-consequence`, is not a
cause of this issue (its Description names one cause and one check) and carries no replay key of
it. It ends at its own 60 s budget and is owned by the open issues
`20270102T064022Z-ecs-2-net-new-causes-updatecontaineragent-accepts-an.md`,
`20270101T115053Z-ecs-the-managed-instances-daemon-no-demand-scenario-cccfe8.md` and
`20270101T035420Z-ecs-the-managed-instances-daemon-no-demand-scenario.md`; the surface it describes
is pinned by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/daemon_without_demand_settles.rs`.

> _Note: this issue was identified against the code base at commit `fd3d67240ef5f4da2458fb1826b6a8bf321f3702`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in the single failing behavioral check listed under '### ecs' that this run's suite marks neither ALREADY FILED nor OWNED by an open issue.

Cause 1 of 1: the end-to-end path 'ASG-backed AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations -> an ACTIVE, agentConnected container instance in the cluster -> RunTask(capacityProviderStrategy) places a task on that instance -> the task reaches RUNNING with launchType EC2' never becomes observable; the check exhausts its whole time budget polling for observations that never arrive and its process is killed. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      a CloudFormation stack holding an AWS::ECS::Cluster, an AWS::IAM::Role + AWS::IAM::InstanceProfile, an AWS::EC2::LaunchTemplate over the ECS-optimized Amazon Linux 2 AMI whose UserData writes ECS_CLUSTER into /etc/ecs/ecs.config, an AWS::AutoScaling::AutoScalingGroup with MinSize/MaxSize/DesiredCapacity 1, an AWS::ECS::CapacityProvider whose AutoScalingGroupProvider carries ManagedScaling {Status ENABLED, TargetCapacity 100} and ManagedTerminationProtection DISABLED, and an AWS::ECS::ClusterCapacityProviderAssociations binding that provider to the cluster with a DefaultCapacityProviderStrategy, reaches CREATE_COMPLETE. The Auto Scaling group's instance then joins the cluster, so ListContainerInstances(cluster, status='ACTIVE') returns its ARN and DescribeContainerInstances reports that entry with status 'ACTIVE' and agentConnected true. RunTask then accepts a capacityProviderStrategy naming that provider, returns tasks with an empty failures list, and the task is placed on that instance and advances to lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to the registered instance's ARN. Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RunTask input carries capacityProviderStrategy (list CapacityProviderStrategy), count (BoxedInteger), launchType (enum LaunchType) and taskDefinition (@required); output carries tasks and failures; modelled errors are AccessDeniedException (403), BlockedException/ClientException/ClusterNotFoundException/ConflictException/InvalidParameterException/PlatformTaskDefinitionIncompatibilityException/PlatformUnknownException/UnsupportedFeatureException (client 400) and ServerException (500). ListContainerInstances input carries status (enum ContainerInstanceStatus) and output containerInstanceArns, paginated on nextToken/maxResults. DescribeContainerInstances takes containerInstances (@required) and returns containerInstances (each with status and agentConnected) plus failures. The convergence timings themselves are recorded behavior only; the shape above is what the model states and the recording shows.

Emulator: the check never completes. The replay detail is, verbatim: 'Error: the check timed out: its process outlived its 60s budget and was killed'. The scenario is a chain of bounded, budget-aware polls (the stack_create_complete waiter capped by the remaining budget, then up to 600 s for an ACTIVE agentConnected container instance, then up to 180 s for the task to leave PENDING, then a bounded disassociate/deregister/DeleteStack teardown). Each of those waits is written to surface its own 'the run budget ended first; not graded' message rather than hang, so the process being killed means at least one awaited observation is never produced at all. No HTTP status, error code or error message diverges here — the divergence is a state that is never reached: the emulator neither registers capacity nor refuses the request. Hypothesis (stated by neither the model nor the recording): either the stack never reaches CREATE_COMPLETE, or it completes without the Auto Scaling group's instance ever being registered into the cluster as an ACTIVE, agentConnected container instance, so a task requested through the capacity provider is accepted and then stays PENDING indefinitely; the teardown then also never settles. The verdict does not name which poll expired, so a fixer must re-replay the check id in trace_ids to localize it.

Why:      a client that provisions EC2 capacity the documented way — Auto Scaling group, capacity provider, cluster association — and then runs work through capacityProviderStrategy gets a task that is accepted and never starts, and no error either: DescribeTasks reports PENDING forever and DescribeContainerInstances never shows any capacity. Every EC2-launch-type workload built on capacity providers is unusable, and any SDK waiter or CLI that blocks on RUNNING (or on CREATE_COMPLETE) hangs instead of failing fast, so the failure surfaces as a hung deployment rather than a diagnosable error.

Fix:      the ECS crate's container-instance registration and task-placement components — the capacity-provider / Auto Scaling group backing must register the group's instance into its cluster as an ACTIVE, agentConnected container instance, and the RunTask handler's capacityProviderStrategy placement path must then place the task on it and advance lastStatus to RUNNING with launchType 'EC2' and that instance's containerInstanceArn — together with the CloudFormation resource providers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations, whose create and delete handlers must bring such a stack to CREATE_COMPLETE and then to DELETE_COMPLETE.

Related open issues that this run's suite did NOT treat as covering this failure — they describe the same check from earlier runs, are still unfixed, and should be closed together with this one: 20261231T005322Z-ecs-a-cfn-declared-asg-backed-capacity-provider--r2.md, 20261230T145518Z-ecs-a-cloudformation-declared-asg-backed-aws-ecs-c753a3.md, 20261230T052758Z-ecs-a-cloudformation-declared-asg-backed-aws-ecs--r2.md, 20261229T082029Z-ecs-a-cfn-declared-asg-backed-aws-ecs.md, 20261228T214121Z-ecs-a-cfn-deployed-asg-backed-capacity-provider.md, 20261228T095521Z-ecs-a-cloudformation-declared-asg-backed-aws-ecs-0647ac.md, 20261228T084526Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider--r3.md, 20261227T032506Z-ecs-a-cfn-deployed-asg-backed-ecs-capacity.md, 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md, 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md, 20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md and 20261223T181125Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-a53672.md. Their recorded replay keys no longer match this run's, so the suite reported the failure as net-new. Adjacent but not covering: 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md (the in-place UPDATE of an AWS::ECS::CapacityProvider, filed under the cloudformation__ecs heading), 20261114T034444Z-cloudformation-ecs-a-cloudformation-created-aws-ecs-capacityprovider-7961a4.md (the provider being invisible to DescribeCapacityProviders) and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md (the CDK L2 variant).

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], listed under '### ecs' and marked neither ALREADY FILED nor OWNED.

Detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed

Scenario shape (from the replayed check source): ssm.GetParameter(Name='/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); cloudformation.CreateStack(Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE') of a template with AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile (AmazonEC2ContainerServiceforEC2Role), AWS::EC2::LaunchTemplate (t3.micro, that AMI, UserData writing ECS_CLUSTER), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), AWS::ECS::CapacityProvider (AutoScalingGroupProvider with ManagedScaling Status ENABLED / TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations (with a DefaultCapacityProviderStrategy); then ecs.RegisterTaskDefinition(networkMode='bridge', one busybox container, memory 128) and ecs.RunTask(count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]).

Expected (AWS), in order:
  1. the stack reaches CREATE_COMPLETE;
  2. ecs.ListContainerInstances(cluster, status='ACTIVE') returns an ARN whose ecs.DescribeContainerInstances entry has status 'ACTIVE' and agentConnected true (the check polls up to 600 s);
  3. ecs.RunTask returns tasks with an empty failures list;
  4. ecs.DescribeTasks shows that task leaving PENDING (polled up to 180 s) with lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to the registered container instance's ARN.

Actual (emulator): none of these observations arrived. Every wait in the check is bounded and budget-aware — it raises its own 'the run budget ended first; not graded' TimeoutError when the runner's remaining time, not the wait's cap, expires — yet the process was killed at its 60 s budget instead, so the emulator produced no awaited state transition at all. The emulator leaves the chain permanently unresolved rather than answering with a wrong value or an error.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ssm.GetParameter(Name='/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); pick a subnet and the default security group of the shared VPC.
3. cloudformation.CreateStack with the template described in Evidence (ECS cluster, instance role + instance profile, launch template, ASG Min/Max/Desired 1, AWS::ECS::CapacityProvider with ManagedScaling ENABLED / TargetCapacity 100 / ManagedTerminationProtection DISABLED, AWS::ECS::ClusterCapacityProviderAssociations with a DefaultCapacityProviderStrategy), Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE'; poll DescribeStacks for CREATE_COMPLETE.
4. Poll ecs.ListContainerInstances(cluster=<cluster>, status='ACTIVE') and ecs.DescribeContainerInstances(cluster=<cluster>, containerInstances=[<arns>]) for an entry with status 'ACTIVE' and agentConnected true — observe whether any instance is ever registered.
5. ecs.RegisterTaskDefinition(family=<f>, networkMode='bridge', containerDefinitions=[{name:'app', image:'public.ecr.aws/docker/library/busybox:1.36', command:['sh','-c','sleep 300'], memory:128, essential:true}]).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<f>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]); assert failures is empty, then poll ecs.DescribeTasks for lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to the registered instance — observe that it never leaves PENDING.
7. Tear down: ecs.PutClusterCapacityProviders(cluster=<cluster>, capacityProviders=[], defaultCapacityProviderStrategy=[]), deregister any container instances, then cloudformation.DeleteStack and poll for DELETE_COMPLETE — observe whether the stack settles.
8. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (it currently exhausts its 60 s budget while polling and is killed).
