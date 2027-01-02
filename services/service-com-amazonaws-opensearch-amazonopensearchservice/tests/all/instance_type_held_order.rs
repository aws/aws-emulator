// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE published instance-type catalog being served in the order
//! each layer of this service HOLDS it in.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`] and
//! the per-operation calls from the suites that own those operations
//! ([`super::instance_type_catalog`], [`super::instance_type_limits`]); this suite adds no
//! second copy of them, and states the rule neither of them does:
//!
//! * a layer that publishes the catalog holds it in a hash table of its own and serves it in
//!   the order that table is WALKED — a type sits in the bucket its own key hashes to and the
//!   table is read bucket by bucket — so the place a type takes is COMPUTED from the name
//!   that layer holds it under rather than read off the order the catalog's entries are
//!   written in. Two layers publish it: the catalog read `ListInstanceTypeDetails`, which
//!   holds an ENTRY under the name this service's own earlier line spells it with, and the
//!   front door's refusal of a value outside the catalog, which holds an ADMISSIBLE VALUE
//!   under the name the instance itself carries. The MEMBERSHIP they state is one set, so
//!   the two orders are two walks of one catalog;
//! * a release's listing is a walk of a table of ITS OWN — filled with the types that
//!   release offers and no others — so the width the walk reduces a key's hash to follows how
//!   many types the release offers, and the listing is not the whole catalog's walk narrowed
//!   to the release; and every entry carries the `AvailabilityZones` member the catalog entry
//!   declares.

use std::collections::BTreeSet;

use serde_json::json;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    published_instance_types, stated_instance_types,
};

use super::constraint_refusal_messages::message;
use super::domain_lifecycle::{Emulator, PREFIX};
use super::exploratory_order::stated_bucket;
use super::instance_type_catalog::{catalog_bucket, instance_types, whole_listing};
use super::instance_type_limits::describe_limits;

/// The releases every case below spans: the oldest Elasticsearch release, the engine-line
/// crossing, and OpenSearch releases from the first to a current one — so the rules hold
/// over listings of several lengths and over both engine lines. Source of the set: the
/// engine versions `ListVersions` publishes, which [`super::version_catalog`] holds.
const RELEASES: [&str; 7] = [
    "Elasticsearch_1.5",
    "Elasticsearch_6.7",
    "Elasticsearch_7.10",
    "OpenSearch_1.0",
    "OpenSearch_2.11",
    "OpenSearch_2.17",
    "OpenSearch_2.19",
];

/// Values the catalog publishes no instance type for, each a different way of being outside
/// it: a family that does not exist, a size a family is not published in, and a value that
/// names no instance type at all. Every one of them earns the refusal that states the
/// accepted set, so the set a row reads back is not one value's.
const OUTSIDE_THE_CATALOG: [&str; 3] = [
    "t9.nonexistent.search",
    "m5.96xlarge.search",
    "not-an-instance-type",
];

