// SPDX-License-Identifier: CC0-1.0

//! What a cluster snapshot reports about the BACKUP that produced it, end to end
//! over the awsQuery wire.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`] and, where a cluster has to hold data,
//! [`crate::snapshot_data`]), so each assertion covers the whole walk:
//! form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The RULES these cases assert, each over a table rather than over one recorded
//! request:
//!
//! * a snapshot reports its backup's accounting — `TotalBackupSizeInMegaBytes`,
//!   `ActualIncrementalBackupSizeInMegaBytes`, `BackupProgressInMegaBytes`,
//!   `CurrentBackupRateInMegaBytesPerSecond`, `ElapsedTimeInSeconds` and
//!   `EstimatedSecondsToCompletion` — on EVERY answer that carries a `Snapshot`.
//!   A backup still being taken has transferred nothing and carries no estimate
//!   yet; a finished one reports the volume of the cluster data the snapshot
//!   holds, all of it transferred, at the `0` rate and `0` estimate the two
//!   members document for a completed backup;
//! * the volume is MEASURED: a snapshot of a cluster no statement has run
//!   against holds nothing, and a snapshot of a cluster holding more data reports
//!   more than one holding less;
//! * `EngineFullVersion` is the engine build the source cluster's version
//!   publishes — the one the version catalog reports as that version's
//!   description — and `RestorableNodeTypes` is the node type the snapshot was
//!   taken of;
//! * a snapshot a call DELETED is reported with no tags, however many it carried
//!   while it existed.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::ops::types::Tag;
use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, element_blocks, Answer, Emulator};
use crate::snapshot_data::{create_cluster, run_sql};

/// The database the clusters that hold data serve.
const DATABASE: &str = "devdb";

/// Every member of the backup accounting, so a case asserts the whole group
/// rather than whichever member it remembered.
///
/// Source: `smithy_query(query="shape", shape="Snapshot")` — the six members
/// that describe the backup rather than the snapshot's identity.
const ACCOUNTING_MEMBERS: [&str; 6] = [
    "TotalBackupSizeInMegaBytes",
    "ActualIncrementalBackupSizeInMegaBytes",
    "BackupProgressInMegaBytes",
    "CurrentBackupRateInMegaBytesPerSecond",
    "ElapsedTimeInSeconds",
    "EstimatedSecondsToCompletion",
];

/// `CreateClusterSnapshot` for `snapshot` of `cluster`, with any extra members.
async fn take_snapshot(
    emulator: &Emulator,
    cluster: &str,
    snapshot: &str,
    extra: &[(&str, &str)],
) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("SnapshotIdentifier", snapshot),
        ("ClusterIdentifier", cluster),
    ];
    params.extend_from_slice(extra);
    emulator.call("CreateClusterSnapshot", &params).await
}

