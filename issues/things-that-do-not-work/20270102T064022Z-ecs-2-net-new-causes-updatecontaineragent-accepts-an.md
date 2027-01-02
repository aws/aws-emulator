Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.update-container-agent-on-a-windows-instance-rejected ecs.update-container-agent-on-al2-arm64-instance-rejected ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.update-container-agent-on-a-windows-instance-rejected|_refusal#26|AssertionError|raise AssertionError(f"expected UpdateContainerAgent to be refused, but it answered {result!r}")
Issue-Key: ecs.update-container-agent-on-al2-arm64-instance-rejected|run#45|AssertionError|assert got_x86 == current, (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e3ea98e4361f2ac4dccc60bdd231d1a1afc59389

# ecs: 2 net-new causes — UpdateContainerAgent accepts an update for a container instance already on the recommended agent instead of refusing with NoUpdateAvailableException, and the Managed-Instances daemon surface still never settles

> _Note: this issue was identified against the code base at commit `e3ea98e4361f2ac4dccc60bdd231d1a1afc59389`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerAgent

## Description
Two distinct root causes in the emulator's ECS surface, both grounded in failing behavioral checks the replay report lists under '### ecs' and does NOT mark 'ALREADY FILED' or 'OWNED by'. They are bundled because they belong to one service; each must be closed on its own.

Cause 1 of 2: UpdateContainerAgent against a Linux container instance that is ALREADY running the recommended/latest agent version is ACCEPTED — it returns a 200 with the container instance and agentUpdateStatus 'PENDING' — instead of being refused with NoUpdateAvailableException. Failing checks: ecs.update-container-agent-on-a-windows-instance-rejected, ecs.update-container-agent-on-al2-arm64-instance-rejected.
  AWS: Smithy (ecs, AmazonEC2ContainerServiceV20141113): UpdateContainerAgent input {cluster, containerInstance (required)} -> output {containerInstance}; modelled errors ClientException (client, 400), ClusterNotFoundException, InvalidParameterException, MissingVersionException, NoUpdateAvailableException (client, 400), UpdateInProgressException, AccessDeniedException (403), ServerException (500). NoUpdateAvailableException is documented as "There's no update available for this Amazon ECS container agent. This might be because the agent is already running the latest version or because it's so old that there's no update path to the current version." When the named instance is a Linux instance whose agent is already at the recommended version, AWS refuses the call with HTTP 400, error code 'NoUpdateAvailableException' and the message 'There is no update available for your container agent.' — that message is entirely fixed text: it interpolates nothing from the request or from state. No agentUpdateStatus is set and versionInfo.agentVersion is unchanged. (Both checks use this up-to-date Linux instance as the positive control for their architecture/OS refusal: 'Update not supported on Windows operating system.' / 'Update not supported on Arm architecture.', both also fixed text under code 'ClientException'.)
  Emulator: the call succeeds. ecs.update-container-agent-on-al2-arm64-instance-rejected records the outcome as ('accepted', 'PENDING') where ('NoUpdateAvailableException', 'There is no update available for your container agent.') was required; ecs.update-container-agent-on-a-windows-instance-rejected shows the returned body — a full containerInstance object with 'agentUpdateStatus': 'PENDING', versionInfo {agentVersion 1.95.0, agentHash, dockerVersion} and status 'ACTIVE' — where a ClientError was required. So the handler never compares the instance's reported agent version against the recommended one; it unconditionally accepts and moves the instance into an agent-update state. NOTE: this inverts what a previously filed issue recorded — 20270101T022308Z-ecs-5-net-new-causes-awsvpctrunking-hosts-register.md (open) describes the Arm branch answering NoUpdateAvailableException while the x86_64 control 'passed'. The Arm/Windows refusals now answer correctly and it is the up-to-date-agent branch that has become a wrong success; that issue carries no replay key for this assertion and does not cover it.
  Why: a client that probes agent updatability (or drives a fleet-wide agent refresh) is told an update was started on a host that has nothing to update; it then waits for an agentUpdateStatus progression (PENDING -> STAGING -> UPDATED) that can never be produced by a real update, and its NoUpdateAvailableException branch — the normal, expected answer for a current fleet — is never exercised. Calls that AWS rejects with 400 are recorded as successful mutations.
  Fix: the UpdateContainerAgent handler and the container-instance state it writes — after the OS/architecture gates, it must compare the instance's versionInfo.agentVersion with the recommended agent version and raise NoUpdateAvailableException (400, fixed message above) without touching agentUpdateStatus, rather than unconditionally setting agentUpdateStatus='PENDING' and returning 200.
  Traces: ecs.update-container-agent-on-a-windows-instance-rejected (fails at its Linux control call), ecs.update-container-agent-on-al2-arm64-instance-rejected (fails at its x86_64 control call).

