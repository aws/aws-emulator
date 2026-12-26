Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected
Issue-Key: backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected|run#10|AssertionError|assert first_state in _NON_TERMINAL, (
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: a0eea0fdb955edf3739b98f02c67b04aa71e6252

# backup__dynamodb__iam__sts: DescribeBackupJob reports COMPLETED for a job started one call earlier, so a just-started job is never in a non-terminal BackupJobState

> _Note: this issue was identified against the code base at commit `a0eea0fdb955edf3739b98f02c67b04aa71e6252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBackupJob

## Description
One net-new root cause (Cause 1 of 1).

Cause 1 of 1: A DynamoDB backup job is terminal on its first read — DescribeBackupJob returns State 'COMPLETED' for a job StartBackupJob created one call earlier — so the non-terminal half of BackupJobState (CREATED, PENDING, RUNNING, ABORTING) is never produced and the distinction between a stoppable and an already-terminal job cannot be exercised.

AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — DescribeBackupJob (GET /backup-jobs/{BackupJobId}) reports State of enum BackupJobState with values CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL, plus PercentDone, BytesTransferred and CompletionDate. A backup job is asynchronous: StartBackupJob returns immediately and the job is first observed in CREATED or PENDING, passes through RUNNING, and only then becomes COMPLETED (with CompletionDate set). That ordering is what makes StopBackupJob's two outcomes distinguishable — accepted (200) while the job is non-terminal, refused HTTP 400 InvalidRequestException 'Cannot update the backup job to ABORTING state' once it is terminal — and what makes the unknown-job refusal (ResourceNotFoundException) a separate class.

Emulator: the first DescribeBackupJob after StartBackupJob already answers State 'COMPLETED'. The check asserts the just-started job is in one of ABORTING/CREATED/PENDING/RUNNING and fails with: "expected the just-started job in one of ['ABORTING', 'CREATED', 'PENDING', 'RUNNING'], got 'COMPLETED'". The job is settled by the start handler rather than advanced over time, so there is no observable in-flight phase for any resource type.

Why: a client cannot observe a backup in progress — PercentDone and BytesTransferred never move, CompletionDate is set at once, and a caller waiting for the job to leave CREATED sees a state machine with one state. Worse, the terminal/non-terminal split that governs StopBackupJob is collapsed: the emulator can only ever produce the terminal-job refusal, so code paths branching on job state are validated against behaviour AWS never shows.

Fix: the StartBackupJob handler in the backup service and the backup-job state DescribeBackupJob reads — persist a started job in a non-terminal state (CREATED, then RUNNING) and transition it to COMPLETED on a later tick/read, setting CompletionDate only at that transition.

Traces: backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (145/162 checks passed overall, bootstrap_signal false). Per-service line: backup__dynamodb__iam__sts 0/1 (0%) 1 failed. The check is marked neither ALREADY FILED nor OWNED.

backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected:
  File "check_backup__dynamodb__iam__sts_stop_backup_job_terminal_and_unknown_job_rejected.py", line 173, in run
    assert first_state in _NON_TERMINAL, (
  AssertionError: expected the just-started job in one of ['ABORTING', 'CREATED', 'PENDING', 'RUNNING'], got 'COMPLETED'

where _NON_TERMINAL = {"CREATED", "PENDING", "RUNNING", "ABORTING"} and _TERMINAL = {"ABORTED", "COMPLETED", "FAILED", "EXPIRED", "PARTIAL"}. first_state is the State of the first DescribeBackupJob after a successful StartBackupJob (role, table and vault setup all succeeded). Expected: a non-terminal BackupJobState. Observed: 'COMPLETED'.

This is the same synchronous-settlement cause observed under the backup and backup__dynamodb__iam headings in this run; those are filed separately because an issue carries one service token. No open backup issue concerns backup-job state progression.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com with AWSBackupServiceRolePolicyForBackup, create a backup vault, and create a DynamoDB table.
3. Call backup StartBackupJob with that vault, the table ARN and the role ARN; note BackupJobId.
4. Call backup DescribeBackupJob with that BackupJobId as the very next request and read State. Expect one of CREATED / PENDING / RUNNING (non-terminal), with PercentDone below 100 and no CompletionDate; observe 'COMPLETED'.
5. Keep polling: expect the state to progress CREATED -> RUNNING -> COMPLETED over successive reads; observe a single terminal state from the first read on.
6. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup__dynamodb__iam__sts section.
