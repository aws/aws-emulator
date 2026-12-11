Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.assessment-run-start-rejected-for-absent-result-key
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms.assessment-run-start-rejected-for-absent-result-key|run#51|AssertionError|assert message.startswith("Role '") and message.endswith(
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# dms StartReplicationTaskAssessmentRun: the S3AccessDeniedFault message for an unusable result location is re-worded, so it no longer states the PutObject permission denial AWS states

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartReplicationTaskAssessmentRun

## Description
One net-new root cause.

Cause 1 of 1: the S3AccessDeniedFault refusal message of StartReplicationTaskAssessmentRun does not use AWS's wording. Failing check: dms.assessment-run-start-rejected-for-absent-result-key.

AWS: StartReplicationTaskAssessmentRun probe-writes the assessment results into ResultLocationBucket using ServiceAccessRoleArn before any assessment is selected. When that write cannot be performed — here because ResultKmsKeyArn names a KMS key id the account does not hold, so the SSE-KMS PutObject the service attempts is denied — the request is refused with the modelled error S3AccessDeniedFault (Smithy: StartReplicationTaskAssessmentRun errors include S3AccessDeniedFault, client error, HTTP 400; input members ServiceAccessRoleArn, ResultLocationBucket, ResultEncryptionMode, ResultKmsKeyArn). The message is a fixed sentence wrapped around two values taken from the request: the FIXED text is "Role '" ... "' does not have permission to call PutObject on bucket '" ... "'"; the VARIABLE parts are the request's ServiceAccessRoleArn (the full role ARN, verbatim) and its ResultLocationBucket name. Recorded behavior confirms this sentence and the S3AccessDeniedFault code; the per-run role ARN and bucket name in the recording are values filled into that template, not part of it.

Emulator: the HTTP status and the error code are correct (the check's code assertion passes — S3AccessDeniedFault), but the message is rephrased to "Role '<ServiceAccessRoleArn>' is not authorized to perform PutObject on the bucket '<ResultLocationBucket>'". Two fixed fragments diverge: "is not authorized to perform" instead of "does not have permission to call", and "on the bucket '...'" instead of "on bucket '...'" (no article).

Why: the error code is shared by every result-location refusal of this operation, so clients and operators distinguish the causes by the message text. Code that matches on AWS's sentence — log scrapers, runbooks, retry wrappers that treat a PutObject-permission denial differently from a bucket-missing or KMS denial, and the documented prerequisite checks for assessment reports — does not match the emulator's wording and classifies a correctly-refused request as an unknown failure.

Fix: the message construction for the S3AccessDeniedFault refusal in the StartReplicationTaskAssessmentRun handler's result-location validation (the DMS service crate's start_replication_task_assessment_run op). Emit AWS's fixed sentence and interpolate the request's ServiceAccessRoleArn and ResultLocationBucket into it; leave the code and the 400 status as they are.

Traces: dms.assessment-run-start-rejected-for-absent-result-key. The same check also asserts that the identical request naming a key the role may use, or SSE_S3 with no key, is refused InvalidParameterValueException with "No individual premigration assessments found for the replication task with ARN <task arn>.", and that no run row is recorded; those steps were not reached because the message assertion fails first, so re-replay the whole check after the fix.

## Evidence
Expected (AWS): code S3AccessDeniedFault, HTTP 400, Error.Message = "Role '<request ServiceAccessRoleArn>' does not have permission to call PutObject on bucket '<request ResultLocationBucket>'".

Actual (emulator): code S3AccessDeniedFault, HTTP 400, Error.Message = "Role '<request ServiceAccessRoleArn>' is not authorized to perform PutObject on the bucket '<request ResultLocationBucket>'".

Replay output of dms.assessment-run-start-rejected-for-absent-result-key:
  File "check_dms_assessment_run_start_rejected_for_absent_result_key.py", line 355, in run
    assert message.startswith("Role '") and message.endswith(
  AssertionError: the absent-key refusal does not name the PutObject denial on the bucket: "Role 'arn:aws:iam::000000000000:role/sim2real-dmsasmt-role-fba792bd794c' is not authorized to perform PutObject on the bucket 'sim2real-dmsasmt-da93718ebf52'"

The role ARN and bucket name in that line are this run's generated values filling the template; the divergence is in the fixed fragments "is not authorized to perform" vs "does not have permission to call" and "on the bucket" vs "on bucket".

## Steps to Reproduce
1. Stand up the prerequisites the check builds: the dms-vpc-role, an S3 bucket, a service-access role allowed s3:PutObject on that bucket and kms:GenerateDataKey/Encrypt/Decrypt on any key of the account, a replication subnet group, an available dms.t3.small replication instance, an S3 source and an S3 target endpoint, and a full-load replication task in state 'ready'.
2. Call StartReplicationTaskAssessmentRun with ReplicationTaskArn=<task arn>, ServiceAccessRoleArn=<role arn>, ResultLocationBucket=<bucket>, ResultLocationFolder='assessments', AssessmentRunName=<unique>, ResultEncryptionMode='SSE_KMS', ResultKmsKeyArn='arn:aws:kms:<region>:<account>:key/0000aaaa-11bb-22cc-33dd-444444eeeeee' (a key id the account does not hold).
3. Read Error.Code and Error.Message from the refusal. Code is S3AccessDeniedFault (correct); the message reads "Role '<role arn>' is not authorized to perform PutObject on the bucket '<bucket>'" instead of AWS's "Role '<role arn>' does not have permission to call PutObject on bucket '<bucket>'".
