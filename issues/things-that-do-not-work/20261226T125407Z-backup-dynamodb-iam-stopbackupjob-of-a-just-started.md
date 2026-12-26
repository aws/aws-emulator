Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__dynamodb__iam.stop-backup-job-leaves-no-recovery-point
Issue-Key: backup|StopBackupJob|InvalidRequestException
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: a0eea0fdb955edf3739b98f02c67b04aa71e6252

# backup__dynamodb__iam: StopBackupJob of a just-started DynamoDB backup job is refused InvalidRequestException 'Cannot update the backup job to ABORTING state' — the job is already terminal, so no job can ever be stopped

> _Note: this issue was identified against the code base at commit `a0eea0fdb955edf3739b98f02c67b04aa71e6252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopBackupJob

## Description
One net-new root cause (Cause 1 of 1).

Cause 1 of 1: StartBackupJob settles the DynamoDB backup job synchronously, so StopBackupJob issued on the very next call finds a terminal job and refuses it. StopBackupJob is consequently unreachable for every job, and ABORTING/ABORTED are unreachable states.

AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — StopBackupJob (POST /backup-jobs/{BackupJobId}) returns HTTP 200 with an empty body and declares InvalidRequestException among its errors; DescribeBackupJob's State is enum BackupJobState with values CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL. AWS accepts StopBackupJob while the job is in a non-terminal state — a job started moments earlier is in CREATED/PENDING/RUNNING — answers 200, moves the job through ABORTING to ABORTED and reports StatusMessage 'Backup job was stopped by user.' (fixed text, no variable parts); the stopped job's reserved recovery point never lands in the vault, so DescribeRecoveryPoint for it is refused HTTP 400 ResourceNotFoundException / 'Cannot find recovery point'. The refusal the emulator gives — HTTP 400 InvalidRequestException with 'Cannot update the backup job to ABORTING state' — is AWS's answer only when the named job is ALREADY terminal; AWS does not give it for a job started one call earlier.

Emulator: StartBackupJob against a DynamoDB table ARN returns, and the immediately following StopBackupJob is refused with InvalidRequestException, 'Cannot update the backup job to ABORTING state' — i.e. the job reached a terminal state (COMPLETED) before the stop request arrived, because the start handler settles the job at creation time instead of recording it as CREATED/RUNNING and advancing it. The error code and message themselves are AWS's wording for the terminal case; the defect is that the job is terminal at all.

Why: a client can never abort a backup job against this emulator. Every StopBackupJob call — including the canonical 'start, then change your mind' flow — is refused with a client error for a job AWS would have stopped, so the caller cannot cancel work, never sees ABORTING/ABORTED, and must treat a 200-returning operation as permanently broken. Code that stops a job to avoid a recovery point landing instead gets the recovery point.

Fix: the StartBackupJob handler in the backup service and the backup-job state it writes (shared with the StopBackupJob handler's state gate) — record a started job in a non-terminal state and advance it to COMPLETED on a later tick, so StopBackupJob's non-terminal acceptance path is reachable, settles the job ABORTED with StatusMessage 'Backup job was stopped by user.', and leaves the stopped job's recovery point out of the vault.

Traces: backup__dynamodb__iam.stop-backup-job-leaves-no-recovery-point.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (145/162 checks passed overall, bootstrap_signal false). Per-service line: backup__dynamodb__iam 0/1 (0%) 1 failed. The check is marked neither ALREADY FILED nor OWNED.

backup__dynamodb__iam.stop-backup-job-leaves-no-recovery-point — verdict 'error':
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the StopBackupJob operation: Cannot update the backup job to ABORTING state

The raising call is `backup.stop_backup_job(BackupJobId=job1_id)` issued directly after a successful StartBackupJob (the IAM role, DynamoDB table and vault creation all succeeded and StartBackupJob returned a BackupJobId). Expected: HTTP 200, then DescribeBackupJob settling State 'ABORTED' with StatusMessage 'Backup job was stopped by user.', the vault holding only the un-stopped control job's recovery point, and DescribeRecoveryPoint of the stopped job's ARN refused ResourceNotFoundException / 'Cannot find recovery point'. Observed: HTTP 400 InvalidRequestException 'Cannot update the backup job to ABORTING state' — the terminal-job refusal, because the job was already COMPLETED.

No open backup issue concerns backup-job state progression or StopBackupJob.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com with AWSBackupServiceRolePolicyForBackup, create a backup vault, and create a DynamoDB table.
3. Call backup StartBackupJob with that vault, the table's ARN and the role ARN; note BackupJobId.
4. Immediately call backup StopBackupJob with that BackupJobId. Expect HTTP 200 and an empty body; observe HTTP 400 InvalidRequestException with message 'Cannot update the backup job to ABORTING state'.
5. Poll DescribeBackupJob for the same id. Expect it to settle State 'ABORTED' with StatusMessage 'Backup job was stopped by user.'; observe it was already 'COMPLETED' before the stop was attempted.
6. List the vault's recovery points. Expect the stopped job's recovery point never to appear; observe it present.
7. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup__dynamodb__iam section.
