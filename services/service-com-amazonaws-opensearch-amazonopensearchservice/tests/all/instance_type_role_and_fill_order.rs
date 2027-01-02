// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH node roles the published instance-type catalog attributes to
//! a family, and for the order the table holding that catalog is FILLED in.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`] and
//! the per-operation calls from the suites that own those operations
//! ([`super::instance_type_catalog`], [`super::instance_type_limits`]); this suite adds no
//! second copy of them, and states the rules neither of them does:
//!
//! * `InstanceTypeDetails$InstanceRole` is the role set the service publishes for the entry's
//!   FAMILY, narrowed to the sizes it publishes a role on — read off the service's own
//!   listings, exactly as the sizes a family is offered in and the releases that offer it are,
//!   and not derived from the family's instance class or from where its data sits. The
//!   recorded listings carry the dedicated-coordinator role for the general-purpose line, for
//!   the compute-optimized line and for most of the memory-optimized one, publish the
//!   NVMe-backed memory-optimized generations of the current fleet for the data tier alone,
//!   and carry the two hot-tier roles alone on a size above the coordinator ceiling that
//!   family's own entry publishes while another family carries the role on its largest size
//!   ([`super::published_generation_half_and_role_ceiling`] holds that ceiling). What IS a
//!   rule about them, and is asserted here over whole
//!   listings, is that the set belongs to the family up to that ceiling: every published size
//!   of a family at or below it reports the same set, every release that offers the family
//!   reports it, and a larger size reports that set less the coordinator role;
//! * two entries the table holds in ONE bucket are read in the order the catalog was entered
//!   into it, which is family by family in the order the service ADDED them — a family's
//!   generation is what dates it — so an older family sharing a bucket with a newer one is
//!   listed first.
//!
//! A family the service does not publish is absent from both surfaces however the compute
//! service publishes its generation, which the last case holds.

use std::collections::{BTreeMap, BTreeSet};

use super::domain_lifecycle::{error_code, Emulator};
use super::instance_type_catalog::{
    catalog_bucket, coordinator_size, family, instance_types, roles, size_rank, whole_listing,
    COORDINATOR_CEILING_SIZE,
};
use super::instance_type_limits::{describe_limits, storage_type_names};

/// The roles a family the service publishes the dedicated-coordinator role for serves.
const DATA_MASTER_COORDINATOR: &[&str] = &["data", "master", "coordinator"];

/// The roles a master-eligible family the coordinator role is not published for serves, and
/// the roles a size above the published ceiling of a coordinator-capable family serves.
const DATA_AND_MASTER: &[&str] = &["data", "master"];

/// The role a family published for the DATA TIER alone serves.
const DATA_ONLY: &[&str] = &["data"];

/// The role the warm tier's own family serves.
const ULTRAWARM_ONLY: &[&str] = &["ultra_warm"];

/// `StorageTypeName`'s `instance`: "built-in storage available for the instance", which the
/// limits read publishes for a family whose data does NOT sit on an attached volume. Source:
/// `smithy_query(query="shape",shape="StorageTypeName")` through the limits answer.
const STORAGE_INSTANCE: &str = "instance";

/// `StorageTypeName`'s `ebs`: the attached volume a family whose data does not sit on
/// built-in storage publishes instead, from that same value set.
const STORAGE_EBS: &str = "ebs";

/// A release that offers every row of [`ROLE_TABLE`] — one of the OpenSearch line, because
/// the OpenSearch-optimized row needs that engine.
const CURRENT_RELEASE: &str = "OpenSearch_2.19";

/// Releases the invariants below are asserted over: one that predates the whole current
/// fleet, the release the fleet is published from, the last Elasticsearch release and two
/// OpenSearch ones — so the rules hold over listings of several lengths and over both engine
/// lines. Source of the set: the engine versions `ListVersions` publishes, which
/// [`super::version_catalog`] holds.
const RELEASES: [&str; 5] = [
    "Elasticsearch_5.1",
    "Elasticsearch_7.9",
    "Elasticsearch_7.10",
    "OpenSearch_1.0",
    "OpenSearch_2.19",
];

