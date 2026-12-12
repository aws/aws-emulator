// SPDX-License-Identifier: CC0-1.0

//! The STATISTICS a table migration reports, counted at the migration's SOURCE: a Glue Data
//! Catalog table is registered over a prefix of a general purpose bucket, objects are put
//! under it, and the migration of that table into an S3 Tables table is read back through
//! `GetTableMigration`.
//!
//! THE RULE UNDER TEST: the counts a migration reports are counted from the objects standing
//! under its source table's own location — the objects found there
//! (`planningStats.objectsScanned`), the ones the plan covers (`planningStats.objectsPlanned`:
//! the data objects, which for a partitioned table are the ones standing in its partitions),
//! the partitions those stand under (`planningStats.partitionCount`) and what became of them
//! (`migrationStats`) — and they are reported from the instant planning finished, which is
//! when `hasValidPlan` becomes answerable. A migration that ended in `succeeded` migrated
//! every object its plan covers, so `objectsMigrated` equals `objectsPlanned`, with nothing
//! failed and nothing left pending; a sync counts every object the source holds when the sync
//! runs, "including objects that earlier migrations migrated", and the earlier migration's own
//! counts do not move when it does.
//!
//! Three services have to agree for that to hold — Glue holds the table whose location the
//! source is, Amazon S3 holds the objects standing there, and S3 Tables runs the migration and
//! answers for it — so the suite lives here rather than in any of their crates, over ONE engine
//! exactly as `core/router/src/lib.rs` mounts them.
//!
//! Nothing here writes into a store to arrange what it asserts, and no expectation is a value
//! this emulator invented: every source object is one a `PutObject` of this suite stored, every
//! table is one Glue's own `CreateTable` registered, and every count asserted is the number of
//! those objects the rule covers, read back through `GetTableMigration`.
//!
//! The rows differ along what the rule generalises over: how many objects stand under the
//! location, whether any of them is a marker no plan covers, how deep under the location they
//! stand, how many partition keys the table declares, whether the registered location carries
//! the trailing separator, and a location nothing stands under at all.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::cloudformation_provisions_s3tables_table_buckets::{label, s3tables};
use super::events_rule_firehose_target_delivery::{send, REGION};
use super::firehose_buffer_flush_carries_mid_interval_arrivals::json_call;

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The general purpose bucket every source table of this suite is registered over.
const SOURCE_BUCKET: &str = "s3tables-migration-source-objects";

/// The Data Catalog database every source table is registered in.
const DATABASE: &str = "migration_source";

/// The namespace of the table bucket every migration here migrates into.
const NAMESPACE: &str = "migrated";

/// The bucket a migration writes its reports to, in the one form the model admits for the
/// member (`S3BucketARN`).
const REPORT_BUCKET: &str = "arn:aws:s3:::s3tables-migration-reports";

/// The states a migration has ENDED in, which it moves no further from (`MigrationState`).
const ENDED_STATES: [&str; 3] = ["succeeded", "failed", "cancelled"];

/// How long a poll keeps looking for a migration to end. GENEROUS: it waits for the CONDITION
/// and asserts nothing about how long the host took to get there.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The storage format of a source table, which the migration documents as the one it migrates
/// ("whose data is stored as Parquet", `GlueTableSource`).
const PARQUET_INPUT_FORMAT: &str = "org.apache.hadoop.hive.ql.io.parquet.MapredParquetInputFormat";

/// The output format such a table carries beside it.
const PARQUET_OUTPUT_FORMAT: &str =
    "org.apache.hadoop.hive.ql.io.parquet.MapredParquetOutputFormat";

/// The serialization library of a table whose objects are Parquet.
const PARQUET_SERDE: &str = "org.apache.hadoop.hive.ql.io.parquet.serde.ParquetHiveSerDe";

/// Glue, Amazon S3 and S3 Tables mounted on ONE shared engine, the way the router mounts every
/// service: the table Glue holds is the source the migration reads, and the objects Amazon S3
/// holds under its location are the objects the migration counts.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_s3tables_s3tablebuckets::EmulatedService::new(engine),
    );
    router
}

/// The role every migration here is started with, in the one form the model admits
/// (`RoleArn`).
fn migration_role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/s3tables-migration")
}

/// One row: a source table, the objects standing under its location, and the counts a
/// migration of it must report.
struct Row {
    /// What this row is about, named in every assertion it makes.
    case: &'static str,
    /// The source table this row registers, which is also the prefix of [`SOURCE_BUCKET`] it
    /// is registered over and the name of the destination table.
    table: &'static str,
    /// The partition keys the source table declares.
    partition_keys: &'static [&'static str],
    /// Whether the registered `StorageDescriptor$Location` carries the trailing separator.
    trailing_separator: bool,
    /// The keys this row puts under that prefix, relative to it.
    objects: &'static [&'static str],
    /// The objects a migration of it must report having FOUND under the location.
    scanned: i64,
    /// The objects its plan must cover.
    planned: i64,
    /// The partitions those stand under.
    partitions: i64,
}

