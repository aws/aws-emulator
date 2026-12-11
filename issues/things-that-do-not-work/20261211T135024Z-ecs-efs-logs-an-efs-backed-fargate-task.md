Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied
Issue-Key: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied|_poll_until#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: a813bcda39ff1ea549f4a3fbccecb3446e6ba77c

# ecs__efs__logs: an EFS-backed Fargate task produces no observable step — the shared-volume / readOnly-mount differential reaches no verdict inside the check budget

> _Note: this issue was identified against the code base at commit `a813bcda39ff1ea549f4a3fbccecb3446e6ba77c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One net-new root cause.

Cause 1 of 1: a Fargate task whose task definition declares an `efsVolumeConfiguration` volume mounted into its container never produces an observable step — no task settles to a terminal `lastStatus`/`exitCode` with its EFS volume actually mounted, and no container output reaches the awslogs log group — so the whole shared-EFS-volume differential (writer task A, reader task B, readOnly task C, verifier task D) burns its entire budget without reaching a single assertion. Failing check: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.

AWS: recorded behavior only for the data plane; the control plane is modeled. Smithy (ECS): `EFSVolumeConfiguration` carries required `fileSystemId`, optional `rootDirectory`, `transitEncryption` (EFSTransitEncryption, default DISABLED), `transitEncryptionPort` and `authorizationConfig`; `EFSAuthorizationConfig` carries `accessPointId` and `iam` (EFSAuthorizationConfigIAM, default DISABLED) — "Determines whether to use the Amazon ECS task role defined in a task definition when mounting the Amazon EFS file system"; `MountPoint` carries `sourceVolume`, `containerPath` and `readOnly` (BoxedBoolean) — "If this value is `true`, the container has read-only access to the volume. If this value is `false`, then the container can write to the volume. The default value is `false`." The recording shows that for such a task definition AWS actually mounts the EFS access point at the container path, so that: (a) a RW task writes a file and its own `wc -c`/`ls -l` report a regular writable file of exactly the bytes written; (b) a second, later task started only after the first has STOPPED reads back the first task's exact bytes through the same volume, each task holding its own awsvpc ENI (distinct `networkInterfaceId` attachment values), i.e. the bytes cross a task boundary rather than a shared runtime; (c) a container whose mountPoint sets `readOnly: true` can still read the current content but has its append refused by the kernel with EROFS, whose text as busybox sh reports it is "Read-only file system", while the container itself still exits 0; (d) the refused write leaves no trace — a later RW task reads exactly the content from (a) and (b); (e) EFS's own metering eventually reports `DescribeFileSystems` `SizeInBytes.Value > 0` for the written bytes, and `DescribeTaskDefinition` echoes `volumes[0].efsVolumeConfiguration.authorizationConfig.accessPointId` and `transitEncryption: "ENABLED"` as registered. Every one of those container-visible observations is delivered to CloudWatch Logs by the `awslogs` driver on the stream `<awslogs-stream-prefix>/<container-name>/<task-id>`.

Emulator: the check reaches none of those statements. It is killed by the suite's cap with `Error: Check timed out after 60.0s`, having made no observation at all: the first RW arm's `_run_and_wait` + `_stream_lines` pair never yields a STOPPED task whose sentinel line (`A-DONE`) has been delivered to the log group, so the very first assertion (exitCode 0, `A-SIZE=<n>`, `A-MODE=-rw…`) is never evaluated. The emulator answers the control plane calls (CreateCluster, EFS CreateFileSystem/CreateMountTarget/CreateAccessPoint, RegisterTaskDefinition, RunTask) but produces no container that executes the supplied command against a mounted EFS volume and emits its stdout.

Why: a client that provisions EFS-backed ECS task storage against the emulator sees a wholly green control plane — task definition registered with `transitEncryption: ENABLED` and an `accessPointId`, task launched, mount target `available` — while nothing that depends on the volume is real. Shared state between tasks (a job handing a file to a later job), the `readOnly: true` mountPoint guard (an over-permissive runtime that accepts the write is exactly the silent data-corruption divergence this arm exists to catch), the EROFS errno a workload branches on, and EFS byte metering are all unobservable. Worse, because no step is observable at all, the run yields no verdict rather than a wrong one, so such workloads cannot be tested against the emulator in either direction.

Fix: the ECS task data plane — the component that, for a RunTask-placed Fargate task, must execute the container's command and attach the declared volumes: mount the EFS access point named in `efsVolumeConfiguration.authorizationConfig` at each `mountPoint.containerPath`, honouring `mountPoint.readOnly` by making the mount read-only so writes fail EROFS, sharing one backing filesystem across tasks of the same `fileSystemId`/accessPointId, settling the task to STOPPED with a container `exitCode`, and streaming container stdout through the `awslogs` log driver to `<awslogs-stream-prefix>/<container>/<task-id>`. Related but not covering: the open issues `20261207T224736Z-efs-a-mount-target-has-no-nfsv4-1.md` (the EFS mount target serves no NFSv4.1 endpoint — the same missing storage plane seen from a plain host rather than from an ECS task), `20261023T153329Z-efs-lambda-the-shared-efs-mount-check-never.md` (the Lambda-side shared-EFS mount), `20261105T143800Z-ecs-2-net-new-causes-containers-never-execute.md` and `20261104T093824Z-ecs-iam-s3-a-fargate-task-s-container.md` (ECS containers never executing, without any EFS volume); none of them carries this check's replay key or the readOnly-mount / cross-task-sharing contract.

Traces: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied (times out in arm A, before any assertion; arms B, C and D are downstream of the same cause).

## Evidence
Check ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied, [mismatch]:

  Error: Check timed out after 60.0s

Expected (AWS, recorded) — with a FARGATE/awsvpc task definition declaring
  volumes=[{name: "shared", efsVolumeConfiguration: {fileSystemId: <fs>, transitEncryption: "ENABLED", authorizationConfig: {accessPointId: <ap>, iam: "ENABLED"}}}]
  containerDefinitions[0].mountPoints=[{sourceVolume: "shared", containerPath: "/mnt/shared", readOnly: <false|true>}]
  containerDefinitions[0].logConfiguration = awslogs -> <log-group>, stream prefix "efs":
  - arm A (readOnly false) writes the marker to /mnt/shared/payload and its stdout, delivered to <log-group>/efs/app/<task-id>, contains `A-SIZE=<len(marker)+1>`, a line starting `A-MODE=-rw`, and `A-DONE`; containers[0].exitCode == 0 and stopCode != TaskFailedToStart.
  - arm B, a distinct task started only after A's stoppedAt, reads `B-SAW=<A's exact bytes>` and appends; A and B hold distinct, non-empty awsvpc `networkInterfaceId` attachment values.
  - arm C (readOnly true) reads the current content (`C-READ=<marker>|B-APPEND|`), and its append is REFUSED: the else branch runs, the captured stderr carries the kernel's EROFS text "Read-only file system", no `C-WROTE` line appears, and the container still exits 0.
  - arm D reads `D-CONTENT=<marker>|B-APPEND|` — C's refused write left no trace.
  - DescribeFileSystems reports SizeInBytes.Value > 0; DescribeAccessPoints lists exactly the created access point; DescribeTaskDefinition echoes authorizationConfig.accessPointId and transitEncryption "ENABLED".

