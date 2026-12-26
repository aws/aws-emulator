// SPDX-License-Identifier: CC0-1.0

//! The capture a restart leaves behind, driven end to end over the wire this service speaks —
//! with Amazon S3 mounted on the SAME engine for the rule that crosses into it, so the object
//! an export writes is the object a consumer of that export reads.
//!
//! THE RULES, one test each:
//!
//! 1. a configuration change this service accepts for a RUNNING application restarts its job,
//!    and an application whose snapshots are enabled ENHANCED ones is restarted from a capture
//!    of its state: exactly one snapshot with `SnapshotInitiator` `SYSTEM` and
//!    `SnapshotInitiatorOperation` `SystemCreateSnapshot`, whichever operation made the change
//!    — and none at all for an application no restart captures;
//! 2. that capture records the application operation it was made for and the state in force
//!    BEFORE the change: the application version the job was running on and the key that state
//!    was encrypted under, while a snapshot taken AFTER the change reads the new key;
//! 3. the savepoint an export writes into the destination bucket is encrypted under the key
//!    the export's destination configuration named, and carries this service's record of the
//!    snapshot whose data it is.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::super::test_wire::{
    await_object, bucket_arn, call, create_application, create_body, create_bucket, create_kms_key,
    object_body, object_encryption, router, router_with_s3_and_kms, snapshot_details,
};
use super::super::{exported_savepoint_prefix, savepoint_metadata_key};
use super::super::{RESERVED_SNAPSHOT_NAME_PREFIX, SNAPSHOT_READY};
use super::{SNAPSHOT_INITIATOR_SYSTEM, SNAPSHOT_OPERATION_SYSTEM_CREATE};

/// How long a suite waits for something the clock owes before giving up. Generous on purpose:
/// every wait below polls the CONDITION, so a slow host waits longer rather than failing.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Two keys of the caller's own, in the key-ARN form `KeyId` takes ("The key ARN, key ID,
/// alias ARN, or alias name of the KMS key used for encryption at rest"). Two, so a row that
/// CHANGES the key in force changes it to a different value. No KMS is mounted in these
/// suites, so nothing is known about either key and the use gate decides nothing.
const FIRST_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";
const SECOND_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/66666666-7777-8888-9999-aaaaaaaaaaaa";

/// The snapshot configuration of an application whose snapshots are enabled ENHANCED ones.
fn enhanced_snapshots() -> Value {
    json!({"SnapshotsEnabled": true, "SnapshotMode": "ENHANCED_SNAPSHOTS"})
}

/// The IAM role an export writes as. No IAM is mounted here, so nothing is known about it and
/// it decides nothing.
const SNAPSHOT_ROLE: &str = "arn:aws:iam::000000000000:role/kda-snapshot-role";

/// The bucket an export in this suite writes its savepoint into.
const BUCKET: &str = "kda-exported-savepoints";

/// A `CreateApplication` body for an application that can be STARTED, carrying the snapshot
/// configuration, the encryption configuration and the log stream a row asks for.
fn application_body(
    name: &str,
    snapshots: Option<Value>,
    encryption: Option<Value>,
    log_stream: Option<&str>,
) -> Value {
    let mut configuration = json!({
        "ApplicationCodeConfiguration": {
            "CodeContentType": "PLAINTEXT",
            "CodeContent": {"TextContent": "-- the application's code"},
        },
    });
    if let Some(snapshots) = snapshots {
        configuration["ApplicationSnapshotConfiguration"] = snapshots;
    }
    if let Some(encryption) = encryption {
        configuration["ApplicationEncryptionConfiguration"] = encryption;
    }
    let mut body = create_body(name, Some(configuration));
    if let Some(log_stream_arn) = log_stream {
        body["CloudWatchLoggingOptions"] = json!([{"LogStreamARN": log_stream_arn}]);
    }
    body
}

/// Start `name` and wait until its job is running.
async fn start_running(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, started) = call(router, "StartApplication", &json!({"ApplicationName": name})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartApplication got {status} {started}"
    );
    await_application_status(router, case, name, "RUNNING").await;
}

