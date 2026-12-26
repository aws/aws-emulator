// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the engine-version catalog this service publishes is the ONE set
//! every version-aware answer projects, and that the catalog has an END.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness and the catalog readers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`], [`super::compatible_versions`],
//! [`super::instance_type_catalog`] and [`super::constraint_refusal_messages`]; this suite
//! adds no second copy of them.
//!
//! The rule, asserted over sets of inputs rather than over one recorded call: a release the
//! service reports anywhere — in the upgrade table, in the refusal that enumerates what it
//! offers, or as the engine a domain runs — is a member of the catalog it publishes, and
//! nothing is published later than the release that catalog leads with. So:
//!
//! * every `SourceVersion` and every `TargetVersion` of the published upgrade table is a
//!   member of the published listing, the table carries a row for every release of the
//!   newest published LINE except its last, and each of those rows reaches that last
//!   release;
//! * a release LATER than the one the listing leads with — derived from that release rather
//!   than named here, so the cases follow the catalog as it grows — is offered nowhere: it
//!   is no member of the listing, no source and no target of the table, a read keyed on a
//!   release refuses it while enumerating the catalog, and no domain can be created on it,
//!   while the same read keyed on a release the listing carries is served;
//! * every reader of a domain — the create, the pending property of the change that create
//!   starts, the describe and the delete — reports the one published release the domain
//!   runs, over a table of creates spanning a request that names no release, the newest
//!   published release, an earlier release of its own line and a release of the older
//!   engine line.
//!
//! WHICH releases the catalog carries is [`super::published_engine_version_currency`]'s
//! subject; this suite states that every answer projects that one set and that the set
//! ends where the listing's head does.

use serde_json::{json, Value};

use super::compatible_versions::{compatible, entries, line, rank, target_versions};
use super::constraint_refusal_messages::message;
use super::domain_lifecycle::{error_code, settled_domain, string_member, Emulator};
use super::instance_type_catalog::{details, list as instance_type_details};
use super::version_catalog::{list, versions};

/// `PropertyValueType`'s `PLAIN_TEXT`, as `ModifyingProperties$ValueType` reports a direct
/// value.
const PLAIN_TEXT: &str = "PLAIN_TEXT";

/// The catalog as a client reads it: the `ListVersions` answer, newest release first.
async fn published(emulator: &Emulator) -> Vec<String> {
    versions(&list(emulator, "").await, "the published listing")
}

