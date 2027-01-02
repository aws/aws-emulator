// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH table a release's published instance-type catalog is held in,
//! and for the two reasons a value that names hardware still names no entry of that catalog.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the per-operation calls from
//! the suites that own those operations ([`super::instance_type_catalog`],
//! [`super::instance_type_limits`]); this suite adds no second copy of them, and states the
//! rules neither of them does:
//!
//! * a release's catalog is held in a table of ITS OWN — filled with that release's entries
//!   and no others — so the width the walk reduces a key's hash to follows how many entries
//!   THAT release offers, and a release's listing is not the whole catalog's walk narrowed
//!   to it;
//! * a family is published in the sizes its own published ladder carries and in no other, so
//!   a value of the stale modelled snapshot naming a size above that ladder names no
//!   instance type on either surface;
//! * a storage-optimized generation is offered from the release that GENERATION arrived on,
//!   whichever processor a half of it runs, while the hot-tier x86 families of the current
//!   fleet carry their own fleet's prerequisite.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    legacy_instance_type, published_instance_types,
};
use service_common::submitted_collections::{map_entry_bucket, map_entry_table_buckets};

use super::domain_lifecycle::{error_code, Emulator};
use super::instance_type_catalog::{family, instance_types, size_rank, whole_listing};
use super::instance_type_limits::describe_limits;

/// Releases every table below spans: the oldest release the service offers, releases on
/// either side of the one the current fleet's Graviton and storage generations arrive on,
/// the last Elasticsearch release and two OpenSearch ones — so the rules hold over listings
/// of several lengths, which is what decides the width of the table each is held in. Source
/// of the set: the engine versions `ListVersions` publishes.
const RELEASES: [&str; 7] = [
    "Elasticsearch_1.5",
    "Elasticsearch_5.1",
    "Elasticsearch_6.7",
    "Elasticsearch_7.8",
    "Elasticsearch_7.10",
    "OpenSearch_1.0",
    "OpenSearch_2.19",
];

/// A release that offers every family named below.
const CURRENT_RELEASE: &str = "OpenSearch_2.19";

/// Values the modelled `OpenSearchPartitionInstanceType` snapshot declares for a size ABOVE
/// the ladder its family is published in, beside the largest size that ladder does carry.
///
/// Source of each ladder: the sizes the service publishes the family in, which
/// `crate::state::INSTANCE_TYPE_CATALOG` holds — the warm tier up to `large`, and the
/// fifth-generation general-purpose and memory-optimized families up to `12xlarge`. The
/// third row is the one the catalog already withheld; the first two are read the same way,
/// so no row is the only evidence for the rule.
const LADDER_TABLE: [(&str, bool); 6] = [
    ("m5.24xlarge.search", false),
    ("m5.12xlarge.search", true),
    ("r5.24xlarge.search", false),
    ("r5.12xlarge.search", true),
    ("ultrawarm1.xlarge.search", false),
    ("ultrawarm1.large.search", true),
];

/// The storage-optimized families of the FOURTH NVMe generation and of the current fleet's
/// own generation, each with one published size, and the processor half each of them runs.
///
/// Every row is offered from the release its GENERATION arrived on — the release the current
/// fleet begins at — so the Intel halves (`i4i`, `i7i`) stand beside the Graviton ones.
const STORAGE_GENERATION_TABLE: [&str; 5] = [
    "i4g.2xlarge.search",
    "i4i.2xlarge.search",
    "im4gn.2xlarge.search",
    "i7i.2xlarge.search",
    "i8g.2xlarge.search",
];

/// The HOT-TIER x86 families of the current fleet, one published size each: these carry
/// their own fleet's prerequisite rather than a generation's, so a release that predates the
/// storage generations above still publishes them.
const HOT_TIER_X86_TABLE: [&str; 3] = [
    "m7i.2xlarge.search",
    "c7i.16xlarge.search",
    "r7i.12xlarge.search",
];

/// The release the storage generations above are offered from, and the one before it.
const STORAGE_GENERATION_FROM: &str = "Elasticsearch_7.9";
const BEFORE_STORAGE_GENERATION: &str = "Elasticsearch_7.8";

/// Where `instance_type` sits in the walk of a table holding `entries` entries: the bucket
/// its key hashes to, and then the order that bucket's chain was filled in (the catalog's
/// sizes smallest first, and the families of one size by name).
///
/// The width is the one a table holding `entries` entries has, which is what this suite
/// varies: the same instance type takes a different place in a narrower table than in a
/// wider one.
fn place(instance_type: &str, entries: usize) -> (usize, usize, String) {
    let buckets = map_entry_table_buckets(entries);
    (
        map_entry_bucket(&legacy_instance_type(instance_type), buckets),
        size_rank(instance_type),
        family(instance_type).to_owned(),
    )
}

