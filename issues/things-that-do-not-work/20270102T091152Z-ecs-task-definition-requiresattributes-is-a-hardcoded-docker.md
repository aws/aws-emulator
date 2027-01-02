Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-health-check-upper-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-health-check-upper-bounds ecs-container-secret-base64-payload-round-trip ecs-fargate-awsvpc-task-definition-rendered-defaults ecs-fargate-linux-parameters-unsupported-fields ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused ecs-register-task-definition-gpu-mps-memory-below-one-refused ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role ecs-register-task-definition-efs-iam-authorization-outside-enum-refused ecs-register-task-definition-proxy-type-outside-appmesh-refused ecs-register-task-definition-rejects-efs-transit-encryption-outside-enum ecs-register-task-definition-rejects-network-mode-outside-enum ecs-register-task-definition-rejects-port-mapping-app-protocol-outside-enum ecs-task-definition-cpu-architecture-enum-edge ecs-task-definition-isolation-mode-enum-edge ecs-task-definition-operating-system-family-enum-edge ecs-ecracc-zero-desired-service-launch-type-for-an-ecr-image-without-execution-role
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4fb64ab8b8753ab014a8dae185579d096a2eb33c

# ecs: task definition requiresAttributes is a hardcoded docker-remote-api attribute

> _Note: this issue was identified against the code base at commit `4fb64ab8b8753ab014a8dae185579d096a2eb33c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
The emulator populates TaskDefinition.requiresAttributes with one fixed, hardcoded entry ({"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"}) instead of DERIVING the list from the features the submitted container definitions actually use. The same wrong list is then persisted with the revision and served back by DescribeTaskDefinition. Three net-new causes, all the same fault, on both the register and the describe path.

Related but NOT covering: the open issue 20261229T133014Z-ecs-registertaskdefinition-omits-the-derived-requiresattributes-list.md describes requiresAttributes being ABSENT on RegisterTaskDefinition; the causes below are about a list that is PRESENT and wrong (a constant attribute emitted where ECS emits a different one, or none at all), and two of the three are on DescribeTaskDefinition, which that issue does not cover.

Cause 1 of 3: DescribeTaskDefinition does not derive the container-health-check capability.
AWS: Smithy com.amazonaws.ecs#TaskDefinition.requiresAttributes (list of com.amazonaws.ecs#Attribute, member name required) is documented as "The container instance attributes required by your task... These attributes are used when determining task placement for tasks hosted on Amazon EC2 instances." The member is not part of the request: ECS derives it at registration from the features the container definitions use, persists it with the revision, and returns it on every DescribeTaskDefinition. A definition whose container declares a healthCheck therefore requires the fixed capability string "ecs.capability.container-health-check", and that is what the recorded response's requiresAttributes[0] is. The attribute NAMES are fixed strings from ECS's capability vocabulary; WHICH of them appear is a function of the request's container definitions only — not of the account, region or run.
Emulator: returns HTTP 200 with requiresAttributes[0] = {"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"} — the health-check capability is never derived, and a constant docker-remote-api attribute stands in its place.
Why: a client that reads requiresAttributes to decide whether a cluster's container instances can host the task — the documented task-placement use — is told the task needs a Docker remote API level it does not need and is NOT told it needs container-health-check support, so it will place a health-checked task on an instance whose agent cannot run the health check.
Fix: the DescribeTaskDefinition handler's response construction and the stored task-definition revision it reads back (the capability-derivation step of the RegisterTaskDefinition handler that wrote it) — requiresAttributes must be computed from the submitted containerDefinitions feature-by-feature.
Traces: ecs-container-health-check-upper-bounds#task#6 (cluster of 9: also ecs-container-secret-base64-payload-round-trip#task#4, ecs-fargate-awsvpc-task-definition-rendered-defaults#task#3, ecs-fargate-linux-parameters-unsupported-fields#task#8, ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point#task#4, ecs-register-task-definition-gpu-mps-* steps).

Cause 2 of 3: RegisterTaskDefinition emits a docker-remote-api.1.21 attribute for definitions that require no attribute at all.
AWS: same Smithy member as above, whose documentation additionally notes "This parameter isn't supported for tasks run on Fargate." For a definition that uses no feature implying a container-instance capability, ECS derives an EMPTY requirement set, so no com.amazonaws.ecs.capability.docker-remote-api.* entry is present anywhere in the returned list. The recorded registration response contains no attribute named "com.amazonaws.ecs.capability.docker-remote-api.1.21".
Emulator: returns HTTP 200 whose taskDefinition.requiresAttributes contains the extra entry {"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"} — expected no such member, got it.
Why: the task definition advertises a container-instance requirement the task does not have. Placement logic and capacity checks keyed on requiresAttributes will exclude otherwise-eligible container instances, and Fargate definitions come back carrying a requirement ECS documents as unsupported on Fargate at all.
Fix: the RegisterTaskDefinition handler's capability-derivation/serialization step — the docker-remote-api attribute must be emitted only when a submitted container definition actually implies that remote-API level, not unconditionally.
Traces: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#6 (cluster of 10: also ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#3, ecs-register-task-definition-proxy-type-outside-appmesh-refused#task#2, ecs-register-task-definition-rejects-network-mode-outside-enum#task#3, ecs-task-definition-cpu-architecture-enum-edge#task#2, ecs-task-definition-isolation-mode-enum-edge#task#2, ecs-task-definition-operating-system-family-enum-edge#task#2).

Cause 3 of 3: DescribeTaskDefinition serves back the same spurious docker-remote-api.1.21 attribute.
AWS: as in cause 2 — the persisted revision carries the derived (here empty) requirement set, so DescribeTaskDefinition's taskDefinition.requiresAttributes contains no com.amazonaws.ecs.capability.docker-remote-api.* entry.
Emulator: returns HTTP 200 with the extra entry {"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"} present in requiresAttributes — expected no such member, got it.
Why: the defect is durable, not just a response-shaping slip: every later read of the revision repeats the phantom requirement, so a client that registers once and describes later never observes the correct requirement set.
Fix: the stored task-definition revision written by RegisterTaskDefinition and the DescribeTaskDefinition handler that renders it — the derived attribute list must be persisted as derived, not reconstructed from a constant on read.
Traces: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#7 (cluster of 9: also ecs-ecracc-zero-desired-service-launch-type-for-an-ecr-image-without-execution-role#task#8, ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#4, ecs-register-task-definition-rejects-port-mapping-app-protocol-outside-enum#task#4, ecs-task-definition-isolation-mode-enum-edge#task#4).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (213 fixtures, 2308 steps, 77 mismatched, score 96.7%). Three net-new clusters, no stub_path and no owned_by on any of them:

1. service=ecs|DescribeTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[0] — fixture ecs-container-health-check-upper-bounds, step task#6, affected_count 9. Status 200 matched. Detail: $.taskDefinition.requiresAttributes[0]: extra (expected {'name': 'ecs.capability.container-health-check'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}).

2. service=ecs|RegisterTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"] — fixture ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role, step task#6, affected_count 10. Status 200 matched. Detail: $.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: extra (expected None, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}).

3. service=ecs|DescribeTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"] — fixture ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role, step task#7, affected_count 9. Status 200 matched. Detail: $.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: extra (expected None, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}).

Model basis: smithy_query shape=TaskDefinition/Attribute and doc TaskDefinition.requiresAttributes on services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json — requiresAttributes is an output-only list of Attribute (name required), documented as the container-instance attributes required by the task and used for task placement, "not supported for tasks run on Fargate". No status or error code diverges in any of the three clusters; the divergence is entirely in the derived attribute list.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: RegisterTaskDefinition with a container definition that declares a healthCheck, then DescribeTaskDefinition on the resulting revision. Expect requiresAttributes to contain {"name": "ecs.capability.container-health-check"}; observe {"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"} in its place. Re-replay ecs-container-health-check-upper-bounds step task#6.
3. Cause 2: RegisterTaskDefinition with a definition that uses no capability-implying feature (e.g. the Fargate/awsvpc ECR-image definition in the fixture). Expect no com.amazonaws.ecs.capability.docker-remote-api.* entry in the 200 response's taskDefinition.requiresAttributes; observe the 1.21 entry present. Re-replay ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role step task#6.
4. Cause 3: DescribeTaskDefinition on that same revision and inspect requiresAttributes again; the phantom 1.21 entry is still served. Re-replay ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role step task#7.
5. Full check: re-run the wire corpus; all three clusters (affected_count 9, 10 and 9) must clear.