/// Whether `VersionString`'s own `@length(min 14, max 18)` and `@pattern`
/// `^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$`
/// (`smithy_query(query="shape",shape="com.amazonaws.opensearch#VersionString")`) admit a
/// value — so a case built below is refused for the CATALOG and not for the boundary.
fn admitted(version: &str) -> bool {
    let Some((engine, numbers)) = version.split_once('_') else {
        return false;
    };
    let Some((major, minor)) = numbers.split_once('.') else {
        return false;
    };
    let digits = |part: &str, most: usize| {
        !part.is_empty() && part.len() <= most && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let shape = match engine {
        "Elasticsearch" => digits(major, 1) && digits(minor, 2),
        "OpenSearch" => digits(major, 2) && digits(minor, 2),
        _ => false,
    };
    shape && (14..=18).contains(&version.len())
}

/// Releases LATER than `head`, the release the listing leads with: the next two minors of
/// its own major and the first minor of the next major, less any value the member's own
/// constraints do not admit.
///
/// Derived from the catalog's own head, so the cases name no release of their own and
/// follow the catalog as it grows.
fn later_than(head: &str) -> Vec<String> {
    let engine = head
        .split_once('_')
        .map(|(engine, _)| engine)
        .unwrap_or_else(|| panic!("case {head}: expected an <engine>_<major>.<minor> release"));
    let (_, major, minor) = rank(head);
    [
        format!("{engine}_{major}.{}", minor + 1),
        format!("{engine}_{major}.{}", minor + 2),
        format!("{engine}_{}.0", major + 1),
    ]
    .into_iter()
    .filter(|candidate| admitted(candidate))
    .collect()
}

/// The `TargetVersions` the table states for `source`, or `None` when it carries no row for
/// it.
pub(crate) fn row(table: &[Value], source: &str) -> Option<Vec<String>> {
    table
        .iter()
        .find(|entry| entry["SourceVersion"].as_str() == Some(source))
        .map(|entry| target_versions(entry, source))
}

/// The `SourceVersion` of every row of the table, in the order the table carries them.
pub(crate) fn sources(table: &[Value]) -> Vec<String> {
    table
        .iter()
        .map(|entry| string_member(entry, "SourceVersion", "a row of the published upgrade table"))
        .collect()
}

#[tokio::test]
async fn the_upgrade_table_is_built_from_the_published_listing() {
    let emulator = Emulator::new();
    let catalog = published(&emulator).await;
    assert!(
        !catalog.is_empty(),
        "case the published listing: expected the catalog the service publishes, got {catalog:?}"
    );

    // The listing leads with the newest release and descends from it, which is what makes
    // its head the end of every path through the table.
    for pair in catalog.windows(2) {
        assert!(
            rank(&pair[0]) > rank(&pair[1]),
            "case {:?}: expected the published listing to descend, got ranks {:?} and {:?}",
            pair,
            rank(&pair[0]),
            rank(&pair[1])
        );
    }
    let head = catalog[0].clone();

    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    assert!(
        !table.is_empty(),
        "case the published upgrade table: expected a row per release the service offers an \
         upgrade from, got {table:?}"
    );

    for source in sources(&table) {
        assert!(
            catalog.contains(&source),
            "case {source}: expected a source the published listing carries, got the listing \
             {catalog:?}"
        );
        for target in row(&table, &source).unwrap_or_default() {
            assert!(
                catalog.contains(&target),
                "case {source} -> {target}: expected a target the published listing carries, got \
                 the listing {catalog:?}"
            );
            assert!(
                rank(&target) > rank(&source),
                "case {source} -> {target}: expected a target later than its source, got ranks \
                 {:?} and {:?}",
                rank(&target),
                rank(&source)
            );
        }
    }

    // The newest published LINE is walkable along its whole length: every release of it but
    // the last is a source, and each of those rows reaches that last release.
    for release in catalog
        .iter()
        .filter(|release| line(release) == line(&head) && **release != head)
    {
        let targets = row(&table, release).unwrap_or_else(|| {
            panic!(
                "case {release}: expected the table to carry a row for a release of the newest \
                 published line, got rows for {:?}",
                sources(&table)
            )
        });
        assert!(
            targets.contains(&head),
            "case {release}: expected the newest published release among its targets, got \
             {targets:?}"
        );
    }

    // Nothing is published past the head, so it is where every path ends and no row's
    // source.
    assert!(
        row(&table, &head).is_none(),
        "case {head}: expected no row for the newest published release, got {:?}",
        row(&table, &head)
    );
}

#[tokio::test]
async fn a_release_later_than_the_newest_published_one_is_offered_nowhere() {
    let emulator = Emulator::new();
    let catalog = published(&emulator).await;
    let head = catalog
        .first()
        .cloned()
        .expect("the published listing carries a release");
    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );

    let candidates = later_than(&head);
    assert!(
        !candidates.is_empty(),
        "case {head}: expected releases later than the newest published one to be constructible \
         inside the member's own constraints"
    );

    for (index, candidate) in candidates.iter().enumerate() {
        assert!(
            !catalog.contains(candidate),
            "case {candidate}: expected the published listing to stop at {head}, got {catalog:?}"
        );
        assert!(
            row(&table, candidate).is_none(),
            "case {candidate}: expected no row of the upgrade table to be sourced on a release \
             the listing does not carry, got {:?}",
            row(&table, candidate)
        );
        for source in sources(&table) {
            let targets = row(&table, &source).unwrap_or_default();
            assert!(
                !targets.contains(candidate),
                "case {candidate}: expected no row of the upgrade table to target a release the \
                 listing does not carry, got {source} -> {targets:?}"
            );
        }

        // A read KEYED on a release answers for a release the service has, and enumerates
        // the ones it has when it refuses — the catalog, in the order it is published in.
        let refused = instance_type_details(&emulator, candidate, "").await;
        assert_eq!(
            refused.status, 400,
            "case {candidate}: expected the read keyed on it to be refused 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {candidate}: expected ValidationException, got {:?}",
            refused.body
        );
        assert_eq!(
            message(&refused, candidate),
            format!(
                "Unsupported Version: {candidate}, allowed Versions are: [{}]",
                catalog.join(", ")
            ),
            "case {candidate}: expected the refusal to enumerate the published catalog"
        );

        // And no domain runs it, so the release the refusal withholds cannot enter the
        // service's state by another door.
        let name = format!("later-than-published-{index}");
        let created = emulator
            .create(json!({ "DomainName": name, "EngineVersion": candidate }))
            .await;
        assert_eq!(
            created.status, 400,
            "case {candidate}: expected a create naming it to be refused 400, got {} with {:?}",
            created.status, created.body
        );
    }

    // The same read keyed on a release the listing DOES carry is served, so what refuses the
    // cases above is the catalog's end and not the read: the newest release, one from the
    // middle of the catalog and the oldest.
    for served in [
        catalog.first(),
        catalog.get(catalog.len() / 2),
        catalog.last(),
    ]
    .into_iter()
    .flatten()
    {
        let answer = instance_type_details(&emulator, served, "").await;
        let rows = details(&answer, served);
        assert!(
            !rows.is_empty(),
            "case {served}: expected the instance types published for a release the listing \
             carries, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn every_reader_of_a_domain_reports_the_published_release_it_runs() {
    let emulator = Emulator::new();
    let catalog = published(&emulator).await;
    let head = catalog
        .first()
        .cloned()
        .expect("the published listing carries a release");

    // The rows are picked OFF the published listing rather than named here, so they follow
    // the catalog: the release a create naming none runs, that same release named
    // explicitly, an earlier release of its own line, and a release of the older engine
    // line.
    let mut rows: Vec<(String, Option<String>, String)> = vec![
        (
            "a create naming no EngineVersion".to_owned(),
            None,
            head.clone(),
        ),
        (
            format!("a create on the newest published release ({head})"),
            Some(head.clone()),
            head.clone(),
        ),
    ];
    let earlier_of_the_line = catalog
        .iter()
        .find(|release| line(release) == line(&head) && **release != head)
        .cloned();
    if let Some(release) = earlier_of_the_line {
        rows.push((
            format!("a create on an earlier release of the newest line ({release})"),
            Some(release.clone()),
            release,
        ));
    }
    let older_engine = catalog
        .iter()
        .find(|release| rank(release).0 != rank(&head).0)
        .cloned();
    if let Some(release) = older_engine {
        rows.push((
            format!("a create on a release of the older engine line ({release})"),
            Some(release.clone()),
            release,
        ));
    }
    assert!(
        rows.len() >= 4,
        "case the row set: expected the published listing to span an earlier release of its \
         newest line and the older engine line, got {catalog:?}"
    );

    for (index, (case, requested, expected)) in rows.into_iter().enumerate() {
        let name = format!("one-catalog-{index}");
        assert!(
            catalog.contains(&expected),
            "case {case}: the row must name a release the published listing carries, got \
             {catalog:?}"
        );

        let mut body = json!({ "DomainName": name });
        if let Some(version) = &requested {
            body["EngineVersion"] = json!(version);
        }
        let created = emulator.create(body).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            created.status, created.body
        );
        let status = created.body["DomainStatus"].clone();
        assert_eq!(
            string_member(&status, "EngineVersion", &case),
            expected,
            "case {case} (CreateDomain): expected the published release the domain runs, got \
             {status:?}"
        );

        // The change a create starts is APPLYING that release, so the property a client
        // polls for the pending engine version carries it — not another property's value.
        let properties = status["ModifyingProperties"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected ModifyingProperties, got {status:?}"))
            .clone();
        let entry = properties
            .iter()
            .find(|entry| entry["Name"].as_str() == Some("EngineVersion"))
            .unwrap_or_else(|| {
                panic!("case {case}: expected an EngineVersion entry, got {properties:?}")
            });
        assert_eq!(
            entry["PendingValue"].as_str(),
            Some(expected.as_str()),
            "case {case} (ModifyingProperties): expected the release the change is applying, got \
             {entry:?}"
        );
        assert_eq!(
            entry["ValueType"].as_str(),
            Some(PLAIN_TEXT),
            "case {case} (ModifyingProperties): expected a direct value, got {entry:?}"
        );

        // The stored record is what the later reads project, so the describe and the answer
        // the teardown read sees report the same release.
        let settled = settled_domain(&emulator, &name).await;
        assert_eq!(
            string_member(&settled, "EngineVersion", &case),
            expected,
            "case {case} (DescribeDomain): expected the release the domain was created on, got \
             {settled:?}"
        );

        let deleted = emulator.delete(&name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case} (DeleteDomain): expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            string_member(&deleted.body["DomainStatus"], "EngineVersion", &case),
            expected,
            "case {case} (DeleteDomain): expected the release the deleted domain ran, got {:?}",
            deleted.body["DomainStatus"]
        );
    }
}
