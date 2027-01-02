// SPDX-License-Identifier: CC0-1.0

//! The PLACEMENT GROUP a stack declares, read back through AMAZON EC2's own wire.
//!
//! RULE: a stack that reports `CREATE_COMPLETE` has created each declared resource in the
//! service that OWNS it, so the identifier it publishes for one is an identifier that service
//! answers a read for, carrying the configuration the template declared — and the stack's
//! deletion is what takes it away again.
//!
//! Amazon EC2 is the owning service here: "Ref returns the name of the placement group", which
//! is the name CloudFormation generated for the resource, so `DescribePlacementGroups` under
//! that name is what says whether the group a completed stack claims really exists. A name no
//! placement group answers to is refused with [`INVALID_PLACEMENT_GROUP_UNKNOWN`], which is also
//! what a deleted one is refused with — the other side of the same rule. Why a client cares: a
//! group CloudFormation reports as created but EC2 denies holding cannot be described, attached
//! to an Auto Scaling group or cleaned up, and every instance placed "in" it lands in no group
//! at all.
//!
//! The rows differ along what the rule generalises over: the strategy the group is organised by
//! (each of the three a template may declare), the strategy-scoped property that goes with it (a
//! partition count, a spread level, neither), the template spelling (JSON, YAML) and whether the
//! declaration carries tags of its own.

use service_com_amazonaws_ec2_amazonec2::state::INVALID_PLACEMENT_GROUP_UNKNOWN;
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, deploy, ec2, member, router, wait_for_the_transition, xml_text,
};

/// The tag value a described EC2 resource carries under `key`, read off the `tagSet` the answer
/// reports — the ONE reading of an EC2 tag set in this crate's suites.
use crate::harness::ec2_tag_value as tag_value;

/// One deployment of a placement group: the template, and what Amazon EC2 must report for the
/// group it declares.
struct PlacementGroupCase {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The logical id the template gives the group.
    logical_id: &'static str,
    /// `Strategy`, and the strategy-scoped members the declaration states, as
    /// `(element of the reported group, value)`.
    strategy: &'static str,
    scoped: &'static [(&'static str, &'static str)],
    /// The tag the declaration asks for, where it asks for one.
    declared_tag: Option<(&'static str, &'static str)>,
}

const PLACEMENT_GROUP_CASES: &[PlacementGroupCase] = &[
    PlacementGroupCase {
        case: "a cluster group declared in JSON",
        stack: "placement-cluster",
        template: r#"{
          "Resources": {
            "Cluster": {
              "Type": "AWS::EC2::PlacementGroup",
              "Properties": { "Strategy": "cluster" }
            }
          }
        }"#,
        logical_id: "Cluster",
        strategy: "cluster",
        scoped: &[],
        declared_tag: None,
    },
    PlacementGroupCase {
        case: "a spread group with a level and a tag, declared in YAML",
        stack: "placement-spread",
        template: "Resources:\n  \
                   Spread:\n    \
                   Type: AWS::EC2::PlacementGroup\n    \
                   Properties:\n      \
                   Strategy: spread\n      \
                   SpreadLevel: rack\n      \
                   Tags:\n        \
                   - Key: team\n          \
                   Value: core\n",
        logical_id: "Spread",
        strategy: "spread",
        scoped: &[("spreadLevel", "rack")],
        declared_tag: Some(("team", "core")),
    },
    PlacementGroupCase {
        case: "a partition group with a count",
        stack: "placement-partition",
        template: r#"{
          "Resources": {
            "Partitioned": {
              "Type": "AWS::EC2::PlacementGroup",
              "Properties": { "Strategy": "partition", "PartitionCount": 3 }
            }
          }
        }"#,
        logical_id: "Partitioned",
        strategy: "partition",
        scoped: &[("partitionCount", "3")],
        declared_tag: None,
    },
];

/// The `PhysicalResourceId` the stack reports for one of its resources, which for this type is
/// the name the group was created under.
async fn physical_id(router: &MultiServiceRouter, stack: &str, logical_id: &str) -> String {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResources({stack}, {logical_id}) must answer 200, got {status} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

#[tokio::test]
async fn the_placement_group_a_stack_declares_is_created_in_ec2() {
    for row in PLACEMENT_GROUP_CASES {
        let case = row.case;
        let router = router();
        deploy(&router, row.stack, row.template).await;

        let group_name = physical_id(&router, row.stack, row.logical_id).await;
        assert!(
            group_name.starts_with(&format!("{}-{}-", row.stack, row.logical_id)),
            "case {case:?}: expected the generated <stack>-<logical id>-<suffix> name, got \
             {group_name:?}"
        );

        // Amazon EC2 holds that group, under the name the stack published, with the strategy the
        // template declared and in the state a group that exists is in.
        let (status, described) = ec2(
            &router,
            "DescribePlacementGroups",
            &[("GroupName.1", &group_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: EC2 must report the placement group {group_name:?} the stack \
             created, got {status} {described}"
        );
        assert_eq!(
            xml_text(&described, "groupName").as_deref(),
            Some(group_name.as_str()),
            "case {case:?}: expected the read to report that group, got {described}"
        );
        assert_eq!(
            xml_text(&described, "strategy").as_deref(),
            Some(row.strategy),
            "case {case:?}: expected the declared strategy, got {described}"
        );
        assert_eq!(
            xml_text(&described, "state").as_deref(),
            Some("available"),
            "case {case:?}: expected the group to be available, got {described}"
        );
        for (element, value) in row.scoped {
            assert_eq!(
                xml_text(&described, element).as_deref(),
                Some(*value),
                "case {case:?}: expected {element}={value} on the reported group, got {described}"
            );
        }
        // The id and the ARN only Amazon EC2 can mint reached the stack, which only a real
        // create could carry.
        let published = xml_text(&described, "groupId").unwrap_or_default();
        assert!(
            published.starts_with("pg-"),
            "case {case:?}: expected EC2 to have minted a pg- id for the group, got \
             {published:?}"
        );
        // The provenance CloudFormation records on every resource it creates reached EC2 too,
        // beside the tags the declaration asked for.
        assert_eq!(
            tag_value(&described, "aws:cloudformation:logical-id"),
            Some(row.logical_id.to_string()),
            "case {case:?}: expected the group to carry the stack's logical-id tag, got \
             {described}"
        );
        assert_eq!(
            tag_value(&described, "aws:cloudformation:stack-name"),
            Some(row.stack.to_string()),
            "case {case:?}: expected the group to carry the stack-name tag, got {described}"
        );
        if let Some((key, value)) = row.declared_tag {
            assert_eq!(
                tag_value(&described, key),
                Some(value.to_string()),
                "case {case:?}: expected the declared tag {key}={value}, got {described}"
            );
        }

        // ...and deleting the stack takes the group away in EC2, which is what the stack having
        // created it means: a name no placement group answers to is refused.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} {body}"
        );
        wait_for_the_transition().await;
        let (status, refused) = ec2(
            &router,
            "DescribePlacementGroups",
            &[("GroupName.1", &group_name)],
        )
        .await;
        assert_eq!(
            (status, xml_text(&refused, "Code")),
            (400, Some(INVALID_PLACEMENT_GROUP_UNKNOWN.to_string())),
            "case {case:?}: expected EC2 to refuse the deleted group {group_name:?}, got \
             {status} {refused}"
        );
    }
}
