Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied
Issue-Key: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied|_poll_until#5|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: e41334373dd0bb9b0c87cdb51ce0e323ff3976cb

# ecs__efs__logs: an EFS-backed Fargate RunTask never settles and its awslogs output never arrives, so the shared-volume / readOnly-mount differential reaches no verdict

> _Note: this issue was identified against the code base at commit `e41334373dd0bb9b0c87cdb51ce0e323ff3976cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an EFS-backed Fargate task launched with RunTask makes no observable progress. Neither the task lifecycle (DescribeTasks reporting lastStatus STOPPED with a container exitCode) nor any awslogs event in the stream the container's logConfiguration names ever materialises, so the whole shared-EFS-volume scenario never reaches a single assertion and the check is killed at its wall-clock budget. Failing check: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RunTask(taskDefinition required) returns RunTaskResponse.tasks: Tasks, and DescribeTasks (readonly) returns the same Tasks shape; Task.lastStatus is the last known status and advances PENDING -> RUNNING -> STOPPED, Task.startedAt is the PENDING->RUNNING transition time and Task.stoppedAt the RUNNING->STOPPED transition time, Task.stopCode/stoppedReason explain a stop, and Container.exitCode is the exit code returned from the container. A container whose logConfiguration uses the awslogs driver has its stdout delivered as CloudWatch Logs events into <awslogs-group>/<awslogs-stream-prefix>/<container>/<task-id>, readable with logs:GetLogEvents. For the in-guest effects the scenario grades — a second task reading back the first task's exact bytes through the shared EFS access point, a readOnly:true mountPoint refusing an append with the kernel's own EROFS text "Read-only file system" while still permitting the read, the refused write leaving no trace, and DescribeFileSystems reporting SizeInBytes.Value > 0 — the model says nothing: recorded behavior only, and the recording shows a real Fargate task executing its container override with those effects observable through the awslogs stream.

Emulator: control-plane setup succeeds (CreateCluster, CreateLogGroup, CreateFileSystem, CreateMountTarget, CreateAccessPoint, IAM roles, RegisterTaskDefinition for both the rw and the readOnly revision), then the replay stalls in the first arm: the check polls DescribeTasks for lastStatus == "STOPPED" (its own budget 900 s) and then GetLogEvents for the "A-DONE" sentinel (budget 420 s). Neither sub-wait can ever be satisfied, so the check yields no verdict and the runner kills it with "Check timed out after 60.0s". Not one of the scenario's claims (cross-task visibility of the EFS bytes, distinct per-task awsvpc ENIs, the EROFS refusal on the readOnly mount, the absence of a trace from the refused write, EFS byte metering) is ever evaluated.

Why: a client that runs a one-shot Fargate job the normal way — RunTask, then wait on DescribeTasks for a terminal state and collect stdout with GetLogEvents — waits forever against the emulator instead of seeing a STOPPED task with an exitCode and its log events. Every workload that shares an EFS volume between tasks, or that relies on readOnly mountPoints as a write boundary, is unverifiable: the emulator neither accepts nor refuses the write, it simply never runs the container.

Fix: the ECS task data plane — the RunTask handler and the task-state machine that advances a task through PENDING/RUNNING/STOPPED and populates Task.startedAt, Task.stoppedAt, Task.stopCode/stoppedReason, Container.lastStatus and Container.exitCode; the awslogs log-driver path that creates <group>/<prefix>/<container>/<task-id> and emits the container's stdout as CloudWatch Logs events; and the EFS volume/access-point mount it runs under (transitEncryption, authorizationConfig.accessPointId, readOnly mountPoints, and EFS SizeInBytes metering).

Note: the open issue 20261215T233711Z-ecs-efs-logs-the-shared-efs-volume-fargate--r2.md describes a similar stall for this scenario, but it does not carry this replay key and the check still fails, so this is filed separately and names it here. Other open issues that look adjacent but do not cover this arm: 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md (awslogs delivery for awsvpc tasks) and 20261023T153329Z-efs-lambda-the-shared-efs-mount-check-never.md (shared EFS mount from Lambda).

Traces: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.

## Evidence
Expected (AWS): after RunTask (launchType FARGATE, awsvpcConfiguration in the mount-target subnet), DescribeTasks eventually reports tasks[0].lastStatus == "STOPPED" with containers[0].exitCode == 0, and GetLogEvents on <log-group>/<stream-prefix>/<container>/<task-id> returns the container's lines. Arm A then shows "A-SIZE=<len(marker)+1>" and "A-MODE=-rw..."; arm B, started only after A's stoppedAt, reads back A's exact marker bytes from the shared access point on its OWN awsvpc ENI; arm C's append through a readOnly:true mountPoint fails with the kernel's "Read-only file system" (EROFS) while its read still returns the current content; arm D shows the refused write left no extra byte; DescribeFileSystems reports SizeInBytes.Value > 0 and DescribeAccessPoints lists exactly the one access point created.

Actual (emulator): no arm completes. The suite reports '#### [mismatch] ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied / Error: Check timed out after 60.0s'. The process is killed while still inside arm A's poll loops — DescribeTasks for lastStatus == "STOPPED" and then GetLogEvents for the "A-DONE" sentinel — i.e. the task never settles into a terminal state and no awslogs event is ever delivered, so no assertion of the scenario is reached and the EROFS refusal is neither produced nor contradicted.

## Steps to Reproduce
1. CreateCluster; CreateLogGroup.
2. CreateFileSystem (Encrypted, PerformanceMode generalPurpose, ThroughputMode bursting) and poll DescribeFileSystems to LifeCycleState "available".
3. CreateMountTarget in the task subnet and CreateAccessPoint on that file system; poll both to "available".
4. RegisterTaskDefinition twice: networkMode awsvpc, requiresCompatibilities [FARGATE], one busybox container mounting volumes[0] (efsVolumeConfiguration = {fileSystemId, transitEncryption ENABLED, authorizationConfig {accessPointId, iam ENABLED}}) at /mnt/shared — once with readOnly false, once with readOnly true — and logConfiguration awslogs pointing at the log group with a stream prefix.
5. RunTask (launchType FARGATE, count 1, awsvpcConfiguration with the mount-target subnet) with a command override that writes a marker to /mnt/shared/payload and echoes a sentinel.
6. Poll DescribeTasks for tasks[0].lastStatus == "STOPPED", then GetLogEvents on <log-group>/<prefix>/<container>/<task-id> for the sentinel.
Observed: step 6 never converges — the task never reaches a terminal lastStatus and no log event arrives, so the check is killed at its budget ("Check timed out after 60.0s") before the cross-task read, the readOnly EROFS refusal or the EFS metering can be graded.
