// SPDX-License-Identifier: CC0-1.0

//! The account's ENHANCED snapshots, and the operations performed on them.
//!
//! An enhanced snapshot is a resource of the ACCOUNT rather than of one application —
//! "Snapshots are not scoped to an application, so you can delete a snapshot independently
//! of the application that it was created from" (`DeleteSnapshot`'s doc) — so it is held
//! here, in a map of its own beside [`super::Application`], and not on the application it
//! was taken from the way a legacy [`super::Snapshot`] is.
//!
//! `CreateSnapshot` and `ImportSnapshot` write a [`EnhancedSnapshot`]; `DescribeSnapshot`
//! and `ListSnapshots` report it; `ExportSnapshot` and `DeleteSnapshot` add an operation to
//! it; `DescribeSnapshotOperation` and `ListSnapshotOperations` report those operations. The
//! projections every one of those readers needs ([`EnhancedSnapshot::details`],
//! [`EnhancedSnapshot::info`], [`SnapshotOperationRecord::details`],
//! [`SnapshotOperationRecord::info`]) live here, so no handler re-derives one.
//!
//! Each of those four writing operations is ASYNCHRONOUS: it answers while its operation is
//! `IN_PROGRESS` and the clock owes the rest — the snapshot becoming `READY`, the snapshot
//! being removed, the exported prefix being written. The span is the one this crate already
//! settles every transition at ([`super::TRANSITION_DELAY`]), and
//! [`EnhancedSnapshot::settle`] materialises the change at the instant it was OWED, so a
//! reporting operation reports it without the read being what caused it.

use std::collections::BTreeMap;
use std::time::Instant;

use ::aws_smithy_types::DateTime;

use super::{
    SNAPSHOT_CREATING, SNAPSHOT_OPERATION_SYSTEM_CREATE, SNAPSHOT_READY, TRANSITION_DELAY,
};
use crate::ops::types::{
    ApplicationOperationDescription, EncryptionConfigurationDescription, S3PrefixLocation,
    SnapshotEncryptionConfiguration, SnapshotInfo, SnapshotInfoDetails,
    SnapshotOperationInfo, SnapshotOperationInfoDetails, SnapshotOperationLocationDescription,
    SnapshotOperationS3PrefixLocation, SnapshotSourceDescription, SourceApplicationDescription,
};

/// The `SnapshotStatus` values an enhanced snapshot takes beyond the two a legacy snapshot
/// drives ([`SNAPSHOT_CREATING`], [`SNAPSHOT_READY`]), spelled as the model's
/// `SnapshotStatus` enum does (`smithy_query(query="shape",shape="SnapshotStatus")`).
pub const SNAPSHOT_DELETING: &str = "DELETING";
pub const SNAPSHOT_FAILED: &str = "FAILED";

/// `SnapshotOperationStatus` values, from the model's enum of that name.
pub const SNAPSHOT_OPERATION_IN_PROGRESS: &str = "IN_PROGRESS";
pub const SNAPSHOT_OPERATION_SUCCESSFUL: &str = "SUCCESSFUL";

/// `SnapshotOperation` values, from the model's enum of that name: the API operation that
/// was performed on the snapshot, spelled as the operation is.
pub const SNAPSHOT_OPERATION_CREATE: &str = "CreateSnapshot";
pub const SNAPSHOT_OPERATION_DELETE: &str = "DeleteSnapshot";
pub const SNAPSHOT_OPERATION_IMPORT: &str = "ImportSnapshot";
pub const SNAPSHOT_OPERATION_EXPORT: &str = "ExportSnapshot";

/// The `SnapshotInitiator` of a snapshot a CALLER asked for: "`USER` indicates a snapshot
/// that you created or imported" (`SnapshotInfo$SnapshotInitiator`). Its counterpart,
/// `SYSTEM`, marks a snapshot the service took on its own
/// ([`super::SNAPSHOT_INITIATOR_SYSTEM`]).
pub const SNAPSHOT_INITIATOR_USER: &str = "USER";

/// The only `SnapshotFormat` the model declares
/// (`smithy_query(query="shape",shape="SnapshotFormat")`), and so the format of every
/// snapshot this service holds.
pub const SNAPSHOT_FORMAT_CANONICAL: &str = "CANONICAL";

/// The only `StorageLocationType` the model declares: "The only supported value is `S3`"
/// (`ExportDestinationConfiguration$DestinationType`).
pub const STORAGE_LOCATION_S3: &str = "S3";

/// The `KeyType` snapshot data is encrypted under when the caller named no key of their own:
/// "If you don't specify this parameter, Managed Service for Apache Flink uses a key of type
/// `AWS_OWNED_KEY`" (`ExportDestinationConfiguration$DestinationEncryptionConfiguration`).
pub const AWS_OWNED_KEY: &str = "AWS_OWNED_KEY";

/// The name prefix no caller may create or import a snapshot under: "Names that begin with
/// SYSTEMSNAPSHOT are reserved" (`CreateSnapshotRequest$SnapshotName`).
pub const RESERVED_SNAPSHOT_NAME_PREFIX: &str = "SYSTEMSNAPSHOT";

/// Whether `name` is in the name space this service reserves for its own snapshots.
///
/// What is reserved is the PREFIX, not one spelling of it: a name beginning with those
/// letters in any case is in that space, so the comparison ignores case and only the first
/// [`RESERVED_SNAPSHOT_NAME_PREFIX`] characters decide. One rule for every operation that
/// mints a snapshot under a name the caller chose, so a create and an import cannot judge
/// the same name differently.
pub fn names_reserved_snapshot_prefix(name: &str) -> bool {
    name.get(..RESERVED_SNAPSHOT_NAME_PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(RESERVED_SNAPSHOT_NAME_PREFIX))
}

/// The object a savepoint's metadata is held in, inside the prefix that savepoint occupies.
///
/// Apache Flink writes a savepoint as a directory whose `_metadata` object holds the
/// savepoint's own record of the state it points at, which is what makes a prefix a
/// savepoint at all: an import reads it ([`savepoint_source_refusal`]) and an export writes
/// it ([`exported_savepoint_metadata_key`]).
pub const SAVEPOINT_METADATA_OBJECT: &str = "_metadata";

/// The segment the exported snapshot DATA is written under, inside the prefix one export
/// wrote ([`exported_savepoint_prefix`]).
const EXPORTED_DATA_SEGMENT: &str = "data/";

/// The full key prefix an export writes its snapshot data under: "This value includes the
/// unique prefix that Managed Service for Apache Flink appends to `KeyPrefix`"
/// (`SnapshotOperationS3PrefixLocation$ExportedPrefix`).
///
/// The unique part is the id of the operation that wrote the data, appended to the key
/// prefix the request named exactly as given — nothing is inserted between them, so a prefix
/// that already ends in a separator does not gain a second one — and the data itself sits in
/// the [`EXPORTED_DATA_SEGMENT`] directory under it. One function composes it, so the prefix
/// a reader is given and the key the export writes cannot disagree.
pub fn exported_savepoint_prefix(key_prefix: &str, operation_id: &str) -> String {
    format!("{key_prefix}{operation_id}/{EXPORTED_DATA_SEGMENT}")
}

