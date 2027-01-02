// SPDX-License-Identifier: CC0-1.0

//! The snapshot the SERVICE takes of a running application, behind a restart it performs
//! itself.
//!
//! # The rule this module implements
//!
//! A configuration change this service accepts for a RUNNING application does not take effect
//! in the job that is already running: the service stops that job and starts it again under
//! the new configuration, which is why such a change leaves the application `UPDATING` until
//! the clock makes the restart due. An application whose snapshots are enabled is restarted
//! from its own state rather than from nothing, so the service CAPTURES that state first — the
//! snapshot is the application's only recovery point across the change, and the one a client
//! verifying that the restart was state-preserving, or restoring the pre-change state, reads.
//!
//! What marks such a capture apart from a caller's own is who asked for it: "`SYSTEM` indicates
//! a snapshot that Managed Service for Apache Flink created" (`SnapshotInfo$SnapshotInitiator`),
//! under the `SnapshotInitiatorOperation` naming that capture
//! ([`SNAPSHOT_OPERATION_SYSTEM_CREATE`], from the model's enum of that name). Its one snapshot
//! operation records the application operation it was made for, which is the member the model
//! says is "present only for `SystemCreateSnapshot` operations"
//! (`SnapshotOperationInfoDetails$ApplicationOperationDescription`).
//!
//! # What is captured, and when
//!
//! The state captured is the one in force BEFORE the change — that is the state the job was
//! running under — so the snapshot reports the application version it was taken of and is
//! stored under the encryption at rest in force at that instant
//! ([`super::application_state_encryption`]): a key change therefore leaves one snapshot of the
//! application's state still under the RETIRED key, which is exactly what an audit of that key
//! reads. So the capture is taken off the stored application BEFORE a handler applies its
//! change ([`system_snapshot_of`]) and written once that handler has recorded the application
//! operation the capture belongs to ([`ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State::begin_system_snapshot`]).
//!
//! Only an application whose snapshots are ENHANCED ones is captured here: `SnapshotInitiator`
//! and `SnapshotInitiatorOperation` are members of the enhanced snapshot surface, so a capture
//! of an application taking legacy snapshots has nowhere to report either and is not minted as
//! one.

use std::time::Instant;

use ::aws_smithy_types::DateTime;

use super::enhanced_snapshots::{
    application_state_encryption, application_takes_enhanced_snapshots, completion_stamp,
    EnhancedSnapshot, SnapshotOperationRecord, MAX_ENHANCED_SNAPSHOTS,
    RESERVED_SNAPSHOT_NAME_PREFIX, SNAPSHOT_FORMAT_CANONICAL, SNAPSHOT_OPERATION_IN_PROGRESS,
};
use super::{
    snapshot_arn, Application, ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State,
    ARN_NAMESPACE, DEFAULT_REGION, SNAPSHOT_CREATING, TRANSITION_DELAY,
};
use crate::ops::types::{
    ApplicationOperationDescription, SnapshotEncryptionConfiguration, SourceApplicationDescription,
};

/// The `SnapshotInitiator` of a snapshot the SERVICE took: "`SYSTEM` indicates a snapshot that
/// Managed Service for Apache Flink created" (`SnapshotInfo$SnapshotInitiator`). Its
/// counterpart, a snapshot a caller asked for, is
/// [`super::SNAPSHOT_INITIATOR_USER`].
pub const SNAPSHOT_INITIATOR_SYSTEM: &str = "SYSTEM";

/// The operation a snapshot the service took on its own was created by, spelled as the
/// model's `SnapshotInitiatorOperation` and `SnapshotOperation` enums both declare it
/// (`smithy_query(query="shape",shape="SnapshotInitiatorOperation")`).
pub const SNAPSHOT_OPERATION_SYSTEM_CREATE: &str = "SystemCreateSnapshot";

/// What a handler read off the stored application before it applied its change, which is what
/// the capture behind the restart records.
///
/// Held as a value rather than read again later because the application has MOVED by the time
/// the capture is written: the version, and the key the state is wrapped under, are the ones
/// the job that is being restarted was running on.
#[derive(Debug, Clone)]
pub struct SystemSnapshotCapture {
    /// The application the state was captured from, as a snapshot describes its source.
    source: SourceApplicationDescription,
    /// "The Flink runtime of the application that the snapshot was created from"
    /// (`SnapshotInfoDetails$RuntimeEnvironment`).
    runtime_environment: String,
    /// The encryption at rest in force for the application when the state was captured.
    encryption: SnapshotEncryptionConfiguration,
    /// The Region the application lives in, which is where its snapshot is held: read off the
    /// application's own ARN, so the snapshot's ARN names the same Region as the application
    /// it was taken from.
    region: String,
}

