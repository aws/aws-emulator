Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers ecs-register-task-definition-awsvpc-refuses-container-hostname ecs-register-task-definition-health-check-bounds ecs-register-task-definition-refuses-success-dependency-on-essential-container ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes ecs-register-task-definition-restart-attempt-period-bounds ecs-register-task-definition-restart-policy-ignored-exit-codes-limit ecs-register-task-definition-off-enum-members-refused ecs-register-task-definition-pid-mode-outside-host-and-task-refused ecs-register-task-definition-rejects-ipc-mode-outside-enum ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected ecs-task-set-epoch-millisecond-timestamps
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecs: task definition responses omit the derived requiresAttributes capability list

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTaskDefinition

## Description
5 causes. The emulator never derives the `requiresAttributes` list that ECS computes from a registered task definition's content, so neither RegisterTaskDefinition's nor DescribeTaskDefinition's `taskDefinition` carries it. Note the open issue 20261229T133014Z-ecs-registertaskdefinition-omits-the-derived-requiresattributes-list.md covers only the RegisterTaskDefinition clusters the replay marks as owned; the five causes below are NOT owned by it (one is a different RegisterTaskDefinition cluster, four are DescribeTaskDefinition, an operation that issue does not name).

Cause 1 of 5: RegisterTaskDefinition omits requiresAttributes on an awsvpc/host-config task definition.
  AWS: Smithy: RegisterTaskDefinition output member `taskDefinition` targets `TaskDefinition`, whose `requiresAttributes` is a list of `Attribute` the service DERIVES from the submitted container/volume content (it is not a request member of RegisterTaskDefinitionRequest). Recorded behavior shows a plain container definition yields at least `{"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"}`. The requirement is that the member is present and lists one entry per capability the definition's content implies; the particular capability names are a function of the submitted content, not of this recording.
  Emulator: `$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]` is missing — expected `{'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}`, got None. Status matches (200).
  Why: a client that reads requiresAttributes to decide whether a cluster's container instances can run the definition (the agent/placement pre-check, and every tool that diffs a registered revision against its source) sees an empty requirement set and concludes any instance will do.
  Fix: the RegisterTaskDefinition handler's task-definition derivation step — the capability-attribute computation that should run over containerDefinitions/volumes before the revision is stored.
  Traces: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#3 (cluster also covers 8 further steps, incl. ecs-register-task-definition-health-check-bounds#task#8).

Cause 2 of 5: DescribeTaskDefinition omits requiresAttributes for a stored revision.
  AWS: Smithy: DescribeTaskDefinition returns the same `TaskDefinition` shape, so the derived `requiresAttributes` must be read back for a stored revision exactly as it was returned at registration.
  Emulator: `$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]` missing, got None, on a 200.
  Why: the read-back path and the write path disagree with AWS in the same way, so a client cannot recover the capability set even by re-describing the revision.
  Fix: DescribeTaskDefinition's serializer/state read for the stored task definition (the derived list must be persisted or recomputed on read).
  Traces: ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4 (cluster covers 8 steps).

Cause 3 of 5: DescribeTaskDefinition omits a multi-entry requiresAttributes list for a definition with docker volume plugin content.
  AWS: recorded behavior only — the recording shows three entries for this definition: `com.amazonaws.ecs.capability.docker-remote-api.1.21`, `ecs.capability.docker-plugin.local`, `com.amazonaws.ecs.capability.docker-remote-api.1.25`. The requirement is that every capability the content implies appears, not just a base one.
  Emulator: `$.taskDefinition.requiresAttributes[0..2]` all missing, got None, on a 200.
  Why: a client cannot tell that the revision needs a Docker volume plugin and a newer remote-API level on the host.
  Fix: the same derivation step, extended over the volume/driver content.
  Traces: ecs-register-task-definition-off-enum-members-refused#task#6.

Cause 4 of 5: DescribeTaskDefinition omits the pid/ipc namespace-sharing capabilities.
  AWS: recorded behavior only — a definition setting pidMode/ipcMode yields `com.amazonaws.ecs.capability.docker-remote-api.1.24` and `ecs.capability.pid-ipc-namespace-sharing`. Smithy: RegisterTaskDefinition input has `pidMode` (`PidMode`) and `ipcMode` (`IpcMode`), i.e. the content that drives these attributes is modelled.
  Emulator: both entries missing, got None, on a 200.
  Why: placement against instances that do not support namespace sharing is no longer gated.
  Fix: the same derivation step, for the pidMode/ipcMode members.
  Traces: ecs-register-task-definition-pid-mode-outside-host-and-task-refused#task#3 (cluster covers ecs-register-task-definition-rejects-ipc-mode-outside-enum#task#4).

Cause 5 of 5: DescribeTaskDefinition omits requiresAttributes on a definition carrying placement constraints.
  AWS: recorded behavior only — the base `com.amazonaws.ecs.capability.docker-remote-api.1.21` entry is present.
  Emulator: `$.taskDefinition.requiresAttributes[0]` missing, got None, on a 200.
  Why: same as cause 2.
  Fix: the same derivation step.
  Traces: ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5 (cluster covers ecs-task-set-epoch-millisecond-timestamps#task#8).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (score 95.0%, 115/2308 steps mismatched). Five net-new clusters, all verdict=mismatch with expected_status==actual_status==200:
- RegisterTaskDefinition, ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#3: `$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)` (9 affected steps)
- DescribeTaskDefinition, ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4: same key missing (8 affected steps)
- DescribeTaskDefinition, ecs-register-task-definition-off-enum-members-refused#task#6: `requiresAttributes[0]`=docker-remote-api.1.21, `[1]`=ecs.capability.docker-plugin.local, `[2]`=docker-remote-api.1.25 all missing
- DescribeTaskDefinition, ecs-register-task-definition-pid-mode-outside-host-and-task-refused#task#3: `requiresAttributes[0]`=docker-remote-api.1.24, `[1]`=ecs.capability.pid-ipc-namespace-sharing missing (2 affected)
- DescribeTaskDefinition, ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5: `requiresAttributes[0]`=docker-remote-api.1.21 missing (2 affected)
Expected in every case: the member present with one entry per implied capability. Actual: the member absent from the response.

## Steps to Reproduce
1. Replay fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers against the emulator and inspect step task#3 (RegisterTaskDefinition): read `$.taskDefinition.requiresAttributes`.
2. Replay ecs-register-task-definition-awsvpc-refuses-container-hostname step task#4, ecs-register-task-definition-off-enum-members-refused step task#6, ecs-register-task-definition-pid-mode-outside-host-and-task-refused step task#3 and ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected step task#5 (all DescribeTaskDefinition) and read the same member.
3. Each response is HTTP 200 with `requiresAttributes` absent; the recorded responses carry the derived capability entries listed above.
