// SPDX-License-Identifier: CC0-1.0

//! The PATCH revision a cluster's database is on, as
//! `DescribeClusterDbRevisions` reports it — end to end over the awsQuery wire.
//!
//! The RULE these cases assert: every revision record carries a
//! `CurrentDatabasePatchRevision` beside the `CurrentDatabaseRevision`, and it is
//! the patch component of the engine BUILD the cluster's engine version is
//! published with — the build the version catalog reports as that version's
//! description. The published model snapshot declares no such member and Amazon
//! Redshift answers with one, so the shape is declared from this crate's own
//! overlay model; the last case pins that overlay against the snapshot, exactly
//! as [`crate::cluster_relocation_and_maintenance_members`] pins the `Cluster`
//! overlay.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, Emulator};

/// One row of the cluster table: the case, the identifier, and the shape the
/// cluster is created with.
struct Row {
    case: &'static str,
    identifier: &'static str,
    params: &'static [(&'static str, &'static str)],
}

/// Every revision record carries the patch revision of the engine build its
/// cluster is on — over a table of cluster shapes.
#[tokio::test]
async fn every_revision_record_carries_the_clusters_database_patch_revision() {
    let emulator = Emulator::new();

    // The rows differ along the SHAPE of the cluster whose revision is read: the
    // node type and the number of nodes, so a value keyed to one cluster's shape
    // would fail here.
    let rows: [Row; 3] = [
        Row {
            case: "a single-node ra3 cluster",
            identifier: "patch-revision-single",
            params: &[("NodeType", "ra3.xlplus"), ("ClusterType", "single-node")],
        },
        Row {
            case: "a two-node ra3 cluster",
            identifier: "patch-revision-two-node",
            params: &[
                ("NodeType", "ra3.4xlarge"),
                ("ClusterType", "multi-node"),
                ("NumberOfNodes", "2"),
            ],
        },
        Row {
            case: "a cluster of the previous node generation",
            identifier: "patch-revision-dc2",
            params: &[("NodeType", "dc2.large"), ("ClusterType", "single-node")],
        },
    ];

    for row in &rows {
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
    }

    // The engine BUILD this service publishes for the engine version every
    // cluster above runs, read off the VERSION CATALOG on the wire rather than
    // from a constant: Amazon Redshift reports a version's build as its
    // `ClusterVersion$Description`, in the `PADB <build>` form.
    let versions = emulator
        .call(
            "DescribeClusterVersions",
            &[("ClusterVersion", state::DEFAULT_CLUSTER_VERSION)],
        )
        .await;
    assert_eq!(
        versions.status, 200,
        "case the version catalog: expected 200, got {} with body {}",
        versions.status, versions.body
    );
    let description = versions.text("Description").unwrap_or_else(|| {
        panic!(
            "case the version catalog: expected a published build description, got body {}",
            versions.body
        )
    });
    let build = description.rsplit(' ').next().unwrap_or_default().to_string();
    let patch = build
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        !patch.is_empty() && patch.chars().all(|digit| digit.is_ascii_digit()),
        "case the version catalog: expected a patch revision in the published build \
         {build:?}, got {patch:?}"
    );

    for row in &rows {
        let read = emulator
            .call(
                "DescribeClusterDbRevisions",
                &[("ClusterIdentifier", row.identifier)],
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {}: expected 200, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.text("CurrentDatabasePatchRevision").as_deref(),
            Some(patch.as_str()),
            "case {}: expected the patch revision of the published engine build {build:?}, got \
             {:?} with body {}",
            row.case,
            read.text("CurrentDatabasePatchRevision"),
            read.body
        );
        // It is reported BESIDE the cluster's database revision, not instead of
        // it, and the two are different numbers.
        let revision = read.text("CurrentDatabaseRevision").unwrap_or_else(|| {
            panic!(
                "case {}: expected a CurrentDatabaseRevision, got body {}",
                row.case, read.body
            )
        });
        assert_ne!(
            revision, patch,
            "case {}: expected the database revision and the patch revision to be the two \
             numbers they are",
            row.case
        );
    }

    // The unfiltered read reports one record per cluster, each carrying the
    // member: a listing is not a different code path for it.
    let all = emulator.call("DescribeClusterDbRevisions", &[]).await;
    assert_eq!(
        all.status, 200,
        "case every cluster: expected 200, got {} with body {}",
        all.status, all.body
    );
    assert_eq!(
        all_text(&all.body, "CurrentDatabasePatchRevision").len(),
        rows.len(),
        "case every cluster: expected one patch revision per cluster, got body {}",
        all.body
    );
}

/// One shape declaration out of a model file, as JSON.
fn shapes_of(path: &str) -> serde_json::Map<String, serde_json::Value> {
    let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("case {path}: the model file reads back: {error}"));
    let parsed: serde_json::Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {path}: the model file parses: {error}"));
    parsed["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("case {path}: a Smithy model declares shapes"))
        .clone()
}

/// The overlay model restates the snapshot's `ClusterDbRevision` exactly, and
/// differs from it by exactly the one member AWS answers with and the snapshot
/// does not declare.
///
/// This is the guard on the overlay (see `smithy-model/LOCAL-ADDITIONS.md`): a
/// snapshot refreshed with that member, with a member the overlay does not
/// restate, or with a changed target, fails here — and the local declaration
/// should then give way to the modelled shape.
#[test]
fn the_overlay_restates_the_snapshots_cluster_db_revision_shape() {
    let snapshot = shapes_of(
        "smithy-model/com-amazonaws-redshift-redshiftserviceversion20121201.json",
    );
    let overlay = shapes_of("smithy-model/local-additions.json");

    let members_of = |shapes: &serde_json::Map<String, serde_json::Value>| {
        shapes["com.amazonaws.redshift#ClusterDbRevision"]["members"]
            .as_object()
            .expect("ClusterDbRevision declares members")
            .clone()
    };
    let snapshot_members = members_of(&snapshot);
    let overlay_members = members_of(&overlay);

    // Every member the snapshot declares is restated, at the SAME target: the
    // overlay generates the one `ClusterDbRevision` type of this crate, so a
    // member it dropped would leave the wire a member short.
    for (name, declared) in &snapshot_members {
        let restated = overlay_members.get(name).unwrap_or_else(|| {
            panic!("case {name}: the overlay must restate every member the snapshot declares")
        });
        assert_eq!(
            restated["target"], declared["target"],
            "case {name}: expected the overlay to target the shape the snapshot targets, got \
             {:?} against {:?}",
            restated["target"], declared["target"]
        );
    }

    // And it adds exactly one.
    let added: Vec<&String> = overlay_members
        .keys()
        .filter(|name| !snapshot_members.contains_key(*name))
        .collect();
    assert_eq!(
        added,
        vec!["CurrentDatabasePatchRevision"],
        "case the overlay's own members: expected exactly the member AWS answers with and the \
         snapshot omits, got {added:?}"
    );
}
