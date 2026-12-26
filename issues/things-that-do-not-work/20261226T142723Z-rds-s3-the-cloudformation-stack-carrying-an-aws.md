Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 9a71e4a163131caf2f8d7b79f081dbc68998bdb9

# rds__s3: the CloudFormation stack carrying an AWS::RDS::DBInstance with its export role, bucket and KMS key never settles, so StartExportTask's InvalidS3BucketFault for a missing destination bucket is never graded

> _Note: this issue was identified against the code base at commit `9a71e4a163131caf2f8d7b79f081dbc68998bdb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the negative snapshot-export deployment never reaches a verdict. The check deploys a stack holding an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com, a KMS key and an AWS::RDS::DBInstance, then takes a manual snapshot and calls StartExportTask twice. The scenario is killed at the check's budget before the refusal under test is ever issued.

AWS: Smithy (com.amazonaws.rds#StartExportTask) requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault as a client error with httpError 400 and awsQueryError code InvalidS3BucketFault. Against AWS, StartExportTask naming a destination bucket that does not exist (or is not in the caller's Region) is refused synchronously with HTTP 400, error code InvalidS3BucketFault and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text is everything outside <bucket>, and <bucket> is the S3BucketName value taken verbatim from the request. The refused call creates nothing: DescribeExportTasks for that ExportTaskIdentifier returns no task. The identical export pointed at a bucket that does exist is accepted and leaves STARTING without reaching FAILED. Reaching that call also requires the stack to reach CREATE_COMPLETE and the manual snapshot to leave 'creating' for 'available' with a readable DBSnapshotArn.

Emulator: the check is killed with 'the check timed out: its process outlived its 60s budget and was killed' while still inside the stack deployment / snapshot-settling phase, before StartExportTask is ever called. Neither the InvalidS3BucketFault status, code and message, nor the absence of a task after the refusal, nor the acceptance of the positive control is ever observed.

Why: a client cannot provision RDS through CloudFormation and then drive the snapshot-export workflow at all against the emulator — the stack never settles, so every call that depends on the DB instance, its snapshot or its export role is unreachable. A caller that relies on the synchronous InvalidS3BucketFault refusal to detect a mistyped or cross-Region destination bucket gets no answer, and cannot tell a refused export from an accepted one.

Fix: the CloudFormation provisioning path for AWS::RDS::DBInstance (and the RDS state it drives: DB instance availability and CreateDBSnapshot settling to 'available'), so the stack reaches a terminal status; and then the StartExportTask handler's destination-bucket validation, which must refuse an absent bucket with 400 / InvalidS3BucketFault and the sentence above, and must create no export task when it does.

This resembles, but is not covered by, several open issues on the same scenario (for example 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md and 20261226T024045Z-rds-s3-a-cloudformation-stack-holding-an-aws--r2.md); the replay report does not mark this check as owned by any of them, so it is filed with its own replay key.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch).

Expected (AWS): after the stack reaches CREATE_COMPLETE and the manual snapshot reports Status 'available', StartExportTask with S3BucketName set to a bucket that does not exist is refused with HTTP 400, Error.Code 'InvalidS3BucketFault' and Error.Message "The S3 bucket <nonexistent-bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text verbatim; <nonexistent-bucket> is the request's S3BucketName). DescribeExportTasks for that identifier then returns no task, and the identical export against the stack's real bucket is accepted and leaves STARTING without FAILED.

Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed'. The process is killed during stack deployment / snapshot settling; StartExportTask is never reached, so no status, code or message is produced for either arm.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose trust policy names Service export.rds.amazonaws.com with an inline s3 export policy, a KMS key, and an AWS::RDS::DBInstance; wait for CREATE_COMPLETE.
2. Call CreateDBSnapshot on the deployed DB instance and poll DescribeDBSnapshots until Status is 'available'; read DBSnapshotArn.
3. Call StartExportTask with SourceArn=<that snapshot ARN>, IamRoleArn=<stack role>, KmsKeyId=<stack key> and S3BucketName=<a bucket name that was never created>.
4. Call DescribeExportTasks for that ExportTaskIdentifier.
5. Repeat step 3 against the bucket the stack created and poll DescribeExportTasks until Status leaves STARTING.

Observed: steps 1-2 never complete; the check is killed at its budget and step 3 is never reached. Expected: step 3 is refused 400 InvalidS3BucketFault with the message above, step 4 returns no task, and step 5 is accepted and does not reach FAILED.
