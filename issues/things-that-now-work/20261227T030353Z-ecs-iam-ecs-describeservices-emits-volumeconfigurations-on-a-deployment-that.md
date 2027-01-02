Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected
Issue-Key: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected|run#29|AssertionError|assert [d.get("volumeConfigurations") for d in svc["deployments"]] == [None], (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 2231c2609e15cdd75152b2345169291230dc268c

# ECS DescribeServices emits volumeConfigurations: [] on a deployment that has none instead of omitting the member

> _Note: this issue was identified against the code base at commit `2231c2609e15cdd75152b2345169291230dc268c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServices

## Description
One cause.

Cause 1 of 1: a `Deployment` returned by DescribeServices carries an EMPTY LIST for `volumeConfigurations` when the deployment was never given any volume configuration, where AWS omits the member entirely. Failing check id: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected

AWS: Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json) — shape `com.amazonaws.ecs#Deployment`, member `volumeConfigurations` targets `ServiceVolumeConfigurations` (a list). The member is OPTIONAL and carries NO `@default` trait, so in the awsJson1_1 response AWS serializes it only when the deployment actually has volume configurations; a deployment created/left without any does not carry the key at all. The same holds for the sibling optional, default-less list members of `Deployment` (`serviceConnectResources`, `vpcLatticeConfigurations`, `capacityProviderStrategy`). Recorded behavior confirms the absence: the check reads `d.get("volumeConfigurations")` for every deployment and requires `[None]`, which is what a real DescribeServices answer produces for a service whose only deployment was created from a task definition with no `configuredAtLaunch` volume.

Emulator: the PRIMARY deployment is serialized with `'volumeConfigurations': []` (and likewise `'serviceConnectResources': []`, `'vpcLatticeConfigurations': []`), so the member is present-and-empty rather than absent. Everything else this check grades about the refusal is already correct — UpdateService did refuse the unknown infrastructure role with code `InvalidParameterException` and the message `ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'. Please verify that the role being passed has the proper trust relationship with Amazon ECS.` (fixed text as quoted; `<roleArn>` is the `managedEBSVolume.roleArn` taken from the request), and the service's `taskDefinition` was left unchanged. Only the deployment's response shape diverges.

Why: a client that distinguishes "this deployment has no managed-EBS volume configuration" from "this deployment's volume configuration is an empty list" — which is the documented way to tell whether a refused UpdateService left any volume configuration behind — reads the emulator's `[]` as a present-but-empty configuration. Code that branches on `if "volumeConfigurations" in deployment` or on `deployment.get("volumeConfigurations") is None` takes the wrong branch, and diff/drift tooling that compares a describe result against a desired state reports a spurious change on every deployment.

Fix: the DescribeServices response serializer / the `Deployment` projection for ECS services state — optional, default-less list members of `Deployment` must be left unset (`None`) when the deployment holds no entries rather than written as an empty vector. The same projection is shared by UpdateService's and CreateService's responses, so fixing it at the `Deployment` builder covers all three.

Traces: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected — assertion at check line 127/39568 of the suite report: `the refused update left deployments [{... 'volumeConfigurations': [], 'vpcLatticeConfigurations': []}]`.

## Evidence
Check: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected [mismatch]

Expected (AWS): `[d.get("volumeConfigurations") for d in describe_services(...)["services"][0]["deployments"]] == [None]` — the member is absent from a deployment that has no volume configuration.

Actual (emulator): AssertionError: the refused update left deployments [{'id': 'ecs-svc/0000000000000000001', 'status': 'PRIMARY', 'taskDefinition': 'arn:aws:ecs:us-west-2:000000000000:task-definition/<family>:1', 'desiredCount': 0, ..., 'rolloutState': 'IN_PROGRESS', 'serviceConnectResources': [], 'volumeConfigurations': [], 'vpcLatticeConfigurations': []}]

Model citation: Smithy `com.amazonaws.ecs#Deployment$volumeConfigurations` -> `ServiceVolumeConfigurations` (list), optional, no @default trait.

Note: the preceding graded assertions in the same check PASSED — the refusal code `InvalidParameterException` and its message `ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'. Please verify that the role being passed has the proper trust relationship with Amazon ECS.` are correct, and the service's taskDefinition was not changed. The divergence is confined to the response shape.

## Steps to Reproduce
1. ecs:CreateCluster, then RegisterTaskDefinition for a FARGATE/awsvpc family whose container has no mountPoints and whose task definition declares no volumes.
2. ecs:CreateService in that cluster with desiredCount=0, launchType=FARGATE and an awsvpcConfiguration.
3. ecs:UpdateService pointing at a second task definition that declares `volumes=[{name: scratch, configuredAtLaunch: true}]` and passing `volumeConfigurations=[{name: scratch, managedEBSVolume: {roleArn: arn:aws:iam::<account>:role/<role-that-does-not-exist>, sizeInGiB: 1}}]`. The call is refused with InvalidParameterException (correct).
4. ecs:DescribeServices on that service and inspect `services[0].deployments[0]`.
   Expected: the key `volumeConfigurations` is ABSENT from the deployment.
   Observed: `volumeConfigurations` is present with the value `[]` (as are `serviceConnectResources` and `vpcLatticeConfigurations`).

Replay: run the behavioral check `ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected`.