/// The key of the savepoint metadata one export writes: the [`SAVEPOINT_METADATA_OBJECT`] of
/// the prefix that export wrote under.
pub fn exported_savepoint_metadata_key(key_prefix: &str, operation_id: &str) -> String {
    format!(
        "{}{SAVEPOINT_METADATA_OBJECT}",
        exported_savepoint_prefix(key_prefix, operation_id)
    )
}

/// The key the savepoint metadata of the prefix `key_prefix` names is held under.
///
/// The metadata object sits INSIDE the directory the prefix names, so a prefix that does not
/// already end in the separator is read as naming that directory and the separator is
/// supplied — which is how a client that names its savepoint directory with or without a
/// trailing separator reaches the same object.
pub fn savepoint_metadata_key(key_prefix: &str) -> String {
    if key_prefix.is_empty() || key_prefix.ends_with('/') {
        format!("{key_prefix}{SAVEPOINT_METADATA_OBJECT}")
    } else {
        format!("{key_prefix}/{SAVEPOINT_METADATA_OBJECT}")
    }
}

/// The `RuntimeEnvironment` generation an application has to run to take enhanced snapshots:
/// "To use `ENHANCED_SNAPSHOTS`, the application must use Apache Flink version 1.20 or
/// later" (`ApplicationSnapshotConfiguration$SnapshotMode`).
pub const MIN_ENHANCED_SNAPSHOT_GENERATION: (u32, u32) = (1, 20);

/// The `SnapshotMode` an application whose snapshots are enhanced ones runs under, from the
/// model's `SnapshotMode` enum.
pub const ENHANCED_SNAPSHOTS_MODE: &str = "ENHANCED_SNAPSHOTS";

/// The ceiling on how many enhanced snapshots this store holds. Same reasoning as
/// [`super::MAX_APPLICATIONS`]: a snapshot is held for the life of the process and only a
/// caller adds one, so the count needs a maximum — and `CreateSnapshot` and `ImportSnapshot`
/// both declare the modelled `LimitExceededException` (HTTP 400) for a caller that reaches
/// it, so the refusal is the service's own rather than a trim a reader could not explain.
pub const MAX_ENHANCED_SNAPSHOTS: usize = 1_000;

/// The ceiling on how many operation records one snapshot retains, trimmed oldest-first.
/// Same reasoning as [`super::MAX_OPERATIONS_PER_APPLICATION`]: the log is one no caller can
/// drain, and no snapshot operation declares a quota error for reading it, so losing the
/// oldest COMPLETED record is not a refusal a real client would see.
pub const MAX_OPERATIONS_PER_SNAPSHOT: usize = 200;

/// The type of resource an enhanced snapshot's ARN names, the `snapshot` of
/// `snapshot/<name>`.
const SNAPSHOT_RESOURCE_TYPE: &str = "snapshot";

/// The ARN of an enhanced snapshot: `arn:aws:kinesisanalytics:<region>:<account>:snapshot/<name>`.
///
/// The name alone identifies the resource — "The name must be unique among the snapshots in
/// your account and Region" (`CreateSnapshotRequest$SnapshotName`) — so the ARN names the
/// snapshot directly rather than through the application it was taken from, which it is not
/// scoped to. `kinesisanalytics` is this service's `arnNamespace`
/// (`smithy_query(query="service_info")`) and the account segment is the emulator's
/// canonical one, both of which [`super::application_arn`] already mints an application's ARN
/// from.
pub fn snapshot_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("{SNAPSHOT_RESOURCE_TYPE}/{name}"),
    )
}

/// Whether an application on `runtime` can run its snapshots as ENHANCED ones: a Managed
/// Service for Apache Flink application ([`super::is_flink_runtime`]) on Apache Flink 1.20 or
/// later ([`MIN_ENHANCED_SNAPSHOT_GENERATION`]).
///
/// The generation is read off the `RuntimeEnvironment` value itself
/// ([`super::runtime_generation`]), so a generation the enum gains later is judged by the
/// same rule rather than needing an entry here.
pub fn runtime_takes_enhanced_snapshots(runtime: &str) -> bool {
    super::is_flink_runtime(runtime)
        && super::runtime_generation(runtime)
            .is_some_and(|generation| generation >= MIN_ENHANCED_SNAPSHOT_GENERATION)
}

/// The `SnapshotMode` a stored application's snapshots are taken under: the one its
/// configuration description carries, else the one an application that selected none runs
/// under ([`super::DEFAULT_SNAPSHOT_MODE`]).
///
/// Read off the STORED description, so what decides is the mode the application runs under
/// rather than a value a request carried.
pub fn application_snapshot_mode(application: &super::Application) -> String {
    application
        .configuration
        .as_ref()
        .and_then(|configuration| {
            configuration
                .application_snapshot_configuration_description
                .as_ref()
        })
        .and_then(|snapshots| snapshots.snapshot_mode.clone())
        .unwrap_or_else(|| super::DEFAULT_SNAPSHOT_MODE.to_string())
}

/// Whether a stored application takes ENHANCED snapshots: the mode its configuration
/// describes is the enhanced one.
pub fn application_takes_enhanced_snapshots(application: &super::Application) -> bool {
    application_snapshot_mode(application) == ENHANCED_SNAPSHOTS_MODE
}

/// How this service words a request refused because the application's runtime does not run
/// enhanced snapshots: the runtime, read off the stored application or taken from the request
/// that would put the application on it, and the version the mode needs.
pub fn enhanced_snapshots_unsupported_message(runtime: &str) -> String {
    let (major, minor) = MIN_ENHANCED_SNAPSHOT_GENERATION;
    format!(
        "{ENHANCED_SNAPSHOTS_MODE} is not supported for applications with runtime environment \
         {runtime}. The application must use Apache Flink version {major}.{minor} or later."
    )
}

/// How this service words a snapshot operation refused because the application does not run
/// its snapshots as enhanced ones: the application the request named and the mode the
/// operation needs it to be in.
pub fn enhanced_snapshots_not_configured_message(application: &str) -> String {
    format!(
        "Application {application} does not use the {ENHANCED_SNAPSHOTS_MODE} snapshot mode. \
         Update the application to that snapshot mode and try again."
    )
}

/// How this service words a snapshot-mode update that would take an application BACK to the
/// legacy mode: "You can't use `UpdateApplication` to change the snapshot mode back to
/// `APPLICATION_SNAPSHOTS_LEGACY`" (`ApplicationSnapshotConfigurationUpdate$SnapshotModeUpdate`).
pub fn snapshot_mode_not_reversible_message(application: &str) -> String {
    format!(
        "Application {application} cannot be updated from {ENHANCED_SNAPSHOTS_MODE} to {}. Use \
         RollbackApplication instead.",
        super::DEFAULT_SNAPSHOT_MODE
    )
}

/// An enhanced snapshot this account holds no record of, for the operations that read or act
/// on the SNAPSHOT itself by name (`DescribeSnapshot`, `DeleteSnapshot`, `ExportSnapshot`).
///
/// The snapshot surface states the account the name was resolved in — a snapshot's "name must
/// be unique among the snapshots in your account and Region"
/// (`CreateSnapshotRequest$SnapshotName`), so the account IS the scope the lookup missed in —
/// and the sentence stops at that clause rather than closing with a period. The
/// snapshot-OPERATION surface words the same absence the shorter way
/// ([`missing_snapshot_for_operation_message`]), which is why the two are separate sentences
/// here rather than one.
pub fn missing_enhanced_snapshot_message(snapshot: &str) -> String {
    format!(
        "Snapshot '{snapshot}' does not exist for account '{}'",
        ::engine::emulator_account_id()
    )
}