Actual (emulator): none of the above is reached. The check is killed at the suite's 60s cap with no observation recorded: the first task never settles to STOPPED with its `A-DONE` sentinel delivered to the log group, so arm A's first assertion never runs and arms B/C/D never start. The marker string, file-system/access-point/task/ENI ids, log-group name, region and account in the recording are per-run values and are not part of the requirement; the requirement is that an EFS-backed Fargate task execute its container against a mounted, cross-task-shared EFS volume, honour mountPoint.readOnly with an EROFS refusal, and stream the container's output through the awslogs driver.

## Steps to Reproduce
1. Create an ECS cluster and a CloudWatch Logs log group; ensure the ECS service-linked role exists.
2. EFS: CreateFileSystem (Encrypted, generalPurpose, bursting) and poll LifeCycleState 'available'; CreateMountTarget in the task's subnet and poll 'available'; CreateAccessPoint with PosixUser 1000:1000 and RootDirectory /data (CreationInfo 1000:1000, 0755) and poll 'available'.
3. Create an ECS task role allowing elasticfilesystem:ClientMount/ClientWrite on the file-system ARN conditioned on the access-point ARN, and an execution role allowing the ecr:* read set plus logs:CreateLogStream/PutLogEvents.
4. RegisterTaskDefinition twice (FARGATE, awsvpc, cpu 256, memory 512) with volumes[0].efsVolumeConfiguration = {fileSystemId, transitEncryption: ENABLED, authorizationConfig: {accessPointId, iam: ENABLED}} and one busybox container mounting sourceVolume "shared" at /mnt/shared — once with readOnly false, once with readOnly true — both logging through the awslogs driver with stream prefix "efs".
5. RunTask (launchType FARGATE, awsvpcConfiguration with the mount target's subnet) on the readOnly:false definition with the command `sh -c 'set -e; echo "$MARKER" > /mnt/shared/payload; sync; echo "A-SIZE=$(wc -c < /mnt/shared/payload)"; echo "A-MODE=$(ls -l /mnt/shared/payload | cut -c1-10)"; echo A-DONE'` and MARKER in the container override environment. Poll DescribeTasks to lastStatus STOPPED, then GetLogEvents on <log-group>/efs/app/<task-id>. AWS delivers A-SIZE/A-MODE/A-DONE with exitCode 0; the emulator delivers nothing and the task never settles, so the check is killed at its cap.
6. After A has STOPPED, RunTask the same definition with `sh -c 'set -e; echo "B-SAW=$(cat /mnt/shared/payload)"; echo B-APPEND >> /mnt/shared/payload; echo B-DONE'` — AWS reads back A's exact bytes across the task boundary, each task on its own ENI.
7. RunTask the readOnly:true definition with `sh -c 'echo "C-READ=$(tr "\n" "|" < /mnt/shared/payload)"; if echo x 2>/tmp/err >> /mnt/shared/payload; then echo C-WROTE; else echo "C-DENIED-ERR=$(tr "\n" " " < /tmp/err)"; fi; echo C-DONE'` — AWS reads the content and refuses the append with "Read-only file system", never emitting C-WROTE, and exits 0.
8. RunTask the readOnly:false definition with `sh -c 'echo "D-CONTENT=$(tr "\n" "|" < /mnt/shared/payload)"; echo D-DONE'` — AWS shows only A's and B's lines.

Replay: run_behavioral_suite and re-run ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.
