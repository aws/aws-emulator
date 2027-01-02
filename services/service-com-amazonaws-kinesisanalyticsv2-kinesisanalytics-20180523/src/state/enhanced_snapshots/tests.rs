// SPDX-License-Identifier: CC0-1.0

//! The rules the ENHANCED snapshot surface follows around the names it mints a snapshot under
//! and the Amazon S3 savepoint it exports and imports, driven end to end over the wire this
//! service speaks — with Amazon S3 mounted on the SAME engine for the two rules that cross into
//! it, so the object an export writes is the object an import reads.
//!
//! THE RULES, one test each:
//!
//! 1. the name space the service reserves for its own snapshots is reserved by PREFIX in any
//!    letter case, so a create or an import naming one is refused HTTP 400
//!    `InvalidArgumentException` whatever else the request carries and whatever status the
//!    application is in;
//! 2. a name this account already holds a snapshot under is refused HTTP 400
//!    `ResourceInUseException`, in the one sentence that quotes the name and the account the
//!    collision was resolved in, and the refusal leaves the snapshot that holds the name and
//!    its operation log untouched;
//! 3. the prefix an export reports is the key prefix the request named, the id of the
//!    operation that wrote the data and the data segment under it — composed from the request
//!    and the operation, so a prefix that already ends in a separator does not gain a second
//!    one — and the savepoint really is in the bucket under it, which is what lets an import
//!    read it back;
//! 4. an import whose source prefix holds no savepoint metadata is refused HTTP 400
//!    `InvalidArgumentException` and stores no snapshot at all;
//! 5. both operations that name an Amazon S3 location RESOLVE that location's bucket where
//!    Amazon S3 holds it, so a location naming a bucket the object store does not hold, or a
//!    `BucketARN` that names no bucket at all, is refused HTTP 400 `InvalidArgumentException`
//!    and leaves nothing stored;
//! 6. a snapshot reports the size of the state it captured: 0 while the capture is still
//!    running, and the size of the savepoint the snapshot holds from the instant it is READY.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::super::test_wire::{
    bucket_arn, call, create_application, create_body, create_bucket, error_code, error_message,
    object_body, object_content_length, object_is_held, router, router_with_s3, snapshot_details,
    stage_object, ACCOUNT,
};
use super::{exported_savepoint_prefix, savepoint_metadata_key, SAVEPOINT_METADATA_OBJECT};

/// The bucket every savepoint these suites write or read lives in.
const BUCKET: &str = "kda-savepoints";

/// The IAM role an export writes and an import reads as. No IAM is mounted here, so nothing is
/// known about it and it decides nothing.
const SNAPSHOT_ROLE: &str = "arn:aws:iam::000000000000:role/kda-snapshot-role";

/// How long a suite waits for a status the clock owes before giving up. Generous on purpose:
/// the waits below poll the CONDITION, so a slow host waits longer rather than failing.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);

