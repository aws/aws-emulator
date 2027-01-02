// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two properties the published instance-type catalog states PER
//! FAMILY — which releases offer a family, and whether an instance of it serves the
//! dedicated-coordinator role — and for the consequence each of them has on the operations
//! that resolve an instance type against the catalog.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`] and
//! the per-operation calls and listing helpers from the suites that own them
//! ([`super::instance_type_catalog`], [`super::instance_type_limits`],
//! [`super::instance_type_fleet_release_scope`]); this suite adds no second copy of them,
//! and states the rules they do not:
//!
//! * what a HOT-TIER family's release scope follows is the engine build that family needs.
//!   A Graviton family needs an engine built for that processor, so the service publishes it
//!   from the release it offers one on and from no earlier release; an x86 hot-tier family
//!   needs no engine of its own, so the only prerequisite it carries is the one its own fleet
//!   begins at, and a release OLDER than the Graviton line is therefore offered the current
//!   x86 hot-tier generations while being offered no Graviton family at all. A
//!   STORAGE-optimized family follows its GENERATION instead, whichever processor its half
//!   runs, so that same release is offered no half of those generations either;
//! * the dedicated-coordinator role is published per family, not per instance class: the
//!   fifth generation of the compute-optimized line carries it as the current generations of
//!   that line do, while the previous generation does not — so what an entry reports is read
//!   off the service's own listing rather than derived from the class the family belongs to.
//!   A tier may be provisioned on exactly the types whose entry carries its role, so the same
//!   answer decides what `CreateDomain` accepts.
//!
//! The per-SIZE half of the coordinator rule — a family publishing the role on the sizes up
//! to the published ceiling and withholding it above — is [`super::instance_type_role_and_fill_order`]'s,
//! and is exercised here only where a row of this suite's own family crosses it.

use std::collections::BTreeSet;

use serde_json::json;

use super::domain_lifecycle::{error_code, Emulator, RECORDED_NOT_FOUND_STATUS};
use super::instance_type_catalog::{family, list_type, roles};
use super::instance_type_fleet_release_scope::{published, sizes_of};
use super::instance_type_limits::describe_limits;

/// The x86 HOT-TIER families of the fleet the service is still adding to: the
/// seventh-generation Intel families of that line. Source of the rows: the published catalog
/// itself (`crate::state::INSTANCE_TYPE_CATALOG`, read here through the service's answers),
/// one family per class of that half of the fleet.
const X86_FLEET_FAMILIES: [&str; 3] = ["m7i", "c7i", "r7i"];

/// The Intel halves of the STORAGE-optimized generations of the same fleet: these follow
/// their generation rather than their processor, so a release is offered them exactly when it
/// is offered the Graviton families that arrived with those generations.
const STORAGE_GENERATION_FAMILIES: [&str; 2] = ["i7i", "i4i"];

/// The Graviton families of the same fleet and of the generations before it, one per class:
/// general purpose, memory optimized and its NVMe-backed half, compute optimized, both
/// Graviton halves of a storage-optimized generation, and the burstable one.
const GRAVITON_FAMILIES: [&str; 8] = ["m8g", "r8g", "r8gd", "c8g", "c6g", "i4g", "im4gn", "t4g"];

/// One row of the release table: the engine version to ask about, whether it is offered the
/// x86 half of the current fleet, and whether it is offered the Graviton families. Source of
/// the releases: the set `ListVersions` publishes, which [`super::version_catalog`] holds.
///
/// The rows span the releases BEFORE the x86 fleet begins, the releases between it and the
/// Graviton line — the interesting ones, and the ones the recorded listings are taken on —
/// the first release of the Graviton line, the last Elasticsearch release, and the
/// OpenSearch line from its first release to a current one.
const RELEASES: [(&str, bool, bool); 10] = [
    ("Elasticsearch_1.5", false, false),
    ("Elasticsearch_2.3", false, false),
    ("Elasticsearch_5.1", true, false),
    ("Elasticsearch_6.8", true, false),
    ("Elasticsearch_7.1", true, false),
    ("Elasticsearch_7.8", true, false),
    ("Elasticsearch_7.9", true, true),
    ("Elasticsearch_7.10", true, true),
    ("OpenSearch_1.0", true, true),
    ("OpenSearch_2.19", true, true),
];

/// The release every role case is read on: one that offers every family named below, so a
/// missing entry is the role rule's business and never a release scope's.
const ROLE_RELEASE: &str = "OpenSearch_2.11";

/// The release the x86 role cases are read on a SECOND time: one older than the Graviton
/// line, so the entries the first rule adds there carry the roles the catalog publishes for
/// them too.
const PRE_GRAVITON_RELEASE: &str = "Elasticsearch_7.1";

