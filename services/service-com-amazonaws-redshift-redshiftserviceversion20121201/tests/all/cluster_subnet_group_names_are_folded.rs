// SPDX-License-Identifier: CC0-1.0

//! A cluster subnet group's NAME is a lower-case identifier, end to end over the
//! awsQuery wire.
//!
//! The RULE every case here asserts: Amazon Redshift holds a
//! `ClusterSubnetGroupName` in its lower-cased form — "The name for the subnet
//! group. Amazon Redshift stores the value as a lowercase string"
//! (`smithy_query(query="doc", shape="CreateClusterSubnetGroupMessage",
//! member="ClusterSubnetGroupName")`) — so whatever case a request spells,
//!
//! * the create reports the folded name, and so does every later read of the
//!   group (`DescribeClusterSubnetGroups`, `ModifyClusterSubnetGroup`, and the
//!   `Cluster$ClusterSubnetGroupName` of a cluster launched into it);
//! * every spelling of that name addresses the one group — a second create under
//!   another case is the group's own already-exists fault, and a delete under
//!   another case removes it;
//! * the `ClusterSubnetGroupNotFoundFault` a name that names no group earns
//!   quotes that same folded identifier, which is the one a later call would
//!   address the group by.
//!
//! The rows differ along what the rule generalises over: the case form the create
//! spelled the name in (capitalised, upper, mixed with digits, already folded) and
//! the case forms a later call addresses it by. EC2 is mounted beside Amazon
//! Redshift on ONE engine (the shared harness), so a subnet exists here only
//! because EC2 answered for it.

use crate::cluster_lifecycle::{all_text, Answer, Emulator};
use crate::cluster_subnet_group_network::{
    assert_refused, call, describe_group, modify_group,
};

/// `CreateClusterSubnetGroup` over `subnet_ids`, under the name as spelled.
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
    call(emulator, "CreateClusterSubnetGroup", &params).await
}

/// One name, in the case form a create spelled it and the forms later calls
/// address it by.
struct NameCase {
    case: &'static str,
    /// The name the create carries.
    requested: &'static str,
    /// Spellings of that same name later calls use, each of which names THIS
    /// group.
    spellings: &'static [&'static str],
}

/// The table the rule is asserted over: the rows differ in the case form the
/// create spelled the name in, and each names the spellings a later call may use.
const NAME_CASES: &[NameCase] = &[
    NameCase {
        case: "a capitalised name",
        requested: "Folded-Subnets",
        spellings: &["Folded-Subnets", "folded-subnets", "FOLDED-SUBNETS"],
    },
    NameCase {
        case: "an upper-case name",
        requested: "UPPER-SUBNETS",
        spellings: &["UPPER-SUBNETS", "upper-subnets", "Upper-Subnets"],
    },
    NameCase {
        case: "a mixed-case name carrying digits",
        requested: "Group2Subnets3Here",
        spellings: &[
            "Group2Subnets3Here",
            "group2subnets3here",
            "GROUP2SUBNETS3HERE",
        ],
    },
    NameCase {
        case: "a name already in lower case",
        requested: "plain-subnets",
        spellings: &["plain-subnets", "PLAIN-SUBNETS", "Plain-Subnets"],
    },
];

