// SPDX-License-Identifier: CC0-1.0

//! The CLEARING PROTOCOL of a group's placement, which is how an update takes a group OUT of the
//! placement group it launches into.
//!
//! RULE: `UpdateAutoScalingGroup$PlacementGroup` names "an existing placement group into which to
//! launch your instances", and the member carries a clearing value of its own — "to remove a
//! placement group setting, pass an empty string for placement-group" — so a request naming the
//! empty string leaves the group launching into NO placement group, while a request naming another
//! group moves it into that one and a request naming none at all leaves the placement it has.
//!
//! Why a client cares: a caller that takes a group out of its placement group — a deployment that
//! drops the setting, an operator moving a fleet off dedicated hardware — has no other call to make
//! it with. A group that kept a placement the client removed goes on launching every new instance
//! into the group it was removed from, which is exactly what such a change exists to stop.
//!
//! The rows differ along what the rule generalises over: what the request states for the member
//! (the empty string, another group's name, nothing at all) and what the group was launching into
//! before it.

use crate::support::{
    borrowed, create_launch_template, element_or_absent, emulator, p, query, seed_subnets,
    SeededSubnet,
};

/// The placement-group strategy the groups here are created with: "`cluster` — a cluster placement
/// group is a logical grouping of instances within a single Availability Zone"
/// (`CreatePlacementGroupRequest$Strategy`).
const CLUSTER: &str = "cluster";

/// The launch template the group launches from.
const TEMPLATE: &str = "lt-placement-clearing";

/// One row: what the update states for `PlacementGroup`, and the placement the group must report
/// afterwards — `None` where it must report none at all.
struct Row {
    case: &'static str,
    group: &'static str,
    /// The placement the group is created with.
    created_with: Option<&'static str>,
    /// What the update states for the member, or `None` where it states the member not at all.
    updated_with: Option<&'static str>,
    expected: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the empty string, which removes the placement",
        group: "placement-cleared",
        created_with: Some("pg-one"),
        updated_with: Some(""),
        expected: None,
    },
    Row {
        case: "another group's name, which moves the placement",
        group: "placement-moved",
        created_with: Some("pg-one"),
        updated_with: Some("pg-two"),
        expected: Some("pg-two"),
    },
    Row {
        case: "no member at all, which leaves the placement alone",
        group: "placement-kept",
        created_with: Some("pg-one"),
        updated_with: None,
        expected: Some("pg-one"),
    },
    Row {
        case: "the empty string on a group that is placed in none",
        group: "placement-none",
        created_with: None,
        updated_with: Some(""),
        expected: None,
    },
];

#[tokio::test]
async fn the_empty_string_removes_a_groups_placement() {
    let (router, engine) = emulator();
    let subnet: SeededSubnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .clone();
    create_launch_template(&router, TEMPLATE).await;
    for name in ["pg-one", "pg-two"] {
        let (code, body) = crate::support::ec2_query(
            &router,
            "CreatePlacementGroup",
            &[p("GroupName", name), p("Strategy", CLUSTER)],
        )
        .await;
        assert_eq!(
            code, 200,
            "expected Amazon EC2 to create the placement group {name}, got {code} {body}"
        );
    }
    for row in ROWS {
        let case = row.case;
        let mut created = vec![
            p("AutoScalingGroupName", row.group),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("DesiredCapacity", "0"),
            p("VPCZoneIdentifier", subnet.id.clone()),
            p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        ];
        if let Some(placement) = row.created_with {
            created.push(p("PlacementGroup", placement));
        }
        let (code, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&created)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the group to be created, got {code} {body}"
        );

        let mut updated = vec![p("AutoScalingGroupName", row.group)];
        if let Some(placement) = row.updated_with {
            updated.push(p("PlacementGroup", placement));
        }
        let (code, body) = query(&router, "UpdateAutoScalingGroup", &borrowed(&updated)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the update to be accepted, got {code} {body}"
        );

        let (code, described) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", row.group)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the group to be described, got {code} {described}"
        );
        let reported = element_or_absent(&described, "PlacementGroup");
        assert_eq!(
            reported, row.expected,
            "case {case:?}: expected the group to report the placement {:?}, got {reported:?} in \
             {described}",
            row.expected
        );
    }
}