/// RULE: a release's catalog is held in a table of its own, so the listing is the walk of a
/// table as wide as THAT release's catalog needs — asserted over a table of releases whose
/// listings differ in length, and shown not to be vacuous by the releases whose listing the
/// whole catalog's own table would order differently.
#[tokio::test]
async fn a_releases_listing_is_the_walk_of_its_own_table() {
    let emulator = Emulator::new();

    let mut widths: BTreeSet<usize> = BTreeSet::new();
    let mut differs = 0_usize;
    for release in RELEASES {
        let reported = instance_types(&whole_listing(&emulator, release, "").await);
        assert!(
            !reported.is_empty(),
            "case {release}: expected the release's published catalog, got no entries"
        );
        widths.insert(map_entry_table_buckets(reported.len()));

        for pair in reported.windows(2) {
            let (left, right) = (place(&pair[0], reported.len()), place(&pair[1], reported.len()));
            assert!(
                left <= right,
                "case {release}: expected the walk of a table holding this release's {} \
                 entries, got {} before {}",
                reported.len(),
                pair[0],
                pair[1]
            );
        }

        // Not the same answer as the whole catalog's table: a release whose own table is
        // narrower than the catalog's orders its entries differently, which is what makes
        // the width the release's rather than the catalog's.
        let mut as_the_catalog_would: Vec<String> = reported.clone();
        let whole_catalog = published_instance_types().len();
        as_the_catalog_would
            .sort_by_cached_key(|instance_type| place(instance_type, whole_catalog));
        if as_the_catalog_would != reported {
            differs += 1;
        }
    }

    assert!(
        widths.len() > 1 && differs >= 3,
        "case the release table: expected listings held in tables of several widths and \
         ordered by their own, got {} width(s) and {differs} listing(s) the catalog's own \
         table would order differently",
        widths.len()
    );
}

/// RULE: a family is published in the sizes its own ladder carries and in no other — a
/// modelled value naming a size above that ladder names no instance type, so no release's
/// listing carries it and the sibling limits read refuses it, while the largest size the
/// ladder does carry is published on every release that offers the family.
#[tokio::test]
async fn a_size_above_a_familys_published_ladder_names_no_instance_type() {
    let emulator = Emulator::new();

    let mut published: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for release in RELEASES {
        published.insert(
            release,
            instance_types(&whole_listing(&emulator, release, "").await)
                .into_iter()
                .collect(),
        );
    }

    for (instance_type, on_the_ladder) in LADDER_TABLE {
        let mut listed_on = 0_usize;
        for release in RELEASES {
            let case = format!("{instance_type} on {release}");
            let carried = published[release].contains(instance_type);
            if on_the_ladder {
                listed_on += usize::from(carried);
            } else {
                assert!(
                    !carried,
                    "case {case}: expected no entry for a size above the family's published \
                     ladder, got one among {} entries",
                    published[release].len()
                );
            }
        }

        let answer = describe_limits(&emulator, CURRENT_RELEASE, instance_type, "").await;
        if on_the_ladder {
            assert!(
                listed_on > 0,
                "case {instance_type}: expected the largest size the ladder carries to be \
                 published by at least one release, got none"
            );
            assert_eq!(
                answer.status, 200,
                "case {instance_type}: expected the limits read to serve a published pairing, \
                 got {} {:?}",
                answer.status, answer.body
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "case {instance_type}: expected the accepted-value refusal, got {} {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {instance_type}: expected the modelled validation refusal, got {:?}",
                answer.body
            );
        }
    }
}

/// RULE: a storage-optimized generation is offered from the release that GENERATION arrived
/// on, whichever processor a half of it runs — so the release before it publishes none of
/// them — while the hot-tier x86 families of the same fleet carry their own fleet's
/// prerequisite and are published on that earlier release.
#[tokio::test]
async fn a_storage_generation_is_gated_on_the_generation_and_not_on_its_processor() {
    let emulator = Emulator::new();

    let before: BTreeSet<String> =
        instance_types(&whole_listing(&emulator, BEFORE_STORAGE_GENERATION, "").await)
            .into_iter()
            .collect();
    let from: BTreeSet<String> =
        instance_types(&whole_listing(&emulator, STORAGE_GENERATION_FROM, "").await)
            .into_iter()
            .collect();
    let current: BTreeSet<String> =
        instance_types(&whole_listing(&emulator, CURRENT_RELEASE, "").await)
            .into_iter()
            .collect();

    for instance_type in STORAGE_GENERATION_TABLE {
        let case = instance_type;
        assert!(
            !before.contains(instance_type),
            "case {case}: expected the release before the generation's prerequisite to \
             publish none of it, got it among {} entries",
            before.len()
        );
        assert!(
            from.contains(instance_type) && current.contains(instance_type),
            "case {case}: expected the release the generation is offered from and a current \
             one to publish it, got {} and {} entries",
            from.len(),
            current.len()
        );
    }

    for instance_type in HOT_TIER_X86_TABLE {
        let case = instance_type;
        assert!(
            before.contains(instance_type),
            "case {case}: expected the earlier release to publish the hot-tier x86 family, \
             got {} entries",
            before.len()
        );
    }
}