/// The same absence as [`missing_enhanced_snapshot_message`], worded as the
/// snapshot-OPERATION surface words it: the snapshot the request named, quoted, and the fact
/// that it does not exist, as a sentence ending in a period and naming no account.
///
/// `DescribeSnapshotOperation` and `ListSnapshotOperations` resolve an operation WITHIN a
/// snapshot, so the snapshot is the enclosing scope of the lookup rather than the resource
/// being addressed, and the refusal states only that it is absent — the sentence shape
/// [`super::missing_application_message`] uses for an application.
pub fn missing_snapshot_for_operation_message(snapshot: &str) -> String {
    format!("Snapshot '{snapshot}' does not exist.")
}

/// How this service words a name this account already holds an enhanced snapshot under, for
/// the operation that IMPORTS one: "You can't reuse the name of an existing
/// snapshot, including a snapshot in the FAILED status, until you delete that snapshot"
/// (`CreateSnapshotRequest$SnapshotName`).
/// The sentence states the name the request asked for and the account the collision was
/// resolved in — the scope a snapshot that is not scoped to an application is unique within —
/// and nothing else: both values are single-quoted, so tooling that parses the name out of the
/// refusal finds it, and the sentence closes at the account with a period rather than
/// continuing into remediation this surface does not emit. The surface that TAKES a snapshot
/// words the same collision its own way ([`created_snapshot_name_in_use_message`]).
pub fn existing_enhanced_snapshot_message(snapshot: &str) -> String {
    format!(
        "A snapshot named '{snapshot}' already exists in account '{}'.",
        ::engine::emulator_account_id()
    )
}

/// How the operation that TAKES a snapshot of a running application words the same collision:
/// the name the request asked for and the account it was resolved in, both UNQUOTED, followed
/// by the remediation sentence that surface closes with.
///
/// "You can't reuse the name of an existing snapshot, including a snapshot in the FAILED
/// status, until you delete that snapshot" (`CreateSnapshotRequest$SnapshotName`): the
/// create surface states that remedy in the refusal itself, where the IMPORT surface
/// ([`existing_enhanced_snapshot_message`]) states the collision alone — so each operation
/// keeps the sentence AWS words it with rather than one sentence answering both.
pub fn created_snapshot_name_in_use_message(snapshot: &str) -> String {
    format!(
        "Snapshot with name {snapshot} already exists under account {}. Delete the existing \
         snapshot before reusing the name.",
        ::engine::emulator_account_id()
    )
}

/// How this service words a lookup miss on one OPERATION of an enhanced snapshot: the id the
/// caller asked for and the snapshot it was looked for in, in the sentence shape
/// [`super::missing_application_version_message`] uses for one version of an application.
pub fn missing_snapshot_operation_message(operation_id: &str, snapshot: &str) -> String {
    format!("Snapshot operation '{operation_id}' does not exist for snapshot {snapshot}.")
}

/// How this service words a name whose prefix the service reserves for its own snapshots: the
/// reserved prefix, the operation the request made, and what to do about it.
///
/// The rejected NAME is not part of it — the refusal states which prefix is reserved and for
/// which operation, not which name the caller sent, since the request already carries that —
/// and `operation` is the operation as the API spells it, so one sentence answers every
/// operation that mints a snapshot under a name the caller chose.
pub fn reserved_snapshot_name_message(operation: &str) -> String {
    format!(
        "{RESERVED_SNAPSHOT_NAME_PREFIX} prefix is not allowed to be used as snapshot name \
         for {operation} operation. please retry with a different name."
    )
}

/// How the ENHANCED snapshot surface words a create refused because the application is not
/// RUNNING: entirely fixed text, naming neither the application nor the status it is in.
///
/// "The application must be in the RUNNING status" (`CreateSnapshot`'s own doc): the enhanced
/// surface reports this as something about the application's CONFIGURATION as it stands
/// rather than as a resource in use, and its sentence states only the status the operation
/// needs and the retry it asks for — a different template from the legacy surface's
/// ([`super::snapshot_requires_running_message`]), which names both.
pub fn enhanced_snapshot_requires_running_message() -> String {
    "Application is not in Running state. Please retry when the application is running."
        .to_string()
}

/// How this service words a snapshot operation refused because the snapshot is not in a
/// status that operation is accepted from: the status it is in, read off the stored snapshot,
/// and the statuses the operation needs.
///
/// One sentence for the delete ("You can delete a snapshot in the `READY` or `FAILED`
/// status") and for the export ("The snapshot must be in the `READY` status"), so two
/// operations cannot report the same ineligible snapshot differently.
pub fn ineligible_snapshot_status_message(
    snapshot: &str,
    status: &str,
    required: &[&str],
) -> String {
    format!(
        "Snapshot '{snapshot}' is in {status} status. This operation is only allowed when the \
         snapshot is in {} status.",
        required.join(" or ")
    )
}

/// How this service words a `SnapshotCreationTimestamp` that does not identify the snapshot
/// the caller addressed the delete to.
///
/// The stamp is the caller's proof that it is deleting the snapshot it last read — "Use the
/// `DescribeSnapshot` operation to get this value"
/// (`DeleteSnapshotRequest$SnapshotCreationTimestamp`) — so a value that does not match sends
/// the caller back to that reader rather than telling it the value is malformed. The stored
/// stamp is not stated: naming it would hand a client a way past the check.
pub fn stale_snapshot_creation_timestamp_message(snapshot: &str) -> String {
    format!(
        "The snapshot with name: '{snapshot}' has a different creation timestamp than the one \
         you provided. Please call DescribeSnapshot to fetch the valid creation timestamp."
    )
}

/// How this service words an operation refused because one of its kind is already running on
/// the resource: `CreateSnapshot`'s "An application can have only one `CreateSnapshot`
/// operation in progress at a time" and `ExportSnapshot`'s "A snapshot can have only one
/// export in progress at a time".
pub fn operation_already_in_progress_message(operation: &str, resource: &str) -> String {
    format!(
        "The number of allowed resources has been exceeded: {resource} already has a \
         {operation} operation in progress. Wait for that operation to finish and try again."
    )
}

/// How this service words a create or import refused because the store is full.
pub fn snapshot_ceiling_message() -> String {
    format!(
        "The number of allowed resources has been exceeded: at most {MAX_ENHANCED_SNAPSHOTS} \
         snapshots can be stored"
    )
}

/// How this service words a bucket ARN that is not the ARN of an Amazon S3 bucket at all — a
/// value that names no location to read or write snapshot data at.
pub fn not_a_bucket_arn_message(bucket_arn: &str) -> String {
    format!("The BucketARN '{bucket_arn}' is not the ARN of an Amazon S3 bucket")
}

