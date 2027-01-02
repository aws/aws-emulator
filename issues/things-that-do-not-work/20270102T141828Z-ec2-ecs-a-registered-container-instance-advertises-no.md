Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed
Issue-Key: ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed|run#31|AssertionError|assert local_required <= held, f"the instance lacks {sorted(local_required - held)!r} for the local driver"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 29c5ade93056e2e6bb48d1f499d885ecdd37e258

# ec2__ecs: a registered container instance advertises no docker-plugin volume-driver capability attributes (ecs.capability.docker-plugin.local missing), so volume-plugin placement constraints can never be evaluated

> _Note: this issue was identified against the code base at commit `29c5ade93056e2e6bb48d1f499d885ecdd37e258`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterContainerInstance

## Description
Cause 1 of 1: the container instance an ECS-optimized EC2 instance registers carries no `ecs.capability.docker-plugin.*` attributes.

AWS: recorded behavior only — the attribute set is reported by the container agent at RegisterContainerInstance and read back through DescribeContainerInstances `attributes`. An ECS-optimized AMI's agent always advertises the Docker volume drivers it has, including the built-in `local` driver, as the attribute name `ecs.capability.docker-plugin.local`. A task definition whose volume uses `dockerVolumeConfiguration.driver` is placed only on instances carrying the matching `ecs.capability.docker-plugin.<driver>` attribute; a task naming a driver the instance lacks stays PENDING and RunTask/the service event reports the unsatisfied placement constraint.
Emulator: DescribeContainerInstances returns an attribute set that does not contain `ecs.capability.docker-plugin.local` at all (the check asserts the instance holds the attributes the built-in local driver requires, and the only missing one is `ecs.capability.docker-plugin.local`). Because the baseline capability is absent, the emulator cannot distinguish a driver the instance has from one it lacks, so the negative placement scenario it gates is unreachable.
Why: a client that registers an ECS-optimized instance and then places a task with a `dockerVolumeConfiguration` driver sees the instance as incapable of even the built-in `local` driver; its tasks are never placed, or — if the emulator ignores the constraint entirely — tasks that AWS would leave PENDING are placed anyway. Either way the documented driver-based placement contract is not observable.
Fix: the attribute set the ECS handler synthesises for a container instance at RegisterContainerInstance (and returns from DescribeContainerInstances) must include the `ecs.capability.docker-plugin.*` attributes an ECS-optimized agent reports, starting with `local`, and the placement evaluation must consult them.

Note: open issue 20261217T071158Z-ec2-ecs-7-net-new-causes-managed-ebs.md covers managed-EBS volume attachment for tasks and 20261231T142907Z-ec2-ecs-a-container-instance-registers-active-in.md covers the container instance's ACTIVE-while-EC2-pending state; neither covers the instance's advertised capability attributes, and the replay report does not mark this check as owned by either.
Traces: ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed.

## Evidence
ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed [mismatch]:
  File "check_ec2__ecs_task_needing_a_volume_plugin_the_instance_lacks_is_not_placed.py", line 186, in run
    assert local_required <= held, f"the instance lacks {sorted(local_required - held)!r} for the local driver"
  AssertionError: the instance lacks ['ecs.capability.docker-plugin.local'] for the local driver

Expected: DescribeContainerInstances `attributes` for an instance launched from the ECS-optimized AMI contains `ecs.capability.docker-plugin.local` (the built-in Docker volume driver the agent always advertises).
Actual: that attribute name is absent from the attribute set the emulator returns.

## Steps to Reproduce
1. Create an ECS cluster and launch a t3.micro EC2 instance from the ECS-optimized AMI (SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id) with an instance profile granting the agent actions, so the container instance registers.
2. Poll DescribeContainerInstances until the container instance is ACTIVE and read its `attributes` list.
3. Observe that no attribute named `ecs.capability.docker-plugin.local` is present (nor any other `ecs.capability.docker-plugin.*`).
4. Register a task definition with a volume using dockerVolumeConfiguration.driver='local' and RunTask it on that cluster: the driver-based placement constraint cannot be evaluated against the missing capability.