/// `InstanceTypeDetails$InstanceRole` as the catalog publishes it for a family that holds
/// data, is master-eligible and can be provisioned as a dedicated coordinator node.
const DATA_MASTER_COORDINATOR: &[&str] = &["data", "master", "coordinator"];

/// The same member for a family that is master-eligible and runs no dedicated coordinator
/// node, and for a size above the published coordinator ceiling of a family that does.
const DATA_AND_MASTER: &[&str] = &["data", "master"];

/// One row per published role set, spanning the property this suite is about: the FIFTH
/// generation of the compute-optimized line at its smallest size and at the largest size the
/// service publishes the coordinator role on, the size of that same family ABOVE the
/// published ceiling, the compute-optimized PREVIOUS generation, which the role is published
/// for on no size, a general-purpose family of the x86 fleet, a storage-optimized generation
/// published for the data tier alone, the Intel half of the fourth NVMe generation and the
/// warm tier's own family. Source of each row: the recorded listings of this operation, which
/// state the set per family.
const ROLE_ROWS: [(&str, &[&str]); 8] = [
    ("c5.large.search", DATA_MASTER_COORDINATOR),
    ("c5.9xlarge.search", DATA_MASTER_COORDINATOR),
    ("c5.18xlarge.search", DATA_AND_MASTER),
    ("c4.xlarge.search", DATA_AND_MASTER),
    ("m7i.2xlarge.search", DATA_MASTER_COORDINATOR),
    ("i7i.4xlarge.search", &["data"]),
    ("i4i.2xlarge.search", DATA_AND_MASTER),
    ("ultrawarm1.medium.search", &["ultra_warm"]),
];

/// The roles one type's entry reports on `release`, read through the catalog read itself.
///
/// The narrowed read is made the way the service requires it
/// ([`super::instance_type_catalog::list_type`]): naming an instance type asks for that
/// type's Availability Zone information, which the retrieve-AZ flag has to enable. Shared
/// with the sibling suites that read one type's roles back.
pub(crate) async fn published_roles(
    emulator: &Emulator,
    release: &str,
    instance_type: &str,
) -> Vec<String> {
    let case = format!("{instance_type} on {release}");
    let answer = list_type(emulator, release, instance_type).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the catalog entry, got {} {:?}",
        answer.status, answer.body
    );
    let entries = answer.body["InstanceTypeDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a listing, got {:?}", answer.body))
        .clone();
    assert_eq!(
        entries.len(),
        1,
        "case {case}: expected the one entry the read named, got {entries:?}"
    );
    roles(&entries[0], &case)
}

/// RULE: a release older than the Graviton line is offered every family of the x86 half of
/// the current fleet and no Graviton family, and a release older than the x86 fleet itself
/// is offered neither half.
#[tokio::test]
async fn a_family_is_offered_from_the_release_its_processor_needs() {
    let emulator = Emulator::new();

    // The sizes each family is published in are read off a current release's listing, so
    // every row is weighed against the service's own answer for that family rather than
    // against a size list of this suite's.
    let newest = published(&emulator, "OpenSearch_2.19").await;
    for (release, offers_x86_fleet, offers_graviton) in RELEASES {
        let listing = published(&emulator, release).await;
        for (families, offered) in [
            (X86_FLEET_FAMILIES.as_slice(), offers_x86_fleet),
            (GRAVITON_FAMILIES.as_slice(), offers_graviton),
            (STORAGE_GENERATION_FAMILIES.as_slice(), offers_graviton),
        ] {
            for named in families {
                let case = format!("{named} on {release}");
                let expected = if offered {
                    sizes_of(&newest, named)
                } else {
                    BTreeSet::new()
                };
                assert!(
                    !offered || expected.len() > 1,
                    "case {case}: the row's premise is that the catalog publishes {named} in \
                     several sizes, but a current release's listing carries {expected:?}"
                );
                assert_eq!(
                    sizes_of(&listing, named),
                    expected,
                    "case {case}: expected the family to be published {}, got a listing of {} \
                     entries",
                    if offered { "whole" } else { "not at all" },
                    listing.len()
                );
            }
        }
    }
}

