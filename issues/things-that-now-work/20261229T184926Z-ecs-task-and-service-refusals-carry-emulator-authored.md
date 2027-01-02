Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume ecs-run-task-fargate-ephemeral-storage-override-bounds ecs-service-awsvpc-subnet-count-limit ecs-task-arn-component-refusals
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RunTask|4xx->4xx|$.message
Issue-Key: ecs|StartTask|4xx->4xx|$.message
Issue-Key: ecs|StartTask|4xx->2xx|$.__type
Issue-Key: ecs|StartTask|4xx->2xx|$.message
Issue-Key: ecs|StartTask|4xx->2xx|status
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Key: ecs|StopTask|4xx->4xx|$.message
Issue-Key: ecs|ExecuteCommand|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecs: task and service refusals carry emulator-authored messages or are skipped entirely

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
6 causes. Across RunTask, StartTask, CreateService, StopTask and ExecuteCommand the emulator reaches a 400 for the right-ish reason but with its own wording, substitutes the wrong value into an otherwise correct template, or skips a refusal altogether.

Cause 1 of 6: RunTask's refusal of a volumeConfiguration with no matching configuredAtLaunch volume is re-worded.
  AWS: Smithy: `RunTask.volumeConfigurations` targets `TaskVolumeConfigurations`; modelled errors include `InvalidParameterException` (400). Recorded behavior: HTTP 400 with message `Volume configuration provided but no matching configuredAtLaunch volume found in task definition.` — the whole sentence is fixed text with no variable part.
  Emulator: HTTP 400 with `$.message` = `The volume name 'data' in your request does not have a matching volume in your Task Definition that is configurable at launch.` — a different sentence that interpolates the requested volume name. (Open issues 20261226T171625Z and 20261226T180919Z describe the inverse wording problem on UpdateService; neither owns this cluster and neither names RunTask.)
  Why: a client matching on the refusal text (and any human reading the failure) sees wording AWS never emits, so error-text assertions and runbooks keyed to AWS's sentence fail.
  Fix: RunTask's validation — the message template for the no-configuredAtLaunch-volume refusal.
  Traces: ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume#task#4 (4 affected steps, incl. ecs-run-task-fargate-ephemeral-storage-override-bounds#task#4).

Cause 2 of 6: StartTask's same refusal is re-worded the same way.
  AWS: Smithy: `StartTask.volumeConfigurations` targets the same `TaskVolumeConfigurations`, errors include `InvalidParameterException` (400). Recorded message is the identical fixed sentence `Volume configuration provided but no matching configuredAtLaunch volume found in task definition.`
  Emulator: HTTP 400 with the same emulator-authored sentence as cause 1.
  Why: as cause 1; listed separately because it is a different operation's validation path and a different replay step.
  Fix: StartTask's validation — the same message template.
  Traces: ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume#task#5.

Cause 3 of 6: StartTask does not refuse a task whose ECS Infrastructure Role cannot be assumed.
  AWS: recorded behavior — HTTP 400, `__type` = `InvalidParameterException`, message `ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'. Please verify that the role being passed has the proper trust relationship with Amazon ECS.` Fixed text is everything but `<roleArn>`, which is the role ARN taken from the task definition / volume configuration in the request; the recording's particular ARN is an environment value.
  Emulator: HTTP 200 — `status: expected 400, got 200`, `$.__type` missing, `$.message` missing; the task is started.
  Why: a caller whose infrastructure role has no ECS trust relationship is told the task started, and only discovers the misconfiguration (if at all) when the volume never attaches — the exact pre-flight check this refusal exists to provide.
  Fix: StartTask's validation — the infrastructure-role trust check before the task is placed.
  Traces: ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume#task#8.

