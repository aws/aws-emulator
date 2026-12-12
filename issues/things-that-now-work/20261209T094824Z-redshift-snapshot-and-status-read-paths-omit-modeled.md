Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-iam-roles-and-snapshots
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-iam-roles-and-snapshots redshift-cluster-table-restore-from-snapshot redshift-cluster-settings-credentials-and-power-cycle
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.ActualIncrementalBackupSizeInMegaBytes
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.BackupProgressInMegaBytes
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.CurrentBackupRateInMegaBytesPerSecond
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.ElapsedTimeInSeconds
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.EstimatedSecondsToCompletion
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.TotalBackupSizeInMegaBytes
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.ActualIncrementalBackupSizeInMegaBytes
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.BackupProgressInMegaBytes
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.CurrentBackupRateInMegaBytesPerSecond
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.ElapsedTimeInSeconds
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.EngineFullVersion
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.EstimatedSecondsToCompletion
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.ManualSnapshotRemainingDays
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.RestorableNodeTypes
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.TotalBackupSizeInMegaBytes
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.ActualIncrementalBackupSizeInMegaBytes
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.BackupProgressInMegaBytes
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.CurrentBackupRateInMegaBytesPerSecond
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.ElapsedTimeInSeconds
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.EstimatedSecondsToCompletion
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.ManualSnapshotRemainingDays
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.TotalBackupSizeInMegaBytes
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.ActualIncrementalBackupSizeInMegaBytes
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.BackupProgressInMegaBytes
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.CurrentBackupRateInMegaBytesPerSecond
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.ElapsedTimeInSeconds
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.EstimatedSecondsToCompletion
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.ManualSnapshotRemainingDays
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.TotalBackupSizeInMegaBytes
Issue-Key: redshift|DescribeClusterDbRevisions|2xx->2xx|$.DescribeClusterDbRevisionsResponse.DescribeClusterDbRevisionsResult.ClusterDbRevisions.ClusterDbRevision.CurrentDatabasePatchRevision
Issue-Key: redshift|DescribeTableRestoreStatus|2xx->2xx|$.DescribeTableRestoreStatusResponse.DescribeTableRestoreStatusResult.TableRestoreStatusDetails.TableRestoreStatus.ProgressInMegaBytes
Issue-Key: redshift|DescribeTableRestoreStatus|2xx->2xx|$.DescribeTableRestoreStatusResponse.DescribeTableRestoreStatusResult.TableRestoreStatusDetails.TableRestoreStatus.TotalDataInMegaBytes
Issue-Key: redshift|GetClusterCredentialsWithIAM|2xx->2xx|$.GetClusterCredentialsWithIAMResponse.GetClusterCredentialsWithIAMResult.NextRefreshTime
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.Tags
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# redshift: snapshot and status read paths omit modeled output members and compute ManualSnapshotRemainingDays one day high

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterSnapshots

## Description
Eight net-new causes: the emulator's response projections for the Snapshot, ClusterDbRevision, TableRestoreStatus and GetClusterCredentialsWithIAM shapes leave modeled members unserialized (and in one case serialize a member AWS leaves empty), and the Snapshot retention countdown is computed one day high.

Cause 1 of 8: CreateClusterSnapshot omits the snapshot's backup-progress and engine members. AWS: Smithy redshift CreateClusterSnapshot -> Snapshot (com.amazonaws.redshift#Snapshot), which models TotalBackupSizeInMegaBytes, ActualIncrementalBackupSizeInMegaBytes, BackupProgressInMegaBytes, CurrentBackupRateInMegaBytesPerSecond (all Double), EstimatedSecondsToCompletion, ElapsedTimeInSeconds (Long) and EngineFullVersion (String, "The cluster version of the cluster used to create the snapshot"). AWS populates all of them on a freshly created snapshot: the size/progress counters at their initial values, ElapsedTimeInSeconds 0, EstimatedSecondsToCompletion -1 while the estimate is not yet known, and EngineFullVersion copied from the source cluster. Emulator: every one of those members is absent. Why: a client polling a backup's progress has no counters to poll and no engine version to record; the absence is indistinguishable from a snapshot type that does not report progress. Fix: the Snapshot serializer used by CreateClusterSnapshot must emit these members from snapshot state (counters initialised at creation, EngineFullVersion taken from the source cluster). Traces: redshift-cluster-iam-roles-and-snapshots#task#14.

