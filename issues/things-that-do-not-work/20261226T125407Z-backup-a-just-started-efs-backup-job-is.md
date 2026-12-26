Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup.delete-recovery-point-wrong-state-rejected
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: backup.delete-recovery-point-wrong-state-rejected|run#19|AssertionError|assert job_state_before != "COMPLETED", (
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: a0eea0fdb955edf3739b98f02c67b04aa71e6252

# backup: a just-started EFS backup job is already COMPLETED on its first DescribeBackupJob — no CREATED/PENDING/RUNNING window exists

> _Note: this issue was identified against the code base at commit `a0eea0fdb955edf3739b98f02c67b04aa71e6252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
One net-new root cause (Cause 1 of 1).

Cause 1 of 1: StartBackupJob settles its job synchronously, so the job is already terminal (COMPLETED) by the time the caller's very next DescribeBackupJob returns, and the in-flight phase of a backup — together with every behaviour that only exists while a job is in flight — is unreachable.

AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — DescribeBackupJob (GET /backup-jobs/{BackupJobId}) reports State of enum BackupJobState with values CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL, alongside the progress members PercentDone, BytesTransferred, BackupSizeInBytes, CompletionDate and ExpectedCompletionDate. The non-terminal members of that enum exist because a backup job is asynchronous: StartBackupJob returns immediately with a BackupJobId and a reserved RecoveryPointArn, and the job is first observed in CREATED/PENDING, moves through RUNNING, and only then reaches COMPLETED with CompletionDate set. Recorded behavior for the same window: while the job is still running the reserved RecoveryPointArn is not yet a queryable recovery point, so DeleteRecoveryPoint and DescribeRecoveryPoint for it are refused HTTP 400 ResourceNotFoundException with the fixed message "Cannot find recovery point" (fixed text, no variable parts), and the identical DeleteRecoveryPoint call succeeds once the job reaches COMPLETED.

Emulator: StartBackupJob of an EFS file system returns, and the first DescribeBackupJob issued immediately afterwards already reports State 'COMPLETED'. No poll interval, however short, can observe CREATED, PENDING or RUNNING, because the state is terminal before the start call's response is even consumed. The check's guard on the in-flight window therefore fails outright: "AssertionError: the job completed before the negative could be observed; the EFS backup was faster than this check's timing assumption".

Why: a client that polls DescribeBackupJob for progress sees no progress at all — PercentDone/BytesTransferred never advance and the job is never observed in flight. More importantly, every behaviour defined only for a running job becomes untestable and unservable against this emulator: the ResourceNotFoundException/'Cannot find recovery point' refusal for a not-yet-materialised recovery point, StopBackupJob's acceptance window, and ABORTING/ABORTED as reachable states. Code written against AWS that waits for a job to leave CREATED, or that relies on the recovery point not existing yet, is exercised against a service whose jobs have no lifetime.

Fix: the StartBackupJob handler in the backup service and the backup-job state it writes — a started job must be recorded in a non-terminal state (CREATED, then RUNNING) and advanced to COMPLETED by a subsequent tick/read rather than at creation time, with the recovery point only indexed (describable, deletable, listed in its vault) once the job becomes terminal.

Traces: backup.delete-recovery-point-wrong-state-rejected. The same synchronous-settlement cause shows up under other service headings of this run and is filed separately there (backup__dynamodb__iam, backup__dynamodb__iam__sts), because an issue carries one service token.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (145/162 checks passed overall, bootstrap_signal false). Per-service line: backup 61/62 (98%) 1 failed. The check is marked neither ALREADY FILED nor OWNED.

backup.delete-recovery-point-wrong-state-rejected:
  File "check_backup_delete_recovery_point_wrong_state_rejected.py", line 51, in run
    assert job_state_before != "COMPLETED", (
  AssertionError: the job completed before the negative could be observed; the EFS backup was faster than this check's timing assumption

job_state_before is the State of the FIRST DescribeBackupJob call made after StartBackupJob returned (the create_file_system / tag_resource / describe_file_systems steps and StartBackupJob itself all succeeded, and StartBackupJob did return a RecoveryPointArn). Expected: one of CREATED, PENDING, RUNNING (the modeled non-terminal BackupJobState values). Observed: 'COMPLETED'. Because the job is terminal, the recovery point is already indexed and the check's in-flight negative — DeleteRecoveryPoint answering ResourceNotFoundException / 'Cannot find recovery point' — can never be reached.

No open backup issue concerns backup-job state progression: 20261221T034316Z-backup-startbackupjob-accepts-recoverypointtags-with-a-reserved-aws.md covers RecoveryPointTags validation only, and 20261102T110405Z-backup-getbackupplan-returns-200-for-a-plan-deleted-by.md covers backup plans.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com with AWSBackupServiceRolePolicyForBackup, create a backup vault, and create an EFS file system; wait for LifeCycleState 'available'.
3. Call backup StartBackupJob with that vault, the file system's ARN and the role ARN; note BackupJobId and RecoveryPointArn.
4. Immediately call backup DescribeBackupJob with that BackupJobId and read State. Expect a non-terminal BackupJobState (CREATED / PENDING / RUNNING) with PercentDone below 100 and no CompletionDate; observe 'COMPLETED'.
5. While that first read should still be non-terminal, call DeleteRecoveryPoint for the job's RecoveryPointArn. Expect HTTP 400 ResourceNotFoundException with message 'Cannot find recovery point'; against the emulator the recovery point already exists and the call succeeds, so the in-flight refusal is unobservable.
6. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup section.
