// SPDX-License-Identifier: CC0-1.0

//! How much data a table restore moves, as `DescribeTableRestoreStatus` reports
//! it — end to end over the awsQuery wire with the Redshift Data API mounted
//! beside the control plane on one engine.
//!
//! The RULE these cases assert: a table restore reports the VOLUME of data it
//! moves (`TotalDataInMegaBytes`, "the total amount of data to restore to the new
//! table") and how much of it has reached the new table so far
//! (`ProgressInMegaBytes`, "the amount of data restored to the new table so
//! far"). The volume is measured off the data the copy really wrote, so a restore
//! of an empty table moves nothing and a restore of a table carrying more than a
//! megabyte moves more than one of a handful of rows; and the progress reaches
//! the total exactly when the restore reports `SUCCEEDED`.
//!
//! The rows differ along what the rule generalises over: how much data the source
//! table holds — none, a handful of rows, more than a megabyte. The harness is
//! shared with [`crate::cluster_lifecycle`] and [`crate::snapshot_data`], which
//! own it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{Answer, Emulator};
use crate::snapshot_data::{create_cluster, create_snapshot, run_sql};

/// The database the cluster serves and the tables live in.
const DATABASE: &str = "devdb";

/// One row of the volume table: the case, the table, the statements that fill it,
/// and the name the restored copy is created under.
struct VolumeRow {
    case: &'static str,
    table: &'static str,
    writes: Vec<String>,
    new_table: &'static str,
}

/// The text one member of an answer carries, or a panic naming the case.
fn member(case: &str, answer: &Answer, name: &str) -> String {
    answer.text(name).unwrap_or_else(|| {
        panic!(
            "case {case}: expected <{name}> on the answer, got body {}",
            answer.body
        )
    })
}

/// That member as the whole number of megabytes it reports.
fn megabytes(case: &str, answer: &Answer, name: &str) -> i64 {
    let text = member(case, answer, name);
    text.parse().unwrap_or_else(|_| {
        panic!("case {case}: expected <{name}> as a whole number, got {text:?}")
    })
}

/// A restore reports the volume it moves and the progress against it, and the
/// progress meets the total when the restore succeeds.
#[tokio::test]
async fn a_table_restore_reports_the_volume_it_moves_and_its_progress() {
    let emulator = Emulator::with_data_api();
    let cluster = "restore-progress-cluster";
    let snapshot = "restore-progress-snapshot";
    create_cluster(&emulator, "a measured restore", cluster, DATABASE).await;

    // The rows differ along the VOLUME the source table holds: nothing, a
    // handful of rows, and more than a megabyte of text.
    let rows = vec![
        VolumeRow {
            case: "a table holding no row",
            table: "empties",
            writes: vec!["CREATE TABLE empties (id INTEGER, name VARCHAR(16))".to_string()],
            new_table: "empties_restored",
        },
        VolumeRow {
            case: "a table holding a handful of rows",
            table: "people",
            writes: vec![
                "CREATE TABLE people (id INTEGER, name VARCHAR(16))".to_string(),
                "INSERT INTO people (id, name) VALUES (1, 'ada'), (2, 'alan'), (3, 'grace')"
                    .to_string(),
            ],
            new_table: "people_restored",
        },
        VolumeRow {
            case: "a table holding more than a megabyte",
            table: "payloads",
            writes: {
                let mut writes =
                    vec!["CREATE TABLE payloads (id INTEGER, body VARCHAR(65535))".to_string()];
                // Three rows of half a megabyte each, so the copy really moves
                // more than one megabyte of values.
                for id in 1..=3 {
                    writes.push(format!(
                        "INSERT INTO payloads (id, body) VALUES ({id}, '{}')",
                        "x".repeat(512 * 1024)
                    ));
                }
                writes
            },
            new_table: "payloads_restored",
        },
    ];

    for row in &rows {
        for sql in &row.writes {
            run_sql(&emulator, row.case, cluster, DATABASE, sql).await;
        }
    }
    create_snapshot(&emulator, "a measured restore", cluster, snapshot).await;
    emulator
        .poll_until(
            "a measured restore",
            "DescribeClusters",
            &[("ClusterIdentifier", cluster)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
    emulator
        .poll_until(
            "a measured restore",
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", snapshot)],
            |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;

    let mut volumes: Vec<(&str, i64)> = Vec::new();
    for row in &rows {
        let asked = emulator
            .call(
                "RestoreTableFromClusterSnapshot",
                &[
                    ("ClusterIdentifier", cluster),
                    ("SnapshotIdentifier", snapshot),
                    ("SourceDatabaseName", DATABASE),
                    ("SourceTableName", row.table),
                    ("NewTableName", row.new_table),
                ],
            )
            .await;
        assert_eq!(
            asked.status, 200,
            "case {}: expected 200, got {} with body {}",
            row.case, asked.status, asked.body
        );
        assert_eq!(
            asked.text("Status").as_deref(),
            Some(state::TABLE_RESTORE_STATUS_IN_PROGRESS),
            "case {}: expected the restore still in progress, got {:?}",
            row.case,
            asked.text("Status")
        );
        let total = megabytes(row.case, &asked, "TotalDataInMegaBytes");
        // Nothing has reached the new table while the restore is in progress.
        assert_eq!(
            megabytes(row.case, &asked, "ProgressInMegaBytes"),
            0,
            "case {}: expected no data reported as restored while the restore is in progress",
            row.case
        );

        let request_id = member(row.case, &asked, "TableRestoreRequestId");
        let (settled, _polls) = emulator
            .poll_until(
                row.case,
                "DescribeTableRestoreStatus",
                &[("TableRestoreRequestId", request_id.as_str())],
                |answer| {
                    answer.text("Status").as_deref()
                        == Some(state::TABLE_RESTORE_STATUS_SUCCEEDED)
                },
            )
            .await;
        // The read reports the same volume the request did, and the progress has
        // reached it: the whole table is in the new table.
        assert_eq!(
            megabytes(row.case, &settled, "TotalDataInMegaBytes"),
            total,
            "case {}: expected the read to report the volume the request did",
            row.case
        );
        assert_eq!(
            megabytes(row.case, &settled, "ProgressInMegaBytes"),
            total,
            "case {}: expected the whole volume restored once the request succeeded, got body {}",
            row.case,
            settled.body
        );

        volumes.push((row.case, total));
    }

    // The volume is MEASURED off the data the copy moved: a table holding no row
    // moves nothing, and a table holding more moves more.
    let volume_of = |case: &str| -> i64 {
        volumes
            .iter()
            .find(|(name, _)| *name == case)
            .map(|(_, volume)| *volume)
            .unwrap_or_else(|| panic!("case {case}: expected a measured volume"))
    };
    let empty = volume_of("a table holding no row");
    let small = volume_of("a table holding a handful of rows");
    let large = volume_of("a table holding more than a megabyte");
    assert_eq!(
        empty, 0,
        "case a table holding no row: expected no data to restore, got {empty}"
    );
    assert!(
        small > empty,
        "case a table holding a handful of rows: expected more data than an empty table's \
         ({small} vs {empty})"
    );
    assert!(
        large > small,
        "case a table holding more than a megabyte: expected more data than the handful of rows' \
         ({large} vs {small})"
    );
}