Cause 2 of 8: DescribeClusterSnapshots omits the same Snapshot members plus RestorableNodeTypes, and reports ManualSnapshotRemainingDays one day high. AWS: Snapshot also models RestorableNodeTypes (RestorableNodeTypeList, "The list of node types that this cluster snapshot is able to restore into") and ManualSnapshotRemainingDays (IntegerOptional, "The number of days until a manual snapshot will pass its retention period"). For a completed snapshot the progress counters equal the backup size, ElapsedTimeInSeconds/EstimatedSecondsToCompletion reflect the finished backup, and RestorableNodeTypes lists the node types the snapshot can restore into. ManualSnapshotRemainingDays is days REMAINING, i.e. the retention period minus the days already elapsed — for a snapshot created today with a 1-day retention AWS reports 0, not 1. Emulator: the progress/engine/RestorableNodeTypes members are absent, and ManualSnapshotRemainingDays is reported as the full ManualSnapshotRetentionPeriod (1 where AWS reports 0). Why: a client that alerts on snapshots about to expire is told it has one more day than it does, and restore planning has no RestorableNodeTypes to consult. Fix: the Snapshot serializer and the ManualSnapshotRemainingDays computation in snapshot state (remaining = retention period minus elapsed days since SnapshotRetentionStartTime, floored at 0). Traces: redshift-cluster-iam-roles-and-snapshots#task#15 (also task#18).

Cause 3 of 8: ModifyClusterSnapshot omits the same Snapshot members and returns ManualSnapshotRemainingDays one day high. AWS: Smithy redshift ModifyClusterSnapshot -> ModifyClusterSnapshotResult.Snapshot; after setting ManualSnapshotRetentionPeriod the response reports the recomputed remaining days (6 for a 7-day retention one day in) plus the full progress/engine members. Emulator: members absent; ManualSnapshotRemainingDays equals the raw new retention period (7). Why/Fix: as cause 2, in ModifyClusterSnapshot's response projection. Traces: redshift-cluster-iam-roles-and-snapshots#task#17.

Cause 4 of 8: DeleteClusterSnapshot omits the same Snapshot members and returns ManualSnapshotRemainingDays one day high. AWS: DeleteClusterSnapshot -> DeleteClusterSnapshotResult.Snapshot, the snapshot as it stood when deleted, with the same members populated. Emulator: members absent; remaining days 7 where AWS reports 6. Why/Fix: as cause 2, in DeleteClusterSnapshot's response projection. Traces: redshift-cluster-iam-roles-and-snapshots#task#20.

Cause 5 of 8: DescribeClusterDbRevisions omits the current database patch revision. AWS: Smithy redshift DescribeClusterDbRevisions -> ClusterDbRevisionsMessage.ClusterDbRevisions. CurrentDatabasePatchRevision is NOT in the on-disk ClusterDbRevision shape — recorded behavior only: AWS serializes a CurrentDatabasePatchRevision element alongside CurrentDatabaseRevision, carrying the cluster's patch revision number. Emulator: the element is absent. Why: a client comparing a cluster's patch level against a target revision has no patch number to compare. Fix: cluster state must carry a patch revision and DescribeClusterDbRevisions must serialize it. Traces: redshift-cluster-iam-roles-and-snapshots#task#12.

Cause 6 of 8: DescribeTableRestoreStatus omits the restore byte counters. AWS: Smithy redshift TableRestoreStatus models ProgressInMegaBytes (LongOptional, "The amount of data restored to the new table so far") and TotalDataInMegaBytes (LongOptional, "The total amount of data to restore"); AWS populates both for a table-restore request. Emulator: both absent. Why: a client cannot show or poll restore progress — there is no numerator and no denominator. Fix: table-restore state must track the two byte counters and DescribeTableRestoreStatus must serialize them. Traces: redshift-cluster-table-restore-from-snapshot#task#9.

Cause 7 of 8: GetClusterCredentialsWithIAM omits NextRefreshTime. AWS: Smithy redshift GetClusterCredentialsWithIAM output models NextRefreshTime (timestamp) alongside Expiration; AWS returns it on every successful call. Emulator: the member is absent. Why: a client that schedules credential refresh off NextRefreshTime has nothing to schedule from and will either refresh blindly or let credentials lapse. Fix: GetClusterCredentialsWithIAM's handler must compute and serialize NextRefreshTime with the issued credential. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#13.

