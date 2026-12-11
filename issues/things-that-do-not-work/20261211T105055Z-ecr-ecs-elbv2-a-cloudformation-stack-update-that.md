Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__elbv2.deploy-cfn-updates-service-on-image-tag-change
Issue-Key: ecr__ecs__elbv2.deploy-cfn-updates-service-on-image-tag-change|run#23|AssertionError|assert final_task_arns.isdisjoint(initial_task_arns), (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: ed882ad7280d1612988047b88e0412523141020b

# ecr__ecs__elbv2: a CloudFormation stack update that changes the ECS task definition reports UPDATE_COMPLETE but the service keeps its existing task — the rollout never replaces tasks

> _Note: this issue was identified against the code base at commit `ed882ad7280d1612988047b88e0412523141020b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: an ECS service whose taskDefinition changes (here via a CloudFormation parameter-driven stack update that registers a new task-definition revision with a different container image tag) is never rolled onto new tasks — the service's pre-update task stays RUNNING and no replacement task is placed, even though the stack update reports UPDATE_COMPLETE. Failing check: ecr__ecs__elbv2.deploy-cfn-updates-service-on-image-tag-change.

AWS: changing a service's task definition starts a NEW deployment whose task set replaces the one it inherited. Smithy (com-amazonaws-ecs-amazonec2containerservicev20141113) UpdateService documents it: "For services using the rolling update (ECS) you can update the desired count, deployment configuration, network configuration, load balancers, ... and task definition. When you update any of these parameters, Amazon ECS starts new tasks with the new configuration", and "If you have updated the container image of your application, you can create a new task definition with that image and deploy it to your service." CloudFormation's AWS::ECS::Service TaskDefinition is an update-without-replacement property, so an UpdateStack that bumps the image tag registers revision N+1 of the family and updates the service in place; when the stack reaches UPDATE_COMPLETE the service has rolled: ecs:ListTasks(cluster, serviceName, desiredStatus=RUNNING) returns a task set DISJOINT from the pre-update one (the old task has been stopped and drained), DescribeServices reports taskDefinition ending in "<family>:2", and the new task re-registers healthy in the SAME, unchanged ELBv2 target group (DescribeTargetHealth reports >=1 healthy target against the original TargetGroupArn). The emulator's own UpdateService handler documents this contract too ("A changed task definition or `forceNewDeployment` starts a NEW deployment, which replaces the task set it inherited").

Emulator: the stack update settles UPDATE_COMPLETE and the target group reports a healthy target again, but ListTasks after the update returns exactly the task ARN it returned before the update — the same single task, never stopped, with no new task placed. The replay fails on the disjointness assertion: "AssertionError: expected the service to redeploy onto new tasks, but {'arn:aws:ecs:<region>:<account>:task/<cluster>/<task-id>'} persisted" (the ARN shown is this run's generated cluster/task id; the requirement is only that the post-update RUNNING set shares no task with the pre-update set). Because the check stops there, the follow-on requirement — DescribeServices.services[0].taskDefinition ending in "<family>:2" — was not reached and may be diverging as well: either the stack update never pushed the new revision onto the service, or it did and the scheduler did not supersede the running task set.

Why: a deploy-by-image-tag workflow — the most common ECS release pattern — silently does nothing against the emulator. CloudFormation announces UPDATE_COMPLETE, so CI/CD and IaC drivers conclude the new image is live, while the cluster keeps running the OLD container forever. Rollout-observing clients (waiters on services-stable, blue/green and canary tooling, anything that diffs task ARNs or task-definition revisions to confirm a release landed) cannot distinguish a successful deployment from a no-op, and rollback logic that triggers on 'tasks did not change' never fires.

Fix: the ECS service rollout path and the CloudFormation AWS::ECS::Service update path that feeds it — the handler that applies a changed taskDefinition to the stored service must mark the service's deployment superseded and let the scheduler stop the inherited task(s) and place replacements for the new revision, and the CFN resource updater for AWS::ECS::Service must push the newly registered task-definition revision (from the updated AWS::ECS::TaskDefinition resource) into that path before the stack resource is allowed to reach UPDATE_COMPLETE. Related open issues that do NOT cover this check: 20261114T080626Z-cloudformation-ecs-logs-an-aws-ecs-taskdefinition-property.md (there the task-definition property update is refused NotImplemented and the stack rolls back; here the update succeeds and the tasks simply do not roll) and 20261208T075404Z-ecs-updateservice-re-applies-the-create-time-availabilityzonerebalancing.md (a different member of UpdateService).

Traces: ecr__ecs__elbv2.deploy-cfn-updates-service-on-image-tag-change.

## Evidence
Expected (AWS): after cfn:UpdateStack flips the ImageTag parameter (latest -> 1-alpine) and the stack reaches UPDATE_COMPLETE, ecs:ListTasks(cluster=<cluster>, serviceName=<service>, desiredStatus='RUNNING') returns a non-empty set of task ARNs that is disjoint from the set returned before the update, and ecs:DescribeServices(cluster=<cluster>, services=[<service>]).services[0].taskDefinition ends with '<family>:2'; the same unchanged target group reports a healthy target for the new task.

Actual (emulator): the stack update reports UPDATE_COMPLETE and the target group reports healthy again, but the post-update RUNNING task set equals the pre-update one. Replay output: '[mismatch] ecr__ecs__elbv2.deploy-cfn-updates-service-on-image-tag-change — AssertionError: expected the service to redeploy onto new tasks, but {\'arn:aws:ecs:us-west-2:000000000000:task/sim2real-xsvc-cl-<id>/<task-id>\'} persisted'. Fixed text of the assertion is the check's; the diverging fact is the intersection being non-empty — the identical task survived the task-definition change.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Replay check ecr__ecs__elbv2.deploy-cfn-updates-service-on-image-tag-change: deploy a CloudFormation stack (parameters VpcId, SubnetA, SubnetB, ImageTag='latest') wiring an ECR pull-through-cache repository, an ECS cluster, an awsvpc/FARGATE AWS::ECS::TaskDefinition whose container image carries the ImageTag parameter, an ALB + target group, and an AWS::ECS::Service with desiredCount 1 behind that target group.
3. Poll elbv2:DescribeTargetHealth on the stack's TargetGroupArn until >=1 target is healthy, then record ecs:ListTasks(cluster, serviceName, desiredStatus='RUNNING') as the initial task set (non-empty).
4. cfn:UpdateStack with the SAME template and ImageTag='1-alpine'; wait for a terminal stack status (observed: UPDATE_COMPLETE).
5. Poll DescribeTargetHealth again until >=1 target is healthy, then read ecs:ListTasks(cluster, serviceName, desiredStatus='RUNNING').
Observed: step 5 returns the exact task ARN recorded in step 3 — no new task was placed and the old one was never stopped. Expected: a set disjoint from step 3, with ecs:DescribeServices reporting taskDefinition '<family>:2'.