/// The rows: one per way the objects of a source table stand under its location.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one object under an unpartitioned table's location, registered without the \
                   trailing separator",
            table: "orders",
            partition_keys: &[],
            trailing_separator: false,
            objects: &["part-00000.parquet"],
            scanned: 1,
            planned: 1,
            partitions: 0,
        },
        Row {
            case: "the markers a writer leaves beside the data, which the plan covers none of",
            table: "clicks",
            partition_keys: &[],
            trailing_separator: true,
            objects: &[
                "part-00000.parquet",
                "part-00001.parquet",
                "_SUCCESS",
                ".part-00002.parquet.crc",
            ],
            scanned: 4,
            planned: 2,
            partitions: 0,
        },
        Row {
            case: "a table partitioned by one key, whose plan covers the objects standing in \
                   its partitions",
            table: "hits",
            partition_keys: &["dt"],
            trailing_separator: true,
            objects: &[
                "dt=2026-01-01/part-00000.parquet",
                "dt=2026-01-01/part-00001.parquet",
                "dt=2026-01-02/part-00000.parquet",
                "part-00000.parquet",
            ],
            scanned: 4,
            planned: 3,
            partitions: 2,
        },
        Row {
            case: "a table partitioned by two keys",
            table: "sessions",
            partition_keys: &["dt", "region"],
            trailing_separator: false,
            objects: &[
                "dt=2026-01-01/region=eu-west-1/part-00000.parquet",
                "dt=2026-01-01/region=us-west-2/part-00000.parquet",
            ],
            scanned: 2,
            planned: 2,
            partitions: 2,
        },
        Row {
            case: "objects in a sub-prefix of an unpartitioned table's location",
            table: "invoices",
            partition_keys: &[],
            trailing_separator: true,
            objects: &["nested/part-00000.parquet", "part-00000.parquet"],
            scanned: 2,
            planned: 2,
            partitions: 0,
        },
        Row {
            case: "a location nothing stands under",
            table: "returns",
            partition_keys: &[],
            trailing_separator: true,
            objects: &[],
            scanned: 0,
            planned: 0,
            partitions: 0,
        },
    ]
}

/// The general purpose bucket every source table of this suite stands in.
async fn given_source_bucket(router: &MultiServiceRouter, case: &str) {
    let (status, body) = send(
        router,
        "s3",
        "PUT",
        &format!("/{SOURCE_BUCKET}"),
        &[],
        format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: creating s3://{SOURCE_BUCKET} must succeed, got {status} {}",
        String::from_utf8_lossy(&body)
    );
}

/// One source object, stored through Amazon S3's own `PutObject`.
///
/// What the statistics count is OBJECTS, not the rows inside one, so each body is only the
/// framing of the format the table declares — distinct per object, so no two keys could be one
/// object the store overwrote.
async fn given_source_object(router: &MultiServiceRouter, case: &str, key: &str, body: &str) {
    let (status, answered) = send(
        router,
        "s3",
        "PUT",
        &format!("/{SOURCE_BUCKET}/{key}"),
        &[],
        format!("PAR1{body}PAR1").into_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: storing s3://{SOURCE_BUCKET}/{key} must succeed, got {status} {}",
        String::from_utf8_lossy(&answered)
    );
}

/// The `StorageDescriptor$Location` a row's table is registered at.
fn location_of(row: &Row) -> String {
    if row.trailing_separator {
        format!("s3://{SOURCE_BUCKET}/{}/", row.table)
    } else {
        format!("s3://{SOURCE_BUCKET}/{}", row.table)
    }
}

/// Register a row's source table through the Data Catalog's own API: the external Hive table
/// over Parquet that a migration's source is, at the prefix this row's objects stand under.
async fn given_source_table(router: &MultiServiceRouter, row: &Row) {
    let partition_keys: Vec<Value> = row
        .partition_keys
        .iter()
        .map(|key| json!({ "Name": key, "Type": "string" }))
        .collect();
    let mut input = json!({
        "Name": row.table,
        "TableType": "EXTERNAL_TABLE",
        "Parameters": { "classification": "parquet", "EXTERNAL": "TRUE" },
        "StorageDescriptor": {
            "Location": location_of(row),
            "Columns": [{ "Name": "id", "Type": "bigint" }],
            "InputFormat": PARQUET_INPUT_FORMAT,
            "OutputFormat": PARQUET_OUTPUT_FORMAT,
            "SerdeInfo": { "SerializationLibrary": PARQUET_SERDE },
        },
    });
    if !partition_keys.is_empty() {
        input["PartitionKeys"] = Value::Array(partition_keys);
    }
    json_call(
        router,
        row.case,
        "glue",
        "AWSGlue.CreateTable",
        json!({ "DatabaseName": DATABASE, "TableInput": input }),
    )
    .await;
}