Cause 8 of 8: DeleteClusterSnapshot serializes the snapshot's tags where AWS returns an empty Tags element. AWS: Snapshot.Tags is modeled (TagList), and the recording shows DeleteClusterSnapshotResult.Snapshot.Tags as an empty element for a snapshot being deleted — the tags are gone with the snapshot. Emulator: serializes the live tag list it still holds for the snapshot. Why: a client that treats a non-empty Tags on a delete response as 'the resource still carries these tags' draws the opposite conclusion from AWS's. Fix: DeleteClusterSnapshot's response projection must emit Tags as empty for the deleted snapshot. Traces: redshift-cluster-settings-credentials-and-power-cycle#task#27.

## Evidence
Cause 1 — redshift-cluster-iam-roles-and-snapshots#task#14 (CreateClusterSnapshot), status 200 both sides: Snapshot.TotalBackupSizeInMegaBytes expected '0.0' got None; .BackupProgressInMegaBytes expected '0.0' got None; .CurrentBackupRateInMegaBytesPerSecond expected '0.0' got None; .ElapsedTimeInSeconds expected '0' got None; .EstimatedSecondsToCompletion expected '-1' got None; .ActualIncrementalBackupSizeInMegaBytes expected '0.0' got None; .EngineFullVersion expected a version string, got None.
Cause 2 — same fixture task#15 (DescribeClusterSnapshots), 200: Snapshots.Snapshot.TotalBackupSizeInMegaBytes/.BackupProgressInMegaBytes/.ActualIncrementalBackupSizeInMegaBytes expected '39.0' got None; .CurrentBackupRateInMegaBytesPerSecond expected a value got None; .ElapsedTimeInSeconds expected '1' got None; .EstimatedSecondsToCompletion expected '0' got None; .EngineFullVersion expected a version string got None; .RestorableNodeTypes expected {'NodeType': 'ra3.large'} got None; .ManualSnapshotRemainingDays expected '0', got '1' (cluster also affected: task#18).
Cause 3 — same fixture task#17 (ModifyClusterSnapshot), 200: same seven members missing; .ManualSnapshotRemainingDays expected '6', got '7'.
Cause 4 — same fixture task#20 (DeleteClusterSnapshot), 200: same seven members missing; .ManualSnapshotRemainingDays expected '6', got '7'.
Cause 5 — same fixture task#12 (DescribeClusterDbRevisions), 200: ClusterDbRevisions.ClusterDbRevision.CurrentDatabasePatchRevision expected a revision number, got None.
Cause 6 — redshift-cluster-table-restore-from-snapshot#task#9 (DescribeTableRestoreStatus), 200: TableRestoreStatusDetails.TableRestoreStatus.ProgressInMegaBytes and .TotalDataInMegaBytes both expected present, got None.
Cause 7 — redshift-cluster-settings-credentials-and-power-cycle#task#13 (GetClusterCredentialsWithIAM), 200: GetClusterCredentialsWithIAMResult.NextRefreshTime expected present, got None.
Cause 8 — redshift-cluster-settings-credentials-and-power-cycle#task#27 (DeleteClusterSnapshot), 200: DeleteClusterSnapshotResult.Snapshot.Tags expected an empty element, got a populated Tag list.
The concrete numbers above (39.0 MB, 1/6/7 days, the version string) are that recording's values; the requirements are that the members be present and that ManualSnapshotRemainingDays be retention-minus-elapsed rather than the raw retention period.

## Steps to Reproduce
1. Replay fixture redshift-cluster-iam-roles-and-snapshots. Step task#14 creates a cluster snapshot: the returned Snapshot has none of TotalBackupSizeInMegaBytes, ActualIncrementalBackupSizeInMegaBytes, BackupProgressInMegaBytes, CurrentBackupRateInMegaBytesPerSecond, EstimatedSecondsToCompletion, ElapsedTimeInSeconds, EngineFullVersion.
2. Step task#15 describes the snapshot: the same members are missing, RestorableNodeTypes is missing, and ManualSnapshotRemainingDays equals the full retention period instead of retention minus elapsed days.
3. Steps task#17 (ModifyClusterSnapshot) and task#20 (DeleteClusterSnapshot) reproduce the same two faults.
4. Step task#12 calls DescribeClusterDbRevisions: no CurrentDatabasePatchRevision element.
5. Replay redshift-cluster-table-restore-from-snapshot step task#9 (DescribeTableRestoreStatus): ProgressInMegaBytes and TotalDataInMegaBytes are absent.
6. Replay redshift-cluster-settings-credentials-and-power-cycle step task#13 (GetClusterCredentialsWithIAM): NextRefreshTime is absent.
7. In the same fixture, step task#27 deletes a tagged snapshot: Snapshot.Tags comes back populated where AWS returns it empty.
