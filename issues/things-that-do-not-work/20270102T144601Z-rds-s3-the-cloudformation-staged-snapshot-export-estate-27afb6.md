Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 448efdbd5ab9496eba6175c0ac7fdce8404d3362

# rds__s3: the CloudFormation-staged snapshot-export estate never reaches a terminal state, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never graded

> _Note: this issue was identified against the code base at commit `448efdbd5ab9496eba6175c0ac7fdce8404d3362`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One net-new root cause, grounded in the single rds__s3 failing check the replay marked neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md owns the eight directly-provisioned snapshot-export checks and 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md owns rds-export-task-wrong-bucket-negative; neither carries this check's replay key, so closing them would leave this CloudFormation-staged leg unreplayed. Several open issues describe the same symptom for this same check id (for example 20270102T045922Z-rds-s3-cloudformation-staged-rds-export-workbench-never-converges-the.md, 20270101T233505Z-rds-s3-the-cloudformation-staged-snapshot-export-chain.md and 20270101T074429Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-291bf2.md) but the replay still does not report the check as OWNED by any of them, so it is re-filed here with its replay key attached rather than silently dropped; a fixer should treat those as the same defect.

Cause 1 of 1: the CloudFormation-staged RDS export estate (an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance) plus the manual DB snapshot taken from it never reaches a terminal state, so the StartExportTask call the scenario exists to grade is never issued. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
AWS: recorded behavior only for the convergence part — the recording deploys the stack (DescribeStacks reaching CREATE_COMPLETE), calls CreateDBSnapshot on the deployed instance, and DescribeDBSnapshots reports the snapshot Status 'available' well inside the check's bounded poll, so the scenario reaches its export calls. Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask with required members ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId, output shape ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, ...} and errors InvalidS3BucketFault (awsQueryError InvalidS3BucketFault, HTTP 400), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400); DescribeExportTasks returns ExportTasks and errors ExportTaskNotFoundFault (404). These refusals are answered synchronously on the StartExportTask call itself, not after a wait. For a destination bucket that does not exist the recorded refusal is HTTP 400, Code 'InvalidS3BucketFault', Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the single variable part being the bucket name copied from the request's S3BucketName — and the rejected call creates no export task, so DescribeExportTasks for that identifier finds none. The identical export against the bucket the stack did create is accepted and leaves STARTING without reaching FAILED.
Emulator: the check is reported only as 'the check timed out: its process outlived its 60s budget and was killed'. No StartExportTask response — no status, no error code, no message — is produced at all; the clock is consumed inside the scenario's own bounded setup polls (DescribeStacks for a terminal StackStatus, then DescribeDBSnapshots for Status in {available, failed, error}), which a converging system returns from instead of exhausting. Hypothesis: the stack stays CREATE_IN_PROGRESS and/or the manual snapshot stays 'creating' indefinitely, so neither poll ever satisfies its predicate.
Why: a client that deploys an RDS instance by CloudFormation, snapshots it and exports the snapshot to S3 hangs forever in the documented wait instead of progressing; neither the modeled InvalidS3BucketFault refusal for a missing destination bucket nor the accepted export to a real bucket is observable, so the whole CloudFormation-staged export path is unusable.
Fix: the RDS crate's snapshot/instance state progression behind DescribeDBSnapshots and DescribeDBInstances, and the CloudFormation provisioner's resource-completion signalling for AWS::RDS::DBInstance (plus AWS::S3::Bucket, AWS::IAM::Role, AWS::KMS::Key in the same stack), so the stack and the manual snapshot reach terminal states; and StartExportTask's own validation, which must answer InvalidS3BucketFault synchronously for a destination bucket that does not exist and create no task.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 807/887 checks passed (91.0%); 64 mismatched, 16 errored. rds__s3 scored 125/136 with 11 failures; ten are OWNED by open issues, leaving this one.

Reported failure:
  [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed
Not one assertion in the check was evaluated.

Bounded waits read from the check source (all three are ordinary polls that a converging system returns from):
  _poll_until(DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  _poll_until(DescribeDBSnapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)
  _poll_until(DescribeExportTasks(ExportTaskIdentifier=<good task>)["ExportTasks"][0]["Status"] != "STARTING", timeout_s=1800, interval_s=15)

Expected (AWS): after the stack reaches CREATE_COMPLETE and the manual snapshot reaches Status 'available', StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<the stack's export role>, KmsKeyId=<the stack's key>) is refused with HTTP 400, Code "InvalidS3BucketFault" and Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text as quoted; the bucket name is the request's S3BucketName), DescribeExportTasks(ExportTaskIdentifier=<id>) lists no such task, and the identical export against the stack's own bucket is accepted and does not end FAILED.
Actual (emulator): no status, no error code and no message at all — the process is killed before the setup polls return. Stack names, role names, bucket names, instance, snapshot and task identifiers are per-run values; the 60 s cap is the suite's per-check budget, not an AWS requirement. The requirement is that the stack and the snapshot reach a terminal state at all and that the refusal is synchronous.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template containing an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key granting that role kms:CreateGrant and kms:DescribeKey, and an AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, PubliclyAccessible=false). Poll DescribeStacks once and read StackStatus — AWS reaches CREATE_COMPLETE.
3. CreateDBSnapshot(DBSnapshotIdentifier=<id>, DBInstanceIdentifier=<the deployed instance>), then poll DescribeDBSnapshots(DBSnapshotIdentifier=<id>) and read Status — it must reach 'available'.
4. StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<the snapshot's DBSnapshotArn>, S3BucketName=<a bucket name that does not exist>, IamRoleArn=<the stack's ExportRole ARN>, KmsKeyId=<the stack's key ARN>) — expect HTTP 400, Code InvalidS3BucketFault and Message "The S3 bucket <that name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." synchronously.
5. DescribeExportTasks(ExportTaskIdentifier=<that id>) — no task must exist.
6. Repeat step 4 with S3BucketName set to the bucket the stack created — it must be accepted and leave STARTING without reaching FAILED.
Against the emulator the run is killed at the 60 s per-check cap inside step 2/3, so step 4 is never reached.