/// The table bucket and namespace every migration here migrates into, by the ARN S3 Tables
/// minted for the bucket.
async fn given_table_bucket(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = s3tables(
        router,
        REGION,
        "PUT",
        "/buckets",
        Some(&json!({ "name": name })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateTableBucket must succeed, got {status} {created}"
    );
    let arn = created["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateTableBucket answers an arn, got {created}"))
        .to_string();
    let (status, answered) = s3tables(
        router,
        REGION,
        "PUT",
        &format!("/namespaces/{}", label(&arn)),
        Some(&json!({ "namespace": [NAMESPACE] })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateNamespace must succeed, got {status} {answered}"
    );
    arn
}

/// Start the migration of a row's source table into a table of `bucket_arn`, and answer the
/// migration id S3 Tables minted for it.
async fn start_migration(router: &MultiServiceRouter, bucket_arn: &str, row: &Row) -> String {
    let (status, started) = s3tables(
        router,
        REGION,
        "POST",
        "/start-table-migration",
        Some(&json!({
            "roleARN": migration_role(),
            "sourceType": "glueTable",
            "source": {
                "glueTable": {
                    "catalogId": ACCOUNT,
                    "databaseName": DATABASE,
                    "tableName": row.table,
                },
            },
            "destinationTable": {
                "tableBucketARN": bucket_arn,
                "namespace": NAMESPACE,
                "name": row.table,
            },
            "migrationOutput": { "bucket": REPORT_BUCKET },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {:?}: StartTableMigration must answer its modelled 202, got {status} {started}",
        row.case
    );
    started["migrationId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: StartTableMigration answers a migrationId, got {started}",
                row.case
            )
        })
        .to_string()
}

/// One `GetTableMigration` read, required to be served.
async fn read_migration(router: &MultiServiceRouter, case: &str, migration_id: &str) -> Value {
    let (status, read) = s3tables(
        router,
        REGION,
        "GET",
        &format!("/get-table-migration?migrationId={migration_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetTableMigration must succeed, got {status} {read}"
    );
    read
}

/// The read of the migration `migration_id` once it has ENDED, looked for until it has.
///
/// Every read on the way is held to the rule's own timing: the statistics are "set when
/// planning finishes", which is the same instant `hasValidPlan` becomes answerable, so a read
/// carries both or neither.
async fn settled(router: &MultiServiceRouter, case: &str, migration_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = read_migration(router, case, migration_id).await;
        let planned = read.get("hasValidPlan").is_some();
        let stats = read.get("migrationStats").is_some();
        assert_eq!(
            stats, planned,
            "case {case:?}: the statistics are set when planning finishes, so a read carries \
             them exactly when it answers hasValidPlan, got {read}"
        );
        let state = read["state"].as_str().unwrap_or_default().to_string();
        if ENDED_STATES.contains(&state.as_str()) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the migration must end, got {state:?} with {read}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The three counts of a read's `migrationStats`, as the assertions below compare them.
fn migration_stats(read: &Value) -> (Option<i64>, Option<i64>, Option<i64>) {
    let stats = &read["migrationStats"];
    (
        stats["objectsMigrated"].as_i64(),
        stats["objectsFailedMigration"].as_i64(),
        stats["objectsPendingMigration"].as_i64(),
    )
}

/// The three counts of a read's `planningStats`.
fn planning_stats(read: &Value) -> (Option<i64>, Option<i64>, Option<i64>) {
    let stats = &read["planningStats"];
    (
        stats["objectsScanned"].as_i64(),
        stats["objectsPlanned"].as_i64(),
        stats["partitionCount"].as_i64(),
    )
}

/// RULE: a migration's statistics are counted from the objects standing under its source
/// table's location — found, planned, and the partitions they stand under — and a migration
/// that ended in `succeeded` reports every planned object as migrated, none failed and none
/// pending.
#[tokio::test]
async fn migration_statistics_count_the_objects_under_the_source_tables_location() {
    let router = emulator();
    let rows = rows();
    given_source_bucket(&router, "the source bucket").await;
    json_call(
        &router,
        "the source database",
        "glue",
        "AWSGlue.CreateDatabase",
        json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    let bucket_arn = given_table_bucket(&router, "the destination bucket", "migration-stats").await;

    // Every row's source is arranged and its migration started before any of them is polled,
    // so the migrations run their clock-owed states alongside each other.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        given_source_table(&router, row).await;
        for (index, key) in row.objects.iter().enumerate() {
            given_source_object(
                &router,
                row.case,
                &format!("{}/{key}", row.table),
                &format!("{}-{index}", row.table),
            )
            .await;
        }
        let migration_id = start_migration(&router, &bucket_arn, row).await;
        started.push((row, migration_id));
    }

    for (row, migration_id) in &started {
        let read = settled(&router, row.case, migration_id).await;
        assert_eq!(
            read["state"].as_str(),
            Some("succeeded"),
            "case {:?}: the migration must end in succeeded, got {read}",
            row.case
        );
        assert_eq!(
            planning_stats(&read),
            (Some(row.scanned), Some(row.planned), Some(row.partitions)),
            "case {:?}: planning reports the objects it found under the source table's \
             location, the ones its plan covers and the partitions they stand under, got {read}",
            row.case
        );
        assert_eq!(
            migration_stats(&read),
            (Some(row.planned), Some(0), Some(0)),
            "case {:?}: a succeeded migration migrated every planned object, with none failed \
             and none pending, got {read}",
            row.case
        );
    }
}

/// RULE: a sync counts every object its source holds when the sync runs, the objects earlier
/// migrations migrated included, and the earlier migration's own counts — set when ITS
/// planning finished — do not move when the source grows.
#[tokio::test]
async fn a_syncs_statistics_count_every_object_its_source_holds_when_it_runs() {
    let case = "a sync after one more object was put under the source table's location";
    let router = emulator();
    let row = Row {
        case,
        table: "orders",
        partition_keys: &[],
        trailing_separator: true,
        objects: &["part-00000.parquet"],
        scanned: 1,
        planned: 1,
        partitions: 0,
    };
    given_source_bucket(&router, case).await;
    json_call(
        &router,
        case,
        "glue",
        "AWSGlue.CreateDatabase",
        json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    given_source_table(&router, &row).await;
    given_source_object(
        &router,
        case,
        &format!("{}/part-00000.parquet", row.table),
        "first",
    )
    .await;
    let bucket_arn = given_table_bucket(&router, case, "migration-sync-stats").await;

    let started = start_migration(&router, &bucket_arn, &row).await;
    let first = settled(&router, case, &started).await;
    assert_eq!(
        (
            first["state"].as_str(),
            first["type"].as_str(),
            migration_stats(&first),
        ),
        (
            Some("succeeded"),
            Some("start"),
            (Some(1), Some(0), Some(0)),
        ),
        "case {case:?}: the start migrated the one object its plan covered, got {first}"
    );
    let table_arn = first["tableARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read names the destination table, got {first}"))
        .to_string();

    // One more source object, and the sync that carries it into the table.
    given_source_object(
        &router,
        case,
        &format!("{}/part-00001.parquet", row.table),
        "second",
    )
    .await;
    let (status, synced) = s3tables(
        &router,
        REGION,
        "POST",
        "/sync-table-migration",
        Some(&json!({
            "roleARN": migration_role(),
            "tableARN": table_arn,
            "migrationOutput": { "bucket": REPORT_BUCKET },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: SyncTableMigration must answer its modelled 202, got {status} {synced}"
    );
    let sync_id = synced["migrationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sync answers a migrationId, got {synced}"))
        .to_string();

    let read = settled(&router, case, &sync_id).await;
    assert_eq!(
        (read["state"].as_str(), read["type"].as_str()),
        (Some("succeeded"), Some("sync")),
        "case {case:?}: the sync must end in succeeded, got {read}"
    );
    assert_eq!(
        planning_stats(&read),
        (Some(2), Some(2), Some(0)),
        "case {case:?}: the sync's plan covers every object the source holds now, including \
         the one the start migrated, got {read}"
    );
    assert_eq!(
        migration_stats(&read),
        (Some(2), Some(0), Some(0)),
        "case {case:?}: the succeeded sync migrated both objects, with none failed and none \
         pending, got {read}"
    );

    // And the start's own counts are the ones ITS planning set: a later read of it reports the
    // same migration, not a recount of a source that has since grown.
    let again = read_migration(&router, case, &started).await;
    assert_eq!(
        (planning_stats(&again), migration_stats(&again)),
        (
            (Some(1), Some(1), Some(0)),
            (Some(1), Some(0), Some(0)),
        ),
        "case {case:?}: the earlier migration's counts do not move when the source grows, got \
         {again}"
    );
}
