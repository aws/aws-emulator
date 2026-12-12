// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypeLimits` publishes for the SUBJECT a read names — the hardware
//! itself, or one domain already provisioned on it — driven as real `restJson1` requests
//! through the router, so what is asserted is what a client sees.
//!
//! The rule under test: `DomainName` is "the name of the domain. Only specify if you need
//! the limits for an existing domain", so it picks WHICH SUBJECT the answer is about. A read
//! that names no domain publishes the service's per-domain data-node quota for the hardware
//! CLASS — what a domain of that class may be created with, which the burstable class is
//! capped far lower at — and a read narrowed to a domain the account holds reports the
//! ceiling that provisioned domain is held to, which the quota states separately, and above
//! the new-domain figure, for the burstable class and in one figure for every other class.
//! Everything else in the answer is the HARDWARE's and so the same for either subject: the
//! roles the type serves, its storage types, each role's additional limit, the data-node
//! floor, and the master and warm ranges.
//!
//! The rows span what the rule generalises over: both classes the data ceiling
//! differentiates, several families and sizes inside each, both engine lines, each of the
//! three roles the limits map is keyed by, both subjects, and a domain whose own hardware is
//! not the hardware the read asks about.
//!
//! The modelled surface each assertion is about:
//!
//! ```text
//! smithy_query(query="operation",operation="DescribeInstanceTypeLimits",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
//! smithy_query(query="shape",shape="Limits,InstanceLimits,InstanceCountLimits,OpenSearchPartitionInstanceType",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
//! ```

use serde_json::{json, Value};

use super::domain_lifecycle::Emulator;
use super::instance_type_limits::{describe_limits, limits_by_role};

/// The releases every pairing is asked on: one release of each engine line, both of which
/// offer every family named below. Asking the same pairing on both is what holds each
/// published figure to the (class, subject) pairing rather than to the release, which decides
/// only whether the hardware is offered at all.
const RELEASES: [&str; 2] = ["Elasticsearch_7.10", "OpenSearch_2.11"];

/// The release the OpenSearch-optimized class and the warm tier are asked on.
const OPENSEARCH_RELEASE: &str = "OpenSearch_2.11";

/// This suite's OWN statement of the per-domain data-node quota, restated here rather than
/// imported from the service so that changing the service's figure fails this suite instead
/// of being asserted against itself: a domain runs up to eighty data nodes, whether it is
/// being created or already provisioned.
const DATA_NODE_QUOTA: i64 = 80;

/// The same quota for the BURSTABLE class as the service publishes it for a domain that
/// would be CREATED on that hardware: ten data nodes.
const BURSTABLE_NEW_DOMAIN_QUOTA: i64 = 10;

/// The same quota for a domain ALREADY PROVISIONED on burstable hardware: twenty data nodes.
const BURSTABLE_PROVISIONED_QUOTA: i64 = 20;

/// The fewest data nodes a domain runs: one node is a whole domain, for either subject.
const DATA_NODE_FLOOR: i64 = 1;

/// A master quorum's published range, which is the ROLE's and the same for either subject.
const MASTER_RANGE: (i64, i64) = (2, 5);

/// The warm tier's published range, likewise.
const WARM_RANGE: (i64, i64) = (2, 150);

/// The burstable instance types the table asks about: every burstable family the catalog
/// publishes (`t3`, `t4g` and the previous generation `t2`) at several of the sizes each is
/// offered in, so neither published figure is one family's or one size's. Source for the
/// families and sizes: `smithy_query(query="shape",shape="OpenSearchPartitionInstanceType")`.
const BURSTABLE_TYPES: [&str; 5] = [
    "t3.nano.search",
    "t3.small.search",
    "t3.2xlarge.search",
    "t4g.medium.search",
    "t2.medium.search",
];

/// The types of every OTHER class, which the quota's single figure applies to: a
/// general-purpose and a Graviton memory-optimized current generation, an NVMe-backed
/// storage-optimized family and a previous generation. Same source as above.
const STANDARD_TYPES: [&str; 4] = [
    "m5.large.search",
    "r6g.12xlarge.search",
    "i3.4xlarge.search",
    "m4.large.search",
];