/// Look again until `name` reports `settled`, or [`SETTLE_DEADLINE`] passes.
async fn await_application_status(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    settled: &str,
) {
    let give_up_at = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let detail = application_detail(router, case, name).await;
        let observed = detail["ApplicationStatus"].as_str().unwrap_or_default().to_string();
        if observed == settled {
            return;
        }
        assert!(
            tokio::time::Instant::now() < give_up_at,
            "case {case:?}: expected {name} to settle at {settled}, got {observed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `ApplicationDetail` of `name` right now.
async fn application_detail(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, answered) = call(
        router,
        "DescribeApplication",
        &json!({"ApplicationName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeApplication got {status} {answered}"
    );
    answered["ApplicationDetail"].clone()
}

/// The `ApplicationVersionId` in force for `name`, which every change to its configuration is
/// addressed to.
async fn version_in_force(router: &MultiServiceRouter, case: &str, name: &str) -> i64 {
    let detail = application_detail(router, case, name).await;
    detail["ApplicationVersionId"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected an ApplicationVersionId, got {detail}"))
}

/// The `CloudWatchLoggingOptionId` the service assigned the log stream `name` carries.
async fn logging_option_id(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let detail = application_detail(router, case, name).await;
    detail["CloudWatchLoggingOptionDescriptions"][0]["CloudWatchLoggingOptionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an attached logging option, got {detail}")
        })
        .to_string()
}

/// Make one accepted configuration change to `name` through `operation`, addressed to the
/// version in force, and answer the `OperationId` it reported.
async fn change_configuration(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    operation: &str,
) -> String {
    let current = version_in_force(router, case, name).await;
    let body = match operation {
        "UpdateApplication" => json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": current,
            "ApplicationConfigurationUpdate": {
                "FlinkApplicationConfigurationUpdate": {
                    "ParallelismConfigurationUpdate": {
                        "ConfigurationTypeUpdate": "CUSTOM",
                        "ParallelismUpdate": 2,
                    },
                },
            },
        }),
        "AddApplicationCloudWatchLoggingOption" => json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": current,
            "CloudWatchLoggingOption": {"LogStreamARN": log_stream(name, "added")},
        }),
        "DeleteApplicationCloudWatchLoggingOption" => json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": current,
            "CloudWatchLoggingOptionId": logging_option_id(router, case, name).await,
        }),
        other => panic!("case {case:?}: this suite drives no operation {other:?}"),
    };
    let (status, answered) = call(router, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} got {status} {answered}"
    );
    answered["OperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an OperationId, got {answered}"))
        .to_string()
}

/// A CloudWatch log stream ARN of the shape `LogStreamARN` takes.
fn log_stream(application: &str, stream: &str) -> String {
    format!(
        "arn:aws:logs:us-east-1:000000000000:log-group:/aws/kinesis-analytics/{application}:\
         log-stream:{stream}"
    )
}

/// Every snapshot `ListSnapshots` reports for `application` whose `SnapshotInitiator` is
/// `initiator`.
///
/// The list is asked for by the source application — the filter the model declares for the
/// snapshots of one application, and the only one a request may carry at a time — and the
/// initiator is read off each entry, which is where the reader reports it.
async fn snapshots_initiated_by(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    initiator: &str,
) -> Vec<Value> {
    let (status, page) = call(
        router,
        "ListSnapshots",
        &json!({"SourceApplicationName": application}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSnapshots got {status} {page}"
    );
    page["SnapshotInfoList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SnapshotInfoList, got {page}"))
        .iter()
        .filter(|snapshot| snapshot["SnapshotInitiator"].as_str() == Some(initiator))
        .cloned()
        .collect()
}