Cause 2 of 2: the ECS Managed Instances daemon surface still never settles — the CreateCapacityProvider(managedInstancesProvider) / PutClusterCapacityProviders / RegisterDaemonTaskDefinition / CreateDaemon / DescribeDaemon sequence reaches no verdict, so the 'a daemon alone launches no instance and schedules no task' behavior can never be observed. Failing check: ecs.e2e-daemon-instance-join-schedules-task-consequence.
  AWS: Smithy (ecs): CreateDaemon input {daemonName (required), clusterArn, daemonTaskDefinitionArn (required), capacityProviderArns (required), deploymentConfiguration, tags, propagateTags, enableECSManagedTags, enableExecuteCommand, clientToken, critical} -> output {daemonArn, status, createdAt, deploymentArn}; DescribeDaemon input {daemonArn (required)} -> {daemon: DaemonDetail}, errors ClientException, ClusterNotFoundException, DaemonNotFoundException, InvalidParameterException, UnsupportedFeatureException, AccessDeniedException, ServerException. Recorded behavior only for the settling: after CreateCapacityProvider with a managedInstancesProvider reaches status ACTIVE and the cluster reads ACTIVE, RegisterDaemonTaskDefinition returns a daemonTaskDefinitionArn and CreateDaemon a daemonArn; DescribeDaemon's daemon.status reaches 'ACTIVE' with a completed rollout over zero instances (its current revision names exactly the bound capacityProviderArn, with runningCount 0 and withoutDaemonCount 0 and zero revision totals), and ListContainerInstances and ListTasks on that cluster both answer []. If the feature were unavailable AWS would refuse CreateCapacityProvider with UnsupportedFeatureException, which the check handles explicitly; the emulator refuses nothing.
  Emulator: the sequence yields no verdict at all — 'the check timed out: its process outlived its 60s budget and was killed' while polling only server-side conditions (capacity-provider status ACTIVE, cluster ACTIVE, daemon status ACTIVE, then the rollout/revision counters). The check launches no EC2 instance and contains no fixed sleeps, so every second it spends is spent waiting on a status the emulator never advances. Hypothesis: one of the polled statuses (the managedInstancesProvider capacity provider, or daemon.status) is never transitioned out of its initial value, so the first _poll_until never returns.
  Why: a client managing per-host agents through ECS daemons cannot learn whether its daemon rolled out: it polls DescribeCapacityProviders/DescribeDaemon forever and can never distinguish 'no instances, so nothing to place' from 'not rolled out yet'. Any automation gated on these statuses hangs.
  Fix: the Managed Instances capacity-provider lifecycle (status transition to ACTIVE) and the daemon state behind DescribeDaemon — daemon.status and its current-revision counters, which must settle at zero over a cluster holding no container instance. Note: open issue 20270101T022308Z-ecs-5-net-new-causes-awsvpctrunking-hosts-register.md lists this check id among its Issue-Trace-Ids and describes the same surface, but it carries no Issue-Key for this check (its keys cover the trunking, arm64, StartTask and deployment-blocked causes only), so the replay report does not mark this failure OWNED and it is re-filed here; if that issue is fixed first this cause can be closed with it.
  Traces: ecs.e2e-daemon-instance-join-schedules-task-consequence.

## Evidence
Replay report, service heading '### ecs' (none of these checks is marked 'ALREADY FILED' or 'OWNED by'):

