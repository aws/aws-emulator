Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected
Issue-Key: backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected|run#28|AssertionError|assert (snap["State"], snap["VolumeId"]) == ("completed", source_id), (
Issue-Key: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected|run#43|AssertionError|assert _image_state(ec2, managed) == "available", "the backup's image is not available"
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.ec2#AmazonEC2
Issue-Commit: a0eea0fdb955edf3739b98f02c67b04aa71e6252

# backup__ec2: 2 net-new causes — a completed EBS backup job's snapshot stays 'pending' in EC2, and a completed EC2-instance backup job's AMI never becomes 'available'

> _Note: this issue was identified against the code base at commit `a0eea0fdb955edf3739b98f02c67b04aa71e6252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
Two net-new root causes in the AWS Backup <-> EC2 pairing. Both are reached only now that the recovery-point ARNs resolve (see 20261225T113819Z-backup-ec2-4-net-new-causes-startrestorejob-performs.md and 20261225T113900Z-backup-ec2-5-net-new-causes-backup-restore.md, which cover restore, copy-job ARNs and the DeleteSnapshot/DeregisterImage refusal WORDING — neither covers the artefact's lifecycle state). Two causes must be closed before submitting.

Cause 1 of 2: when a backup job of an EBS volume reports State COMPLETED, the EC2 snapshot its recovery point names is still State 'pending' and never settles.
AWS: Smithy — backup DescribeBackupJob's State is enum BackupJobState (CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL); ec2 DescribeSnapshots reports Snapshot.State of enum SnapshotState with values pending, completed, error, recoverable, recovering. Recorded behavior: an EBS recovery point IS its EC2 snapshot (ARN arn:<partition>:ec2:<region>::snapshot/snap-<8-17 lower-case hex>), and a backup job reaches COMPLETED only once that snapshot has itself reached State 'completed' with VolumeId naming the backed-up volume; a 'completed' snapshot is usable as a CreateVolume SnapshotId source.
Emulator: DescribeBackupJob settles the job 'COMPLETED' and the recovery-point ARN resolves to a snapshot whose VolumeId does match the source volume, but DescribeSnapshots reports State 'pending', and polling does not move it. The EC2 snapshot is created in a non-terminal state and nothing advances it.
Why: a client that waits for the backup job and then uses the snapshot — the documented restore-by-hand path (CreateVolume with SnapshotId, snapshot copy, sharing) — is handed an artefact AWS would have finished. Any code gated on the EC2 snapshot_completed waiter blocks forever, and a caller cannot tell a still-copying snapshot from a finished one because the backup job's COMPLETED no longer implies it.
Fix: the StartBackupJob handler's EBS path in the backup service, where it creates the snapshot in the EC2 state — the snapshot must be driven to SnapshotState 'completed' (with Progress '100%') no later than the moment the backup job becomes COMPLETED, through the same EC2 snapshot state the DescribeSnapshots handler reads.
Traces: backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected.

Cause 2 of 2: when a backup job of an EC2 instance reports State COMPLETED, the AMI its recovery point names does not read ImageState 'available'.
AWS: Smithy — ec2 DescribeImages reports Image.State of enum ImageState with values pending, available, invalid, deregistered, transient, failed, error, disabled. Recorded behavior: an EC2-instance recovery point IS an AMI (ARN arn:<partition>:ec2:<region>::image/ami-<8-17 lower-case hex>); the backup job reaches COMPLETED only once that image has reached State 'available', the image is resolvable through DescribeImages, and it stays 'available' after EC2's Backup-ownership refusal of DeregisterImage.
Emulator: after DescribeBackupJob settles 'COMPLETED' and the recovery-point ARN parses as an image ARN, the image read does not report 'available' — the check's helper returns either a non-terminal state or 'absent' when DescribeImages does not find the id, so the backup's AMI either never lands in the EC2 image state or never settles there. Either way the recovery point names an image a client cannot use.
Why: the backup of an instance is only useful through its AMI — RunInstances from it, DescribeImages on it, the ownership checks EC2 performs on it. A caller that honours the backup job's COMPLETED and then reads the AMI gets a resource that is not usable, and the image-level behaviour that follows (the AuthFailure ownership refusal of DeregisterImage, the image surviving that refusal) is unreachable behind it.
Fix: the StartBackupJob handler's EC2-instance path in the backup service, where it registers the backup AMI in the EC2 image state — register the image so DescribeImages resolves it and drive it to ImageState 'available' no later than the backup job's transition to COMPLETED.
Traces: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (145/162 checks passed overall, bootstrap_signal false). Per-service line: backup__ec2 0/8 (0%) 8 failed; six of the eight are marked OWNED by 20261225T113819Z-backup-ec2-4-net-new-causes-startrestorejob-performs.md and are skipped here. The two below are marked neither ALREADY FILED nor OWNED.

Cause 1 — backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected:
  File "check_backup__ec2_deleted_ebs_recovery_point_snapshot_seeding_a_volume_rejected.py", line 195, in run
    assert (snap["State"], snap["VolumeId"]) == ("completed", source_id), (
  AssertionError: the recovery point's snapshot is 'pending' of a volume matching the source
  The preceding assertions passed: the job reached State 'COMPLETED' and its RecoveryPointArn matched arn:<partition>:ec2:<region>::snapshot/snap-<hex>, and the snapshot's VolumeId is the source volume. Expected Snapshot.State 'completed'; observed 'pending'. (The volume and snapshot ids are per-run values; the requirement is the terminal state.)

Cause 2 — backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected:
  File "check_backup__ec2_ec2_deregister_image_of_instance_recovery_point_rejected.py", line 210, in run
    assert _image_state(ec2, managed) == "available", "the backup's image is not available"
  AssertionError: the backup's image is not available
  The preceding assertions passed: the instance ran, CreateImage's own image reached 'available', the backup job ended State 'COMPLETED', and its RecoveryPointArn matched arn:<partition>:ec2:<region>::image/ami-<hex>. Expected Image.State 'available' for that AMI; observed a state other than 'available' (the helper reports 'absent' when DescribeImages does not resolve the id). This check previously failed later, at the DeregisterImage refusal assertion owned by 20261225T113819Z-...; it now stops earlier, at this image-state gate, which that issue does not describe.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com with AWSBackupServiceRolePolicyForBackup and create a backup vault.
3. Cause 1: create a 1 GiB gp3 EC2 volume and wait for it to be available. Call backup StartBackupJob with ResourceArn arn:<partition>:ec2:<region>:<account>:volume/<vol-id>, poll DescribeBackupJob to State 'COMPLETED', parse the snap- id out of RecoveryPointArn, then call ec2 DescribeSnapshots on it. Expect State 'completed' (and the snapshot usable as a CreateVolume SnapshotId); observe State 'pending' that never advances.
4. Cause 2: run an instance from the AL2023 SSM-parameter AMI and wait for it to be running. Call backup StartBackupJob with ResourceArn arn:<partition>:ec2:<region>:<account>:instance/<i-id>, poll DescribeBackupJob to State 'COMPLETED', parse the ami- id out of RecoveryPointArn, then call ec2 DescribeImages on it. Expect State 'available'; observe the image not available (not resolvable or not settled).
5. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup__ec2 section.