/// RULE: publication and admission agree — a pairing the listing publishes is one the limits
/// read answers for, including on a release older than the Graviton line.
#[tokio::test]
async fn the_limits_read_answers_for_every_pairing_the_listing_publishes() {
    let emulator = Emulator::new();

    for (release, offers_x86_fleet, offers_graviton) in RELEASES {
        let listing = published(&emulator, release).await;
        for (named, offered) in X86_FLEET_FAMILIES
            .iter()
            .map(|named| (*named, offers_x86_fleet))
            .chain(
                STORAGE_GENERATION_FAMILIES
                    .iter()
                    .map(|named| (*named, offers_graviton)),
            )
        {
            let publishes = sizes_of(&listing, named);
            assert_eq!(
                publishes.is_empty(),
                !offered,
                "case {named} on {release}: expected the release to publish the family {}",
                if offered { "whole" } else { "not at all" }
            );
            let Some(instance_type) = publishes.iter().next() else {
                continue;
            };
            let case = format!("{instance_type} on {release}");
            let answer = describe_limits(&emulator, release, instance_type, "").await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the limits of a published pairing, got {} {:?}",
                answer.status, answer.body
            );
        }
    }
}

/// RULE: the roles an entry reports are the ones the service publishes for THAT family, so
/// the fifth generation of the compute-optimized line carries the dedicated-coordinator role
/// while the previous generation of the same line does not.
#[tokio::test]
async fn the_coordinator_role_is_published_per_family() {
    let emulator = Emulator::new();

    for (instance_type, expected) in ROLE_ROWS {
        let case = format!("{instance_type} on {ROLE_RELEASE}");
        assert_eq!(
            published_roles(&emulator, ROLE_RELEASE, instance_type).await,
            expected,
            "case {case}: expected the roles the catalog publishes for the family"
        );
    }

    // The same answer on a release older than the Graviton line, for the families that
    // release is offered: a release scope decides WHETHER an entry is published and never
    // which roles it reports.
    for (instance_type, expected) in ROLE_ROWS {
        if !X86_FLEET_FAMILIES.contains(&family(instance_type)) && family(instance_type) != "c5" {
            continue;
        }
        let case = format!("{instance_type} on {PRE_GRAVITON_RELEASE}");
        assert_eq!(
            published_roles(&emulator, PRE_GRAVITON_RELEASE, instance_type).await,
            expected,
            "case {case}: expected the published roles to be the family's on every release \
             that offers it"
        );
    }
}

/// RULE, end to end: a coordinator node option is provisioned on exactly the types whose
/// published entry carries the coordinator role — the fifth-generation compute family is one
/// of them, and neither the previous generation of that line nor a size of the fifth above
/// the published ceiling is.
#[tokio::test]
async fn a_coordinator_node_option_follows_the_published_role() {
    let emulator = Emulator::new();

    let rows: [(&str, bool); 4] = [
        ("c5.large.search", true),
        ("c5.9xlarge.search", true),
        ("c5.18xlarge.search", false),
        ("c4.xlarge.search", false),
    ];

    for (index, (instance_type, coordinator_capable)) in rows.into_iter().enumerate() {
        // The row's premise is the service's own published content, not a second copy of it.
        let published = published_roles(&emulator, ROLE_RELEASE, instance_type).await;
        assert_eq!(
            published.contains(&"coordinator".to_owned()),
            coordinator_capable,
            "case {instance_type}: the row's premise is that the coordinator role is {}, but \
             the catalog reports {published:?}",
            if coordinator_capable {
                "published"
            } else {
                "not published"
            }
        );

        let name = format!("coordinator-scope-{index}");
        let case = format!("CreateDomain({name}, a coordinator option on {instance_type})");
        let answer = emulator
            .create(json!({
                "DomainName": name,
                "EngineVersion": ROLE_RELEASE,
                "ClusterConfig": {
                    "InstanceType": "m5.large.search",
                    "InstanceCount": 2,
                    "NodeOptions": [{
                        "NodeType": "coordinator",
                        "NodeConfig": { "Enabled": true, "Type": instance_type, "Count": 2 },
                    }],
                },
            }))
            .await;

        if coordinator_capable {
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the option to be provisioned, got {} {:?}",
                answer.status, answer.body
            );
            // Round trip: the option reads back on the type it was created with.
            let read = emulator.describe(&name).await;
            assert_eq!(
                read.body["DomainStatus"]["ClusterConfig"]["NodeOptions"][0]["NodeConfig"]["Type"],
                json!(instance_type),
                "case {case}: expected the stored cluster to carry the option, got {:?}",
                read.body["DomainStatus"]["ClusterConfig"]
            );
        } else {
            assert_eq!(
                answer.status, 409,
                "case {case}: expected the modelled refusal, got {} {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                error_code(&answer),
                "InvalidTypeException",
                "case {case}: expected the unsupported-type refusal, got {:?}",
                answer.body
            );
            let read = emulator.describe(&name).await;
            assert_eq!(
                read.status, RECORDED_NOT_FOUND_STATUS,
                "case {case}: a refused create stores no domain, got {} {:?}",
                read.status, read.body
            );
        }
    }
}