Cause 4 of 6: CreateService's subnet-lookup refusal names the wrong subnet id.
  AWS: recorded behavior — HTTP 400 with message `Error retrieving subnet information for [<all requested subnet ids, comma-separated, in request order>]: The subnet ID '<id>' does not exist (ErrorCode: InvalidSubnetID.NotFound)`. `<id>` is the subnet that actually does not exist, not simply the first element of the list: the recording lists sixteen subnets and names the ninth. The bracketed list and `<id>` are values from the request and the emulator's subnet state; the rest is fixed text.
  Emulator: HTTP 400 with the correct template and the correct bracketed list, but `<id>` is `subnet-00000000000000001` — the first subnet in the request — instead of the first one that is actually absent from state.
  Why: the message is a diagnostic: it tells the operator which subnet to create or correct. Naming a subnet that does exist sends them to the wrong resource, and a client parsing the id out of the message retries against the wrong subnet.
  Fix: CreateService's awsvpc network-configuration validation — the subnet-existence check must report the first id missing from state, not the head of the request list.
  Traces: ecs-service-awsvpc-subnet-count-limit#task#4.

Cause 5 of 6: StopTask does not validate the ARN components of its `task` argument.
  AWS: Smithy: `StopTask.task` is a required String; modelled errors include `InvalidParameterException` (400). Recorded behavior: a task ARN whose partition component is wrong is refused with HTTP 400 and message `Invalid partition in ARN` — fixed text, no variable part; the ARN is validated structurally before any lookup.
  Emulator: HTTP 400 but `$.message` = `The referenced task was not found` — it skips ARN validation and falls through to a state lookup, reporting a not-found.
  Why: a client that passes a cross-partition or malformed ARN is told the task does not exist rather than that its ARN is invalid, so it retries or polls for a task that could never be addressed, instead of fixing the ARN.
  Fix: StopTask's input validation — parse and validate the `task` ARN's partition/region/account/resource-type components before the state lookup.
  Traces: ecs-task-arn-component-refusals#task#3.

Cause 6 of 6: ExecuteCommand does not validate the ARN components of its `task` argument either.
  AWS: Smithy: `ExecuteCommand.task` is a required String; modelled errors include `InvalidParameterException` (400). Recorded behavior: HTTP 400 with the same fixed message `Invalid partition in ARN`.
  Emulator: HTTP 400 with `$.message` = `The specified task was not found. Specify a valid task ID and try again.` — a third, different not-found sentence.
  Why: as cause 5; listed separately because it is a different operation with its own (and differently worded) fallthrough.
  Fix: ExecuteCommand's input validation — the same ARN component validation ahead of the lookup.
  Traces: ecs-task-arn-component-refusals#task#7 (2 affected steps, incl. #task#9).

## Evidence
Replay of simparity-wire-aws-v1 (score 95.0%, 115/2308 steps mismatched):
- RunTask ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume#task#4 (4 affected), 400->400: `$.message: value_mismatch (expected 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.', got "The volume name 'data' in your request does not have a matching volume in your Task Definition that is configurable at launch.")`
- StartTask #task#5, 400->400: identical message mismatch
- StartTask #task#8, 400->200: `$.__type: missing (expected 'InvalidParameterException')`; `$.message: missing (expected "ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'. Please verify that the role being passed has the proper trust relationship with Amazon ECS.")`
- CreateService ecs-service-awsvpc-subnet-count-limit#task#4, 400->400: same template and same 16-subnet bracketed list, but the named id is 'subnet-00000000000000001' where the recording names 'subnet-00000000000000009' (the subnet that does not exist)
- StopTask ecs-task-arn-component-refusals#task#3, 400->400: `$.message: value_mismatch (expected 'Invalid partition in ARN', got 'The referenced task was not found')`
- ExecuteCommand ecs-task-arn-component-refusals#task#7 (2 affected), 400->400: `$.message: value_mismatch (expected 'Invalid partition in ARN', got 'The specified task was not found. Specify a valid task ID and try again.')`

## Steps to Reproduce
1. Replay ecs-run-and-start-task-volume-configuration-needs-a-configured-at-launch-volume: step task#4 (RunTask) and task#5 (StartTask) return 400 with the emulator's volume-name sentence instead of AWS's fixed 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.'; step task#8 (StartTask) returns 200 where a 400 InvalidParameterException about assuming the ECS Infrastructure Role is recorded.
2. Replay ecs-service-awsvpc-subnet-count-limit step task#4 (CreateService) and read the subnet id interpolated into the 'does not exist' clause: it is the first requested subnet, not the missing one.
3. Replay ecs-task-arn-component-refusals step task#3 (StopTask) and steps task#7/task#9 (ExecuteCommand) with a task ARN carrying a wrong partition: each returns a not-found message instead of 'Invalid partition in ARN'.
