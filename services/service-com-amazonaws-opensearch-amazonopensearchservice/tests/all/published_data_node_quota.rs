// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the instance-count range `DescribeInstanceTypeLimits` publishes for
//! each node role of an instance type.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`] and
//! the two readers from [`super::instance_type_limits`]; this suite adds no second copy of
//! either.
//!
//! The rule under test: the instance-count range a role publishes is that ROLE's published
//! per-domain node quota for the instance CLASS asked about — the data role scales to the
//! documented per-domain data-node quota, which the burstable class is capped separately
//! and far lower at, while a master quorum and the warm tier publish their own ranges — so
//! the ceiling is a function of the (instance type, role) pairing rather than one figure for
//! every pairing, and it does not vary with the engine release the pairing is asked about,
//! which decides only whether that pairing is offered at all.
//!
//! The rows therefore span what the rule generalises over: both classes the data ceiling
//! differentiates, every burstable family the service publishes and several of the sizes
//! each is offered in, current and previous generations of the standard class, both engine
//! lines, and each of the three roles the limits map is keyed by.

use serde_json::Value;

use super::domain_lifecycle::Emulator;
use super::instance_type_limits::{describe_limits, limits_by_role};

/// The engine releases the table is asked on: one release of each engine line, both of
/// which offer every pairing named below. Asking the same pairing on both is what holds the
/// published ceiling to the pairing rather than to the release.
const RELEASES: [&str; 2] = ["Elasticsearch_7.10", "OpenSearch_2.19"];

/// The release the OpenSearch-optimized class is asked on, which is the OpenSearch line's:
/// that class arrived with it, so no Elasticsearch release offers it.
const OPENSEARCH_RELEASE: &str = "OpenSearch_2.19";

/// This suite's OWN statement of the documented per-domain data-node quota: a domain runs
/// up to eighty data nodes. Restated here rather than imported from the service, so changing
/// it in the service fails this suite instead of being asserted against itself.
const DATA_NODE_QUOTA: i64 = 80;

/// The same quota for the BURSTABLE class, which the published quota caps separately: a
/// burstable domain runs up to ten data nodes.
const BURSTABLE_DATA_NODE_QUOTA: i64 = 10;

/// The fewest data nodes a domain runs: one node is a whole domain.
const DATA_NODE_FLOOR: i64 = 1;

/// A master quorum's published range: more than one node, and nothing bought above five.
const MASTER_RANGE: (i64, i64) = (2, 5);

/// The warm tier's published range: attached in a pair or more.
const WARM_RANGE: (i64, i64) = (2, 150);

/// The burstable instance types the data-node table is asked about: every burstable family
/// the catalog publishes (`t3`, `t4g` and the previous generation `t2`) at several of the
/// sizes each is offered in, so the ceiling is held to the CLASS rather than to one family
/// or one size. Source for the families and the sizes each publishes:
/// `smithy_query(query="shape",shape="OpenSearchPartitionInstanceType")`.
const BURSTABLE_TYPES: [&str; 8] = [
    "t3.nano.search",
    "t3.small.search",
    "t3.medium.search",
    "t3.xlarge.search",
    "t3.2xlarge.search",
    "t4g.small.search",
    "t4g.medium.search",
    "t2.medium.search",
];

/// The types of every OTHER class, which the quota's own figure applies to: the
/// general-purpose and compute-optimized current generations at their smallest and largest
/// published sizes, a Graviton memory-optimized family, an NVMe-backed one, a
/// storage-optimized one and two previous generations. Same source as above.
const STANDARD_TYPES: [&str; 8] = [
    "m5.large.search",
    "m5.12xlarge.search",
    "c5.large.search",
    "r6g.12xlarge.search",
    "r6gd.large.search",
    "i3.4xlarge.search",
    "m4.large.search",
    "r4.16xlarge.search",
];

/// One OpenSearch-optimized type, which the same figure applies to and which only the
/// OpenSearch line offers.
const OPENSEARCH_OPTIMIZED_TYPE: &str = "or1.medium.search";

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

/// The published range of one role for one pairing, over the wire.
async fn published_range(
    emulator: &Emulator,
    release: &str,
    instance_type: &str,
    role: &str,
) -> (i64, i64) {
    let case = format!("{release} {instance_type} {role}");
    let map = limits_by_role(
        &describe_limits(emulator, release, instance_type, "").await,
        &case,
    );
    counts(&map, role, &case)
}

