// SPDX-License-Identifier: CC0-1.0

//! What a snapshot reports about the BACKUP that produced it, and the shape it
//! can be restored into.
//!
//! The `Snapshot` shape carries a backup's accounting beside the members that
//! identify it: how much data the complete backup is
//! (`TotalBackupSizeInMegaBytes`, "the size of the complete set of backup data
//! that would be used to restore the cluster"), how much of it is an incremental
//! backup (`ActualIncrementalBackupSizeInMegaBytes`), how much has been
//! transferred so far (`BackupProgressInMegaBytes`), at what rate
//! (`CurrentBackupRateInMegaBytesPerSecond`, "returns 0 for a completed
//! backup"), how long the backup has been running or took
//! (`ElapsedTimeInSeconds`) and what remains of it
//! (`EstimatedSecondsToCompletion`, "returns 0 for a completed backup") — see
//! `smithy_query(query="shape", shape="Snapshot")`.
//!
//! Every one of them is DERIVED here, from the snapshot's own status, its
//! creation instant and the copy of the cluster's databases the record holds, so
//! no path that mints or reads a snapshot can report a different accounting for
//! the same record. Nothing is measured that this emulator does not hold: the
//! size is the size of that copy as the SQL engine the data lives in counts it
//! (`ClusterData::bytes`), and the two members the service publishes as `0` for a
//! finished backup are reported as the documentation states.

use super::*;

/// How many bytes one megabyte of reported data volume is.
///
/// Amazon Redshift measures the storage of a provisioned cluster in megabyte
/// disk blocks — the *System tables and views reference*, `STV_BLOCKLIST`, is
/// "the number of 1 MB disk blocks used by each slice, table, or column in a
/// database" — so a volume this service reports in megabytes is counted in
/// blocks of this size.
const BYTES_PER_MEGABYTE: u64 = 1024 * 1024;

/// `Snapshot$EstimatedSecondsToCompletion` while the service has not estimated
/// the backup yet.
///
/// The member's documented value for a backup that is DONE is `0`
/// (`smithy_query(query="doc", shape="Snapshot",
/// member="EstimatedSecondsToCompletion")` — "returns 0 for a completed
/// backup"), so `0` cannot also stand for "no estimate yet"; Amazon Redshift
/// reports this sentinel for a backup it has just begun, which is what lets a
/// client tell the two apart.
pub const ESTIMATE_NOT_YET_KNOWN: i64 = -1;

/// `data_bytes` of data in the megabytes every member of this service that
/// reports a volume is counted in.
///
/// Counted in whole [`BYTES_PER_MEGABYTE`] blocks, rounded UP: a block is
/// occupied from the moment there is anything in it, so data the engine really
/// holds is never reported as no data at all — and a store that holds nothing
/// reports nothing.
///
/// Shared by the snapshot's backup size and the table restore's two counters
/// ([`restored_megabytes`]), so no two reads of this service measure one volume
/// differently.
pub fn data_megabytes(data_bytes: i64) -> i64 {
    let blocks = u64::try_from(data_bytes.max(0))
        .unwrap_or_default()
        .div_ceil(BYTES_PER_MEGABYTE);
    i64::try_from(blocks).unwrap_or(i64::MAX)
}

/// `data_bytes` of backup data in the megabytes the `Snapshot` members report,
/// which are `Double` — the same volume [`data_megabytes`] counts.
pub fn backup_megabytes(data_bytes: i64) -> f64 {
    data_megabytes(data_bytes) as f64
}

/// How long a finished backup took, in the whole seconds
/// `Snapshot$ElapsedTimeInSeconds` is measured in.
///
/// The backup runs for as long as the snapshot is reported `creating`, which is
/// [`PROVISIONING_SPAN`], rounded UP to the second the member is counted in: a
/// backup that ran for part of a second ran, so it reports the second it ran in
/// rather than claiming no time passed.
fn completed_backup_seconds() -> i64 {
    i64::try_from(PROVISIONING_SPAN.as_millis().div_ceil(1_000)).unwrap_or(1)
}

/// The accounting of a backup that is STILL BEING TAKEN, as of `now`.
///
/// Nothing has been transferred to the snapshot yet, so every volume and the
/// transfer rate are zero; the backup has been running since the snapshot's own
/// `SnapshotCreateTime` ("the time (in UTC format) when Amazon Redshift began
/// the snapshot"), which is what `ElapsedTimeInSeconds` counts — zero for the
/// call that begins it; and the service has published no estimate of what is
/// left ([`ESTIMATE_NOT_YET_KNOWN`]).
pub fn backup_in_progress(snapshot: &mut Snapshot, now: ::aws_smithy_types::DateTime) {
    let running_for = snapshot
        .snapshot_create_time
        .map(|began| (now.secs() - began.secs()).max(0))
        .unwrap_or_default();
    snapshot.total_backup_size_in_mega_bytes = Some(0.0);
    snapshot.actual_incremental_backup_size_in_mega_bytes = Some(0.0);
    snapshot.backup_progress_in_mega_bytes = Some(0.0);
    snapshot.current_backup_rate_in_mega_bytes_per_second = Some(0.0);
    snapshot.elapsed_time_in_seconds = Some(running_for);
    snapshot.estimated_seconds_to_completion = Some(ESTIMATE_NOT_YET_KNOWN);
}