/// How this service words a snapshot location whose bucket Amazon S3 ANSWERED it does not
/// hold: "The bucket must be owned by your account and must be in the same Region as the
/// request" (`ExportDestinationConfiguration$DestinationS3PrefixLocation` and
/// `ImportSourceConfiguration$SourceS3PrefixLocation`).
pub fn missing_bucket_message(bucket_arn: &str) -> String {
    format!(
        "Bucket '{bucket_arn}' does not exist. The bucket must be owned by your account and \
         must be in the same Region as the request."
    )
}

/// The refusal a snapshot location earns because its bucket is not one this account's object
/// store holds, or `None` when the location names a bucket Amazon S3 answered for.
///
/// An import reads its savepoint data from the location and an export writes the snapshot
/// data to it, so both RESOLVE the bucket where Amazon S3 holds it before the operation is
/// accepted — otherwise a caller is told data moved to or from a location that does not
/// exist. The question is the tree's shared one
/// ([`::service_common::s3_client::bucket_is_absent`]), put over the emulator's own
/// in-process transport, so it opens no connection and resolves no host, and it refuses only
/// what the object store ANSWERED: an emulator assembled with no Amazon S3 to ask refuses
/// nothing.
///
/// Call it with NO state guard held — it awaits.
pub async fn snapshot_bucket_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket_arn: &str,
) -> Option<String> {
    let Some(bucket) = ::service_common::arn::resource(bucket_arn).filter(|name| !name.is_empty())
    else {
        return Some(not_a_bucket_arn_message(bucket_arn));
    };
    ::service_common::s3_client::bucket_is_absent(ctx, region, bucket)
        .await
        .then(|| missing_bucket_message(bucket_arn))
}

/// How this service words an import whose source location holds no Apache Flink savepoint:
/// entirely fixed text, naming neither the bucket nor the prefix the request carried.
pub fn invalid_savepoint_source_message() -> String {
    "The specified S3 path does not contain a valid flink savepoint. Please provide the S3 \
     path to a valid flink savepoint directory"
        .to_string()
}

/// The refusal an import's source location earns because the object store ANSWERED that it
/// holds no savepoint under that prefix, or `None` when nothing establishes that.
///
/// "The Amazon S3 bucket and key prefix that contain the savepoint data to import"
/// (`ImportSourceConfiguration$SourceS3PrefixLocation`): what makes a prefix a savepoint is
/// the metadata object Apache Flink writes inside it ([`SAVEPOINT_METADATA_OBJECT`]), so the
/// import READS that object before it accepts the operation — otherwise a caller is handed a
/// snapshot for data that is not a savepoint and the restore fails far from the call that
/// caused it. The read is the tree's shared one
/// ([`::service_common::s3_object_read::read_object`]), made over the emulator's own
/// in-process transport, so it opens no connection and resolves no host, and it refuses only
/// what the object store ANSWERED is not there: an emulator assembled with no Amazon S3 to
/// ask refuses nothing, and neither does an object the store answered something else about.
///
/// Call it with NO state guard held — it awaits.
pub async fn savepoint_source_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3PrefixLocation,
) -> Option<String> {
    let bucket =
        ::service_common::arn::resource(&location.bucket_arn).filter(|name| !name.is_empty())?;
    let answered = super::object_store_answer(
        ctx,
        region,
        bucket,
        &savepoint_metadata_key(&location.key_prefix),
        None,
    )
    .await;
    matches!(
        answered,
        ::service_common::s3_object_read::ObjectRead::Absent
    )
    .then(invalid_savepoint_source_message)
}

/// The ceiling on how many exported-savepoint objects this store holds owed at once. A
/// hand-over removes each one as the clock makes it due, so the list is only as long as the
/// exports accepted since the last read of the destination store; the ceiling bounds the
/// case where nothing ever reads it, and the oldest owed object is dropped first.
pub const MAX_OWED_SAVEPOINT_OBJECTS: usize = 200;

/// One object an accepted export owes the destination's object store, once the clock makes
/// the export due.
///
/// An export "writes the data under a unique prefix that it appends to the key prefix that
/// you specify" (`ExportDestinationConfiguration$DestinationS3PrefixLocation`), and that
/// write lands when the export COMPLETES rather than when it is accepted — so what the export
/// owes is recorded here with the instant it comes due, and
/// [`super::owed_savepoint_objects`] hands it over at that instant.
#[derive(Debug, Clone)]
pub struct OwedSavepointObject {
    /// The Region the destination bucket is addressed in: the one the export was asked for
    /// in, so the hand-over reaches the same object store this service resolved the bucket
    /// in.
    pub region: String,
    /// The destination bucket, as Amazon S3 names it.
    pub bucket: String,
    /// The key the savepoint metadata is written under
    /// ([`exported_savepoint_metadata_key`]).
    pub key: String,
    /// The customer managed key the destination data is to be encrypted under, and `None`
    /// for data encrypted under the key AWS owns: "Describes the encryption configuration of
    /// the destination data" (`ExportDestinationConfiguration$DestinationEncryptionConfiguration`),
    /// so the object the export leaves behind is stored under the key the export asked for
    /// rather than under whatever the destination applies by default.
    pub key_id: Option<String>,
    /// The savepoint metadata this export writes at [`Self::key`]
    /// ([`exported_savepoint_document`]).
    pub document: String,
    /// When the export completes on the monotonic clock, which is when this object is owed.
    pub due_at: Instant,
}

/// The savepoint a completed capture holds: this service's record of the state a snapshot
/// points at, as the operation `operation_id` wrote it.
///
/// A savepoint is a directory whose metadata object "holds the savepoint's own record of the
/// state it points at" ([`SAVEPOINT_METADATA_OBJECT`]), so what a snapshot of this service
/// holds is that record, derived from the stored snapshot: which snapshot it is, the
/// application version its state came from, and the operation that wrote these bytes. That is
/// what a consumer of an export of it — an `ImportSnapshot` of the prefix, an archive, an audit
/// of the keys the objects are encrypted under — can act on. The RUNNING STATE of an Apache
/// Flink job is not part of it: this emulator runs no such job, and bytes invented for one
/// would be a savepoint nothing could restore.
///
/// Derived entirely from stored state, so two reads of one snapshot's savepoint agree — which
/// is what lets the snapshot's SIZE be read off it ([`captured_savepoint_size`]) and an export
/// write the same document every time ([`exported_savepoint_document`]). Every operation id
/// this store mints is written in one form of one length
/// ([`super::ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State::mint_id`]), so the
/// record an export rewrites under its own id is exactly as long as the one the capture left:
/// the size a reader is given for a snapshot is the size of the savepoint object an export of
/// it puts in the bucket, which is a number that client can fetch and check.
fn captured_savepoint_record(snapshot: &EnhancedSnapshot, operation_id: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "SnapshotName": snapshot.name,
        "SnapshotArn": snapshot.arn,
        "SnapshotFormat": snapshot.format,
        "SnapshotCreationTimestamp": snapshot.creation_timestamp.secs(),
        "RuntimeEnvironment": snapshot.runtime_environment,
        "SourceApplicationName": snapshot
            .source_application
            .as_ref()
            .map(|source| source.application_name.clone()),
        "SourceApplicationVersionId": snapshot
            .source_application
            .as_ref()
            .map(|source| source.application_version_id),
        "SnapshotOperationId": operation_id,
    })
}