/// RULE: the data role's ceiling is the per-domain data-node quota published for the
/// instance CLASS — the burstable class's own figure for a burstable type and the quota's
/// figure for every other — at every size of the class and on either engine line.
#[tokio::test]
async fn the_data_ceiling_is_the_classes_published_node_quota() {
    let emulator = Emulator::new();

    // (the instance type, the releases it is asked on, the ceiling its class publishes).
    let rows = BURSTABLE_TYPES
        .iter()
        .map(|instance_type| (*instance_type, &RELEASES[..], BURSTABLE_DATA_NODE_QUOTA))
        .chain(
            STANDARD_TYPES
                .iter()
                .map(|instance_type| (*instance_type, &RELEASES[..], DATA_NODE_QUOTA)),
        )
        .chain(std::iter::once((
            OPENSEARCH_OPTIMIZED_TYPE,
            &[OPENSEARCH_RELEASE][..],
            DATA_NODE_QUOTA,
        )));

    for (instance_type, releases, ceiling) in rows {
        for release in releases {
            let case = format!("{release} {instance_type}");
            let published = published_range(&emulator, release, instance_type, "data").await;
            assert_eq!(
                published,
                (DATA_NODE_FLOOR, ceiling),
                "case {case}: expected the data role's published count range, got {published:?}"
            );
        }
    }
}

/// RULE, the other half: the range belongs to the (instance type, role) pairing, so the two
/// classes publish DIFFERENT data ceilings, the master quorum and the warm tier publish
/// their own ranges whatever the instance type, and no one figure is shared by every
/// pairing.
#[tokio::test]
async fn each_role_and_class_publishes_its_own_range() {
    let emulator = Emulator::new();

    // (case, the instance type, the role, the range the service publishes for it).
    let rows: [(&str, &str, &str, (i64, i64)); 6] = [
        (
            "a burstable type's data tier",
            "t3.medium.search",
            "data",
            (DATA_NODE_FLOOR, BURSTABLE_DATA_NODE_QUOTA),
        ),
        (
            "a standard type's data tier",
            "r6g.12xlarge.search",
            "data",
            (DATA_NODE_FLOOR, DATA_NODE_QUOTA),
        ),
        (
            "a burstable type's master quorum",
            "t3.medium.search",
            "master",
            MASTER_RANGE,
        ),
        (
            "a standard type's master quorum",
            "r6g.12xlarge.search",
            "master",
            MASTER_RANGE,
        ),
        (
            "the warm tier at its smallest size",
            "ultrawarm1.medium.search",
            "ultra_warm",
            WARM_RANGE,
        ),
        (
            "the warm tier at its largest size",
            "ultrawarm1.large.search",
            "ultra_warm",
            WARM_RANGE,
        ),
    ];

    for (case, instance_type, role, expected) in rows {
        let published = published_range(&emulator, OPENSEARCH_RELEASE, instance_type, role).await;
        assert_eq!(
            published, expected,
            "case {case}: expected the role's published count range for {instance_type}, got \
             {published:?}"
        );
    }

    // The two classes are differentiated, and a data tier scales further than the quorum
    // that governs it: both relations are what keeps the ceiling the pairing's own rather
    // than one figure handed to every pairing.
    let (_, burstable_ceiling) =
        published_range(&emulator, OPENSEARCH_RELEASE, "t3.medium.search", "data").await;
    let (_, standard_ceiling) = published_range(
        &emulator,
        OPENSEARCH_RELEASE,
        "r6g.12xlarge.search",
        "data",
    )
    .await;
    assert!(
        burstable_ceiling < standard_ceiling,
        "case the two classes: expected the burstable data ceiling below every other class's, \
         got {burstable_ceiling} and {standard_ceiling}"
    );
    let (_, master_ceiling) =
        published_range(&emulator, OPENSEARCH_RELEASE, "t3.medium.search", "master").await;
    assert!(
        burstable_ceiling > master_ceiling,
        "case a burstable domain: expected more data nodes than master nodes, got \
         {burstable_ceiling} and {master_ceiling}"
    );
}

/// RULE: the published range is reference data — this read reports it and changes nothing —
/// so the same pairing publishes the same range however often it is asked, and asking about
/// another pairing in between moves neither.
#[tokio::test]
async fn the_published_range_is_the_same_on_every_call() {
    let emulator = Emulator::new();

    for instance_type in ["t3.small.search", "m5.large.search"] {
        let case = format!("{OPENSEARCH_RELEASE} {instance_type}");
        let first = limits_by_role(
            &describe_limits(&emulator, OPENSEARCH_RELEASE, instance_type, "").await,
            &case,
        );
        let _ = describe_limits(&emulator, OPENSEARCH_RELEASE, "t4g.medium.search", "").await;
        let again = limits_by_role(
            &describe_limits(&emulator, OPENSEARCH_RELEASE, instance_type, "").await,
            &case,
        );
        assert_eq!(
            first, again,
            "case {case}: expected the same published limits on a second read, got {first:?} and \
             {again:?}"
        );
    }
}