/// One row per published role set and per class of the catalog, each naming a different
/// family and a different published size. Source of the sets: the recorded listings of this
/// operation, which carry the coordinator role for the general-purpose line, for both
/// processor halves of the compute-optimized line and for the EBS-backed memory families,
/// withhold it from the Graviton2 NVMe-backed one, publish the NVMe-backed memory families
/// of the current fleet for the data tier alone, carry it on the largest size of the
/// memory-optimized Graviton3 family, and withhold it from a size above the published
/// ceiling of the compute-optimized Intel family (`c7i.16xlarge.search`, whose own family
/// publishes it on every smaller size).
const ROLE_TABLE: [(&str, &[&str]); 21] = [
    // General purpose, every processor line of it: the role is published for all of them.
    ("m7i.2xlarge.search", DATA_MASTER_COORDINATOR),
    ("m8g.xlarge.search", DATA_MASTER_COORDINATOR),
    ("m6g.12xlarge.search", DATA_MASTER_COORDINATOR),
    ("m5.large.search", DATA_MASTER_COORDINATOR),
    // Memory optimized, the EBS-backed half of a generation beside the NVMe-backed one,
    // over three generations: what each publishes is the family's own.
    ("r8g.2xlarge.search", DATA_MASTER_COORDINATOR),
    ("r8gd.2xlarge.search", DATA_ONLY),
    ("r7g.xlarge.search", DATA_MASTER_COORDINATOR),
    // The largest size that family is offered in, which the recorded listing carries the
    // role on: the coordinator ceiling is published per family.
    ("r7g.16xlarge.search", DATA_MASTER_COORDINATOR),
    ("r7gd.4xlarge.search", DATA_ONLY),
    ("r6g.4xlarge.search", DATA_MASTER_COORDINATOR),
    ("r6gd.16xlarge.search", DATA_AND_MASTER),
    // Compute optimized, which the role is published for on every processor line of it — and
    // the size above the ceiling of one of those families, which publishes it no longer.
    ("c8g.12xlarge.search", DATA_MASTER_COORDINATOR),
    ("c7g.2xlarge.search", DATA_MASTER_COORDINATOR),
    ("c7i.2xlarge.search", DATA_MASTER_COORDINATOR),
    ("c7i.16xlarge.search", DATA_AND_MASTER),
    ("c6g.2xlarge.search", DATA_MASTER_COORDINATOR),
    ("c5.4xlarge.search", DATA_MASTER_COORDINATOR),
    // Storage optimized: the generations that predate the engine fork stay
    // master-eligible, the ones that arrived after it are published for the data tier.
    ("i4g.16xlarge.search", DATA_AND_MASTER),
    ("i8g.4xlarge.search", DATA_ONLY),
    // The OpenSearch-optimized line and the warm tier.
    ("or2.large.search", DATA_ONLY),
    ("ultrawarm1.large.search", ULTRAWARM_ONLY),
];

/// The published sizes of the Graviton storage-optimized family of the fourth NVMe
/// generation, smallest first — the family the recorded listings publish beside `i4i` and
/// `im4gn`. Source of the ladder: the sizes the compute service offers that family in, the
/// way every other family's ladder in `crate::state::INSTANCE_TYPE_CATALOG` is stated.
const GRAVITON_STORAGE_LADDER: [&str; 6] = [
    "i4g.large.search",
    "i4g.xlarge.search",
    "i4g.2xlarge.search",
    "i4g.4xlarge.search",
    "i4g.8xlarge.search",
    "i4g.16xlarge.search",
];

/// Values that name a family of the compute service the SEARCH catalog does not publish, so
/// they name no instance type at all: two sizes of the sixth-generation Intel line, which
/// this service publishes no family of, and a burstable Graviton size the catalog publishes
/// no entry for.
const OUTSIDE_THE_CATALOG: [&str; 3] = [
    "m6i.2xlarge.search",
    "c6i.8xlarge.search",
    "t4g.2xlarge.search",
];