/// How many bytes the savepoint a completed capture holds occupies
/// ([`captured_savepoint_record`]).
///
/// "The size of the snapshot, in bytes. The value is 0 until the snapshot status is READY"
/// (`SnapshotInfoDetails$SnapshotSizeInBytes`): the size is of the state the snapshot captured,
/// so it is the length of the savepoint this service holds for that snapshot — the very bytes
/// an export of it writes into the destination prefix — and not a number chosen for it. Read
/// off stored state, so every read of one snapshot reports the same size.
fn captured_savepoint_size(snapshot: &EnhancedSnapshot, operation_id: &str) -> i64 {
    i64::try_from(
        captured_savepoint_record(snapshot, operation_id)
            .to_string()
            .len(),
    )
    .unwrap_or(i64::MAX)
}

/// The savepoint metadata one export writes into the destination prefix: the snapshot's own
/// savepoint record ([`captured_savepoint_record`]), written under the id of the export that
/// wrote it, so a consumer of the objects knows which export left them there.
fn exported_savepoint_document(snapshot: &EnhancedSnapshot, operation_id: &str) -> String {
    captured_savepoint_record(snapshot, operation_id).to_string()
}

/// One operation performed on an enhanced snapshot.
///
/// The `SnapshotOperationId` `CreateSnapshot`, `ImportSnapshot`, `ExportSnapshot` and
/// `DeleteSnapshot` return is the id of a record held HERE, so the value handed to a client
/// is backed by state rather than minted and forgotten, and `DescribeSnapshotOperation`
/// answers from it.
#[derive(Debug, Clone)]
pub struct SnapshotOperationRecord {
    pub operation_id: String,
    /// A `SnapshotOperation` value: which API operation this record is of.
    pub operation: String,
    /// A `SnapshotOperationStatus` value.
    pub status: String,
    pub start_time: DateTime,
    pub end_time: Option<DateTime>,
    /// When this operation finishes on the monotonic clock, while it is still outstanding.
    pub due_at: Option<Instant>,
    /// The same instant on the wall clock, so the completion timestamp a reader sees is the
    /// instant the change was OWED and does not drift with when it is observed.
    pub due_wall: DateTime,
    /// The encryption of the data this operation READ, which only an import has.
    pub source_encryption: Option<EncryptionConfigurationDescription>,
    /// The encryption of the data this operation WROTE, which an import and an export have.
    pub destination_encryption: Option<EncryptionConfigurationDescription>,
    /// Where this operation read the snapshot data from, which only an import has.
    pub source_location: Option<SnapshotOperationLocationDescription>,
    /// Where this operation wrote the snapshot data to, which only an export has.
    pub destination_location: Option<SnapshotOperationLocationDescription>,
    /// The application operation this snapshot operation was performed FOR, which only a
    /// capture the service made on its own has: "Describes the application operation that
    /// initiated a snapshot operation" (`ApplicationOperationDescription`).
    pub application_operation: Option<ApplicationOperationDescription>,
}

impl SnapshotOperationRecord {
    /// The `SnapshotOperationInfo` `ListSnapshotOperations` reports.
    pub fn info(&self) -> SnapshotOperationInfo {
        SnapshotOperationInfo {
            snapshot_operation_id: self.operation_id.clone(),
            snapshot_operation: self.operation.clone(),
            snapshot_operation_status: self.status.clone(),
            start_time: Some(self.start_time),
            end_time: self.end_time,
        }
    }

    /// The `SnapshotOperationInfoDetails` `DescribeSnapshotOperation` reports, over the ARN
    /// of the snapshot the operation was performed on.
    ///
    /// Each optional member is present for the operations the model says carries it and
    /// absent for the rest: the two locations and the two encryption descriptions are the
    /// ones this operation recorded when it was accepted, and
    /// `ApplicationOperationDescription` is "present only for `SystemCreateSnapshot`
    /// operations" — the capture the service makes behind a restart it performs itself
    /// ([`super::system_snapshots`]), which records the application operation it was made
    /// for.
    pub fn details(&self, snapshot_arn: &str) -> SnapshotOperationInfoDetails {
        SnapshotOperationInfoDetails {
            snapshot_operation_id: self.operation_id.clone(),
            snapshot_operation: self.operation.clone(),
            snapshot_operation_status: self.status.clone(),
            snapshot_arn: snapshot_arn.to_string(),
            source_encryption_configuration_description: self.source_encryption.clone(),
            destination_encryption_configuration_description: self.destination_encryption.clone(),
            snapshot_source_location_description: self.source_location.clone(),
            snapshot_destination_location_description: self.destination_location.clone(),
            application_operation_description: self.application_operation.clone(),
            start_time: Some(self.start_time),
            end_time: self.end_time,
            // "This field is present only if `SnapshotOperationStatus` is `FAILED`", and no
            // operation this service accepts fails: every one it does not accept is refused
            // with a modelled error instead.
            snapshot_operation_failure_details: None,
        }
    }
}

/// One stored enhanced snapshot of application state.
#[derive(Debug, Clone)]
pub struct EnhancedSnapshot {
    pub name: String,
    pub arn: String,
    pub description: Option<String>,
    /// A `SnapshotStatus` enum value.
    pub status: String,
    pub creation_timestamp: DateTime,
    /// "The Flink runtime of the application that the snapshot was created from. This field
    /// is not present for imported snapshots" (`SnapshotInfoDetails$RuntimeEnvironment`).
    pub runtime_environment: Option<String>,
    /// The key the snapshot data is encrypted under.
    pub encryption: Option<SnapshotEncryptionConfiguration>,
    /// A `SnapshotInitiator` enum value.
    pub initiator: String,
    /// A `SnapshotInitiatorOperation` enum value: the operation that created the snapshot.
    pub initiator_operation: String,
    /// The application the snapshot was created from, absent for an imported snapshot.
    pub source_application: Option<SourceApplicationDescription>,
    /// The Amazon S3 location an imported snapshot was read from, absent for one created
    /// from an application.
    pub source_location: Option<S3PrefixLocation>,
    /// A `SnapshotFormat` enum value.
    pub format: String,
    /// How many bytes the state this snapshot captured occupies: 0 while the capture is still
    /// running, and the size of the savepoint the snapshot holds from the instant that capture
    /// completes ([`captured_savepoint_size`]), which is the rule
    /// `SnapshotInfoDetails$SnapshotSizeInBytes` states ("The value is 0 until the snapshot
    /// status is READY").
    pub size_in_bytes: i64,
    pub tags: BTreeMap<String, String>,
    /// Every operation performed on this snapshot, oldest first, so a walk of the log is in
    /// the order the operations were started on every call and a pagination token can resume
    /// it by naming the operation the next page starts at. Bounded by
    /// [`MAX_OPERATIONS_PER_SNAPSHOT`].
    pub operations: Vec<SnapshotOperationRecord>,
}