/// The accounting of a backup that is DONE, holding `data_bytes` of cluster
/// data.
///
/// The whole backup has been transferred, so what it holds is both the size of
/// the complete set of backup data and the progress against it; a manual
/// snapshot is one whole copy of the cluster's databases, so the incremental
/// size is that same volume. The rate and the estimate are the `0` the two
/// members document for a completed backup, and the elapsed time is how long the
/// backup ran ([`completed_backup_seconds`]).
pub fn backup_complete(snapshot: &mut Snapshot, data_bytes: i64) {
    let volume = backup_megabytes(data_bytes);
    snapshot.total_backup_size_in_mega_bytes = Some(volume);
    snapshot.actual_incremental_backup_size_in_mega_bytes = Some(volume);
    snapshot.backup_progress_in_mega_bytes = Some(volume);
    snapshot.current_backup_rate_in_mega_bytes_per_second = Some(0.0);
    snapshot.elapsed_time_in_seconds = Some(completed_backup_seconds());
    snapshot.estimated_seconds_to_completion = Some(0);
}

/// Recompute the backup accounting of a STORED snapshot holding `data_bytes` of
/// cluster data, as of `now`.
///
/// Which of the two accountings above a record reports follows from its own
/// `Status`: a snapshot Amazon Redshift is still taking ([`STATUS_CREATING`])
/// reports a backup in flight, and a record in any other status reports the
/// finished one. Called by
/// [`ComAmazonawsRedshiftRedshiftserviceversion20121201State::settle`]: the
/// elapsed time of a running backup grows with the clock, and the backup's own
/// completion falls due at an instant that passed whether or not anybody called,
/// so recomputing this on a read shows nothing a later caller could not already
/// have observed.
pub fn refresh_backup_accounting(
    snapshot: &mut Snapshot,
    data_bytes: i64,
    now: ::aws_smithy_types::DateTime,
) {
    if snapshot.status.as_deref() == Some(STATUS_CREATING) {
        backup_in_progress(snapshot, now);
    } else {
        backup_complete(snapshot, data_bytes);
    }
}

/// `Snapshot$EngineFullVersion` — "the cluster version of the cluster used to
/// create the snapshot. For example, 1.0.15503" — of a snapshot whose source
/// cluster ran the engine version `cluster_version`.
///
/// The engine version a cluster runs is a two-part number
/// ([`DEFAULT_CLUSTER_VERSION`]); the FULL version is the BUILD of that version,
/// which this service publishes per version in [`PUBLISHED_ENGINE_BUILDS`] and
/// reports as a `ClusterVersion$Description`. So the snapshot's full version is
/// read off that one catalog rather than being a second number for the same
/// thing, and `None` for a record carrying a version the catalog does not
/// publish — there is no build to report for it.
pub fn snapshot_engine_full_version(cluster_version: Option<&str>) -> Option<String> {
    let cluster_version = cluster_version?;
    engine_build_of(cluster_version).map(str::to_string)
}

/// `Snapshot$RestorableNodeTypes` — "the list of node types that this cluster
/// snapshot is able to restore into".
///
/// A snapshot holds the data of a cluster of ONE shape, and the restore that
/// reads it provisions that shape:
/// `smithy_query(query="doc", shape="RestoreFromClusterSnapshotMessage",
/// member="NodeType")` is "the node type that the restored cluster will be
/// provisioned with" and states the restriction "if you have a DC instance type,
/// you must restore into that same instance type and size". So the node type a
/// snapshot publishes as restorable is the one the snapshot was taken of, and
/// the list carries that one entry; a record that carries no node type at all
/// names no shape to restore into and reports an empty list.
pub fn restorable_node_types(node_type: Option<&str>) -> Vec<String> {
    node_type
        .filter(|node_type| !node_type.is_empty())
        .map(|node_type| vec![node_type.to_string()])
        .unwrap_or_default()
}

/// Recompute every member a snapshot derives from the SHAPE of the cluster it
/// was taken of: the engine build that cluster ran, and the node types the
/// snapshot restores into.
///
/// Both are read off the snapshot's own record, so a record minted by a create, a
/// copy or a final snapshot reports them the same way, and re-running it changes
/// nothing: [`snapshot_of`] applies it when the record is minted and
/// [`ComAmazonawsRedshiftRedshiftserviceversion20121201State::settle`] keeps it
/// in step with the record as it stands.
pub fn refresh_snapshot_shape(snapshot: &mut Snapshot) {
    snapshot.engine_full_version = snapshot_engine_full_version(snapshot.cluster_version.as_deref());
    snapshot.restorable_node_types = Some(restorable_node_types(snapshot.node_type.as_deref()));
}