/// RULE, as a table: an entry reports the role set the service publishes for its family —
/// one row per published set and per class of the catalog.
#[tokio::test]
async fn an_entry_reports_the_role_set_published_for_its_family() {
    let emulator = Emulator::new();
    let listing = whole_listing(&emulator, CURRENT_RELEASE, "").await;

    for (instance_type, expected) in ROLE_TABLE {
        let case = format!("{instance_type} on {CURRENT_RELEASE}");
        let entry = listing
            .iter()
            .find(|entry| entry["InstanceType"].as_str() == Some(instance_type))
            .unwrap_or_else(|| panic!("case {case}: expected the release's catalog to publish it"));
        let reported = roles(entry, &case);
        assert_eq!(
            reported,
            expected
                .iter()
                .map(|role| (*role).to_owned())
                .collect::<Vec<String>>(),
            "case {case}: expected the roles the service publishes for the family, got \
             {reported:?}"
        );
    }

    // The table spans every set the catalog publishes, so no row's rule rests on one of
    // them: a listing reports all four.
    let published: BTreeSet<Vec<String>> = listing
        .iter()
        .map(|entry| roles(entry, CURRENT_RELEASE))
        .collect();
    assert_eq!(
        published.len(),
        4,
        "case {CURRENT_RELEASE}: expected the four role sets the catalog publishes, got \
         {published:?}"
    );
}

/// RULE, as an invariant over whole listings: the role set belongs to the FAMILY up to the
/// size the service publishes the coordinator role to — every published size of a family at
/// or below that ceiling reports it, every release that offers the family reports the same
/// one, and a larger size reports that set less the coordinator role, so neither a release
/// nor a size inside the ceiling moves it.
#[tokio::test]
async fn the_role_set_is_the_familys_on_every_size_and_every_release() {
    let emulator = Emulator::new();

    let mut by_family: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let mut entries = 0_usize;
    let mut above_the_ceiling = 0_usize;
    for release in RELEASES {
        let listing = whole_listing(&emulator, release, "").await;
        assert!(
            !listing.is_empty(),
            "case {release}: expected the release's published catalog, got no entries"
        );
        for entry in &listing {
            let instance_type = entry["InstanceType"].as_str().unwrap_or_default().to_owned();
            let case = format!("{instance_type} on {release}");
            let reported = roles(entry, &case);
            assert!(
                !reported.is_empty(),
                "case {case}: expected the roles an instance of the family serves, got none"
            );
            entries += 1;
            if !coordinator_size(&instance_type) {
                above_the_ceiling += 1;
                assert!(
                    !reported.iter().any(|role| role == "coordinator"),
                    "case {case}: expected no dedicated-coordinator role above the published \
                     ceiling of {COORDINATOR_CEILING_SIZE}, got {reported:?}"
                );
                continue;
            }
            let remembered = by_family
                .entry(family(&instance_type).to_owned())
                .or_insert_with(|| (case.clone(), reported.clone()));
            assert_eq!(
                reported, remembered.1,
                "case {case}: expected the role set the family publishes, the same as {}, got \
                 {reported:?}",
                remembered.0
            );
        }
    }

    // The invariant really spans the catalog: several releases, every family, many sizes —
    // and sizes on both sides of the published ceiling.
    assert!(
        entries > 400 && by_family.len() > 20 && above_the_ceiling > 20,
        "case the release table: expected the rule asserted over the whole catalog, got \
         {entries} entries across {} families, {above_the_ceiling} of them above the ceiling",
        by_family.len()
    );
}

/// RULE: the Graviton storage-optimized family of the fourth NVMe generation is published —
/// its whole size ladder, with the roles a storage-optimized generation of its era serves —
/// from the release that generation is offered from, and on no earlier release; and every
/// size of it is a pairing the sibling limits read serves, reporting the storage its
/// generation's data sits on.
#[tokio::test]
async fn the_graviton_storage_generation_is_published_whole() {
    let emulator = Emulator::new();

    // The release the generation is published from, the one before it, and a current
    // release: a family is offered from its own prerequisite onwards, on either engine line.
    let offered = instance_types(&whole_listing(&emulator, "Elasticsearch_7.9", "").await);
    let before = instance_types(&whole_listing(&emulator, "Elasticsearch_7.8", "").await);
    let current = instance_types(&whole_listing(&emulator, CURRENT_RELEASE, "").await);

    for instance_type in GRAVITON_STORAGE_LADDER {
        let case = instance_type;
        assert!(
            offered.contains(&instance_type.to_string()),
            "case {case}: expected the release the generation is offered from to publish it, \
             got {} entries",
            offered.len()
        );
        assert!(
            current.contains(&instance_type.to_string()),
            "case {case}: expected a current release to publish it too, got {} entries",
            current.len()
        );
        assert!(
            !before.contains(&instance_type.to_string()),
            "case {case}: expected the release before the generation's prerequisite to \
             publish none of it"
        );

        // Read back through the sibling limits read: a type the catalog offers a caller is a
        // type the caller may then name — and the storage it publishes is the one its
        // generation's data sits on, built into the instance rather than attached to it, so
        // the two halves of this family's entry cannot disagree about what it IS.
        let answer = describe_limits(&emulator, CURRENT_RELEASE, instance_type, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the limits read to serve a published pairing, got {} {:?}",
            answer.status, answer.body
        );
        let kinds = storage_type_names(&answer, case);
        assert_eq!(
            kinds,
            BTreeSet::from([STORAGE_INSTANCE.to_owned()]),
            "case {case}: expected the built-in storage of an NVMe-backed generation and no \
             attached volume, got {kinds:?}"
        );
    }

    // The same read about the EBS-backed family of a general-purpose generation publishes a
    // volume instead, so the assertion above is the family's own answer and not what every
    // entry reports.
    let answer = describe_limits(&emulator, CURRENT_RELEASE, "m6g.large.search", "").await;
    let kinds = storage_type_names(&answer, "m6g.large.search");
    assert_eq!(
        kinds,
        BTreeSet::from([STORAGE_EBS.to_owned()]),
        "case m6g.large.search: expected the attached volume of an EBS-backed family, got \
         {kinds:?}"
    );
}