/// One OpenSearch-optimized type, offered by the OpenSearch line alone.
const OPENSEARCH_OPTIMIZED_TYPE: &str = "or1.medium.search";

/// The role an instance holding the domain's data takes, as `LimitsByRole`'s own
/// documentation keys the map.
const ROLE_DATA: &str = "data";

/// The cluster's dedicated master, from the same documentation.
const ROLE_MASTER: &str = "master";

/// A node of the warm tier, from the same documentation.
const ROLE_ULTRA_WARM: &str = "ultra_warm";

/// A domain this suite provisions on BURSTABLE hardware, to narrow a read to.
const BURSTABLE_DOMAIN: &str = "provisioned-burstable";

/// A domain provisioned on hardware of another class, so a narrowed read is shown to be
/// about the type the REQUEST names and not about the domain's own.
const STANDARD_DOMAIN: &str = "provisioned-standard";

/// One role's published instance-count range, read off the answer.
fn counts(map: &Value, role: &str, case: &str) -> (i64, i64) {
    let published = &map[role]["InstanceLimits"]["InstanceCountLimits"];
    let minimum = published["MinimumInstanceCount"]
        .as_i64()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a MinimumInstanceCount for {role}, got {published:?}")
        });
    let maximum = published["MaximumInstanceCount"]
        .as_i64()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a MaximumInstanceCount for {role}, got {published:?}")
        });
    (minimum, maximum)
}

/// The whole `LimitsByRole` map of one read: `domain` empty for the published read, and a
/// domain name for the read narrowed to it.
async fn limits(emulator: &Emulator, release: &str, instance_type: &str, domain: &str) -> Value {
    let query = if domain.is_empty() {
        String::new()
    } else {
        format!("domainName={domain}")
    };
    let case = format!("{release} {instance_type} domain={domain:?}");
    limits_by_role(
        &describe_limits(emulator, release, instance_type, &query).await,
        &case,
    )
}