impl EnhancedSnapshot {
    /// Apply every change the clock owes this snapshot, if any is due at `now`, and answer
    /// whether the snapshot has been DELETED by one of them.
    ///
    /// The same rule as [`super::Application::settle`]: each change was owed at its
    /// operation's `due_at` whether or not anybody called, so materialising it on a read is
    /// not a read-driven mutation. Everything derived from it — the completion timestamp, the
    /// exported prefix — is stamped at `due_wall`, so repeated reads report identical values.
    fn settle(&mut self, now: Instant) -> bool {
        let due: Vec<usize> = self
            .operations
            .iter()
            .enumerate()
            .filter(|(_, operation)| operation.due_at.is_some_and(|at| now >= at))
            .map(|(index, _)| index)
            .collect();
        let mut deleted = false;
        for index in due {
            let operation = &mut self.operations[index];
            operation.status = SNAPSHOT_OPERATION_SUCCESSFUL.to_string();
            operation.end_time = Some(operation.due_wall);
            operation.due_at = None;
            let kind = operation.operation.clone();
            let operation_id = operation.operation_id.clone();
            match kind.as_str() {
                // The snapshot the operation was taking, or importing, now holds its data.
                SNAPSHOT_OPERATION_CREATE
                | SNAPSHOT_OPERATION_IMPORT
                | SNAPSHOT_OPERATION_SYSTEM_CREATE => {
                    self.status = SNAPSHOT_READY.to_string();
                    // "The value is 0 until the snapshot status is READY"
                    // (`SnapshotInfoDetails$SnapshotSizeInBytes`): the capture is complete, so
                    // the savepoint it wrote is what the snapshot is now sized by.
                    let captured = captured_savepoint_size(self, &operation_id);
                    self.size_in_bytes = captured;
                }
                // "The response returns the snapshot ARN with the DELETING status": the
                // snapshot is gone once the delete completes.
                SNAPSHOT_OPERATION_DELETE => deleted = true,
                // "This value includes the unique prefix that Managed Service for Apache
                // Flink appends to KeyPrefix. This field is present only after an
                // ExportSnapshot operation completes successfully"
                // (`SnapshotOperationS3PrefixLocation$ExportedPrefix`). The unique segment is
                // the id of the operation that wrote the data, so the prefix a reader is
                // given names the export it came from and is stable across reads.
                SNAPSHOT_OPERATION_EXPORT => {
                    if let Some(location) = self.operations[index].destination_location.as_mut() {
                        let prefix = location.s3_prefix_location.key_prefix.clone();
                        location.s3_prefix_location.exported_prefix =
                            Some(exported_savepoint_prefix(&prefix, &operation_id));
                    }
                }
                _ => {}
            }
        }
        deleted
    }

    /// Whether an operation of `kind` is still outstanding on this snapshot.
    pub fn has_operation_in_progress(&self, kind: &str) -> bool {
        self.operations
            .iter()
            .any(|operation| operation.operation == kind && operation.due_at.is_some())
    }

    /// The instant the LAST outstanding operation on this snapshot finishes, if any is.
    ///
    /// `DeleteSnapshot` waits on it: "If a snapshot operation, such as an export, uses the
    /// snapshot, Managed Service for Apache Flink waits for that operation to finish before
    /// it deletes the snapshot."
    pub fn operations_settled_at(&self) -> Option<Instant> {
        self.operations
            .iter()
            .filter_map(|operation| operation.due_at)
            .max()
    }

    /// One operation of this snapshot by id.
    pub fn operation(&self, operation_id: &str) -> Option<&SnapshotOperationRecord> {
        self.operations
            .iter()
            .find(|operation| operation.operation_id == operation_id)
    }

    /// Append one operation record and answer it, trimming the log oldest-first at
    /// [`MAX_OPERATIONS_PER_SNAPSHOT`].
    fn push_operation(&mut self, record: SnapshotOperationRecord) {
        self.operations.push(record);
        if self.operations.len() > MAX_OPERATIONS_PER_SNAPSHOT {
            let excess = self.operations.len() - MAX_OPERATIONS_PER_SNAPSHOT;
            self.operations.drain(..excess);
        }
    }

    /// The `SnapshotInfo` `ListSnapshots` reports.
    pub fn info(&self) -> SnapshotInfo {
        SnapshotInfo {
            snapshot_name: self.name.clone(),
            snapshot_arn: self.arn.clone(),
            snapshot_status: self.status.clone(),
            snapshot_creation_timestamp: self.creation_timestamp,
            snapshot_initiator: self.initiator.clone(),
            snapshot_initiator_operation: self.initiator_operation.clone(),
            source_application_name: self
                .source_application
                .as_ref()
                .map(|application| application.application_name.clone()),
            snapshot_format: self.format.clone(),
        }
    }

    /// The `SnapshotInfoDetails` `DescribeSnapshot` reports.
    pub fn details(&self) -> SnapshotInfoDetails {
        SnapshotInfoDetails {
            snapshot_name: self.name.clone(),
            snapshot_arn: self.arn.clone(),
            snapshot_description: self.description.clone(),
            snapshot_status: self.status.clone(),
            snapshot_creation_timestamp: self.creation_timestamp,
            runtime_environment: self.runtime_environment.clone(),
            // "The size of the snapshot, in bytes. The value is 0 until the snapshot status
            // is READY" (`SnapshotInfoDetails$SnapshotSizeInBytes`). Read off the snapshot,
            // which is sized by the savepoint it holds at the instant its capture completed
            // ([`captured_savepoint_size`]), so a snapshot still being captured reports the
            // member's modelled default and one that has reached READY reports the state it
            // holds.
            snapshot_size_in_bytes: self.size_in_bytes,
            snapshot_encryption_configuration_description: self.encryption.clone(),
            snapshot_initiator: self.initiator.clone(),
            snapshot_initiator_operation: self.initiator_operation.clone(),
            // "For a snapshot that was created from an application,
            // `SourceApplicationDescription` is present. For an imported snapshot,
            // `S3PrefixLocation` is present" (`SnapshotSourceDescription`).
            snapshot_source_description: SnapshotSourceDescription {
                s3_prefix_location: self.source_location.clone(),
                source_application_description: self.source_application.clone(),
            },
            snapshot_format: self.format.clone(),
        }
    }
}

/// The location an operation read or wrote snapshot data at, as the model describes one.
pub fn operation_location(location: &S3PrefixLocation) -> SnapshotOperationLocationDescription {
    SnapshotOperationLocationDescription {
        location_type: STORAGE_LOCATION_S3.to_string(),
        s3_prefix_location: SnapshotOperationS3PrefixLocation {
            bucket_arn: location.bucket_arn.clone(),
            key_prefix: location.key_prefix.clone(),
            // Written when the export that wrote the data completes
            // ([`EnhancedSnapshot::settle`]).
            exported_prefix: None,
        },
    }
}

/// The encryption of snapshot data the caller configured, else the key AWS owns, which is
/// what the service encrypts data under when a request names no key ([`AWS_OWNED_KEY`]).
pub fn described_encryption(
    configured: Option<&SnapshotEncryptionConfiguration>,
) -> EncryptionConfigurationDescription {
    match configured {
        Some(encryption) => EncryptionConfigurationDescription {
            // A key id is reported only for a key the caller owns, the same rule every
            // encryption description of this service reports one by
            // ([`super::reported_key_id`]).
            key_id: super::reported_key_id(&encryption.key_type, encryption.key_id.as_deref()),
            key_type: encryption.key_type.clone(),
        },
        None => EncryptionConfigurationDescription {
            key_id: None,
            key_type: AWS_OWNED_KEY.to_string(),
        },
    }
}