/// RULE: a family the service does not publish names no instance type on either surface —
/// the listing carries none of its sizes and the limits read refuses one with the
/// accepted-value refusal, whatever the release.
#[tokio::test]
async fn a_family_the_service_does_not_publish_names_no_instance_type() {
    let emulator = Emulator::new();

    for release in RELEASES {
        let published: BTreeSet<String> =
            instance_types(&whole_listing(&emulator, release, "").await)
                .into_iter()
                .collect();
        for value in OUTSIDE_THE_CATALOG {
            let case = format!("{value} on {release}");
            assert!(
                !published.contains(value),
                "case {case}: expected the listing to publish no size of a family the \
                 service does not publish, got {} entries",
                published.len()
            );
            let answer = describe_limits(&emulator, release, value, "").await;
            assert_eq!(
                answer.status, 400,
                "case {case}: expected the accepted-value refusal, got {} {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case}: expected the modelled validation refusal, got {:?}",
                answer.body
            );
        }
    }
}

/// RULE: two entries one bucket of the table holds are read in the order the catalog was
/// ENTERED into it — the catalog's sizes smallest first, and the families of one size by
/// name — so a bucket holding a smaller size beside a larger one lists the smaller one first.
#[tokio::test]
async fn one_buckets_entries_are_read_in_the_order_the_catalog_was_entered() {
    let emulator = Emulator::new();

    let mut shared_buckets = 0_usize;
    let mut crossings = 0_usize;
    for release in RELEASES {
        let reported = instance_types(&whole_listing(&emulator, release, "").await);

        // Which families share a bucket is the TABLE's business; what this asserts is the
        // order inside one, which is the only thing the fill order decides.
        let mut by_bucket: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for instance_type in &reported {
            by_bucket
                .entry(catalog_bucket(instance_type, reported.len()))
                .or_default()
                .push(instance_type.clone());
        }
        for (bucket, held) in &by_bucket {
            if held.len() < 2 {
                continue;
            }
            shared_buckets += 1;
            for pair in held.windows(2) {
                assert!(
                    entered_rank(&pair[0]) <= entered_rank(&pair[1]),
                    "case {release}: expected bucket {bucket} read in the order the catalog \
                     was entered, got {} before {}",
                    pair[0],
                    pair[1]
                );
                if family(&pair[0]) != family(&pair[1]) {
                    crossings += 1;
                }
            }
        }
    }

    // Not vacuous: the releases above really do fill buckets with more than one family.
    assert!(
        shared_buckets > 20 && crossings > 20,
        "case the release table: expected buckets holding several families, got \
         {shared_buckets} shared buckets and {crossings} family crossings"
    );
}

/// Where one instance type sits in the order the catalog was entered into the table: its
/// SIZE on the published size ladder, which is what the entries of one bucket are read by,
/// and its family's name to separate two types of one size.
///
/// Source of the rule: the recorded listing of a release reads a bucket holding four entries
/// with the three `2xlarge` ones ahead of the `24xlarge` one, so the catalog is entered size
/// by size rather than family by family.
fn entered_rank(instance_type: &str) -> (usize, String) {
    (
        size_rank(instance_type),
        family(instance_type).to_owned(),
    )
}
