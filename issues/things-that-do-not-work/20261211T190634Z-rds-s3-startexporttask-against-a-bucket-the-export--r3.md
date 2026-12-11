Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.rds-export-task-wrong-bucket-negative
Issue-Key: rds__s3.rds-export-task-wrong-bucket-negative|_start_export_task_expect_error#11|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 97b096633b9e8a7c0d0d59370e995c71f6699a50

# rds__s3: StartExportTask against a bucket the export role has no grant on still reaches no verdict — the provision-snapshot-then-export chain never settles, so the IamRoleMissingPermissions refusal and the authorized-bucket control are both unobserved

> _Note: this issue was identified against the code base at commit `97b096633b9e8a7c0d0d59370e995c71f6699a50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
This issue carries 1 root cause.

Why this is not already covered: the replay marked this check neither ALREADY FILED nor OWNED by any open issue. Open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries the eight OTHER export checks of this family and explicitly notes it does not carry this one, so it would close without this check ever being replayed. Resolved issue 20261205T200624Z-rds-s3-startexporttask-against-a-bucket-the-export--r2.md carried exactly this check id and claimed the IamRoleMissingPermissions refusal had been made observable; because it is resolved it no longer owns the check, and the check still produces no verdict at all. This is a convergence failure (NO response is produced), not a refusal of a call the recording succeeded on, so it is reported as the live defect it is rather than as a reopened refusal.

Cause 1 of 1: the provision-snapshot-then-export sequence never reaches a state the caller can read inside the per-check budget, so NEITHER StartExportTask's modeled IamRoleMissingPermissions refusal for a bucket the export role has no grant on NOR the acceptance of the same role against the bucket it IS granted is ever produced. Failing check id for this cause: rds__s3.rds-export-task-wrong-bucket-negative.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask with required input ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId; output ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, ...} where ExportTask.Status is documented as one of CANCELED | CANCELING | COMPLETE | FAILED | IN_PROGRESS | STARTING; and errors including IamRoleMissingPermissionsFault (errorKind client, httpError 400, awsQueryError code IamRoleMissingPermissions, doc "The IAM role requires additional permissions to export to an Amazon S3 bucket."), IamRoleNotFoundFault (404, IamRoleNotFound), InvalidS3BucketFault (400), KMSKeyNotAccessibleFault (400), DBSnapshotNotFoundFault (404, DBSnapshotNotFound), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400). DescribeExportTasks returns ExportTasks and errors ExportTaskNotFoundFault (404). Every one of those refusals is answered on the StartExportTask call itself, not after a wait. Recorded behavior for this scenario: with an export role whose S3 statement is scoped by resource ARN to bucket A only, StartExportTask targeting an existing bucket B is refused synchronously with HTTP 400, Code "IamRoleMissingPermissions" and Message "The IAM role <IamRoleArn> isn't authorized to call s3:GetBucketLocation on the S3 bucket <S3BucketName>." — the fixed text is "The IAM role ", " isn't authorized to call s3:GetBucketLocation on the S3 bucket " and the terminating "."; the two variable parts are the IamRoleArn and the S3BucketName taken verbatim from the request (RDS probes s3:GetBucketLocation first, so that is the action named). No object is written under <ExportTaskIdentifier>/ in bucket B. The same role/snapshot/key targeting bucket A is accepted with Status in (STARTING, IN_PROGRESS, COMPLETE) and an independent DescribeExportTasks(ExportTaskIdentifier=...) reports the same. The surrounding reads are recorded behavior: DescribeDBInstances reports DBInstanceStatus 'available' and DescribeDBSnapshots reports Status 'available' on the caller's FIRST probe after creation, so no sleep is needed to reach the export call.

Emulator: the check ends with "Check timed out after 60.0s" and NOT ONE assertion is evaluated — no HTTP status, no error code, no message and no export-task Status is produced for either leg. The budget is consumed inside the check's own pre-export terminal-state waits: _wait_db_instance_available polls DescribeDBInstances for DBInstanceStatus == 'available' with interval_s=20.0, then _wait_snapshot_available polls DescribeDBSnapshots for Status == 'available' with interval_s=15.0; only then is StartExportTask called at all. Hypothesis: at least one of those two statuses is not already terminal on the first read, so a single sleep is enough to exhaust the cap and the StartExportTask legs are never entered.

Why: a client relying on AWS's behavior learns that its export role is mis-scoped the moment it calls StartExportTask, by an IamRoleMissingPermissions refusal that names the action and the bucket, and otherwise gets an accepted task it can poll. Against the emulator it gets neither: the call hangs in a provisioning poll, so it cannot distinguish "the role lacks s3:GetBucketLocation on this bucket" from "the snapshot is still being created" from "the export was accepted", and nothing proves the refused export leaves the unauthorized bucket empty.

Fix: the RDS crate's DB-instance and DB-snapshot lifecycle state behind DescribeDBInstances/DescribeDBSnapshots (they must report 'available' on the first read after creation rather than only after a later transition), plus StartExportTask's own handler validation, which must evaluate the supplied IamRoleArn's grant on the requested S3BucketName and answer the modeled IamRoleMissingPermissionsFault synchronously with AWS's wording, and must make an accepted task readable through DescribeExportTasks with a Status drawn from the modeled set.

Traces: rds__s3.rds-export-task-wrong-bucket-negative (killed at the 60 s per-check cap before its first assertion).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 3080/3434 checks passed (89.7%); 289 mismatched, 65 errored. Under service heading `rds__s3` this check is the only failure the report marked neither ALREADY FILED nor OWNED by an open issue.

[mismatch] rds__s3.rds-export-task-wrong-bucket-negative
  Error: Check timed out after 60.0s

Check intent (from the replayed check's own docstring): "StartExportTask with a role granted only bucket A, targeting existing bucket B, fails with IamRoleMissingPermissions naming s3:GetBucketLocation on B and writes nothing there, while the same role targeting bucket A is accepted and described as started."

Blocking waits read from the check source, all of them BEFORE StartExportTask is reached:
  _create_snapshot(): CreateDBInstance(DBInstanceClass='db.t3.micro', ...) -> _wait_db_instance_available(rds, instance_id, timeout_s=2400.0, interval_s=20.0), which loops on DescribeDBInstances(...)['DBInstances'][0]['DBInstanceStatus'] == 'available'
  then CreateDBSnapshot -> _wait_snapshot_available(rds, snapshot_id, timeout_s=1800.0, interval_s=15.0), which loops on DescribeDBSnapshots(...)['DBSnapshots'][0]['Status'] == 'available'

Expected (AWS):
  StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<bucket B, which exists but the role has no grant on>, IamRoleArn=<role scoped to bucket A>, KmsKeyId=<valid key>)
    -> HTTP 400, Error.Code "IamRoleMissingPermissions",
       Error.Message "The IAM role <that role ARN> isn't authorized to call s3:GetBucketLocation on the S3 bucket <that bucket name>."
    -> ListObjectsV2(Bucket=<bucket B>, Prefix="<ExportTaskIdentifier>/") returns no objects
  StartExportTask(..., S3BucketName=<bucket A>, same role/key)
    -> accepted, ExportTask.Status in ("STARTING", "IN_PROGRESS", "COMPLETE")
    -> DescribeExportTasks(ExportTaskIdentifier=<that id>)['ExportTasks'][0]['Status'] in the same set

Actual (emulator): no verdict at all — the run is killed at the 60 s per-check cap while still polling DescribeDBInstances/DescribeDBSnapshots for 'available', so no status, no error code, no message and no export-task Status was observed for either leg. Instance, snapshot, bucket, role, key and task identifiers are per-run values and are not part of the requirement; the message template and the status/code are.

Related issues that do NOT carry this check's replay key: open 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md (the other eight export checks, same root shape), open 20261210T145854Z-rds-s3-2-causes-a-snapshot-export-task.md, resolved 20261205T200624Z-rds-s3-startexporttask-against-a-bucket-the-export--r2.md (claimed this exact check).

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, then replay simparity-behavioral-aws-v1 and re-run rds__s3.rds-export-task-wrong-bucket-negative.
2. Isolate the stalled pre-export state: create a DB subnet group over the run's subnets, CreateDBInstance(DBInstanceClass='db.t3.micro', ...), then call DescribeDBInstances ONCE and read DBInstanceStatus — AWS's recording has it 'available' on that first read, with no sleep.
3. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read Status — it must be 'available' on that first read.
4. CreateKey in KMS (KeyUsage=ENCRYPT_DECRYPT, KeySpec=SYMMETRIC_DEFAULT). Create two S3 buckets A and B. CreateRole trusted by export.rds.amazonaws.com with its S3 statement scoped by resource ARN to bucket A only, plus the KMS grant actions.
5. Call StartExportTask with S3BucketName = bucket B (the ungranted one). Expect HTTP 400 with Code IamRoleMissingPermissions and Message "The IAM role <role ARN> isn't authorized to call s3:GetBucketLocation on the S3 bucket <bucket B>." synchronously on that call, and ListObjectsV2 on bucket B under "<ExportTaskIdentifier>/" empty.
6. Call StartExportTask with S3BucketName = bucket A: it must be accepted with Status in (STARTING, IN_PROGRESS, COMPLETE), and DescribeExportTasks on that identifier must report the same.
7. Against the emulator the run is killed at the 60 s per-check cap before step 5 resolves, so none of these is observable. The check must pass before this issue is closed.
