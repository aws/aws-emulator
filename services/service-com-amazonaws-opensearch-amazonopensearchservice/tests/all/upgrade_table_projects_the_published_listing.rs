// SPDX-License-Identifier: CC0-1.0

//! End-to-end test that the published upgrade table is a PROJECTION of the published
//! engine-version listing, row for row.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness and the catalog readers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`], [`super::compatible_versions`]
//! and [`super::engine_version_catalog_is_one_published_set`]; this suite adds no second
//! copy of them.
//!
//! The rule: the two catalog reads project ONE published set of engine releases, read in
//! opposite directions. `ListVersions` publishes it newest release first; the unfiltered
//! `GetCompatibleVersions` table carries, oldest release first, exactly one row for every
//! member of that listing at or after the published upgrade floor that has somewhere ahead of
//! it, and no row for any other member — and each such row states the SAME targets
//! the per-domain form of the same call states for a domain running that release. So no
//! release the service publishes is skipped as a source, none is invented, and the two
//! surfaces cannot drift about which release is the newest one an upgrade can reach.
//!
//! The inputs are not a hand-written list: every release the service publishes is a case,
//! read from the listing over the wire, so the table spans both engine lines, several majors
//! and minors of each, the releases below the table's floor, the release the floor itself
//! names and the newest release of all — and follows the catalog as it grows rather than
//! fixing the releases one recorded answer happened to carry. WHICH releases the catalog
//! carries is [`super::published_engine_version_currency`]'s subject, and the shape of each
//! row is [`super::compatible_versions`]'s; this suite states that the row SET and its order
//! are the listing's.

use serde_json::json;

use super::compatible_versions::{compatible, entries, rank, target_versions, UPGRADE_FLOOR};
use super::domain_lifecycle::{string_member, Emulator};
use super::engine_version_catalog_is_one_published_set::{row, sources};
use super::version_catalog::{list, versions};

/// The one row the per-domain form of the call states for a domain running `release`: its
/// `SourceVersion` is the release that domain runs and its `TargetVersions` the releases
/// reachable from it.
///
/// A domain is created on the release and read straight away — the engine version a domain
/// runs is settled by the create, so nothing is waited for here.
async fn reachable_from(emulator: &Emulator, index: usize, release: &str) -> Vec<String> {
    let name = format!("projected-source-{index}");
    let created = emulator
        .create(json!({ "DomainName": name, "EngineVersion": release }))
        .await;
    assert_eq!(
        created.status, 200,
        "case {release}: expected a domain to be creatable on a release the service publishes, \
         got {} with {:?}",
        created.status, created.body
    );

    let answer = compatible(emulator, Some(&name)).await;
    let rows = entries(&answer, release);
    assert_eq!(
        rows.len(),
        1,
        "case {release}: expected the per-domain read to state one row, got {rows:?}"
    );
    assert_eq!(
        string_member(&rows[0], "SourceVersion", release),
        release,
        "case {release}: expected the release the domain runs as the row's source, got {:?}",
        rows[0]
    );
    target_versions(&rows[0], release)
}

#[tokio::test]
async fn the_table_carries_one_row_per_published_release_with_somewhere_ahead_of_it() {
    let emulator = Emulator::new();

    // The listing is published newest first, so reading it backwards is the order the table
    // is walked in.
    let catalog = versions(&list(&emulator, "").await, "the published listing");
    assert!(
        catalog.len() > 1,
        "case the published listing: expected the catalog the service publishes, got {catalog:?}"
    );
    for pair in catalog.windows(2) {
        assert!(
            rank(&pair[0]) > rank(&pair[1]),
            "case {:?}: expected the published listing to descend from the newest release, got \
             ranks {:?} and {:?}",
            pair,
            rank(&pair[0]),
            rank(&pair[1])
        );
    }
    let oldest_first: Vec<String> = catalog.iter().rev().cloned().collect();

    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    let published_rows = sources(&table);
    // The floor is the suite's OWN expectation of the oldest release an upgrade is offered
    // from — stated once in [`super::compatible_versions`] rather than read off the answer
    // being graded, so a table that lost its oldest rows fails here instead of moving the
    // floor along with them.
    assert_eq!(
        published_rows.first().map(String::as_str),
        Some(UPGRADE_FLOOR),
        "case the first row of the published table: expected the release the service offers the \
         oldest upgrade from, got {published_rows:?}"
    );
    let floor = UPGRADE_FLOOR.to_owned();

    // Every published release is a case: the one the per-domain read reaches something from,
    // at or after the floor the table publishes, is a row of the table with those same
    // targets; every other one is no row at all.
    let mut expected_rows: Vec<(String, Vec<String>)> = Vec::new();
    for (index, release) in oldest_first.iter().enumerate() {
        let reachable = reachable_from(&emulator, index, release).await;
        for target in &reachable {
            assert!(
                catalog.contains(target),
                "case {release} -> {target}: expected a target the published listing carries, got \
                 the listing {catalog:?}"
            );
            assert!(
                rank(target) > rank(release),
                "case {release} -> {target}: expected a target later than its source, got ranks \
                 {:?} and {:?}",
                rank(target),
                rank(release)
            );
        }

        if rank(release) >= rank(&floor) && !reachable.is_empty() {
            expected_rows.push((release.clone(), reachable));
        } else {
            assert!(
                row(&table, release).is_none(),
                "case {release}: expected no row of the published table for a release the service \
                 offers no upgrade from — one older than the floor {floor} or with nothing ahead \
                 of it ({reachable:?}) — got {:?}",
                row(&table, release)
            );
        }
    }

    assert_eq!(
        published_rows,
        expected_rows
            .iter()
            .map(|(release, _)| release.clone())
            .collect::<Vec<_>>(),
        "case the published upgrade table: expected a row per published release with somewhere \
         ahead of it, oldest first, got {published_rows:?}"
    );
    for (release, reachable) in &expected_rows {
        assert_eq!(
            row(&table, release).as_ref(),
            Some(reachable),
            "case {release}: expected the published table and the per-domain read to state the \
             same targets, got {:?}",
            row(&table, release)
        );
    }

    // The newest published release is where the projection ends: the listing leads with it,
    // nothing is reachable from it, and so it is the source of no row.
    let head = &catalog[0];
    assert!(
        !expected_rows
            .iter()
            .any(|(release, _)| release == head),
        "case {head}: expected the newest published release to reach nothing, got {expected_rows:?}"
    );
    // ... and it is reachable from the release behind it, so a client reading the table does
    // find the newest release the listing advertises.
    let behind = &catalog[1];
    assert!(
        row(&table, behind)
            .unwrap_or_default()
            .contains(head),
        "case {behind}: expected the newest published release among the targets of the release \
         behind it, got {:?}",
        row(&table, behind)
    );
}