/// An application that takes ENHANCED snapshots and is RUNNING, which is what `CreateSnapshot`
/// needs of it.
async fn running_enhanced_application(router: &MultiServiceRouter, case: &str, name: &str) {
    let body = create_body(
        name,
        Some(json!({
            "ApplicationCodeConfiguration": {
                "CodeContentType": "PLAINTEXT",
                "CodeContent": {"TextContent": "-- the application's code"},
            },
            "ApplicationSnapshotConfiguration": {
                "SnapshotsEnabled": true,
                "SnapshotMode": "ENHANCED_SNAPSHOTS",
            },
        })),
    );
    create_application(router, case, &body).await;
    let (status, started) = call(
        router,
        "StartApplication",
        &json!({ "ApplicationName": name }),
    )
    .await;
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
        let (status, answered) = call(
            router,
            "DescribeApplication",
            &json!({ "ApplicationName": name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeApplication got {status} {answered}"
        );
        let observed = answered["ApplicationDetail"]["ApplicationStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string();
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
            "case {case:?}: expected operation {operation_id} to settle at {settled}, got \
             {details}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An `ImportSnapshot` body reading a savepoint from `key_prefix` under this suite's bucket.
fn import_body(name: &str, key_prefix: &str) -> Value {
    json!({
        "SnapshotName": name,
        "ImportSourceConfiguration": {
            "SourceType": "S3",
            "ImportRoleArn": SNAPSHOT_ROLE,
            "SourceS3PrefixLocation": {
                "BucketARN": bucket_arn(BUCKET),
                "KeyPrefix": key_prefix,
            },
        },
    })
}

/// RULE 1: the reserved name space is reserved by PREFIX, in any letter case, for every
/// operation that mints a snapshot under a name the caller chose.
///
/// The rows differ along the LETTER CASE the prefix is written in and along where in the name
/// it falls — a name that only CONTAINS it is a name of the caller's own — and each row is
/// driven through both operations that mint a snapshot. The application is deliberately left
/// READY: the name is not a valid argument whatever status the application is in, which is why
/// a reserved name is refused about the NAME and not about the application.
#[tokio::test]
async fn the_reserved_snapshot_name_prefix_is_reserved_in_any_letter_case() {
    // (case, the snapshot name, reserved)
    let rows: [(&str, &str, bool); 6] = [
        ("the prefix as the service spells it", "SYSTEMSNAPSHOT-one", true),
        ("the prefix in lower case", "systemsnapshot-two", true),
        ("the prefix in mixed case", "SystemSnapshot-three", true),
        ("the prefix alone", "SYSTEMSNAPSHOT", true),
        ("the prefix inside the name", "keep-SYSTEMSNAPSHOT-four", false),
        ("a name of the caller's own", "system.snapshot-five", false),
    ];
    let refusal = |operation: &str| {
        format!(
            "SYSTEMSNAPSHOT prefix is not allowed to be used as snapshot name for {operation} \
             operation. please retry with a different name."
        )
    };

    let router = router();
    let application = "reserved-names";
    create_application(&router, "the application the names are minted under", &create_body(application, None)).await;

    for (case, snapshot, reserved) in rows {
        for operation in ["CreateSnapshot", "ImportSnapshot"] {
            let body = match operation {
                "CreateSnapshot" => {
                    json!({"ApplicationName": application, "SnapshotName": snapshot})
                }
                _ => import_body(snapshot, "savepoints/"),
            };
            let (status, answered) = call(&router, operation, &body).await;
            if reserved {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "InvalidArgumentException"),
                    "case {case:?} through {operation}: expected the reserved-name refusal, got \
                     {status} {answered}"
                );
                assert_eq!(
                    error_message(&answered),
                    refusal(operation),
                    "case {case:?} through {operation}: expected the reserved-name sentence, got \
                     {answered}"
                );
                continue;
            }
            // A name of the caller's own is NOT refused about the name: the create is refused
            // about the application it would snapshot (which is not running), and the import —
            // with no object store mounted to answer for its source — is served.
            assert_ne!(
                error_message(&answered),
                refusal(operation),
                "case {case:?} through {operation}: a name that only contains the prefix is the \
                 caller's own, got {status} {answered}"
            );
        }
    }
}

/// The prefix every savepoint RULE 2 imports from is staged under, so an import that reaches
/// the name check has a source the object store answers for.
const STAGED_SAVEPOINT_PREFIX: &str = "holds-a-savepoint/";

/// Mint a snapshot under `snapshot` through `operation` — the two operations that mint one
/// under a name the caller chose — and answer the id of the operation that minted it.
async fn hold_the_name(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    application: &str,
    snapshot: &str,
) -> String {
    let body = match operation {
        "CreateSnapshot" => json!({"ApplicationName": application, "SnapshotName": snapshot}),
        _ => import_body(snapshot, STAGED_SAVEPOINT_PREFIX),
    };
    let (status, held) = call(router, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the {operation} that holds the name got {status} {held}"
    );
    held["SnapshotOperationId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Look again until `snapshot` reports `settled`, and answer the `SnapshotInfoDetails` it
/// reported then.
async fn await_snapshot_status(
    router: &MultiServiceRouter,
    case: &str,
    snapshot: &str,
    settled: &str,
) -> Value {
    let give_up_at = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let details = snapshot_details(router, case, snapshot).await;
        if details["SnapshotStatus"].as_str() == Some(settled) {
            return details;
        }
        assert!(
            tokio::time::Instant::now() < give_up_at,
            "case {case:?}: expected {snapshot} to settle at {settled}, got {details}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// How many operations `ListSnapshotOperations` reports for `snapshot`.
async fn snapshot_operation_count(
    router: &MultiServiceRouter,
    case: &str,
    snapshot: &str,
) -> usize {
    let (status, answered) = call(
        router,
        "ListSnapshotOperations",
        &json!({ "SnapshotName": snapshot }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSnapshotOperations got {status} {answered}"
    );
    answered["SnapshotOperationInfoList"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE 2: a name this account already holds an enhanced snapshot under is a resource in use,
/// refused in the sentence the operation that COLLIDED with it words that collision with —
/// the create surface naming the snapshot and the account unquoted and closing with the
/// remedy, the import surface quoting both and closing at the account — and the refusal is
/// inert, leaving the snapshot that holds the name and its operation log exactly as they were.
///
/// A table rather than one case, because the rule generalises over WHICH operation minted the
/// snapshot that holds the name, WHICH operation collides with it, and the FORM of the name:
/// the rows cross both operations that mint a snapshot under a caller-chosen name and vary the
/// name along the characters `SnapshotV2Name`'s `^[a-zA-Z0-9_.-]+$` admits (dashes, underscores,
/// dots, mixed case — from `smithy_query(query="shape",shape="SnapshotV2Name")`) and along the
/// `@length` 1..100 ceiling that shape sets.
#[tokio::test]
async fn a_name_a_snapshot_already_holds_is_refused_as_in_use() {
    // A name exactly as long as `SnapshotV2Name`'s `@length` ceiling allows.
    let at_the_ceiling = format!("held-at-the-length-ceiling-{}", "n".repeat(73));
    // (case, the snapshot name, the operation that holds the name, the operation that collides)
    let rows: [(&str, &str, &str, &str); 5] = [
        (
            "a created snapshot's name, created over",
            "held-name",
            "CreateSnapshot",
            "CreateSnapshot",
        ),
        (
            "a created snapshot's name, imported over",
            "held_name.two",
            "CreateSnapshot",
            "ImportSnapshot",
        ),
        (
            "an imported snapshot's name, imported over",
            "Held.Name-Three",
            "ImportSnapshot",
            "ImportSnapshot",
        ),
        (
            "an imported snapshot's name, created over",
            "held_name_4",
            "ImportSnapshot",
            "CreateSnapshot",
        ),
        (
            "a name as long as the ceiling admits",
            at_the_ceiling.as_str(),
            "CreateSnapshot",
            "ImportSnapshot",
        ),
    ];

    let router = router_with_s3();
    create_bucket(&router, BUCKET).await;
    stage_object(
        &router,
        BUCKET,
        &savepoint_metadata_key(STAGED_SAVEPOINT_PREFIX),
    )
    .await;
    let application = "snapshot-name-collision";
    running_enhanced_application(&router, "the application the names are minted under", application)
        .await;

    for (case, snapshot, held_by, collided_by) in rows {
        let holding = hold_the_name(&router, case, held_by, application, snapshot).await;
        await_snapshot_operation(&router, case, snapshot, &holding, "SUCCESSFUL").await;
        let before = await_snapshot_status(&router, case, snapshot, "READY").await;
        let operations_before = snapshot_operation_count(&router, case, snapshot).await;

        let body = match collided_by {
            "CreateSnapshot" => json!({"ApplicationName": application, "SnapshotName": snapshot}),
            _ => import_body(snapshot, STAGED_SAVEPOINT_PREFIX),
        };
        let (status, again) = call(&router, collided_by, &body).await;
        assert_eq!(
            (status, error_code(&again).as_str()),
            (400, "ResourceInUseException"),
            "case {case:?} through {collided_by}: expected the collision to be refused, got \
             {status} {again}"
        );
        // Each operation keeps the wording AWS refuses the collision with on that surface.
        let expected_message = if collided_by == "CreateSnapshot" {
            format!(
                "Snapshot with name {snapshot} already exists under account {ACCOUNT}. Delete \
                 the existing snapshot before reusing the name."
            )
        } else {
            format!("A snapshot named '{snapshot}' already exists in account '{ACCOUNT}'.")
        };
        assert_eq!(
            error_message(&again),
            expected_message,
            "case {case:?} through {collided_by}: expected the name-collision sentence of that \
             operation, got {again}"
        );

        // The refusal is inert: the snapshot that holds the name is exactly as it was — read
        // ONCE, with no waiting, so a status the refusal moved is a mismatch here rather than a
        // deadline — and its operation log gained nothing.
        let after = snapshot_details(&router, case, snapshot).await;
        assert_eq!(
            (
                after["SnapshotArn"].as_str(),
                after["SnapshotStatus"].as_str(),
                after["SnapshotInitiatorOperation"].as_str(),
                after["SnapshotCreationTimestamp"].as_f64(),
            ),
            (
                before["SnapshotArn"].as_str(),
                Some("READY"),
                before["SnapshotInitiatorOperation"].as_str(),
                before["SnapshotCreationTimestamp"].as_f64(),
            ),
            "case {case:?} through {collided_by}: the refusal must leave the held snapshot as it \
             was, got {after} from {before}"
        );
        let operations_after = snapshot_operation_count(&router, case, snapshot).await;
        assert_eq!(
            operations_after, operations_before,
            "case {case:?} through {collided_by}: the refusal must record no operation, got \
             {operations_after} after {operations_before}"
        );
    }
}

/// RULE 3, the composition itself, over the key prefixes a request can carry.
///
/// A table rather than one case, because what the rule generalises over is the SHAPE of the key
/// prefix the request named: the service appends its unique part to the prefix exactly as
/// given, so a prefix that ends in a separator keeps one and a prefix that does not keeps none.
#[test]
fn the_exported_prefix_appends_the_operation_and_the_data_segment() {
    // (case, the key prefix, the expected exported prefix)
    let rows: [(&str, &str, &str); 4] = [
        (
            "a prefix ending in a separator",
            "exports/",
            "exports/an-operation/data/",
        ),
        (
            "a prefix ending in a name",
            "exports/one",
            "exports/onean-operation/data/",
        ),
        (
            "a nested prefix",
            "team/exports/nightly/",
            "team/exports/nightly/an-operation/data/",
        ),
        ("the bucket's own root", "/", "/an-operation/data/"),
    ];
    for (case, key_prefix, expected) in rows {
        let composed = exported_savepoint_prefix(key_prefix, "an-operation");
        assert_eq!(
            composed, expected,
            "case {case:?}: expected {expected:?}, got {composed:?}"
        );
        assert_eq!(
            savepoint_metadata_key(&composed),
            format!("{expected}{SAVEPOINT_METADATA_OBJECT}"),
            "case {case:?}: the savepoint metadata sits inside the prefix the export wrote"
        );
    }
}

/// RULE 3 end to end, and the round trip RULE 4 is the complement of: the prefix a completed
/// export reports is the one the savepoint was really written under, and an import of that
/// prefix is served and stores a snapshot a reader reports.
#[tokio::test]
async fn an_exported_savepoint_is_in_the_bucket_under_the_prefix_the_export_reports() {
    let case = "an export of a READY snapshot, imported back";
    let router = router_with_s3();
    create_bucket(&router, BUCKET).await;
    let application = "exported-savepoint";
    running_enhanced_application(&router, case, application).await;

    let snapshot = "exported-savepoint-one";
    let (status, taken) = call(
        &router,
        "CreateSnapshot",
        &json!({"ApplicationName": application, "SnapshotName": snapshot}),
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
    await_snapshot_operation(&router, case, snapshot, &create_operation, "SUCCESSFUL").await;

    let key_prefix = "exports/";
    let (status, exported) = call(
        &router,
        "ExportSnapshot",
        &json!({
            "SnapshotName": snapshot,
            "ExportDestinationConfiguration": {
                "DestinationType": "S3",
                "ExportRoleArn": SNAPSHOT_ROLE,
                "DestinationS3PrefixLocation": {
                    "BucketARN": bucket_arn(BUCKET),
                    "KeyPrefix": key_prefix,
                },
            },
        }),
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
    let details =
        await_snapshot_operation(&router, case, snapshot, &export_operation, "SUCCESSFUL").await;

    let reported = details["SnapshotDestinationLocationDescription"]["S3PrefixLocation"]
        ["ExportedPrefix"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        reported,
        exported_savepoint_prefix(key_prefix, &export_operation),
        "case {case:?}: expected the prefix, the operation id and the data segment, got {details}"
    );
    // ... and the savepoint really is there: what the operation reports addresses the data, and
    // the object carries the savepoint's own record rather than being an empty key — a
    // zero-length `_metadata` is not a savepoint.
    let metadata = savepoint_metadata_key(&reported);
    assert!(
        object_is_held(&router, BUCKET, &metadata).await,
        "case {case:?}: expected the export to have written {metadata} into {BUCKET}"
    );
    let headed = object_content_length(&router, BUCKET, &metadata).await;
    let held = object_body(&router, BUCKET, &metadata).await;
    assert_eq!(
        (headed > 0, headed),
        (true, held.len() as i64),
        "case {case:?}: expected {metadata} to head back the length of the savepoint record it \
         holds, got {headed} for {} byte(s)",
        held.len()
    );

    // The round trip: an import of the prefix the export reported is served, and the snapshot it
    // stores is one a reader reports from the location it was read from.
    let imported_name = "exported-savepoint-reimported";
    let (status, imported) = call(&router, "ImportSnapshot", &import_body(imported_name, &reported)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ImportSnapshot of the exported prefix got {status} {imported}"
    );
    let (status, described) = call(
        &router,
        "DescribeSnapshot",
        &json!({ "SnapshotName": imported_name }),
    )
    .await;
    assert_eq!(
        (
            status,
            described["SnapshotInfoDetails"]["SnapshotSourceDescription"]["S3PrefixLocation"]
                ["KeyPrefix"]
                .as_str(),
        ),
        (200, Some(reported.as_str())),
        "case {case:?}: expected the imported snapshot to report where it was read from, got \
         {status} {described}"
    );
}

/// RULE 4: a source prefix the object store holds no savepoint metadata under is refused, and
/// nothing is stored for it.
///
/// The rows differ along WHAT the store holds under the prefix: nothing at all, an object that
/// is not the savepoint's metadata, and — the complement — the metadata itself, which is served.
#[tokio::test]
async fn an_import_needs_a_savepoint_under_the_source_prefix() {
    let router = router_with_s3();
    create_bucket(&router, BUCKET).await;
    stage_object(&router, BUCKET, "holds-a-savepoint/_metadata").await;
    stage_object(&router, BUCKET, "holds-other-data/part-0000").await;

    // (case, the source key prefix, refused)
    let rows: [(&str, &str, bool); 4] = [
        ("a prefix nothing was written under", "holds-nothing/", true),
        (
            "a prefix holding data that is not a savepoint",
            "holds-other-data/",
            true,
        ),
        ("a prefix holding the savepoint metadata", "holds-a-savepoint/", false),
        (
            // The metadata object sits inside the directory the prefix names, so a prefix
            // written without the trailing separator names the same savepoint.
            "the same prefix without its trailing separator",
            "holds-a-savepoint",
            false,
        ),
    ];
    let refusal = "The specified S3 path does not contain a valid flink savepoint. Please \
                   provide the S3 path to a valid flink savepoint directory";

    for (index, (case, key_prefix, refused)) in rows.into_iter().enumerate() {
        let name = format!("savepoint-source-{index}");
        let (status, answered) = call(&router, "ImportSnapshot", &import_body(&name, key_prefix)).await;
        if !refused {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the import to be served, got {status} {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected the import to be refused, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            refusal,
            "case {case:?}: expected the invalid-savepoint refusal, got {answered}"
        );
        // A refused import stores no snapshot at all.
        let (status, described) = call(&router, "DescribeSnapshot", &json!({ "SnapshotName": name })).await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused import must store no snapshot, got {status} {described}"
        );
    }
}

/// The bucket name this account's object store does NOT hold, so a location naming it is one
/// Amazon S3 answers for with no such bucket.
const ABSENT_BUCKET: &str = "kda-no-such-savepoint-bucket";

/// An `ExportSnapshot` body writing `snapshot` to `bucket_arn` under `key_prefix` — the bucket
/// stated as the ARN the request carries, so a row can name one the object store does not hold.
fn export_to(snapshot: &str, bucket_arn: &str, key_prefix: &str) -> Value {
    json!({
        "SnapshotName": snapshot,
        "ExportDestinationConfiguration": {
            "DestinationType": "S3",
            "ExportRoleArn": SNAPSHOT_ROLE,
            "DestinationS3PrefixLocation": {
                "BucketARN": bucket_arn,
                "KeyPrefix": key_prefix,
            },
        },
    })
}

/// An `ImportSnapshot` body reading `snapshot` from `bucket_arn` under `key_prefix`, by the same
/// reading as [`export_to`].
fn import_from(snapshot: &str, bucket_arn: &str, key_prefix: &str) -> Value {
    json!({
        "SnapshotName": snapshot,
        "ImportSourceConfiguration": {
            "SourceType": "S3",
            "ImportRoleArn": SNAPSHOT_ROLE,
            "SourceS3PrefixLocation": {
                "BucketARN": bucket_arn,
                "KeyPrefix": key_prefix,
            },
        },
    })
}

/// RULE 5: a snapshot location's bucket is resolved where Amazon S3 holds it, so the location
/// the object store answers for is served and the one it does not is refused, with nothing
/// stored for the refusal.
///
/// The rows span what the rule generalises over: WHICH operation named the location (each of
/// the two that do), and what the `BucketARN` resolves to in the object store — a bucket it
/// holds, a bucket it does not, and a value that names no bucket at all, which is a location
/// that could never be read or written whatever the store holds.
#[tokio::test]
async fn a_snapshot_location_is_resolved_where_the_object_store_holds_its_bucket() {
    let setup = "the application the exported snapshot is taken of";
    let router = router_with_s3();
    create_bucket(&router, BUCKET).await;
    stage_object(&router, BUCKET, "resolved-savepoint/_metadata").await;
    let application = "snapshot-location";
    running_enhanced_application(&router, setup, application).await;
    let snapshot = "snapshot-location-source";
    hold_the_name(&router, setup, "CreateSnapshot", application, snapshot).await;
    await_snapshot_status(&router, setup, snapshot, "READY").await;

    // The sentences this service words a location refusal with, as the caller reads them: the
    // bucket Amazon S3 answered it does not hold, and a value that is not a bucket ARN.
    let missing = |arn: &str| {
        format!(
            "Bucket '{arn}' does not exist. The bucket must be owned by your account and must \
             be in the same Region as the request."
        )
    };
    let not_a_bucket =
        |arn: &str| format!("The BucketARN '{arn}' is not the ARN of an Amazon S3 bucket");

    let held = bucket_arn(BUCKET);
    let absent = bucket_arn(ABSENT_BUCKET);
    // A well-formed Amazon S3 ARN carrying no bucket at all: the resource part is empty, so the
    // value names no location.
    let nameless = "arn:aws:s3:::".to_string();

    // (case, the operation, the BucketARN the request carries, the refusal it earns)
    let rows: [(&str, &str, &str, Option<String>); 6] = [
        (
            "an export to a bucket the object store holds",
            "ExportSnapshot",
            held.as_str(),
            None,
        ),
        (
            "an import from a prefix of that bucket holding a savepoint",
            "ImportSnapshot",
            held.as_str(),
            None,
        ),
        (
            "an export to a bucket the object store does not hold",
            "ExportSnapshot",
            absent.as_str(),
            Some(missing(&absent)),
        ),
        (
            "an import from a bucket the object store does not hold",
            "ImportSnapshot",
            absent.as_str(),
            Some(missing(&absent)),
        ),
        (
            "an export to a BucketARN naming no bucket",
            "ExportSnapshot",
            nameless.as_str(),
            Some(not_a_bucket(&nameless)),
        ),
        (
            "an import from a BucketARN naming no bucket",
            "ImportSnapshot",
            nameless.as_str(),
            Some(not_a_bucket(&nameless)),
        ),
    ];

    for (index, (case, operation, bucket, refusal)) in rows.into_iter().enumerate() {
        let imported = format!("snapshot-location-imported-{index}");
        let body = match operation {
            "ExportSnapshot" => export_to(snapshot, bucket, "exports/resolved/"),
            _ => import_from(&imported, bucket, "resolved-savepoint/"),
        };
        let (status, answered) = call(&router, operation, &body).await;
        let Some(refusal) = refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the location to be served, got {status} {answered}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected the location to be refused, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            refusal,
            "case {case:?}: expected the refusal to state what the location is, got {answered}"
        );
        if operation == "ImportSnapshot" {
            // A refused import stores no snapshot at all.
            let (status, described) = call(
                &router,
                "DescribeSnapshot",
                &json!({ "SnapshotName": imported }),
            )
            .await;
            assert_eq!(
                (status, error_code(&described).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: a refused import must store no snapshot, got {status} {described}"
            );
        }
    }
}

/// RULE 6: a snapshot's reported size is 0 while its capture is still running and the size of
/// the state it captured from the instant that capture completes — so it is read off what the
/// snapshot HOLDS and is not a number chosen for it.
///
/// The rows span what the rule generalises over: WHICH operation minted the snapshot (each of
/// the two that mint one under a name the caller chose) and how much state the capture holds,
/// which the rows vary through the snapshot the savepoint is of — a bigger record is a bigger
/// size. Every row is read twice once READY, because a size that moved between reads would be
/// decided by the reading rather than by the state, and every row is EXPORTED, because the
/// number only means something if it is the length of the savepoint object a client can then
/// fetch out of the bucket.
#[tokio::test]
async fn a_snapshot_is_sized_by_the_state_it_holds_once_it_is_ready() {
    let case = "snapshot sizes";
    let router = router_with_s3();
    create_bucket(&router, BUCKET).await;
    // The savepoint an imported row reads: an import resolves its source before it stores
    // anything, so the prefix it names has to hold one.
    stage_object(&router, BUCKET, "savepoints/_metadata").await;
    let application = "sized-snapshots";
    running_enhanced_application(&router, case, application).await;

    // (case, the operation that mints it, the name the savepoint is recorded under)
    let rows: [(&str, &str, &str); 4] = [
        ("a created snapshot", "CreateSnapshot", "sized-create"),
        (
            "a created snapshot holding more state",
            "CreateSnapshot",
            "sized-create-with-a-considerably-longer-name",
        ),
        ("an imported snapshot", "ImportSnapshot", "sized-import"),
        (
            "an imported snapshot holding more state",
            "ImportSnapshot",
            "sized-import-with-a-considerably-longer-name",
        ),
    ];

    let mut sizes: Vec<(&str, i64)> = Vec::new();
    for (index, (row, operation, snapshot)) in rows.into_iter().enumerate() {
        let body = match operation {
            "CreateSnapshot" => {
                json!({"ApplicationName": application, "SnapshotName": snapshot})
            }
            _ => import_body(snapshot, "savepoints/"),
        };
        let (status, minted) = call(&router, operation, &body).await;
        assert_eq!(
            status, 200,
            "case {row:?}: {operation} must be served, got {status} {minted}"
        );

        // While the capture is still running the snapshot holds no state, which is the size the
        // member reports. A host slow enough to settle it first reports the size it then holds.
        let captured = snapshot_details(&router, case, snapshot).await;
        if captured["SnapshotStatus"].as_str() != Some("READY") {
            assert_eq!(
                captured["SnapshotSizeInBytes"].as_i64(),
                Some(0),
                "case {row:?}: a snapshot still being captured holds no state, got {captured}"
            );
        }

        let ready = await_snapshot_status(&router, case, snapshot, "READY").await;
        let size = ready["SnapshotSizeInBytes"].as_i64().unwrap_or_default();
        assert!(
            size > 0,
            "case {row:?}: a READY snapshot reports the size of the state it holds, got {ready}"
        );
        // Read again: the size is the snapshot's, so it does not move between reads.
        let re_read = snapshot_details(&router, case, snapshot).await;
        assert_eq!(
            re_read["SnapshotSizeInBytes"].as_i64(),
            Some(size),
            "case {row:?}: the size must not move between reads, got {re_read} after {size}"
        );

        // The size is of REAL bytes: an export of the snapshot puts the savepoint it holds in
        // the bucket, and what the object store heads back for that object is the size the
        // snapshot reported.
        let key_prefix = format!("exports/sized-{index}/");
        let (status, exported) = call(
            &router,
            "ExportSnapshot",
            &export_to(snapshot, &bucket_arn(BUCKET), &key_prefix),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {row:?}: ExportSnapshot must be served, got {status} {exported}"
        );
        let export_operation = exported["SnapshotOperationId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let details =
            await_snapshot_operation(&router, case, snapshot, &export_operation, "SUCCESSFUL")
                .await;
        let reported = details["SnapshotDestinationLocationDescription"]["S3PrefixLocation"]
            ["ExportedPrefix"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let metadata = savepoint_metadata_key(&reported);
        assert!(
            object_is_held(&router, BUCKET, &metadata).await,
            "case {row:?}: expected the export to have written {metadata} into {BUCKET}"
        );
        let length = object_content_length(&router, BUCKET, &metadata).await;
        assert_eq!(
            length, size,
            "case {row:?}: the snapshot's size is the length of the savepoint a client fetches, \
             got {length} for a snapshot reporting {size}"
        );
        sizes.push((row, size));
    }

    // The size follows the state: within each pair, the snapshot holding the bigger record
    // reports the bigger size.
    for pair in sizes.chunks(2) {
        let [(smaller, small), (larger, large)] = pair else {
            continue;
        };
        assert!(
            large > small,
            "case {larger:?}: expected a bigger size than {smaller:?}, got {large} after {small}"
        );
    }
}