/// Look again until the snapshot operation `operation_id` of `snapshot` reports `settled`, and
/// answer the detail it reported then.
async fn await_snapshot_operation(
    router: &MultiServiceRouter,
    case: &str,
    snapshot: &str,
    operation_id: &str,
    settled: &str,
) -> Value {
    let give_up_at = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = call(
            router,
            "DescribeSnapshotOperation",
            &json!({"SnapshotName": snapshot, "SnapshotOperationId": operation_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeSnapshotOperation got {status} {answered}"
        );
        let details = answered["SnapshotOperationInfoDetails"].clone();
        if details["SnapshotOperationStatus"].as_str() == Some(settled) {
            return details;
        }
        assert!(
            tokio::time::Instant::now() < give_up_at,
            "case {case:?}: expected operation {operation_id} to settle at {settled}, got {details}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE 1: a change this service accepts for a RUNNING application whose snapshots are enabled
/// ENHANCED ones leaves exactly ONE system snapshot behind, and an application no restart
/// captures leaves none.
///
/// The rows span what the rule generalises over: WHICH operation changed the configuration
/// (each of the three this service restarts a running application for), whether the application
/// was running at all, and what its configuration says about snapshots (enabled enhanced ones,
/// switched off, the legacy mode, and no snapshot configuration at all).
#[tokio::test]
async fn a_restart_of_a_running_application_is_taken_behind_one_system_snapshot() {
    // (case, the operation that changes the configuration, whether the application is RUNNING,
    //  what its create configured about snapshots, how many SYSTEM snapshots the change leaves)
    let rows: [(&str, &str, bool, Option<Value>, usize); 7] = [
        (
            "an update of a running application taking enhanced snapshots",
            "UpdateApplication",
            true,
            Some(enhanced_snapshots()),
            1,
        ),
        (
            "a log stream attached to the same application",
            "AddApplicationCloudWatchLoggingOption",
            true,
            Some(enhanced_snapshots()),
            1,
        ),
        (
            "a log stream detached from the same application",
            "DeleteApplicationCloudWatchLoggingOption",
            true,
            Some(enhanced_snapshots()),
            1,
        ),
        (
            "an update of an application that is not running",
            "UpdateApplication",
            false,
            Some(enhanced_snapshots()),
            0,
        ),
        (
            "an update of a running application whose snapshots are switched off",
            "UpdateApplication",
            true,
            Some(json!({"SnapshotsEnabled": false, "SnapshotMode": "ENHANCED_SNAPSHOTS"})),
            0,
        ),
        (
            "an update of a running application taking legacy snapshots",
            "UpdateApplication",
            true,
            Some(json!({"SnapshotsEnabled": true})),
            0,
        ),
        (
            "an update of a running application that configured no snapshots",
            "UpdateApplication",
            true,
            None,
            0,
        ),
    ];

    let router = router();
    for (index, (case, operation, running, snapshots, expected)) in rows.into_iter().enumerate() {
        let name = format!("system-snapshot-{index}");
        let detaches = operation == "DeleteApplicationCloudWatchLoggingOption";
        let body = application_body(
            &name,
            snapshots,
            None,
            detaches.then(|| log_stream(&name, "errors")).as_deref(),
        );
        create_application(&router, case, &body).await;
        if running {
            start_running(&router, case, &name).await;
        }

        change_configuration(&router, case, &name, operation).await;
        if running {
            // The restart the change started settles back to RUNNING, by which time the
            // capture it was taken behind is READY.
            await_application_status(&router, case, &name, "RUNNING").await;
        }

        let captured = snapshots_initiated_by(&router, case, &name, SNAPSHOT_INITIATOR_SYSTEM).await;
        assert_eq!(
            captured.len(),
            expected,
            "case {case:?}: expected {expected} system snapshot(s) of {name}, got {captured:?}"
        );
        for snapshot in &captured {
            assert_eq!(
                (
                    snapshot["SnapshotInitiatorOperation"].as_str(),
                    snapshot["SnapshotStatus"].as_str(),
                    snapshot["SourceApplicationName"].as_str(),
                ),
                (
                    Some(SNAPSHOT_OPERATION_SYSTEM_CREATE),
                    Some(SNAPSHOT_READY),
                    Some(name.as_str()),
                ),
                "case {case:?}: expected the capture to be reported as the service's own, got \
                 {snapshot:?}"
            );
            // The service takes its own snapshots inside the name space it reserves for them,
            // so a capture can never collide with a name a caller chose.
            let snapshot_name = snapshot["SnapshotName"].as_str().unwrap_or_default();
            assert!(
                snapshot_name.starts_with(RESERVED_SNAPSHOT_NAME_PREFIX),
                "case {case:?}: expected the capture to be named inside the reserved prefix, got \
                 {snapshot_name:?}"
            );
        }

        // Whatever the row, the capture is the SERVICE's: no snapshot of the application is
        // reported as one a caller asked for.
        let by_user = snapshots_initiated_by(&router, case, &name, "USER").await;
        assert!(
            by_user.is_empty(),
            "case {case:?}: no caller asked for a snapshot of {name}, got {by_user:?}"
        );
    }
}

/// RULE 2: the capture records the operation it was made for and the state in force BEFORE the
/// change, while a snapshot taken after the change reads the new state.
#[tokio::test]
async fn the_capture_records_the_operation_and_the_key_in_force_before_the_change() {
    let case = "the customer managed key of a running application changed";
    let router = router();
    let name = "system-snapshot-key-change";
    let body = application_body(
        name,
        Some(enhanced_snapshots()),
        Some(json!({"KeyType": "CUSTOMER_MANAGED_KEY", "KeyId": FIRST_KEY})),
        None,
    );
    create_application(&router, case, &body).await;
    start_running(&router, case, name).await;
    let version_before = version_in_force(&router, case, name).await;

    // The change: the application moves onto a second key of the caller's own.
    let current = version_in_force(&router, case, name).await;
    let (status, updated) = call(
        &router,
        "UpdateApplication",
        &json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": current,
            "ApplicationConfigurationUpdate": {
                "ApplicationEncryptionConfigurationUpdate": {
                    "KeyTypeUpdate": "CUSTOMER_MANAGED_KEY",
                    "KeyIdUpdate": SECOND_KEY,
                },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateApplication got {status} {updated}"
    );
    let application_operation_id = updated["OperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an OperationId, got {updated}"))
        .to_string();
    await_application_status(&router, case, name, "RUNNING").await;

    // Exactly one capture, and it is of the version the job was running on.
    let captured = snapshots_initiated_by(&router, case, name, SNAPSHOT_INITIATOR_SYSTEM).await;
    assert_eq!(
        captured.len(),
        1,
        "case {case:?}: expected one system snapshot behind the restart, got {captured:?}"
    );
    let snapshot = captured[0]["SnapshotName"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let details = snapshot_details(&router, case, &snapshot).await;
    assert_eq!(
        (
            details["SnapshotInitiator"].as_str(),
            details["SnapshotInitiatorOperation"].as_str(),
            details["SnapshotEncryptionConfigurationDescription"]["KeyType"].as_str(),
            details["SnapshotEncryptionConfigurationDescription"]["KeyId"].as_str(),
            details["SnapshotSourceDescription"]["SourceApplicationDescription"]
                ["ApplicationVersionId"]
                .as_i64(),
        ),
        (
            Some(SNAPSHOT_INITIATOR_SYSTEM),
            Some(SNAPSHOT_OPERATION_SYSTEM_CREATE),
            Some("CUSTOMER_MANAGED_KEY"),
            Some(FIRST_KEY),
            Some(version_before),
        ),
        "case {case:?}: expected the capture to report the state in force before the change, got \
         {details}"
    );

    // Its one snapshot operation names the application operation the capture was made for.
    let (status, operations) = call(
        &router,
        "ListSnapshotOperations",
        &json!({"SnapshotName": snapshot}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSnapshotOperations got {status} {operations}"
    );
    let listed = operations["SnapshotOperationInfoList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected the operation list, got {operations}"))
        .clone();
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the capture's single operation, got {listed:?}"
    );
    let operation_id = listed[0]["SnapshotOperationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let operation =
        await_snapshot_operation(&router, case, &snapshot, &operation_id, "SUCCESSFUL").await;
    assert_eq!(
        (
            operation["SnapshotOperation"].as_str(),
            operation["ApplicationOperationDescription"]["ApplicationOperationId"].as_str(),
            operation["ApplicationOperationDescription"]["ApplicationName"].as_str(),
        ),
        (
            Some(SNAPSHOT_OPERATION_SYSTEM_CREATE),
            Some(application_operation_id.as_str()),
            Some(name),
        ),
        "case {case:?}: expected the capture's operation to name the application operation, got \
         {operation}"
    );

    // ... and a snapshot taken AFTER the change is wrapped under the key now in force.
    let after = "taken-after-the-key-change";
    let (status, taken) = call(
        &router,
        "CreateSnapshot",
        &json!({"ApplicationName": name, "SnapshotName": after}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSnapshot got {status} {taken}"
    );
    let details = snapshot_details(&router, case, after).await;
    assert_eq!(
        (
            details["SnapshotEncryptionConfigurationDescription"]["KeyType"].as_str(),
            details["SnapshotEncryptionConfigurationDescription"]["KeyId"].as_str(),
        ),
        (Some("CUSTOMER_MANAGED_KEY"), Some(SECOND_KEY)),
        "case {case:?}: expected a snapshot taken after the change to read the new key, got \
         {details}"
    );
}

/// How one row's export names the encryption of the destination data.
enum DestinationKey {
    /// The request configures no destination encryption at all.
    Unconfigured,
    /// The key AWS owns, which is what the service encrypts under when a request names no key.
    AwsOwned,
    /// One of the keys of the caller's own this suite created, by index.
    CustomerManaged(usize),
}

/// RULE 3: the savepoint an export writes is in the destination bucket under the key the
/// export asked for, and holds this service's record of the snapshot it is of.
///
/// The rows span what the rule generalises over: the destination encryption the request
/// configured — none at all, the key AWS owns, and each of two keys of the caller's own, so the
/// key the object is stored under follows the request rather than one value.
#[tokio::test]
async fn an_exported_savepoint_is_written_under_the_key_the_export_asked_for() {
    // (case, the key the export's destination configuration names)
    let rows: [(&str, DestinationKey); 4] = [
        ("no destination encryption configured", DestinationKey::Unconfigured),
        ("the key AWS owns", DestinationKey::AwsOwned),
        ("a key of the caller's own", DestinationKey::CustomerManaged(0)),
        (
            "another key of the caller's own",
            DestinationKey::CustomerManaged(1),
        ),
    ];

    let setup = "the application the snapshots are taken of";
    let router = router_with_s3_and_kms();
    create_bucket(&router, BUCKET).await;
    // The object store resolves the key a write is to be encrypted under in KMS, so the keys a
    // row names are keys this account really holds.
    let keys = [
        create_kms_key(&router, setup).await,
        create_kms_key(&router, setup).await,
    ];
    let name = "exported-savepoint-keys";
    create_application(
        &router,
        setup,
        &application_body(name, Some(enhanced_snapshots()), None, None),
    )
    .await;
    start_running(&router, setup, name).await;

    for (index, (case, destination_key)) in rows.into_iter().enumerate() {
        let (encryption, expected_key) = match destination_key {
            DestinationKey::Unconfigured => (None, None),
            DestinationKey::AwsOwned => (Some(json!({"KeyType": "AWS_OWNED_KEY"})), None),
            DestinationKey::CustomerManaged(which) => (
                Some(json!({
                    "KeyType": "CUSTOMER_MANAGED_KEY",
                    "KeyId": keys[which],
                })),
                Some(keys[which].clone()),
            ),
        };

        let snapshot = format!("exported-savepoint-{index}");
        let (status, taken) = call(
            &router,
            "CreateSnapshot",
            &json!({"ApplicationName": name, "SnapshotName": snapshot}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateSnapshot got {status} {taken}"
        );
        let create_operation = taken["SnapshotOperationId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        await_snapshot_operation(&router, case, &snapshot, &create_operation, "SUCCESSFUL").await;

        let key_prefix = format!("exports/{index}/");
        let mut destination = json!({
            "DestinationType": "S3",
            "ExportRoleArn": SNAPSHOT_ROLE,
            "DestinationS3PrefixLocation": {
                "BucketARN": bucket_arn(BUCKET),
                "KeyPrefix": key_prefix,
            },
        });
        if let Some(encryption) = encryption {
            destination["DestinationEncryptionConfiguration"] = encryption;
        }
        let (status, exported) = call(
            &router,
            "ExportSnapshot",
            &json!({"SnapshotName": snapshot, "ExportDestinationConfiguration": destination}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ExportSnapshot got {status} {exported}"
        );
        let export_operation = exported["SnapshotOperationId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        await_snapshot_operation(&router, case, &snapshot, &export_operation, "SUCCESSFUL").await;

        // The object the completed export reports: under the prefix it reported, in the bucket
        // it was told to write to.
        let metadata =
            savepoint_metadata_key(&exported_savepoint_prefix(&key_prefix, &export_operation));
        assert!(
            await_object(&router, BUCKET, &metadata, SETTLE_DEADLINE).await,
            "case {case:?}: expected the export to have written {metadata} into {BUCKET}"
        );

        let (algorithm, key_id) = object_encryption(&router, BUCKET, &metadata).await;
        match expected_key.as_deref() {
            Some(key) => assert_eq!(
                (algorithm.as_deref(), key_id.as_deref()),
                (Some("aws:kms"), Some(key)),
                "case {case:?}: expected the object to be stored under the key the export named"
            ),
            // Data the service encrypts under the key AWS owns names no key of the caller's,
            // which leaves the destination's own default in force.
            None => assert_eq!(
                (algorithm.as_deref() == Some("aws:kms"), key_id.as_deref()),
                (false, None),
                "case {case:?}: expected no key of the caller's on the object, got \
                 {algorithm:?} {key_id:?}"
            ),
        }

        // And the object really holds the savepoint's record of the snapshot it is of, rather
        // than being an empty key.
        let held = object_body(&router, BUCKET, &metadata).await;
        let document: Value = serde_json::from_slice(&held).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected the savepoint metadata to be readable, got {error} for \
                 {:?}",
                String::from_utf8_lossy(&held)
            )
        });
        assert_eq!(
            (
                document["SnapshotName"].as_str(),
                document["SnapshotOperationId"].as_str(),
                document["SourceApplicationName"].as_str(),
            ),
            (
                Some(snapshot.as_str()),
                Some(export_operation.as_str()),
                Some(name),
            ),
            "case {case:?}: expected the metadata to record the snapshot it is of, got {document}"
        );
    }
}
