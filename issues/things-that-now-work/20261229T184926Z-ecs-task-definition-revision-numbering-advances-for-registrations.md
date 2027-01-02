Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused ecs-register-task-definition-refuses-references-to-undeclared-containers ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListTaskDefinitions|2xx->2xx|$.taskDefinitionArns[*]
Issue-Related: 20261229T184926Z-ecs-registered-task-definitions-report-the-wrong-compatibilities.md
Issue-Related: 20261229T184926Z-ecs-task-definition-responses-omit-the-derived-requiresattributes--r2.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecs: task definition revision numbering advances for registrations AWS refuses

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTaskDefinitions

## Description
4 causes. ECS allocates a family's next revision number only to a registration it ACCEPTS. The emulator allocates one per attempt, so every registration it wrongly accepts (see the companion issue on RegisterTaskDefinition validation) leaves a phantom revision in the family: ListTaskDefinitions returns ARNs for revisions that do not exist on AWS, and the next genuine registration is minted one or more revisions too high.

Cause 1 of 4: ListTaskDefinitions returns a shifted ARN list for a family where a registration was wrongly accepted.
  AWS: Smithy: ListTaskDefinitions output member `taskDefinitionArns` is a list of task-definition ARNs; recorded behavior shows the family's accepted revisions only, in ascending revision order, so index N of the list is the Nth accepted revision. The requirement is the set of ARNs, one per accepted registration; the concrete family name, account and region in the recording are environment values, not requirements.
  Emulator: `$.taskDefinitionArns[1]` names revision `:2` where `:3` is required, and an extra `$.taskDefinitionArns[2]` naming `:3` is appended — i.e. the list contains one more revision than the family has.
  Why: a client that resolves "the latest revision" from this listing, or that stores the ARN at a given index, binds a service or task to a revision AWS does not have.
  Fix: the RegisterTaskDefinition handler's revision allocation in state — the family counter must advance only after validation succeeds; ListTaskDefinitions then reads back correctly.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#9 (2 affected steps, incl. ecs-register-task-definition-refuses-references-to-undeclared-containers#task#5).

Cause 2 of 4: ListTaskDefinitions reports three phantom revisions for a family whose later registrations AWS refused outright.
  AWS: recorded behavior — the listing holds exactly the one accepted revision; no entry exists beyond index 0.
  Emulator: extra `$.taskDefinitionArns[1]`, `[2]` and `[3]` naming revisions `:2`, `:3` and `:4` (expected None for all three) on a 200.
  Why: the family looks four revisions deep when it is one, so revision-pinning and clean-up logic both operate on revisions that never existed.
  Fix: as cause 1.
  Traces: ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused#task#7.

Cause 3 of 4: ListTaskDefinitions reports revisions for a family where AWS accepted none.
  AWS: recorded behavior — `taskDefinitionArns` has no entry for this family at this point in the fixture (both registrations were refused).
  Emulator: extra `$.taskDefinitionArns[0]` and `[1]` naming revisions `:1` and `:2` (expected None) on a 200.
  Why: a client sees a family that AWS never created.
  Fix: as cause 1.
  Traces: ecs-register-task-definition-refuses-references-to-undeclared-containers#task#3.

Cause 4 of 4: the family's first genuinely accepted registration is minted as revision 3.
  AWS: recorded behavior — the registration is revision 1 and its ARN ends `:1`, because it is the family's first accepted registration.
  Emulator: `$.taskDefinition.revision: value_mismatch (expected 1, got 3)` and `$.taskDefinition.taskDefinitionArn` ends `:3` instead of `:1` (plus the missing `requiresAttributes` entry covered by the requiresAttributes issue). Status 200.
  Why: the ARN the client receives and stores for this revision differs from the one AWS would return, so every reference built from it (service taskDefinition, RunTask taskDefinition, deployment records) names a different revision.
  Fix: as cause 1 — revision allocation must be the last step of a successful RegisterTaskDefinition, not the first.
  Traces: ecs-register-task-definition-refuses-references-to-undeclared-containers#task#4.

## Evidence
Replay of simparity-wire-aws-v1 (score 95.0%). Four clusters, all verdict=mismatch with expected_status==actual_status==200:
- ListTaskDefinitions ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#9 (2 affected): `$.taskDefinitionArns[1]: value_mismatch (expected '...:3', got '...:2')`; `$.taskDefinitionArns[2]: extra (expected None, got '...:3')`
- ListTaskDefinitions ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused#task#7: `taskDefinitionArns[1]`, `[2]`, `[3]` all extra (expected None), naming revisions :2, :3, :4
- ListTaskDefinitions ecs-register-task-definition-refuses-references-to-undeclared-containers#task#3: `taskDefinitionArns[0]` and `[1]` extra (expected None), naming revisions :1 and :2
- RegisterTaskDefinition ecs-register-task-definition-refuses-references-to-undeclared-containers#task#4: `$.taskDefinition.revision: value_mismatch (expected 1, got 3)`; `$.taskDefinition.taskDefinitionArn` ends ':3' instead of ':1'

## Steps to Reproduce
1. Replay ecs-register-task-definition-refuses-references-to-undeclared-containers: steps task#1/task#2 are registrations AWS refuses but the emulator accepts; step task#3 (ListTaskDefinitions) then shows revisions :1 and :2 that the recording does not have, and step task#4 mints the first accepted revision as 3 instead of 1.
2. Replay ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused step task#7 (ListTaskDefinitions): three extra revision ARNs (:2, :3, :4) beyond the one recorded.
3. Replay ecs-register-task-definition-efs-iam-authorization-outside-enum-refused step task#9: the ARN at index 1 is revision :2 instead of :3 and an extra index 2 appears.