/// The encryption an enhanced snapshot is STORED under: the caller's configuration, else the
/// key AWS owns.
pub fn stored_encryption(
    configured: Option<&SnapshotEncryptionConfiguration>,
) -> SnapshotEncryptionConfiguration {
    configured
        .map(|encryption| SnapshotEncryptionConfiguration {
            // Stored as it will be REPORTED, so a read of the snapshot and a read of the
            // operation that wrote it state the same key ([`super::reported_key_id`]).
            key_id: super::reported_key_id(&encryption.key_type, encryption.key_id.as_deref()),
            key_type: encryption.key_type.clone(),
        })
        .unwrap_or_else(|| SnapshotEncryptionConfiguration {
            key_id: None,
            key_type: AWS_OWNED_KEY.to_string(),
        })
}

/// The encryption an enhanced snapshot of an application's state is stored under: the
/// encryption at rest in force for that application, since the snapshot holds the state the
/// application's own key wraps — "an application encrypted at rest under a key of the
/// caller's own has its state and its snapshots wrapped under that key"
/// ([`super::encryption_at_rest`]).
///
/// Read off the STORED application at the instant the state is captured, so a snapshot taken
/// before a key change reports the key that was in force then and one taken after it reports
/// the new key. An application whose configuration describes no encryption at all is stored
/// under the key AWS owns, the same default [`stored_encryption`] gives a request that named
/// none.
pub fn application_state_encryption(
    application: &super::Application,
) -> SnapshotEncryptionConfiguration {
    application
        .configuration
        .as_ref()
        .and_then(|configuration| {
            configuration
                .application_encryption_configuration_description
                .as_ref()
        })
        .map(|encryption| SnapshotEncryptionConfiguration {
            key_id: super::reported_key_id(&encryption.key_type, encryption.key_id.as_deref()),
            key_type: encryption.key_type.clone(),
        })
        .unwrap_or_else(|| stored_encryption(None))
}

impl super::ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State {
    /// Apply every change the clock owes the enhanced snapshot named, if there is one.
    ///
    /// Call this FIRST in a handler that names a single snapshot, so the operation decides
    /// against the status that snapshot has now. It touches only that entry, so the work a
    /// request does under the state lock does not grow with the store.
    pub fn settle_snapshot_named(&mut self, name: &str) {
        let now = Instant::now();
        let deleted = self
            .snapshots_v2
            .get_mut(name)
            .is_some_and(|snapshot| snapshot.settle(now));
        if deleted {
            self.snapshots_v2.remove(name);
        }
    }

    /// Apply every change the clock owes any enhanced snapshot. For `ListSnapshots`, which
    /// reports on every stored snapshot at once; the walk is bounded by
    /// [`MAX_ENHANCED_SNAPSHOTS`].
    pub fn settle_snapshots(&mut self) {
        let now = Instant::now();
        let mut deleted: Vec<String> = Vec::new();
        for (name, snapshot) in self.snapshots_v2.iter_mut() {
            if snapshot.settle(now) {
                deleted.push(name.clone());
            }
        }
        for name in deleted {
            self.snapshots_v2.remove(&name);
        }
    }

    /// Whether any snapshot of this account is still being created from `application`.
    ///
    /// "An application can have only one `CreateSnapshot` operation in progress at a time"
    /// (`CreateSnapshot`'s doc), judged over the snapshots the store holds rather than a
    /// counter beside them, so the answer follows the snapshots themselves.
    pub fn application_has_snapshot_in_progress(&self, application: &str) -> bool {
        self.snapshots_v2.values().any(|snapshot| {
            snapshot
                .source_application
                .as_ref()
                .is_some_and(|source| source.application_name == application)
                && snapshot.has_operation_in_progress(SNAPSHOT_OPERATION_CREATE)
        })
    }

    /// Store a snapshot that is being CREATED from the application `source` describes, with
    /// its create operation outstanding, and answer the operation's id.
    ///
    /// The snapshot is `CREATING` when this call answers and `READY` once the clock makes
    /// that change due, so a caller reading straight back still sees the transient status —
    /// which is what `DescribeSnapshot` is for: "The response returns the snapshot ARN with
    /// the CREATING status. To check the status of the snapshot, use `DescribeSnapshot`."
    ///
    /// The version, the runtime and the creation timestamp recorded are the application's as
    /// it stands now, so the details a reader gets are about the application that was
    /// snapshotted and not about whatever it is later updated to — and so is the key its data
    /// is wrapped under ([`application_state_encryption`]).
    #[allow(clippy::too_many_arguments)]
    pub fn begin_snapshot_create(
        &mut self,
        source: SourceApplicationDescription,
        runtime_environment: String,
        name: &str,
        arn: String,
        description: Option<String>,
        tags: BTreeMap<String, String>,
        now: DateTime,
    ) -> String {
        let operation_id = self.mint_id(SNAPSHOT_OPERATION_CREATE);
        let encryption = self
            .applications
            .get(&source.application_name)
            .map_or_else(|| stored_encryption(None), application_state_encryption);
        let snapshot = EnhancedSnapshot {
            name: name.to_string(),
            arn,
            description,
            status: SNAPSHOT_CREATING.to_string(),
            creation_timestamp: now,
            runtime_environment: Some(runtime_environment),
            encryption: Some(encryption),
            initiator: SNAPSHOT_INITIATOR_USER.to_string(),
            initiator_operation: SNAPSHOT_OPERATION_CREATE.to_string(),
            source_application: Some(source),
            source_location: None,
            format: SNAPSHOT_FORMAT_CANONICAL.to_string(),
            // The capture is still running, so the snapshot holds no state yet.
            size_in_bytes: 0,
            tags,
            operations: Vec::new(),
        };
        self.insert_snapshot(
            snapshot,
            SnapshotOperationRecord {
                operation_id: operation_id.clone(),
                operation: SNAPSHOT_OPERATION_CREATE.to_string(),
                status: SNAPSHOT_OPERATION_IN_PROGRESS.to_string(),
                start_time: now,
                end_time: None,
                due_at: Some(Instant::now() + TRANSITION_DELAY),
                due_wall: completion_stamp(now),
                source_encryption: None,
                destination_encryption: None,
                source_location: None,
                destination_location: None,
                application_operation: None,
            },
        );
        operation_id
    }