#[tokio::test]
async fn a_subnet_group_is_stored_and_reported_under_the_folded_name() {
    let emulator = Emulator::new();

    for row in NAME_CASES {
        let case = row.case;
        let folded = row.requested.to_ascii_lowercase();
        let subnet_ids = emulator.subnet_ids(case, 1).await;
        let created = create_group(&emulator, row.requested, &subnet_ids).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200, got {} with body {}",
            created.status, created.body
        );
        // The create's own answer already reports the folded name.
        assert_eq!(
            created.text("ClusterSubnetGroupName").as_deref(),
            Some(folded.as_str()),
            "case {case}: expected the create to report the folded name {folded:?}, got {:?}",
            created.text("ClusterSubnetGroupName")
        );

        // ...and so does every read, however the read spells the name it asks
        // about.
        for spelling in row.spellings {
            let described = describe_group(&emulator, spelling).await;
            assert_eq!(
                described.status, 200,
                "case {case}, read as {spelling:?}: expected the group to resolve, got {} \
                 with body {}",
                described.status, described.body
            );
            assert_eq!(
                all_text(&described.body, "ClusterSubnetGroupName"),
                vec![folded.clone()],
                "case {case}, read as {spelling:?}: expected exactly the group under its folded \
                 name {folded:?}, got body {}",
                described.body
            );
        }

        // A modify addressed by another case reaches the same group and reports
        // the same folded name.
        let modified = modify_group(
            &emulator,
            row.spellings[row.spellings.len() - 1],
            Some("the group under test, modified"),
            &subnet_ids,
        )
        .await;
        assert_eq!(
            modified.status, 200,
            "case {case}: expected the modify to be served, got {} with body {}",
            modified.status, modified.body
        );
        assert_eq!(
            modified.text("ClusterSubnetGroupName").as_deref(),
            Some(folded.as_str()),
            "case {case}: expected the modify to report the folded name {folded:?}, got {:?}",
            modified.text("ClusterSubnetGroupName")
        );

        // The same rule decides IDENTITY: a second create spelling the name in
        // another case asks for the group that already exists.
        let repeat = create_group(
            &emulator,
            &row.requested.to_ascii_uppercase(),
            &subnet_ids,
        )
        .await;
        assert_refused(case, &repeat, 400, "ClusterSubnetGroupAlreadyExists");
    }
}

#[tokio::test]
async fn a_cluster_reports_the_folded_name_of_the_group_it_was_launched_into() {
    let emulator = Emulator::new();
    let subnet_ids = emulator.subnet_ids("the cluster's network", 2).await;
    let created = create_group(&emulator, "Launched-Into-Subnets", &subnet_ids).await;
    assert_eq!(
        created.status, 200,
        "case seed the group: expected 200, got {} with body {}",
        created.status, created.body
    );

    // The cluster names the group in a case of its own; the cluster reports the
    // group's stored identifier, which is the folded one.
    let cluster = emulator
        .call(
            "CreateCluster",
            &[
                ("ClusterIdentifier", "folded-group-user"),
                ("NodeType", "ra3.xlplus"),
                ("MasterUsername", "admin"),
                ("MasterUserPassword", "Probe-Passw0rd"),
                ("ClusterSubnetGroupName", "LAUNCHED-INTO-SUBNETS"),
            ],
        )
        .await;
    assert_eq!(
        cluster.status, 200,
        "case launch a cluster into the group: expected 200, got {} with body {}",
        cluster.status, cluster.body
    );
    assert_eq!(
        cluster.text("ClusterSubnetGroupName").as_deref(),
        Some("launched-into-subnets"),
        "case launch a cluster into the group: expected the group's folded name, got {:?}",
        cluster.text("ClusterSubnetGroupName")
    );
}

#[tokio::test]
async fn a_deleted_group_is_reported_absent_under_the_folded_name() {
    let emulator = Emulator::new();

    for row in NAME_CASES {
        let case = row.case;
        let folded = row.requested.to_ascii_lowercase();
        let subnet_ids = emulator.subnet_ids(case, 1).await;
        let created = create_group(&emulator, row.requested, &subnet_ids).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200, got {} with body {}",
            created.status, created.body
        );

        // A delete addressed by another case removes the one group the name
        // addresses.
        let deleted = call(
            &emulator,
            "DeleteClusterSubnetGroup",
            &[(
                "ClusterSubnetGroupName".to_string(),
                row.requested.to_ascii_uppercase(),
            )],
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {case}: expected the delete to be served, got {} with body {}",
            deleted.status, deleted.body
        );

        // The refusal a later read earns quotes the identifier the lookup was
        // made with — the folded name, whatever case the read spelled. The
        // sentence is written out here rather than computed from the code under
        // test; its one variable part is that identifier.
        let expected = format!("Cluster Subnet group '{folded}' not found.");
        for spelling in row.spellings {
            let described = describe_group(&emulator, spelling).await;
            let read_case = format!("{case}, read back as {spelling:?}");
            assert_refused(&read_case, &described, 400, "ClusterSubnetGroupNotFoundFault");
            assert_eq!(
                described.text("Message").as_deref(),
                Some(expected.as_str()),
                "case {read_case}: expected the refusal {expected:?}, got {:?}",
                described.text("Message")
            );
        }
    }
}