/// The values a refusal's bracketed set lists, in the order it lists them.
fn listed_set(message: &str, case: &str) -> Vec<String> {
    message
        .rsplit_once("enum value set: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .unwrap_or_else(|| panic!("case {case}: expected a bracketed value set, got {message:?}"))
        .split(", ")
        .map(str::to_owned)
        .collect()
}

/// The instance type the published catalog LEADS with, and the entries that follow it in the
/// catalog's own walk, as the service publishes them.
///
/// ANCHORS, and the reason this suite does not rest on the bucket property alone: a property
/// recomputed from the same key the code sorts by holds for whatever that key is, while these
/// move the moment either the key a layer holds a type under or the table's width changes. The
/// entries after the first are asserted as an ORDER rather than at a position, because which
/// index each takes also depends on which types a release offers.
const CATALOG_LEADS_WITH: &str = "m7i.2xlarge.search";

/// The entries the catalog's walk puts after [`CATALOG_LEADS_WITH`], in that order.
const CATALOG_FOLLOWS: [&str; 4] = [
    "c8g.12xlarge.search",
    "oi2.8xlarge.search",
    "r7i.12xlarge.search",
    "i4g.16xlarge.search",
];

/// How the accepted-value set the FRONT DOOR states opens — the other layer's walk of the
/// same catalog, anchored for the same reason.
const ACCEPTED_SET_OPENS: [&str; 12] = [
    "m6g.xlarge.search",
    "im4gn.8xlarge.search",
    "m3.xlarge.search",
    "r4.16xlarge.search",
    "c6g.4xlarge.search",
    "m5.xlarge.search",
    "r7gd.4xlarge.search",
    "m8g.12xlarge.search",
    "r6g.4xlarge.search",
    "i3.4xlarge.search",
    "or1.8xlarge.search",
    "m5.large.search",
];

/// RULE, anchored: each layer's walk of the catalog puts the service's own entries where the
/// service publishes them — the catalog read leads with the entry the catalog leads with and
/// keeps the ones after it in its order, and the refusal's set opens as the front door's walk
/// opens it.
#[tokio::test]
async fn each_walk_puts_the_published_entries_where_the_service_publishes_them() {
    let emulator = Emulator::new();

    // A release past every prerequisite the catalog gates a generation on, so every anchored
    // entry is one it offers.
    let release = "OpenSearch_2.19";
    let reported = instance_types(&whole_listing(&emulator, release, "").await);
    assert_eq!(
        reported.first().map(String::as_str),
        Some(CATALOG_LEADS_WITH),
        "case {release}: expected the catalog to lead with {CATALOG_LEADS_WITH}, got {:?}",
        &reported[..reported.len().min(4)]
    );
    let mut cursor = 0_usize;
    for anchor in CATALOG_FOLLOWS {
        let found = reported
            .iter()
            .position(|instance_type| instance_type == anchor)
            .unwrap_or_else(|| {
                panic!("case {release}: expected the listing to publish {anchor}")
            });
        assert!(
            found > cursor,
            "case {release}: expected {anchor} after the entries it follows, got it at {found} \
             with the previous anchor at {cursor}"
        );
        cursor = found;
    }

    // The other layer's walk, read off the refusal: its opening is the front door's, which is
    // not the catalog's — the same types, each held under the name that layer names it by.
    let answer = describe_limits(&emulator, release, OUTSIDE_THE_CATALOG[0], "").await;
    let case = format!("{} on {release}", OUTSIDE_THE_CATALOG[0]);
    let listed = listed_set(&message(&answer, &case), &case);
    assert!(
        listed.len() > ACCEPTED_SET_OPENS.len(),
        "case {case}: expected the whole accepted set, got {} values",
        listed.len()
    );
    assert_eq!(
        &listed[..ACCEPTED_SET_OPENS.len()],
        &ACCEPTED_SET_OPENS
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<String>>()[..],
        "case {case}: expected the accepted set to open as the front door walks it"
    );
}

/// RULE: a release's listing is served in the order the table THAT RELEASE's catalog is held
/// in is walked — a table as wide as that release's catalog needs, so not the whole catalog's
/// order narrowed to it — with every entry's modelled members reported.
#[tokio::test]
async fn the_listing_is_the_walk_of_the_releases_own_table() {
    let emulator = Emulator::new();

    let published = published_instance_types();
    let mut narrowed_releases = 0_usize;
    let mut reordered_releases = 0_usize;
    for release in RELEASES {
        let listing = whole_listing(&emulator, release, "").await;
        let reported = instance_types(&listing);
        assert!(
            !reported.is_empty(),
            "case {release}: expected the release's published catalog, got no entries"
        );

        // Walked bucket by bucket: the bucket of each served type never decreases along the
        // listing. Read off the ANSWER against the table's own rule
        // ([`catalog_bucket`], over the entries THIS release offers) rather than against a
        // list rebuilt here.
        let buckets: Vec<usize> = reported
            .iter()
            .map(|instance_type| catalog_bucket(instance_type, reported.len()))
            .collect();
        for (position, pair) in buckets.windows(2).enumerate() {
            assert!(
                pair[0] <= pair[1],
                "case {release}: expected the catalog read bucket by bucket, got \
                 {} (bucket {}) before {} (bucket {})",
                reported[position],
                pair[0],
                reported[position + 1],
                pair[1]
            );
        }

        // The release's OWN table: a release that offers less than the whole catalog holds
        // its entries in a table of its own width, so the whole catalog's order narrowed to
        // the release is a DIFFERENT sequence of the same types.
        let offered: BTreeSet<&str> = reported.iter().map(String::as_str).collect();
        let narrowed: Vec<String> = published
            .iter()
            .filter(|instance_type| offered.contains(*instance_type))
            .map(|instance_type| (*instance_type).to_owned())
            .collect();
        assert_eq!(
            reported.iter().collect::<BTreeSet<&String>>(),
            narrowed.iter().collect::<BTreeSet<&String>>(),
            "case {release}: expected the same types in either order, got {} entries",
            reported.len()
        );
        if reported.len() < published.len() {
            narrowed_releases += 1;
            if reported != narrowed {
                reordered_releases += 1;
            }
        }

        // Every entry carries the members a catalog entry declares, the Availability Zones
        // among them — reported as a null for a read that asked for no zones, which is what
        // tells a client "this read asked for none" from "the member is not reported".
        for entry in &listing {
            let instance_type = entry["InstanceType"].as_str().unwrap_or_default();
            assert!(
                entry
                    .as_object()
                    .is_some_and(|members| members.contains_key("AvailabilityZones")),
                "case {release}: expected {instance_type} to report AvailabilityZones, got \
                 {entry:?}"
            );
            assert!(
                entry["AvailabilityZones"].is_null(),
                "case {release}: expected {instance_type} to report no zones for a read that \
                 asked for none, got {:?}",
                entry["AvailabilityZones"]
            );
        }
    }

    // The table really spans releases that offer less than the whole catalog, and those
    // listings really are ordered by their own table rather than by the catalog's.
    assert!(
        narrowed_releases >= 2 && reordered_releases >= 2,
        "case the release table: expected releases offering less than the whole catalog and \
         ordering it their own way, got {narrowed_releases} narrowed and {reordered_releases} \
         reordered"
    );
}

/// RULE: the refusal of a value outside the catalog states that same catalog, in the order
/// the FRONT DOOR holds its admissible values in — one membership, a second walk of it.
#[tokio::test]
async fn a_refusal_states_the_same_catalog_in_the_front_doors_own_order() {
    let emulator = Emulator::new();

    let published: BTreeSet<&str> = published_instance_types().into_iter().collect();
    let front_door: Vec<&str> = stated_instance_types();

    // The rows span the members the type is carried in, the values that are outside the
    // catalog, and the release the read names: none of them decides the accepted set.
    let mut rows: Vec<(String, String)> = Vec::new();
    for value in OUTSIDE_THE_CATALOG {
        for release in ["OpenSearch_2.19", "Elasticsearch_7.10"] {
            let case = format!("{value} at the URI label on {release}");
            let answer = describe_limits(&emulator, release, value, "").await;
            assert_eq!(
                answer.status, 400,
                "case {case}: expected the published set to be what a request is held to, got \
                 {} {:?}",
                answer.status, answer.body
            );
            rows.push((case.clone(), message(&answer, &case)));
        }
        let case = format!("{value} as a data node's type");
        let answer = emulator
            .call(
                "POST",
                &format!("{PREFIX}/opensearch/domain"),
                Some(json!({
                    "DomainName": "held-order-tenant",
                    "ClusterConfig": {"InstanceType": value}
                })),
            )
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected the published set to be what a request is held to, got {} \
             {:?}",
            answer.status, answer.body
        );
        rows.push((case.clone(), message(&answer, &case)));
    }

    for (case, stated) in &rows {
        let listed = listed_set(stated, case);

        // Walked bucket by bucket, out of the table the front door holds the admissible
        // values in ([`stated_bucket`]).
        let buckets: Vec<usize> = listed.iter().map(|value| stated_bucket(value)).collect();
        for (position, pair) in buckets.windows(2).enumerate() {
            assert!(
                pair[0] <= pair[1],
                "case {case}: expected the set stated bucket by bucket, got {} (bucket {}) \
                 before {} (bucket {})",
                listed[position],
                pair[0],
                listed[position + 1],
                pair[1]
            );
        }

        // ONE membership: the set a refusal offers is the catalog a listing publishes,
        // nothing added and nothing dropped.
        let stated_set: BTreeSet<&str> = listed.iter().map(String::as_str).collect();
        assert_eq!(
            stated_set,
            published,
            "case {case}: expected the published catalog as the accepted set, got {} values \
             against {}",
            stated_set.len(),
            published.len()
        );

        // And it is the front door's OWN walk of it, which is not the catalog's: the two
        // layers hold the same types under the names each of them names a type by.
        let listed_values: Vec<&str> = listed.iter().map(String::as_str).collect();
        assert_eq!(
            listed_values, front_door,
            "case {case}: expected the order the front door walks its table in, got {:?}",
            &listed[..listed.len().min(4)]
        );
        assert_ne!(
            listed_values,
            published_instance_types(),
            "case {case}: expected a walk of the front door's own table rather than the \
             catalog's published order"
        );
    }

    // One set, one listing: every row above states the same one, so neither the member, the
    // value nor the release moves it.
    let (first_case, first) = rows.first().expect("the rows above state at least one set");
    for (case, stated) in &rows {
        assert_eq!(
            listed_set(stated, case),
            listed_set(first, first_case),
            "case {case}: expected the set {first_case} states"
        );
    }
}