/// The state a restart of `application` captures, or `None` when a restart of it captures
/// none.
///
/// Call this BEFORE applying the change the restart is for, with the application as it still
/// stands. `None` for an application whose snapshots are not enabled — "Describes whether
/// snapshots are enabled for a Managed Service for Apache Flink application"
/// (`ApplicationSnapshotConfiguration$SnapshotsEnabled`), and an application that takes none
/// has no state to restart from — and for one whose snapshots are not ENHANCED ones (see the
/// module docs).
#[must_use]
pub fn system_snapshot_of(application: &Application) -> Option<SystemSnapshotCapture> {
    if !application_takes_enhanced_snapshots(application) || !snapshots_enabled(application) {
        return None;
    }
    Some(SystemSnapshotCapture {
        source: SourceApplicationDescription {
            application_name: application.name.clone(),
            application_creation_timestamp: application.create_timestamp,
            application_version_id: application.version_id,
        },
        runtime_environment: application.runtime_environment.clone(),
        encryption: application_state_encryption(application),
        region: ::service_common::arn::region_of(&application.arn, ARN_NAMESPACE)
            .unwrap_or(DEFAULT_REGION)
            .to_string(),
    })
}

/// Whether a stored application's snapshots are enabled, read off its stored description:
/// what decides is the configuration the application runs under rather than a value a request
/// carried.
fn snapshots_enabled(application: &Application) -> bool {
    application
        .configuration
        .as_ref()
        .and_then(|configuration| {
            configuration
                .application_snapshot_configuration_description
                .as_ref()
        })
        .is_some_and(|snapshots| snapshots.snapshots_enabled)
}

impl ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State {
    /// Mint the captured state as a SYSTEM snapshot of the account, taken for the application
    /// operation `application_operation_id`, and answer the name it was stored under.
    ///
    /// The capture is asynchronous in the same way a caller's own is: the snapshot is
    /// `CREATING` with its operation `IN_PROGRESS` when this call answers, and the clock owes
    /// `READY` at the span this crate settles every transition at — the same span the restart
    /// itself settles at, so an application that is `RUNNING` again has its capture.
    ///
    /// `None` when this store already holds as many snapshots as it will
    /// ([`MAX_ENHANCED_SNAPSHOTS`]): there is no caller to refuse, so the restart proceeds
    /// without a capture rather than the store growing without limit.
    pub fn begin_system_snapshot(
        &mut self,
        capture: SystemSnapshotCapture,
        application_operation_id: &str,
        now: DateTime,
    ) -> Option<String> {
        if self.snapshots_v2.len() >= MAX_ENHANCED_SNAPSHOTS {
            return None;
        }
        let operation_id = self.mint_id(SNAPSHOT_OPERATION_SYSTEM_CREATE);
        let name = self.system_snapshot_name();
        let snapshot = EnhancedSnapshot {
            arn: snapshot_arn(&capture.region, &name),
            name: name.clone(),
            // A capture the service made for itself carries no description: the member holds
            // "a description of the snapshot" the caller gave it, and no caller named this
            // one.
            description: None,
            status: SNAPSHOT_CREATING.to_string(),
            creation_timestamp: now,
            runtime_environment: Some(capture.runtime_environment),
            encryption: Some(capture.encryption),
            initiator: SNAPSHOT_INITIATOR_SYSTEM.to_string(),
            initiator_operation: SNAPSHOT_OPERATION_SYSTEM_CREATE.to_string(),
            source_application: Some(capture.source.clone()),
            source_location: None,
            format: SNAPSHOT_FORMAT_CANONICAL.to_string(),
            // The capture is still running, so the snapshot holds no state yet.
            size_in_bytes: 0,
            // Tags are "one or more tags to assign to the snapshot" a caller asks for, and
            // this snapshot answers no request.
            tags: ::std::collections::BTreeMap::new(),
            operations: Vec::new(),
        };
        self.insert_snapshot(
            snapshot,
            SnapshotOperationRecord {
                operation_id,
                operation: SNAPSHOT_OPERATION_SYSTEM_CREATE.to_string(),
                status: SNAPSHOT_OPERATION_IN_PROGRESS.to_string(),
                start_time: now,
                end_time: None,
                due_at: Some(Instant::now() + TRANSITION_DELAY),
                due_wall: completion_stamp(now),
                source_encryption: None,
                destination_encryption: None,
                source_location: None,
                destination_location: None,
                // The linkage back to the application operation the capture was made for,
                // which is what `DescribeSnapshotOperation` reports it by.
                application_operation: Some(ApplicationOperationDescription {
                    application_operation_id: Some(application_operation_id.to_string()),
                    application_name: Some(capture.source.application_name),
                }),
            },
        );
        Some(name)
    }

    /// A fresh name for a snapshot the service takes on its own, inside the name space it
    /// reserves for exactly those: "Names that begin with SYSTEMSNAPSHOT are reserved"
    /// (`CreateSnapshotRequest$SnapshotName`), which is why no caller can take this name or
    /// collide with it.
    ///
    /// The unique part is a server-assigned id of this store ([`Self::mint_id`]), so two
    /// captures of one application are two snapshots, and the whole name satisfies
    /// `SnapshotV2Name` (`^[a-zA-Z0-9_.-]+$`, 1..100).
    fn system_snapshot_name(&mut self) -> String {
        format!(
            "{RESERVED_SNAPSHOT_NAME_PREFIX}-{}",
            self.mint_id(SNAPSHOT_OPERATION_SYSTEM_CREATE)
        )
    }
}

#[cfg(test)]
mod tests;