    /// Store a snapshot that is being IMPORTED from an Amazon S3 location, with its import
    /// operation outstanding, and answer the operation's id.
    ///
    /// The snapshot carries no runtime environment — "This field is not present for imported
    /// snapshots" — and its source is the location the savepoint data was read from.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_snapshot_import(
        &mut self,
        name: &str,
        arn: String,
        description: Option<String>,
        format: String,
        source: S3PrefixLocation,
        source_encryption: EncryptionConfigurationDescription,
        destination_encryption: EncryptionConfigurationDescription,
        tags: BTreeMap<String, String>,
        now: DateTime,
    ) -> String {
        let operation_id = self.mint_id(SNAPSHOT_OPERATION_IMPORT);
        let snapshot = EnhancedSnapshot {
            name: name.to_string(),
            arn,
            description,
            status: SNAPSHOT_CREATING.to_string(),
            creation_timestamp: now,
            runtime_environment: None,
            encryption: Some(SnapshotEncryptionConfiguration {
                key_id: destination_encryption.key_id.clone(),
                key_type: destination_encryption.key_type.clone(),
            }),
            initiator: SNAPSHOT_INITIATOR_USER.to_string(),
            initiator_operation: SNAPSHOT_OPERATION_IMPORT.to_string(),
            source_application: None,
            source_location: Some(source.clone()),
            format,
            // The import is still running, so the snapshot holds no state yet.
            size_in_bytes: 0,
            tags,
            operations: Vec::new(),
        };
        self.insert_snapshot(
            snapshot,
            SnapshotOperationRecord {
                operation_id: operation_id.clone(),
                operation: SNAPSHOT_OPERATION_IMPORT.to_string(),
                status: SNAPSHOT_OPERATION_IN_PROGRESS.to_string(),
                start_time: now,
                end_time: None,
                due_at: Some(Instant::now() + TRANSITION_DELAY),
                due_wall: completion_stamp(now),
                source_encryption: Some(source_encryption),
                destination_encryption: Some(destination_encryption),
                source_location: Some(operation_location(&source)),
                destination_location: None,
                application_operation: None,
            },
        );
        operation_id
    }

    /// Record an EXPORT of a stored snapshot to an Amazon S3 location and answer the
    /// operation's id, or `None` when no snapshot is stored under `name`.
    ///
    /// The snapshot's own status does not move: an export reads the snapshot's data, so the
    /// snapshot stays `READY` while the export runs and only the operation is outstanding.
    ///
    /// The export also OWES the destination bucket the savepoint it writes
    /// ([`OwedSavepointObject`]), owed at the same instant the operation completes, so the
    /// prefix this operation reports and the object the bucket holds are the same place.
    pub fn begin_snapshot_export(
        &mut self,
        name: &str,
        region: &str,
        destination: &S3PrefixLocation,
        destination_encryption: EncryptionConfigurationDescription,
        now: DateTime,
    ) -> Option<String> {
        let operation_id = self.mint_id(SNAPSHOT_OPERATION_EXPORT);
        let due_at = Instant::now() + TRANSITION_DELAY;
        let document = exported_savepoint_document(self.snapshots_v2.get(name)?, &operation_id);
        let owed = ::service_common::arn::resource(&destination.bucket_arn)
            .filter(|bucket| !bucket.is_empty())
            .map(|bucket| OwedSavepointObject {
                region: region.to_string(),
                bucket: bucket.to_string(),
                key: exported_savepoint_metadata_key(&destination.key_prefix, &operation_id),
                // Only a key of the caller's own is named on the write; data the service
                // encrypts under the key AWS owns is written with no key named, which is the
                // one the destination applies by default ([`super::reported_key_id`]).
                key_id: destination_encryption.key_id.clone(),
                document,
                due_at,
            });
        let snapshot = self.snapshots_v2.get_mut(name)?;
        snapshot.push_operation(SnapshotOperationRecord {
            operation_id: operation_id.clone(),
            operation: SNAPSHOT_OPERATION_EXPORT.to_string(),
            status: SNAPSHOT_OPERATION_IN_PROGRESS.to_string(),
            start_time: now,
            end_time: None,
            due_at: Some(due_at),
            due_wall: completion_stamp(now),
            source_encryption: None,
            destination_encryption: Some(destination_encryption),
            source_location: None,
            destination_location: Some(operation_location(destination)),
            application_operation: None,
        });
        if let Some(owed) = owed {
            self.owed_savepoint_objects.push(owed);
            if self.owed_savepoint_objects.len() > MAX_OWED_SAVEPOINT_OBJECTS {
                let excess = self.owed_savepoint_objects.len() - MAX_OWED_SAVEPOINT_OBJECTS;
                self.owed_savepoint_objects.drain(..excess);
            }
        }
        Some(operation_id)
    }

    /// Take every exported savepoint the clock has already made due, leaving the rest.
    ///
    /// Taken out in the one critical section that observes them due, so however many readers
    /// ask at once no object is handed over twice.
    pub fn take_due_savepoint_objects(&mut self, now: Instant) -> Vec<OwedSavepointObject> {
        let (due, pending): (Vec<OwedSavepointObject>, Vec<OwedSavepointObject>) =
            ::std::mem::take(&mut self.owed_savepoint_objects)
                .into_iter()
                .partition(|owed| now >= owed.due_at);
        self.owed_savepoint_objects = pending;
        due
    }

    /// Record a DELETE of a stored snapshot and answer the operation's id, or `None` when no
    /// snapshot is stored under `name`.
    ///
    /// The snapshot takes the `DELETING` status now and is removed once the delete completes.
    /// A delete waits on the operations already running on the snapshot — "Managed Service
    /// for Apache Flink waits for that operation to finish before it deletes the snapshot" —
    /// so it becomes due no earlier than the last of them.
    pub fn begin_snapshot_delete(&mut self, name: &str, now: DateTime) -> Option<String> {
        let operation_id = self.mint_id(SNAPSHOT_OPERATION_DELETE);
        let snapshot = self.snapshots_v2.get_mut(name)?;
        let own_due = Instant::now() + TRANSITION_DELAY;
        let due_at = snapshot
            .operations_settled_at()
            .map_or(own_due, |running| running.max(own_due));
        snapshot.status = SNAPSHOT_DELETING.to_string();
        snapshot.push_operation(SnapshotOperationRecord {
            operation_id: operation_id.clone(),
            operation: SNAPSHOT_OPERATION_DELETE.to_string(),
            status: SNAPSHOT_OPERATION_IN_PROGRESS.to_string(),
            start_time: now,
            end_time: None,
            due_at: Some(due_at),
            due_wall: completion_stamp(now),
            source_encryption: None,
            destination_encryption: None,
            source_location: None,
            destination_location: None,
            application_operation: None,
        });
        Some(operation_id)
    }

    /// Store `snapshot` with `operation` as the operation that is bringing it into being.
    pub(super) fn insert_snapshot(&mut self, mut snapshot: EnhancedSnapshot, operation: SnapshotOperationRecord) {
        snapshot.push_operation(operation);
        self.snapshots_v2.insert(snapshot.name.clone(), snapshot);
    }

    /// The enhanced snapshots of this account in the order `ListSnapshots` reports them:
    /// "The results are sorted in descending order of snapshot creation timestamp."
    ///
    /// Two snapshots created in the same second are ordered by name, so one call's walk is
    /// the next call's walk and a pagination token naming a position in it resumes the same
    /// sequence.
    pub fn snapshots_newest_first(&self) -> Vec<&EnhancedSnapshot> {
        let mut snapshots: Vec<&EnhancedSnapshot> = self.snapshots_v2.values().collect();
        snapshots.sort_by(|left, right| {
            right
                .creation_timestamp
                .secs()
                .cmp(&left.creation_timestamp.secs())
                .then_with(|| left.name.cmp(&right.name))
        });
        snapshots
    }
}

/// The wall-clock instant an operation accepted at `now` completes at: the next whole
/// second, the resolution this service reports timestamps at, which is the same stamp
/// [`super::ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State::begin_transition`]
/// gives an application's clock-owed transition.
pub(super) fn completion_stamp(now: DateTime) -> DateTime {
    DateTime::from_secs(now.secs() + 1)
}

#[cfg(test)]
mod tests;