/// The snapshot `identifier` as `DescribeClusterSnapshots` reports it, once the
/// clock-owed `creating` -> `available` transition has been materialised.
async fn available_snapshot(emulator: &Emulator, case: &str, identifier: &str) -> Answer {
    let (answer, _polls) = emulator
        .poll_until(
            case,
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", identifier)],
            |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
    answer
}

/// The text one member of the answer's snapshot carries, or a panic naming the
/// case: every member asserted here is one the service must report.
fn member(case: &str, answer: &Answer, name: &str) -> String {
    answer.text(name).unwrap_or_else(|| {
        panic!(
            "case {case}: expected <{name}> on the answer, got body {}",
            answer.body
        )
    })
}

/// The engine build this service publishes for engine version `version`, read off
/// the VERSION CATALOG on the wire rather than from a constant — Amazon Redshift
/// reports a version's build as its `ClusterVersion$Description`, in the
/// `PADB <build>` form.
async fn published_engine_build(emulator: &Emulator, version: &str) -> String {
    let answer = emulator
        .call("DescribeClusterVersions", &[("ClusterVersion", version)])
        .await;
    assert_eq!(
        answer.status, 200,
        "case the version catalog: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    let description = member("the version catalog", &answer, "Description");
    description
        .rsplit(' ')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One row of the shape table: the case, the cluster's identifier, the members it
/// is created with, and the node type it runs.
struct ShapeRow {
    case: &'static str,
    identifier: &'static str,
    params: &'static [(&'static str, &'static str)],
    node_type: &'static str,
}

/// A backup that has just begun reports every counter at its initial value, the
/// engine build of the cluster it copied, and the node type it restores into —
/// over a table of cluster shapes.
#[tokio::test]
async fn a_backup_just_begun_reports_every_counter_at_its_initial_value() {
    let emulator = Emulator::new();
    // The transient side of the backup is what this case is about, so the clock
    // is stopped where it stands: the `creating` -> `available` transition cannot
    // fall due however long the host takes over the calls below.
    emulator.stop_clock();

    // The rows differ along the SHAPE of the cluster the snapshot is taken of:
    // the node type and the number of nodes, which is what the engine build and
    // the restorable node types are read from.
    let rows = [
        ShapeRow {
            case: "a single-node ra3 cluster",
            identifier: "backup-begun-single",
            params: &[("NodeType", "ra3.xlplus"), ("ClusterType", "single-node")],
            node_type: "ra3.xlplus",
        },
        ShapeRow {
            case: "a two-node ra3 cluster",
            identifier: "backup-begun-two-node",
            params: &[
                ("NodeType", "ra3.4xlarge"),
                ("ClusterType", "multi-node"),
                ("NumberOfNodes", "2"),
            ],
            node_type: "ra3.4xlarge",
        },
        ShapeRow {
            case: "a cluster of the previous node generation",
            identifier: "backup-begun-dc2",
            params: &[("NodeType", "dc2.large"), ("ClusterType", "single-node")],
            node_type: "dc2.large",
        },
    ];

    let build = published_engine_build(&emulator, state::DEFAULT_CLUSTER_VERSION).await;
    assert!(
        !build.is_empty(),
        "case the version catalog: expected a published engine build, got {build:?}"
    );

    for row in rows {
        let mut params: Vec<(&str, &str)> = vec![
            ("ClusterIdentifier", row.identifier),
            ("MasterUsername", "admin"),
            ("MasterUserPassword", "Probe-Passw0rd"),
        ];
        params.extend_from_slice(row.params);
        let created = emulator.call("CreateCluster", &params).await;
        assert_eq!(
            created.status, 200,
            "case {}: CreateCluster expected 200, got {} with body {}",
            row.case, created.status, created.body
        );

        let snapshot = format!("{}-snap", row.identifier);
        let taken = take_snapshot(&emulator, row.identifier, &snapshot, &[]).await;
        assert_eq!(
            taken.status, 200,
            "case {}: CreateClusterSnapshot expected 200, got {} with body {}",
            row.case, taken.status, taken.body
        );
        assert_eq!(
            taken.text("Status").as_deref(),
            Some(state::STATUS_CREATING),
            "case {}: expected the snapshot still being taken, got {:?}",
            row.case,
            taken.text("Status")
        );

        // Nothing has been transferred, nothing is being transferred, the backup
        // has been running since this very call, and the service has published no
        // estimate of what is left yet.
        for (name, expected) in [
            ("TotalBackupSizeInMegaBytes", "0.0"),
            ("ActualIncrementalBackupSizeInMegaBytes", "0.0"),
            ("BackupProgressInMegaBytes", "0.0"),
            ("CurrentBackupRateInMegaBytesPerSecond", "0.0"),
            ("ElapsedTimeInSeconds", "0"),
            (
                "EstimatedSecondsToCompletion",
                &state::ESTIMATE_NOT_YET_KNOWN.to_string(),
            ),
        ] {
            let served = member(row.case, &taken, name);
            assert_eq!(
                served, expected,
                "case {}: expected <{name}> {expected:?} on a backup just begun, got \
                 {served:?}",
                row.case
            );
        }

        // The engine build the SOURCE cluster ran, which is the build the version
        // catalog publishes for the engine version it runs.
        assert_eq!(
            member(row.case, &taken, "EngineFullVersion"),
            build,
            "case {}: expected the published engine build of the cluster's version",
            row.case
        );
        // The shape the snapshot restores into is the shape it was taken of.
        assert_eq!(
            all_text(&taken.body, "NodeType"),
            vec![row.node_type.to_string(), row.node_type.to_string()],
            "case {}: expected the snapshot's own node type reported as restorable, got body {}",
            row.case,
            taken.body
        );

        // A read of the same snapshot reports the same accounting: the members
        // are the record's, not the create response's.
        let described = emulator
            .call(
                "DescribeClusterSnapshots",
                &[("SnapshotIdentifier", snapshot.as_str())],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {} read back: expected 200, got {} with body {}",
            row.case, described.status, described.body
        );
        for name in ACCOUNTING_MEMBERS {
            let served = member(row.case, &described, name);
            // The one member that MOVES while the backup runs is the time it has
            // been running, which the clock decides; the rest are what the create
            // reported.
            if name == "ElapsedTimeInSeconds" {
                let running: i64 = served.parse().unwrap_or_else(|_| {
                    panic!("case {}: expected <{name}> as a whole number, got {served:?}", row.case)
                });
                assert!(
                    running >= 0,
                    "case {}: expected <{name}> counted from the snapshot's creation, got \
                     {served:?}",
                    row.case
                );
                continue;
            }
            assert_eq!(
                Some(served.as_str()),
                taken.text(name).as_deref(),
                "case {} read back: expected <{name}> as the create reported it, got {:?}",
                row.case,
                taken.text(name)
            );
        }
    }
}

/// One row of the volume table: the case, the cluster, and the statements that
/// put data in it before the snapshot is taken.
struct VolumeRow {
    case: &'static str,
    cluster: &'static str,
    snapshot: &'static str,
    writes: Vec<String>,
}

/// A text of `bytes` characters, for a row that has to put more than one
/// megabyte of data in a cluster.
fn payload(bytes: usize) -> String {
    "x".repeat(bytes)
}

/// A finished backup reports the volume of the cluster data the snapshot holds —
/// measured, so a cluster holding nothing reports nothing and a cluster holding
/// more reports more — with all of it transferred and the documented zeroes for
/// the rate and the estimate.
#[tokio::test]
async fn a_finished_backup_reports_the_volume_the_snapshot_holds() {
    let emulator = Emulator::with_data_api();

    // The rows differ along the VOLUME of data the snapshot holds: none at all,
    // one small table, and more than one megabyte of it.
    let rows = vec![
        VolumeRow {
            case: "a cluster no statement has run against",
            cluster: "backup-volume-empty",
            snapshot: "backup-volume-empty-snap",
            writes: Vec::new(),
        },
        VolumeRow {
            case: "a cluster holding one small table",
            cluster: "backup-volume-small",
            snapshot: "backup-volume-small-snap",
            writes: vec![
                "CREATE TABLE people (id INTEGER, name VARCHAR(16))".to_string(),
                "INSERT INTO people (id, name) VALUES (1, 'ada'), (2, 'alan')".to_string(),
            ],
        },
        VolumeRow {
            case: "a cluster holding more than a megabyte",
            cluster: "backup-volume-large",
            snapshot: "backup-volume-large-snap",
            writes: {
                let mut writes = vec![
                    "CREATE TABLE payloads (id INTEGER, body VARCHAR(65535))".to_string(),
                ];
                // Four rows of a quarter of a megabyte each, so the data really
                // occupies more engine pages than the small table's does.
                for id in 1..=4 {
                    writes.push(format!(
                        "INSERT INTO payloads (id, body) VALUES ({id}, '{}')",
                        payload(256 * 1024)
                    ));
                }
                writes
            },
        },
    ];

    let mut volumes: Vec<(&str, f64)> = Vec::new();
    for row in &rows {
        create_cluster(&emulator, row.case, row.cluster, DATABASE).await;
        for sql in &row.writes {
            run_sql(&emulator, row.case, row.cluster, DATABASE, sql).await;
        }
        let taken = take_snapshot(&emulator, row.cluster, row.snapshot, &[]).await;
        assert_eq!(
            taken.status, 200,
            "case {}: CreateClusterSnapshot expected 200, got {} with body {}",
            row.case, taken.status, taken.body
        );

        let described = available_snapshot(&emulator, row.case, row.snapshot).await;
        let total = member(row.case, &described, "TotalBackupSizeInMegaBytes");
        let volume: f64 = total.parse().unwrap_or_else(|_| {
            panic!(
                "case {}: expected <TotalBackupSizeInMegaBytes> as a number, got {total:?}",
                row.case
            )
        });

        // The whole backup has been transferred, so the progress and the
        // incremental size are that same volume.
        for name in [
            "ActualIncrementalBackupSizeInMegaBytes",
            "BackupProgressInMegaBytes",
        ] {
            assert_eq!(
                member(row.case, &described, name),
                total,
                "case {}: expected <{name}> at the whole backup size {total:?}",
                row.case
            );
        }
        // "Returns 0 for a completed backup", for both members that document it.
        assert_eq!(
            member(row.case, &described, "CurrentBackupRateInMegaBytesPerSecond"),
            "0.0",
            "case {}: expected no transfer rate on a completed backup",
            row.case
        );
        assert_eq!(
            member(row.case, &described, "EstimatedSecondsToCompletion"),
            "0",
            "case {}: expected no time left on a completed backup",
            row.case
        );
        // The backup took the time it ran for, which is a whole second or more.
        let elapsed = member(row.case, &described, "ElapsedTimeInSeconds");
        let took: i64 = elapsed.parse().unwrap_or_else(|_| {
            panic!(
                "case {}: expected <ElapsedTimeInSeconds> as a whole number, got {elapsed:?}",
                row.case
            )
        });
        assert!(
            took >= 1,
            "case {}: expected a finished backup to report the time it took, got {elapsed:?}",
            row.case
        );

        volumes.push((row.case, volume));
    }

    // The volume is measured off the data the snapshot holds: nothing for a
    // cluster no statement has run against, something for a cluster holding a
    // table, and more for the cluster holding more than a megabyte.
    let volume_of = |case: &str| -> f64 {
        volumes
            .iter()
            .find(|(name, _)| *name == case)
            .map(|(_, volume)| *volume)
            .unwrap_or_else(|| panic!("case {case}: expected a measured volume"))
    };
    let empty = volume_of("a cluster no statement has run against");
    let small = volume_of("a cluster holding one small table");
    let large = volume_of("a cluster holding more than a megabyte");
    assert_eq!(
        empty, 0.0,
        "case a cluster no statement has run against: expected no backup data, got {empty}"
    );
    assert!(
        small > empty,
        "case a cluster holding one small table: expected more backup data than an empty \
         cluster's ({small} vs {empty})"
    );
    assert!(
        large > small,
        "case a cluster holding more than a megabyte: expected more backup data than the small \
         table's ({large} vs {small})"
    );
}

/// Every answer that carries a snapshot carries the same accounting: the modify
/// and the delete report what the read reports, and the delete reports no tags.
#[tokio::test]
async fn every_answer_that_carries_a_snapshot_carries_the_same_accounting() {
    let emulator = Emulator::new();
    let cluster = "backup-answers-cluster";
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case seed the cluster: expected 200, got {} with body {}",
        created.status, created.body
    );

    // The rows differ along the tags the snapshot carries while it exists — none,
    // one, three — because the delete reports them as empty whatever it held.
    let rows: Vec<(&str, usize)> = vec![
        ("a snapshot carrying no tag", 0),
        ("a snapshot carrying one tag", 1),
        ("a snapshot carrying three tags", 3),
    ];

    for (case, tags) in rows {
        let snapshot = format!("backup-answers-{tags}");
        let mut tag_params: Vec<(String, String)> = Vec::new();
        for ordinal in 1..=tags {
            tag_params.push((format!("Tags.Tag.{ordinal}.Key"), format!("key-{ordinal}")));
            tag_params.push((
                format!("Tags.Tag.{ordinal}.Value"),
                format!("value-{ordinal}"),
            ));
        }
        let extra: Vec<(&str, &str)> = tag_params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let taken = take_snapshot(&emulator, cluster, &snapshot, &extra).await;
        assert_eq!(
            taken.status, 200,
            "case {case}: CreateClusterSnapshot expected 200, got {} with body {}",
            taken.status, taken.body
        );

        let described = available_snapshot(&emulator, case, &snapshot).await;
        assert_eq!(
            element_blocks(&described.body, "Tag").len(),
            tags,
            "case {case}: expected the {tags} tag(s) the snapshot was created with, got body {}",
            described.body
        );

        // The modify reports the record as the read reports it, with the period
        // it just set.
        let modified = emulator
            .call(
                "ModifyClusterSnapshot",
                &[
                    ("SnapshotIdentifier", snapshot.as_str()),
                    ("ManualSnapshotRetentionPeriod", "7"),
                ],
            )
            .await;
        assert_eq!(
            modified.status, 200,
            "case {case}: ModifyClusterSnapshot expected 200, got {} with body {}",
            modified.status, modified.body
        );
        for name in ACCOUNTING_MEMBERS {
            assert_eq!(
                member(case, &modified, name),
                member(case, &described, name),
                "case {case}: expected the modify to report <{name}> as the read does"
            );
        }
        // A snapshot taken today under a seven-day period has six WHOLE days of
        // it left: the count is the period less the days already elapsed.
        assert_eq!(
            modified.text("ManualSnapshotRemainingDays").as_deref(),
            Some("6"),
            "case {case}: expected six whole days left of a seven-day period, got {:?}",
            modified.text("ManualSnapshotRemainingDays")
        );

        // And so does the delete — except for the tags, which went with the
        // snapshot.
        let deleted = emulator
            .call(
                "DeleteClusterSnapshot",
                &[("SnapshotIdentifier", snapshot.as_str())],
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case}: DeleteClusterSnapshot expected 200, got {} with body {}",
            deleted.status, deleted.body
        );
        assert_eq!(
            deleted.text("Status").as_deref(),
            Some(state::STATUS_DELETED),
            "case {case}: expected the removed snapshot reported as {}, got {:?}",
            state::STATUS_DELETED,
            deleted.text("Status")
        );
        for name in ACCOUNTING_MEMBERS {
            assert_eq!(
                member(case, &deleted, name),
                member(case, &described, name),
                "case {case}: expected the delete to report <{name}> as the read does"
            );
        }
        assert!(
            element_blocks(&deleted.body, "Tag").is_empty(),
            "case {case}: expected no tag on the snapshot the delete removed, got body {}",
            deleted.body
        );
        assert_eq!(
            deleted.text("ManualSnapshotRemainingDays").as_deref(),
            Some("6"),
            "case {case}: expected the delete to report the days left of the period it had, got \
             {:?}",
            deleted.text("ManualSnapshotRemainingDays")
        );
    }
}

/// A snapshot a FORCED modify deleted is reported the same way the delete reports
/// one: in the `deleted` status and carrying no tag.
#[tokio::test]
async fn a_snapshot_a_forced_modify_deleted_is_reported_with_no_tags() {
    let emulator = Emulator::new();

    // A period that has ALREADY passed for the snapshot is what makes a modify
    // force a delete, so the record is seeded old — every create stamps the
    // current instant — and given the tags the rule is about.
    crate::modify_cluster_snapshot::seed_snapshot(
        &emulator,
        "backup-forced-old",
        state::SNAPSHOT_TYPE_MANUAL,
        2,
        state::MANUAL_RETENTION_INDEFINITE,
    );
    tag_stored_snapshot(&emulator, "backup-forced-old", &[("owner", "analytics")]);

    let described = emulator
        .call(
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", "backup-forced-old")],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case a forced modify: expected the seeded snapshot read served, got {} with body {}",
        described.status, described.body
    );
    assert_eq!(
        element_blocks(&described.body, "Tag").len(),
        1,
        "case a forced modify: expected the tag the snapshot carries while it exists, got body {}",
        described.body
    );

    let forced = emulator
        .call(
            "ModifyClusterSnapshot",
            &[
                ("SnapshotIdentifier", "backup-forced-old"),
                ("ManualSnapshotRetentionPeriod", "1"),
                ("Force", "true"),
            ],
        )
        .await;
    assert_eq!(
        forced.status, 200,
        "case a forced modify: expected 200, got {} with body {}",
        forced.status, forced.body
    );
    assert_eq!(
        forced.text("Status").as_deref(),
        Some(state::STATUS_DELETED),
        "case a forced modify: expected the snapshot reported as {}, got {:?}",
        state::STATUS_DELETED,
        forced.text("Status")
    );
    assert!(
        element_blocks(&forced.body, "Tag").is_empty(),
        "case a forced modify: expected no tag on the snapshot it deleted, got body {}",
        forced.body
    );
}

/// Put `tags` on a snapshot the store already holds.
///
/// A seeded record carries none, and the rule under test is about a snapshot
/// that DID carry tags until the call that removed it.
fn tag_stored_snapshot(emulator: &Emulator, identifier: &str, tags: &[(&str, &str)]) {
    let store = state::service_state(&*emulator.engine).expect("the Redshift store");
    let mut store = store.lock();
    let stored = store
        .snapshots
        .iter_mut()
        .find(|stored| stored.snapshot.snapshot_identifier.as_deref() == Some(identifier))
        .expect("the seeded snapshot is in the store");
    stored.snapshot.tags = Some(
        tags.iter()
            .map(|(key, value)| Tag {
                key: Some((*key).to_string()),
                value: Some((*value).to_string()),
            })
            .collect(),
    );
}

/// The copy a `CopyClusterSnapshot` mints is a backup of its OWN: it begins with
/// nothing transferred and no estimate, where the source it was copied from
/// reports a finished backup.
#[tokio::test]
async fn a_copied_snapshot_begins_a_backup_of_its_own() {
    let emulator = Emulator::new();
    let cluster = "backup-copy-cluster";
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case seed the cluster: expected 200, got {} with body {}",
        created.status, created.body
    );
    // `CopyClusterSnapshot` copies a snapshot Amazon Redshift took on its own
    // schedule, which only a seeded record can be — the sibling suite owns that
    // seed.
    crate::copy_cluster_snapshot::seed_automated(
        &emulator,
        cluster,
        "backup-copy-source",
        state::STATUS_AVAILABLE,
    );

    // The SOURCE's backup is finished: that is what the copy's own accounting has
    // to differ from.
    let source = emulator
        .call(
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", "backup-copy-source")],
        )
        .await;
    assert_eq!(
        source.status, 200,
        "case a copied snapshot: expected the source read served, got {} with body {}",
        source.status, source.body
    );
    assert_eq!(
        member("a copied snapshot", &source, "EstimatedSecondsToCompletion"),
        "0",
        "case a copied snapshot: expected the source to report a completed backup"
    );

    let copied = emulator
        .call(
            "CopyClusterSnapshot",
            &[
                ("SourceSnapshotIdentifier", "backup-copy-source"),
                ("TargetSnapshotIdentifier", "backup-copy-target"),
            ],
        )
        .await;
    assert_eq!(
        copied.status, 200,
        "case a copied snapshot: expected 200, got {} with body {}",
        copied.status, copied.body
    );
    for (name, expected) in [
        ("BackupProgressInMegaBytes", "0.0"),
        ("CurrentBackupRateInMegaBytesPerSecond", "0.0"),
        ("ElapsedTimeInSeconds", "0"),
        (
            "EstimatedSecondsToCompletion",
            &state::ESTIMATE_NOT_YET_KNOWN.to_string(),
        ),
    ] {
        let served = member("a copied snapshot", &copied, name);
        assert_eq!(
            served, expected,
            "case a copied snapshot: expected <{name}> {expected:?} on a backup just begun, got \
             {served:?}"
        );
    }

    // Once the clock has finished it, the copy reports a finished backup of the
    // same data the source holds.
    let settled = available_snapshot(&emulator, "a copied snapshot", "backup-copy-target").await;
    assert_eq!(
        member("a copied snapshot", &settled, "BackupProgressInMegaBytes"),
        member("a copied snapshot", &settled, "TotalBackupSizeInMegaBytes"),
        "case a copied snapshot: expected the whole backup transferred once it is available"
    );
    assert_eq!(
        member("a copied snapshot", &settled, "EstimatedSecondsToCompletion"),
        "0",
        "case a copied snapshot: expected no time left on a completed backup"
    );
}

