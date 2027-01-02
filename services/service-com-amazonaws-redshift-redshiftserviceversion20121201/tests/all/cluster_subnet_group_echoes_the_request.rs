// SPDX-License-Identifier: CC0-1.0

//! What a cluster subnet group create ECHOES is what the request carried: when a `SubnetIds`
//! entry names no subnet of the account, the identifiers the refusal lists.
//!
//! The RULE: **an unusable `SubnetIds` entry is named back verbatim** — the refusal's variable
//! part is the identifiers the request listed, character for character, so the caller is told
//! which template value is at fault. (The group's NAME is not echoed: Amazon Redshift "stores
//! the value as a lowercase string", which is the rule the sibling suite
//! `cluster_subnet_group_names_are_folded` asserts.)
//!
//! The rows differ along what the rule generalises over: the FORM of the offending identifier
//! (all zeros, hex digits, the short eight-character form) and how many of them a request
//! names.
//!
//! EC2 is mounted beside Amazon Redshift on ONE engine (the shared harness), so a subnet
//! exists here only because EC2 answered for it.

use crate::cluster_lifecycle::{Answer, Emulator};

/// `CreateClusterSubnetGroup` over `subnet_ids`, under `name`.
async fn create_group(emulator: &Emulator, name: &str, subnet_ids: &[String]) -> Answer {
    let mut params: Vec<(String, String)> = vec![
        ("ClusterSubnetGroupName".to_string(), name.to_string()),
        ("Description".to_string(), "the group under test".to_string()),
    ];
    for (index, subnet_id) in subnet_ids.iter().enumerate() {
        params.push((
            format!("SubnetIds.SubnetIdentifier.{}", index + 1),
            subnet_id.clone(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("CreateClusterSubnetGroup", &borrowed).await
}

/// The fixed text of the refusal a `SubnetIds` list naming subnets the account does not have
/// earns, written out here rather than computed from the code under test. The one variable
/// part is the identifiers, comma-joined, exactly as the request spelled them.
fn invalid_subnets_refusal(requested: &[&str]) -> String {
    format!(
        "Some input subnets in :[{}] are invalid.",
        requested.join(",")
    )
}

/// The table the echo rule is asserted over: identifiers of the `subnet-` form EC2 mints no
/// subnet for, differing in the FORM of the identifier and in how many a request names.
///
/// The all-zero row matters on its own: a request may name an identifier whose digits happen
/// to read like other values this emulator carries, and the refusal still names the string the
/// request carried and nothing else.
const UNUSABLE_SUBNET_CASES: &[(&str, &[&str])] = &[
    ("one identifier of all zeros", &["subnet-0000000000000000"]),
    (
        "one identifier of hexadecimal digits",
        &["subnet-0a1b2c3d4e5f60718"],
    ),
    ("one identifier in the short form", &["subnet-0abc1234"]),
    (
        "two identifiers, both unusable",
        &["subnet-0000000000000000", "subnet-0ffffffffffffffff"],
    ),
];

#[tokio::test]
async fn an_unusable_subnet_is_named_back_exactly_as_the_request_spelled_it() {
    let emulator = Emulator::new();

    for (case, requested) in UNUSABLE_SUBNET_CASES {
        let subnet_ids: Vec<String> = requested.iter().map(|id| (*id).to_string()).collect();
        let refused = create_group(&emulator, "group-over-absent-subnets", &subnet_ids).await;
        assert_eq!(
            (refused.status, refused.error_code().as_deref()),
            (400, Some("InvalidParameterValue")),
            "case {case}: expected the create to be refused, got {} with body {}",
            refused.status,
            refused.body
        );
        let expected = invalid_subnets_refusal(requested);
        assert_eq!(
            refused.text("Message").as_deref(),
            Some(expected.as_str()),
            "case {case}: expected the refusal {expected:?}, got {:?}",
            refused.text("Message")
        );

        // Nothing was stored: the refusal is a refusal, not a create reported as one.
        let described = emulator
            .call(
                "DescribeClusterSubnetGroups",
                &[("ClusterSubnetGroupName", "group-over-absent-subnets")],
            )
            .await;
        assert_eq!(
            (described.status, described.error_code().as_deref()),
            (400, Some("ClusterSubnetGroupNotFoundFault")),
            "case {case}: expected no group to have been stored, got {} with body {}",
            described.status,
            described.body
        );
    }
}