/// An emulator holding the two domains every narrowed read below names.
async fn emulator_with_domains() -> Emulator {
    let emulator = Emulator::new();
    for (name, instance_type, volume) in [
        (BURSTABLE_DOMAIN, "t3.small.search", 10),
        (STANDARD_DOMAIN, "m5.large.search", 20),
    ] {
        let created = emulator
            .create(json!({
                "DomainName": name,
                "EngineVersion": OPENSEARCH_RELEASE,
                "ClusterConfig": { "InstanceType": instance_type, "InstanceCount": 1 },
                "EBSOptions": {
                    "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": volume,
                },
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case create {name}: expected HTTP 200, got {} {:?}",
            created.status, created.body
        );
    }
    emulator
}

/// RULE: the data role's ceiling is the per-domain data-node quota published for the
/// instance CLASS and the SUBJECT the read names — the burstable class's new-domain figure
/// for a published read and its provisioned-domain figure for a read narrowed to a domain,
/// the one quota figure for every other class — at every size of each class and on either
/// engine line, while the floor is one node throughout.
#[tokio::test]
async fn the_data_ceiling_is_the_quota_published_for_the_subject() {
    let emulator = emulator_with_domains().await;

    // (the instance type, the releases it is asked on, the published ceiling, the ceiling a
    // domain already provisioned on that class is held to).
    let rows = BURSTABLE_TYPES
        .iter()
        .map(|instance_type| {
            (
                *instance_type,
                &RELEASES[..],
                BURSTABLE_NEW_DOMAIN_QUOTA,
                BURSTABLE_PROVISIONED_QUOTA,
            )
        })
        .chain(STANDARD_TYPES.iter().map(|instance_type| {
            (
                *instance_type,
                &RELEASES[..],
                DATA_NODE_QUOTA,
                DATA_NODE_QUOTA,
            )
        }))
        .chain(std::iter::once((
            OPENSEARCH_OPTIMIZED_TYPE,
            &[OPENSEARCH_RELEASE][..],
            DATA_NODE_QUOTA,
            DATA_NODE_QUOTA,
        )));

    for (instance_type, releases, published_ceiling, provisioned_ceiling) in rows {
        for release in releases {
            let case = format!("{release} {instance_type}");
            let published = counts(
                &limits(&emulator, release, instance_type, "").await,
                ROLE_DATA,
                &case,
            );
            assert_eq!(
                published,
                (DATA_NODE_FLOOR, published_ceiling),
                "case {case}: expected the quota published for the class, got {published:?}"
            );

            // Either held domain is a subject of the same kind: the quota is the service's
            // for a provisioned domain, not that domain's own hardware's.
            for domain in [BURSTABLE_DOMAIN, STANDARD_DOMAIN] {
                let case = format!("{case} narrowed to {domain}");
                let narrowed = counts(
                    &limits(&emulator, release, instance_type, domain).await,
                    ROLE_DATA,
                    &case,
                );
                assert_eq!(
                    narrowed,
                    (DATA_NODE_FLOOR, provisioned_ceiling),
                    "case {case}: expected the quota published for a provisioned domain, got \
                     {narrowed:?}"
                );
            }
        }
    }
}

/// RULE, the other half: the data ceiling is the ONLY figure the subject moves. Every other
/// published member of the answer — the role keys, the storage types, each role's additional
/// limit, the data-node floor and the master and warm ranges — belongs to the hardware, so
/// the two answers are otherwise identical.
#[tokio::test]
async fn only_the_data_ceiling_differs_between_the_two_subjects() {
    let emulator = emulator_with_domains().await;

    for instance_type in [
        "t3.small.search",
        "t4g.medium.search",
        "m5.large.search",
        "ultrawarm1.medium.search",
    ] {
        let case = format!("{OPENSEARCH_RELEASE} {instance_type}");
        let published = limits(&emulator, OPENSEARCH_RELEASE, instance_type, "").await;
        let narrowed =
            limits(&emulator, OPENSEARCH_RELEASE, instance_type, BURSTABLE_DOMAIN).await;

        // The one member the subject decides, lifted out of the narrowed answer and written
        // over the published one: everything else has to agree exactly.
        let mut rewritten = published.clone();
        if let Some(ceiling) = narrowed
            .pointer(&format!(
                "/{ROLE_DATA}/InstanceLimits/InstanceCountLimits/MaximumInstanceCount"
            ))
            .cloned()
        {
            rewritten[ROLE_DATA]["InstanceLimits"]["InstanceCountLimits"]
                ["MaximumInstanceCount"] = ceiling;
        }
        assert_eq!(
            rewritten, narrowed,
            "case {case}: expected the two subjects to differ in the data ceiling alone, got \
             {published:?} and {narrowed:?}"
        );

        // The ranges of the roles the type serves are the role's own under either subject.
        for (role, range) in [(ROLE_MASTER, MASTER_RANGE), (ROLE_ULTRA_WARM, WARM_RANGE)] {
            if published[role].is_null() {
                continue;
            }
            for (subject, map) in [("published", &published), ("narrowed", &narrowed)] {
                let case = format!("{case} {role} {subject}");
                let reported = counts(map, role, &case);
                assert_eq!(
                    reported, range,
                    "case {case}: expected the role's own published range, got {reported:?}"
                );
            }
        }
    }
}

/// RULE: both answers are reference data — this read reports them and changes nothing — so
/// each subject publishes the same figures however often it is asked, and asking about the
/// other subject in between moves neither.
#[tokio::test]
async fn each_subject_publishes_the_same_figures_on_every_call() {
    let emulator = emulator_with_domains().await;

    for instance_type in ["t3.small.search", "m5.large.search"] {
        let case = format!("{OPENSEARCH_RELEASE} {instance_type}");
        let published = limits(&emulator, OPENSEARCH_RELEASE, instance_type, "").await;
        let narrowed =
            limits(&emulator, OPENSEARCH_RELEASE, instance_type, STANDARD_DOMAIN).await;

        let published_again = limits(&emulator, OPENSEARCH_RELEASE, instance_type, "").await;
        let narrowed_again =
            limits(&emulator, OPENSEARCH_RELEASE, instance_type, STANDARD_DOMAIN).await;
        assert_eq!(
            published, published_again,
            "case {case}: expected the published read to answer the same twice, got \
             {published:?} and {published_again:?}"
        );
        assert_eq!(
            narrowed, narrowed_again,
            "case {case}: expected the narrowed read to answer the same twice, got \
             {narrowed:?} and {narrowed_again:?}"
        );
    }
}