/// The remaining-day count is the retention period less the days of it already
/// elapsed, over a table of periods — including both published bounds and the
/// sentinel.
#[tokio::test]
async fn the_remaining_days_are_the_period_less_the_days_elapsed() {
    let emulator = Emulator::new();
    let cluster = "backup-remaining-cluster";
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case seed the cluster: expected 200, got {} with body {}",
        created.status, created.body
    );

    // The rows differ along the PERIOD a snapshot taken now is kept for: the
    // documented lower bound, a value inside the range, the documented upper
    // bound, and the "indefinitely" sentinel — which is under no period at all
    // and so reports no count.
    let rows: Vec<(&str, i32, Option<i32>)> = vec![
        (
            "the documented shortest period",
            state::MANUAL_RETENTION_BOUNDS.0,
            Some(state::MANUAL_RETENTION_BOUNDS.0),
        ),
        ("a period inside the range", 7, Some(7)),
        (
            "the documented longest period",
            state::MANUAL_RETENTION_BOUNDS.1,
            Some(state::MANUAL_RETENTION_BOUNDS.1),
        ),
        (
            "a snapshot retained indefinitely",
            state::MANUAL_RETENTION_INDEFINITE,
            None,
        ),
    ];

    for (index, (case, period, remaining)) in rows.into_iter().enumerate() {
        let snapshot = format!("backup-remaining-{index}");
        let taken = take_snapshot(
            &emulator,
            cluster,
            &snapshot,
            &[("ManualSnapshotRetentionPeriod", &period.to_string())],
        )
        .await;
        assert_eq!(
            taken.status, 200,
            "case {case}: expected 200, got {} with body {}",
            taken.status, taken.body
        );
        // The window begins at this very answer's `SnapshotCreateTime`, so none
        // of it has elapsed yet and the whole period is left.
        assert_eq!(
            taken.text("ManualSnapshotRemainingDays"),
            remaining.map(|days| days.to_string()),
            "case {case}: expected {remaining:?} whole days left of a {period}-day period at the \
             instant it starts, got {:?}",
            taken.text("ManualSnapshotRemainingDays")
        );

        // A LATER read of the same snapshot: part of the first day of the window
        // has gone by now, so the count of whole days left is one short of the
        // period — which is the rule, not a value stored at the create.
        let described = emulator
            .call(
                "DescribeClusterSnapshots",
                &[("SnapshotIdentifier", snapshot.as_str())],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case} read back: expected 200, got {} with body {}",
            described.status, described.body
        );
        let elapsed_a_part_of_the_first_day = remaining.map(|days| (days - 1).to_string());
        assert_eq!(
            described.text("ManualSnapshotRemainingDays"),
            elapsed_a_part_of_the_first_day,
            "case {case} read back: expected {elapsed_a_part_of_the_first_day:?} whole days left \
             once part of the window has gone, got {:?}",
            described.text("ManualSnapshotRemainingDays")
        );
    }

    // Snapshots taken days ago report the period less the days of it that have
    // elapsed: the rows differ along the AGE of the record, which no create can
    // stamp, so each is seeded.
    for (case, age_days, period, left) in [
        ("a snapshot a day into a ten-day period", 1, 10, 8),
        ("a snapshot most of the way through its period", 9, 10, 0),
        ("a snapshot long past its period", 30, 10, 0),
    ] {
        let identifier = format!("backup-remaining-aged-{age_days}");
        crate::modify_cluster_snapshot::seed_snapshot(
            &emulator,
            &identifier,
            state::SNAPSHOT_TYPE_MANUAL,
            age_days,
            period,
        );
        let described = emulator
            .call(
                "DescribeClusterSnapshots",
                &[("SnapshotIdentifier", identifier.as_str())],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case}: expected 200, got {} with body {}",
            described.status, described.body
        );
        assert_eq!(
            described.text("ManualSnapshotRemainingDays").as_deref(),
            Some(left.to_string().as_str()),
            "case {case}: expected {left} whole days left of a {period}-day period {age_days} \
             day(s) in, got {:?}",
            described.text("ManualSnapshotRemainingDays")
        );
    }
}
