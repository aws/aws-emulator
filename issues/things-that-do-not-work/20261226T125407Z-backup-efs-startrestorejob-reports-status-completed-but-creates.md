Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system backup__efs.efs-restore-copies-source-tags-only-when-requested backup__efs.restore-from-deleted-efs-recovery-point-rejected
Issue-Key: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system|_poll#35|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.efs-restore-copies-source-tags-only-when-requested|_poll#29|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.restore-from-deleted-efs-recovery-point-rejected|_poll#25|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: a0eea0fdb955edf3739b98f02c67b04aa71e6252

# backup__efs: StartRestoreJob reports Status COMPLETED but creates no EFS file system — the restored file system with the requested CreationToken never exists

> _Note: this issue was identified against the code base at commit `a0eea0fdb955edf3739b98f02c67b04aa71e6252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRestoreJob

## Description
One net-new root cause (Cause 1 of 1), observed by all three failing backup__efs checks.

Cause 1 of 1: StartRestoreJob for an EFS recovery point settles the restore job Status COMPLETED without performing any restore — no EFS file system is created, so DescribeFileSystems finds nothing carrying the CreationToken the restore metadata asked for, and the job's CreatedResourceArn names a file system that does not exist.
AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — StartRestoreJob (PUT /restore-jobs) takes RecoveryPointArn, Metadata and IamRoleArn and returns RestoreJobId; DescribeRestoreJob (GET /restore-jobs/{RestoreJobId}) reports Status of enum RestoreJobStatus (PENDING, RUNNING, COMPLETED, ABORTED, FAILED) together with CreatedResourceArn, ResourceType, PercentDone and CompletionDate. Status COMPLETED is the service's statement that the restore finished and the resource exists: for an EFS recovery point restored with Metadata {file-system-id, newFileSystem: "true", Encrypted, PerformanceMode, CreationToken}, AWS creates a NEW file system — a new fs-<hex> id, never the source's id, carrying the requested CreationToken, settling LifeCycleState 'available' and resolvable by elasticfilesystem DescribeFileSystems — and CreatedResourceArn is exactly that file system's FileSystemArn (arn:<partition>:elasticfilesystem:<region>:<account-id>:file-system/fs-<hex>). The restore copies the source's tags onto the new file system only when the restore requests the tag copy, and it does not revive the deleted source id.
Emulator: DescribeRestoreJob settles Status 'COMPLETED' (that assertion passes in all three checks), but elasticfilesystem DescribeFileSystems never returns any file system bearing the restore's CreationToken — the poll's last read is the empty list []. The restore job is marked finished while no resource was created, so the whole post-restore surface (the new id, LifeCycleState 'available', CreatedResourceArn agreeing with the file system's ARN, the conditional tag copy) is unreachable.
Why: restore is the purpose of a backup, and COMPLETED is the only signal a client has that it may use the restored resource. A caller that waits for COMPLETED and then looks up the file system by CreationToken — the documented EFS restore flow — finds nothing and has no error to react to: the service reported success. This is strictly worse than a failure, because retry and alerting logic keyed on Status never fires, and nothing a client does can obtain the restored data. Note this is a DIFFERENT emulator behaviour from the EC2/EBS restore gap already filed in 20261225T113819Z-backup-ec2-4-net-new-causes-startrestorejob-performs.md, where the restore job settles FAILED with a self-describing StatusMessage; here it falsely settles COMPLETED, and neither that issue nor 20261225T113900Z-backup-ec2-5-net-new-causes-backup-restore.md covers the EFS path.
Fix: the StartRestoreJob handler in the backup service and the restore-job state DescribeRestoreJob reads — for an EFS recovery point, create the file system in the EFS state from the recovery point's restore metadata (honouring CreationToken, PerformanceMode, Encrypted and the source-tag copy), drive it to LifeCycleState 'available', report its ARN in CreatedResourceArn, and only then settle the job COMPLETED; a restore the handler cannot perform must settle FAILED rather than COMPLETED.
Traces: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system, backup__efs.efs-restore-copies-source-tags-only-when-requested, backup__efs.restore-from-deleted-efs-recovery-point-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (145/162 checks passed overall, bootstrap_signal false). Per-service line: backup__efs 0/3 (0%) 3 failed. None of the three is marked ALREADY FILED or OWNED.

All three stop at the same place — the poll for the file system the restore should have created — after DescribeRestoreJob already reported Status 'COMPLETED':

1) backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system
   File "...efs_recovery_point_outlives_its_deleted_source_file_system.py", line 173, in _restored
     found = _poll(lambda: _file_systems(efs, token), ...)
   AssertionError: the restored file system never settled; last read was []
   (_restored first asserts job["Status"] == "COMPLETED" at line 176 of the helper and that assertion passed; the vault, the source file system, the backup job's COMPLETED, the recovery point's Status/ResourceArn/ResourceType=='EFS' reads, the FileSystemNotFound refusal for the deleted source, and GetRecoveryPointRestoreMetadata all passed before it.)

2) backup__efs.efs-restore-copies-source-tags-only-when-requested
   File "...efs_restore_copies_source_tags_only_when_requested.py", line 234, in run
   AssertionError: the file system restored with copy tags True never settled; last read was []

3) backup__efs.restore-from-deleted-efs-recovery-point-rejected
   File "...restore_from_deleted_efs_recovery_point_rejected.py", line 182, in _restored
   AssertionError: the restored file system never settled; last read was []

Expected in each: DescribeFileSystems returns exactly one file system whose CreationToken is the one passed in the restore Metadata, with LifeCycleState 'available', a new fs-<hex> id different from the source's, and a FileSystemArn equal to the restore job's CreatedResourceArn. Observed: the empty list for the whole poll window, while the restore job claims COMPLETED. (The tokens and ids are per-run values; the requirement is that a COMPLETED EFS restore has created a resolvable, available file system carrying the requested token.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com with AWSBackupServiceRolePolicyForBackup plus the elasticfilesystem Restore/CreateFilesystem/DescribeFilesystems/DeleteFilesystem/TagResource actions, and create a backup vault.
3. Create an EFS file system with a known CreationToken and wait for LifeCycleState 'available'; call backup StartBackupJob with the file system's ARN and poll DescribeBackupJob to State 'COMPLETED'; note RecoveryPointArn.
4. Call backup StartRestoreJob with that RecoveryPointArn, the role ARN and Metadata {"file-system-id": <source fs id>, "newFileSystem": "true", "Encrypted": "false", "PerformanceMode": "generalPurpose", "CreationToken": <a fresh token>}; note RestoreJobId.
5. Poll backup DescribeRestoreJob until Status is terminal. Observe Status 'COMPLETED'.
6. Call elasticfilesystem DescribeFileSystems and filter on the fresh CreationToken. Expect exactly one NEW file system (fs-<hex>, id different from the source's) settling LifeCycleState 'available', whose FileSystemArn equals the restore job's CreatedResourceArn; observe no file system at all — the listing stays empty indefinitely.
7. Repeat step 4 with and without the source-tag copy requested to see that the conditional tag behaviour is unreachable, and replay the behavioral suite simparity-behavioral-aws-v1 to read the backup__efs section.
