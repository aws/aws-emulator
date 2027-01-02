Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cluster-group-live-automated-backup-delete-rejected rds.log-file-portion-answers-an-unissued-marker-with-no-data rds.rds-max-allocated-storage-echoes-and-refuses-a-threshold-under-ten-percent-above
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.cluster-group-live-automated-backup-delete-rejected|run#14|AssertionError|assert (code, message) == ("InvalidDBClusterGroupAutomatedBackupState", _LIVE_GROUP_MESSAGE), (
Issue-Key: rds.log-file-portion-answers-an-unissued-marker-with-no-data|run#13|AssertionError|assert unissued.get("Marker") is None, (
Issue-Key: rds.rds-max-allocated-storage-echoes-and-refuses-a-threshold-under-ten-percent-above|run#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c10de5e3fecfedd1bf08ad75b036d28d66a20e37

# rds: 3 net-new control-plane causes — DeleteDBClusterGroupAutomatedBackup's live-group refusal is emulator-worded, DownloadDBLogFilePortion echoes a Marker RDS never issued, and CreateDBInstance still accepts MaxAllocatedStorage below the 10% floor

> _Note: this issue was identified against the code base at commit `c10de5e3fecfedd1bf08ad75b036d28d66a20e37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DownloadDBLogFilePortion

## Description
3 net-new root causes in the RDS control plane: one re-worded refusal message, one pagination-token representation defect, one missing input validation. Each has its own failing check.

Cause 1 of 3: DeleteDBClusterGroupAutomatedBackup refuses the automated backup of a still-existing DB cluster group with the emulator's own wording instead of AWS's message.
AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) binds DeleteDBClusterGroupAutomatedBackup to the errors DBClusterGroupAutomatedBackupNotFoundFault (httpError 404, awsQueryError code DBClusterGroupAutomatedBackupNotFound) and InvalidDBClusterGroupAutomatedBackupStateFault (httpError 400, awsQueryError code InvalidDBClusterGroupAutomatedBackupState); its only input member is DBClusterGroupResourceId (required, length 1..64, pattern ^clustergroup-[a-f0-9]+$). Recorded behavior: deleting the automated backup of a cluster group that still exists is refused HTTP 400 InvalidDBClusterGroupAutomatedBackupState with the message, whose text is entirely fixed with no part interpolated from the request, "Aurora can't delete the cluster group automated backup because the cluster group still exists. You can only delete automated backups of deleted cluster groups."
Emulator: the same call is refused with the right code, InvalidDBClusterGroupAutomatedBackupState, but the message "The automated backups are associated with the active DB cluster group <db-cluster-group-identifier> and can't be deleted." — different fixed text, and it interpolates the group identifier, which AWS's message does not carry at all. (The identifier seen in the recording is the request's own group name, a per-run value; the requirement is AWS's fixed sentence.)
Why: a client that keys on the refusal text — idempotent teardown that distinguishes "delete the group first" from "this backup is gone", user-facing mapping of the refusal, log-based alerting — does not match, and a request both AWS and the emulator refuse is reported with incompatible wording.
Fix: the refusal message in the DeleteDBClusterGroupAutomatedBackup handler's live-group validation path.
Traces: rds.cluster-group-live-automated-backup-delete-rejected.

Cause 2 of 3: DownloadDBLogFilePortion echoes back a Marker that RDS never issued instead of omitting Marker from the response.
AWS: Smithy models DownloadDBLogFilePortionMessage.Marker as "The pagination token provided in the previous request or \"0\". If the Marker parameter is specified the response includes only records beyond the marker until the end of the file or up to NumberOfLines.", and the operation is paginated with inputToken Marker / outputToken Marker / pageSize NumberOfLines; the output members are LogFileData, Marker and AdditionalDataPending. The tokens RDS itself issues have the form <digits>:<digits>. Recorded behavior: a Marker value RDS never issued is answered 200 with no log data, NO Marker member in the response and AdditionalDataPending=false; the markers RDS did issue keep resuming the same file line by line, and a later whole-file read still begins with the earlier lines.
Emulator: the same call is answered with the request's own opaque string echoed back in the output Marker member (the recording shows the response carrying the unissued token the client sent). The response therefore advertises a position that does not exist in the file.
Why: a client paginating a log file treats output Marker as the cursor for the next page. Echoing an arbitrary input token back makes the loop non-terminating or makes a caller believe a bogus cursor is a valid resume point, instead of AWS's contract where an unrecognised marker ends the read with no Marker and nothing pending.
Fix: the Marker handling of the DownloadDBLogFilePortion handler/serializer — a marker the emulator did not mint must produce empty LogFileData, AdditionalDataPending=false and no Marker member, never an echo of the input.
Traces: rds.log-file-portion-answers-an-unissued-marker-with-no-data.

Cause 3 of 3: CreateDBInstance accepts a storage-autoscaling threshold below the documented 10% floor.
AWS: MaxAllocatedStorage is the upper limit RDS can autoscale storage to; the Smithy member documents the setting and points at the storage-autoscaling user guide, so the floor itself is AWS-documented/recorded behavior — the maximum storage threshold must be at least 10 percent above AllocatedStorage. A value under that is refused with error code InvalidParameterCombination and the message, whose text is fixed with no variable part, "The maximum allocated storage must be increased by at least 10 percent.", and the refused create leaves no DB instance behind (DescribeDBInstances answers DBInstanceNotFound for the identifier).
Emulator: CreateDBInstance with AllocatedStorage=20 and MaxAllocatedStorage=21 (105% of the allocation) is ACCEPTED, returns 200 and creates the instance; no validation of the threshold against the allocation is performed. NOTE: the resolved issue 20261111T084329Z-rds-four-control-plane-validation-and-representation-divergences.md claimed this exact rule as its Cause 2, and the check still fails on the identical assertion, so the validation is still absent in this checkout.
Why: the emulator is over-permissive on a documented input constraint — a template or script that AWS rejects at create time provisions an instance here whose autoscaling ceiling AWS would never allow, which is the exact inversion a fidelity emulator must not have.
Fix: input validation in the CreateDBInstance handler (and the same rule on ModifyDBInstance), comparing MaxAllocatedStorage against AllocatedStorage before the instance record is created, raising InvalidParameterCombination with AWS's fixed message.
Traces: rds.rds-max-allocated-storage-echoes-and-refuses-a-threshold-under-ten-percent-above.

## Evidence
Cause 1 — rds.cluster-group-live-automated-backup-delete-rejected:
  Expected (AWS): (Error.Code, Error.Message) == ('InvalidDBClusterGroupAutomatedBackupState', "Aurora can't delete the cluster group automated backup because the cluster group still exists. You can only delete automated backups of deleted cluster groups.")
  Actual (emulator): AssertionError: deleting a live group's backup answered 'InvalidDBClusterGroupAutomatedBackupState': "The automated backups are associated with the active DB cluster group sim2real-behav-cglive-8959a8780aca and can't be deleted."
  The code and status are right; only the message diverges. 'sim2real-behav-cglive-8959a8780aca' is the run's own group identifier (a per-run value), and AWS's message interpolates nothing at all.

Cause 2 — rds.log-file-portion-answers-an-unissued-marker-with-no-data:
  Expected (AWS): DownloadDBLogFilePortion(Marker=<a token RDS never issued>, NumberOfLines=1) -> LogFileData == '', no 'Marker' member in the response, AdditionalDataPending == False.
  Actual (emulator): AssertionError: a Marker RDS never issued was answered with a Marker: 'sim2real-never-issued' — i.e. the response echoed the client's own input token ('sim2real-never-issued' is the check's literal probe value, not part of the requirement).

Cause 3 — rds.rds-max-allocated-storage-echoes-and-refuses-a-threshold-under-ten-percent-above:
  Expected (AWS): ClientError InvalidParameterCombination, message 'The maximum allocated storage must be increased by at least 10 percent.', and DescribeDBInstances answering not-found for the refused identifier.
  Actual (emulator): AssertionError: CreateDBInstance accepted MaxAllocatedStorage=21 with AllocatedStorage=20; the threshold must be at least 10% more. (the call returned 200 and created the instance)

## Steps to Reproduce
Cause 1 (rds.cluster-group-live-automated-backup-delete-rejected): CreateDBClusterGroup(DBClusterGroupIdentifier=<name>, Engine='aurora-mysql'); poll DescribeDBClusterGroups until Status='available' and DescribeDBClusterGroupAutomatedBackups(DBClusterGroupResourceId=<resource id>) shows one backup with Status='active'; call DeleteDBClusterGroupAutomatedBackup(DBClusterGroupResourceId=<that resource id>) while the group still exists and read Error.Code and Error.Message.

Cause 2 (rds.log-file-portion-answers-an-unissued-marker-with-no-data): create a small mysql db.t3.micro instance and wait for 'available'; DescribeDBLogFiles and pick the largest log file with Size>0; DownloadDBLogFilePortion(Marker='0', NumberOfLines=1) to get a real issued marker; then call DownloadDBLogFilePortion(LogFileName=<same file>, Marker='sim2real-never-issued', NumberOfLines=1) and inspect LogFileData, Marker and AdditionalDataPending in the response.

Cause 3 (rds.rds-max-allocated-storage-echoes-and-refuses-a-threshold-under-ten-percent-above): CreateDBInstance(Engine='postgres', DBInstanceClass='db.t3.micro', StorageType='gp2', AllocatedStorage=20, MaxAllocatedStorage=21, DBSubnetGroupName=<a subnet group>, MasterUsername/MasterUserPassword set) and observe it succeeds instead of being refused InvalidParameterCombination; then DescribeDBInstances for the identifier and observe an instance exists.