[mismatch] ecs.update-container-agent-on-al2-arm64-instance-rejected
  AssertionError: the x86_64 Amazon Linux 2 instance, already on the recommended agent, answered ('accepted', 'PENDING') instead of ('NoUpdateAvailableException', 'There is no update available for your container agent.')
  Expected: HTTP 400, Error.Code 'NoUpdateAvailableException', Error.Message 'There is no update available for your container agent.' (fixed text, nothing interpolated); agentUpdateStatus and versionInfo.agentVersion unchanged.
  Actual: a 200 whose containerInstance carries agentUpdateStatus 'PENDING'. The same check's arm64 assertion (ClientException 'Update not supported on Arm architecture.') now passes.

[mismatch] ecs.update-container-agent-on-a-windows-instance-rejected
  AssertionError: expected UpdateContainerAgent to be refused, but it answered {'containerInstance': {'containerInstanceArn': 'arn:aws:ecs:<region>:<account>:container-instance/<cluster>/<id>', 'ec2InstanceId': 'i-...', 'version': 1, 'versionInfo': {'agentVersion': '1.95.0', 'agentHash': '79b1330a', 'dockerVersion': 'DockerVersion: 25.0.8'}, ..., 'status': 'ACTIVE', 'agentConnected': True, 'runningTasksCount': 0, 'pendingTasksCount': 0, 'agentUpdateStatus': 'PENDING', 'attributes': [{'name': 'ecs.instance-type', 'value': 't3.micro'}, ...]}}
  (the t3.micro host is this check's LINUX control instance; its Windows assertion — ClientException 'Update not supported on Windows operating system.' — passed.)
  Expected: 400 NoUpdateAvailableException 'There is no update available for your container agent.'
  Actual: 200 with agentUpdateStatus 'PENDING'.

[mismatch] ecs.e2e-daemon-instance-join-schedules-task-consequence
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: CreateCapacityProvider(managedInstancesProvider) -> DescribeCapacityProviders status 'ACTIVE'; PutClusterCapacityProviders; DescribeClusters status 'ACTIVE'; RegisterDaemonTaskDefinition -> daemonTaskDefinitionArn; CreateDaemon -> daemonArn; DescribeDaemon daemon.status 'ACTIVE' with a completed rollout over zero instances (one current revision naming that capacityProviderArn, runningCount 0, withoutDaemonCount 0, zero totals); ListContainerInstances == [] and ListTasks == [].
  Actual: no verdict — the check only polls server-side statuses (no instance launch, no fixed sleeps) and none of them becomes true inside the budget.

## Steps to Reproduce
Cause 1:
1. Create a cluster; launch an ECS-optimized Amazon Linux instance into it (t3.micro / x86_64 is enough) and wait for it to register ACTIVE with agentConnected true and a versionInfo.agentVersion equal to the recommended agent version.
2. Call UpdateContainerAgent(cluster=<cluster>, containerInstance=<that instance ARN>).
   Expected: HTTP 400, code 'NoUpdateAvailableException', message 'There is no update available for your container agent.'
   Observed: HTTP 200 with the containerInstance and agentUpdateStatus 'PENDING'.
3. DescribeContainerInstances the instance -> agentUpdateStatus must be absent and versionInfo.agentVersion unchanged; observed agentUpdateStatus 'PENDING'.
4. Regression guard: the OS/architecture gates must still refuse first — UpdateContainerAgent on a Windows instance -> ClientException 'Update not supported on Windows operating system.'; on an arm64 Amazon Linux 2 instance -> ClientException 'Update not supported on Arm architecture.'

Cause 2:
1. Create the ECS infrastructure role and the EC2 instance profile required for Managed Instances.
2. CreateCapacityProvider(cluster=<cluster>, managedInstancesProvider={infrastructureRoleArn, instanceLaunchTemplate{ec2InstanceProfileArn, instanceRequirements, networkConfiguration, monitoring}}) and poll DescribeCapacityProviders until status == 'ACTIVE' (this poll is where the check is killed).
3. PutClusterCapacityProviders binding it as the cluster default; poll DescribeClusters until status == 'ACTIVE'.
4. RegisterDaemonTaskDefinition, then CreateDaemon(clusterArn, daemonTaskDefinitionArn, capacityProviderArns=[<cp arn>]).
5. Poll DescribeDaemon until daemon.status == 'ACTIVE', then assert the rollout is complete over zero instances (one current revision naming that capacityProviderArn with runningCount 0 / withoutDaemonCount 0 and zero totals) and that ListContainerInstances and ListTasks are both [].
