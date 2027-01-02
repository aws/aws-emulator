// SPDX-License-Identifier: CC0-1.0

//! A Classic Load Balancer a group is attached to is ONE association, reported by the modern
//! read of a group's attachments as well as by the legacy one.
//!
//! THE RULE UNDER TEST: Amazon EC2 Auto Scaling holds every load balancer of a group under one
//! surface — "use the `DescribeTrafficSources` API to return details about the state of the
//! attachments between traffic sources and your Auto Scaling group"
//! (`smithy_query(query="doc",shape="AttachTrafficSources")`) — so a Classic Load Balancer
//! associated with a group, whichever member the client wrote it in (`LoadBalancerNames` on
//! the group's own create, `AttachLoadBalancers`, or an `elb` traffic source), is reported by
//! `DescribeTrafficSources` as ONE entry carrying `Identifier` = the load balancer's name
//! ("for Classic Load Balancers, this will be the name of the Classic Load Balancer in this
//! account and Region", `TrafficSourceIdentifier$Identifier`) and `Type` = `elb` ("`elb` if
//! `Identifier` is the name of a Classic Load Balancer", `TrafficSourceIdentifier$Type`),
//! whose `State` is one the model publishes for an attachment. The `TrafficSourceType` filter
//! SELECTS among what the group holds and changes nothing else about the answer.
//!
//! The rows span what the rule generalises over: WHERE the association was stated (the create,
//! a later attach of the legacy member, an `elb` traffic source, the same balancer in two of
//! them), HOW MANY the group holds, whether a target group of the other kind is held beside
//! them, and which type the read selects (none, `elb`, `elbv2`, and a kind the group holds
//! none of).
//!
//! Auto Scaling, Amazon EC2, Elastic Load Balancing (Classic) and Elastic Load Balancing v2
//! are mounted on ONE engine and driven over their own wires, so every load balancer and
//! target group a row names is one the owning service really holds.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_classic_load_balancer, create_launch_template, create_target_group,
    emulator_with_classic_elb, p, query, seed_subnets, tag_value, tag_values, vpc_of, REGION,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-elb-traffic-source";

/// The Availability Zone every group here places instances in, and every load balancer here is
/// enabled for.
const ZONE: &str = "us-west-2a";

/// The Classic Load Balancers the account holds, created once per emulator.
const HELD: [&str; 3] = ["clb-ts-one", "clb-ts-two", "clb-ts-three"];

/// The port the target group of the mixed row listens on.
const TARGET_GROUP_PORT: i32 = 80;

/// `TrafficSourceIdentifier$Type` for a Classic Load Balancer's name, and for an Elastic Load
/// Balancing target group's ARN: "`elb` if `Identifier` is the name of a Classic Load
/// Balancer", "`elbv2` if `Identifier` is the ARN of an Application Load Balancer, Gateway
/// Load Balancer, or Network Load Balancer target group"
/// (`smithy_query(query="doc",shape="TrafficSourceIdentifier",member="Type")`).
const TYPE_ELB: &str = "elb";
const TYPE_ELBV2: &str = "elbv2";

/// The third value the same member lists, which no group here is attached under: "`vpc-lattice`
/// if `Identifier` is the ARN of a VPC Lattice target group".
const TYPE_VPC_LATTICE: &str = "vpc-lattice";

/// The states the model publishes for an attachment (`TrafficSourceState$State`: "`Adding` …
/// `Added` … `InService` … `Removing` … `Removed`"). Which of them one attachment stands in is
/// the concern of the suite that drives the registrations; here every reported attachment must
/// stand in ONE of them rather than in no state at all.
const ATTACHMENT_STATES: [&str; 5] = ["Adding", "Added", "InService", "Removing", "Removed"];

/// One traffic source as a client reads it off the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedSource {
    identifier: String,
    source_type: String,
    state: String,
}

/// Create one group, naming `load_balancer_names` under the legacy member and
/// `target_group_arns` under its own, and require the create to be served.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    load_balancer_names: &[&str],
    target_group_arns: &[String],
) {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("AvailabilityZones.member.1", ZONE),
        p("MinSize", "0"),
        p("MaxSize", "0"),
        p("DesiredCapacity", "0"),
    ];
    for (index, name) in load_balancer_names.iter().enumerate() {
        params.push(p(&format!("LoadBalancerNames.member.{}", index + 1), *name));
    }
    for (index, arn) in target_group_arns.iter().enumerate() {
        params.push(p(&format!("TargetGroupARNs.member.{}", index + 1), arn));
    }
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating {group:?} expected 200, got {status}: {body}"
    );
}

/// Attach `names` to `group` through the LEGACY member, and require the call to be served.
async fn attach_load_balancers(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    names: &[&str],
) {
    if names.is_empty() {
        return;
    }
    let mut params = vec![p("AutoScalingGroupName", group)];
    for (index, name) in names.iter().enumerate() {
        params.push(p(&format!("LoadBalancerNames.member.{}", index + 1), *name));
    }
    let (status, body) = query(router, "AttachLoadBalancers", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: attaching {names:?} to {group:?} expected 200, got {status}: {body}"
    );
}

/// Attach `names` to `group` as `elb` TRAFFIC SOURCES, and require the call to be served.
async fn attach_traffic_sources(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    names: &[&str],
) {
    if names.is_empty() {
        return;
    }
    let mut params = vec![p("AutoScalingGroupName", group)];
    for (index, name) in names.iter().enumerate() {
        let member = index + 1;
        params.push(p(
            &format!("TrafficSources.member.{member}.Identifier"),
            *name,
        ));
        params.push(p(&format!("TrafficSources.member.{member}.Type"), TYPE_ELB));
    }
    let (status, body) = query(router, "AttachTrafficSources", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: attaching the traffic sources {names:?} to {group:?} expected 200, got \
         {status}: {body}"
    );
}

/// The traffic sources `group` reports, in the order reported, optionally narrowed to one
/// `TrafficSourceType`.
async fn reported_sources(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    selected_type: Option<&str>,
) -> Vec<ReportedSource> {
    let mut params = vec![p("AutoScalingGroupName", group)];
    if let Some(selected) = selected_type {
        params.push(p("TrafficSourceType", selected));
    }
    let (status, body) = query(router, "DescribeTrafficSources", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the traffic sources of {group:?} expected 200, got {status}: \
         {body}"
    );
    tag_values(&body, "member")
        .into_iter()
        .map(|member| {
            let identifier = tag_value(&member, "Identifier");
            // "This is replaced by `Identifier`" (`TrafficSourceState$TrafficSource`): the
            // deprecated member carries the same value, so a client reading the older member
            // reads the same association.
            let deprecated = tag_value(&member, "TrafficSource");
            assert_eq!(
                deprecated, identifier,
                "case {case:?}: the deprecated member must carry the identifier, got {member:?}"
            );
            ReportedSource {
                identifier,
                source_type: tag_value(&member, "Type"),
                state: tag_value(&member, "State"),
            }
        })
        .collect()
}

/// The Classic Load Balancers `group` reports through the LEGACY read of the same
/// attachments.
async fn reported_load_balancers(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeLoadBalancers",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the load balancers of {group:?} expected 200, got {status}: \
         {body}"
    );
    tag_values(&body, "member")
        .into_iter()
        .map(|member| tag_value(&member, "LoadBalancerName"))
        .collect()
}

/// The identifiers of the sources of `wanted_type`, in the order reported, with every one of
/// them held to the type and to a published state.
fn identifiers_of(case: &str, reported: &[ReportedSource], wanted_type: &str) -> Vec<String> {
    reported
        .iter()
        .filter(|source| source.source_type == wanted_type)
        .map(|source| {
            assert!(
                ATTACHMENT_STATES.contains(&source.state.as_str()),
                "case {case:?}: the attachment {:?} must stand in one of {ATTACHMENT_STATES:?}, \
                 got {:?}",
                source.identifier,
                source.state
            );
            source.identifier.clone()
        })
        .collect()
}

/// One row: where the group's Classic Load Balancers were stated, and what the modern read
/// must then report.
struct Row {
    case: &'static str,
    /// The names the group's own create carries under `LoadBalancerNames`.
    at_create: &'static [&'static str],
    /// The names a later `AttachLoadBalancers` adds.
    attached_later: &'static [&'static str],
    /// The names a later `AttachTrafficSources` adds as `elb` traffic sources.
    as_traffic_sources: &'static [&'static str],
    /// Whether the group also holds one Elastic Load Balancing v2 target group.
    with_target_group: bool,
    /// The `elb` identifiers the read must report, in order: a traffic source the client
    /// stated as one keeps the position it was attached at, and a load balancer named only
    /// under the legacy member follows.
    expected_elb: &'static [&'static str],
}

/// Every row of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one load balancer named at create",
            at_create: &[HELD[0]],
            attached_later: &[],
            as_traffic_sources: &[],
            with_target_group: false,
            expected_elb: &[HELD[0]],
        },
        Row {
            case: "two load balancers named at create",
            at_create: &[HELD[0], HELD[1]],
            attached_later: &[],
            as_traffic_sources: &[],
            with_target_group: false,
            expected_elb: &[HELD[0], HELD[1]],
        },
        Row {
            case: "every load balancer the account holds, named at create",
            at_create: &[HELD[0], HELD[1], HELD[2]],
            attached_later: &[],
            as_traffic_sources: &[],
            with_target_group: false,
            expected_elb: &[HELD[0], HELD[1], HELD[2]],
        },
        Row {
            case: "one named at create and one attached afterwards",
            at_create: &[HELD[0]],
            attached_later: &[HELD[2]],
            as_traffic_sources: &[],
            with_target_group: false,
            expected_elb: &[HELD[0], HELD[2]],
        },
        Row {
            case: "one attached through the legacy member only",
            at_create: &[],
            attached_later: &[HELD[1]],
            as_traffic_sources: &[],
            with_target_group: false,
            expected_elb: &[HELD[1]],
        },
        Row {
            case: "one stated as an elb traffic source only",
            at_create: &[],
            attached_later: &[],
            as_traffic_sources: &[HELD[2]],
            with_target_group: false,
            expected_elb: &[HELD[2]],
        },
        Row {
            case: "the same load balancer named at create and again as a traffic source",
            at_create: &[HELD[0]],
            attached_later: &[],
            as_traffic_sources: &[HELD[0]],
            with_target_group: false,
            expected_elb: &[HELD[0]],
        },
        Row {
            case: "a load balancer named at create beside a target group of the other kind",
            at_create: &[HELD[1]],
            attached_later: &[],
            as_traffic_sources: &[],
            with_target_group: true,
            expected_elb: &[HELD[1]],
        },
        Row {
            case: "no load balancer of either kind",
            at_create: &[],
            attached_later: &[],
            as_traffic_sources: &[],
            with_target_group: false,
            expected_elb: &[],
        },
    ]
}

/// A group's Classic Load Balancers are reported by `DescribeTrafficSources` as `elb` traffic
/// sources, whichever member they were stated in, and the `TrafficSourceType` filter selects
/// among them.
#[tokio::test]
async fn a_classic_load_balancer_of_a_group_is_reported_as_an_elb_traffic_source() {
    let (router, engine) = emulator_with_classic_elb();
    let subnets = seed_subnets(&engine, 1);
    let vpc_id = vpc_of(&router, &subnets[0]).await;
    create_launch_template(&router, TEMPLATE).await;
    for name in HELD {
        create_classic_load_balancer(&router, REGION, ZONE, name).await;
    }

    for (index, row) in rows().iter().enumerate() {
        let group = format!("asg-elb-source-{index}");
        let target_groups: Vec<String> = if row.with_target_group {
            vec![
                create_target_group(
                    &router,
                    &format!("tg-elb-source-{index}"),
                    TARGET_GROUP_PORT,
                    "instance",
                    &vpc_id,
                )
                .await,
            ]
        } else {
            Vec::new()
        };
        create_group(&router, row.case, &group, row.at_create, &target_groups).await;
        attach_load_balancers(&router, row.case, &group, row.attached_later).await;
        attach_traffic_sources(&router, row.case, &group, row.as_traffic_sources).await;

        // Every attachment the group holds, of every kind.
        let reported = reported_sources(&router, row.case, &group, None).await;
        let elb = identifiers_of(row.case, &reported, TYPE_ELB);
        assert_eq!(
            elb, row.expected_elb,
            "case {:?}: expected the elb traffic sources {:?}, got {reported:?}",
            row.case, row.expected_elb
        );
        let elbv2 = identifiers_of(row.case, &reported, TYPE_ELBV2);
        assert_eq!(
            elbv2, target_groups,
            "case {:?}: expected the elbv2 traffic sources {target_groups:?}, got {reported:?}",
            row.case
        );
        assert_eq!(
            reported.len(),
            row.expected_elb.len() + target_groups.len(),
            "case {:?}: every attachment is reported once and nothing else is, got {reported:?}",
            row.case
        );

        // The same read narrowed to one kind: "if you provide a traffic source type, then the
        // results only include that traffic source type".
        let only_elb = reported_sources(&router, row.case, &group, Some(TYPE_ELB)).await;
        assert_eq!(
            identifiers_of(row.case, &only_elb, TYPE_ELB),
            row.expected_elb,
            "case {:?}: the elb filter must select the elb attachments, got {only_elb:?}",
            row.case
        );
        assert_eq!(
            only_elb.len(),
            row.expected_elb.len(),
            "case {:?}: the elb filter must select nothing else, got {only_elb:?}",
            row.case
        );
        let only_elbv2 = reported_sources(&router, row.case, &group, Some(TYPE_ELBV2)).await;
        assert_eq!(
            identifiers_of(row.case, &only_elbv2, TYPE_ELBV2),
            target_groups,
            "case {:?}: the elbv2 filter must select the target groups, got {only_elbv2:?}",
            row.case
        );
        let none_held = reported_sources(&router, row.case, &group, Some(TYPE_VPC_LATTICE)).await;
        assert!(
            none_held.is_empty(),
            "case {:?}: the group holds no {TYPE_VPC_LATTICE} attachment, got {none_held:?}",
            row.case
        );

        // And the legacy read of the same association reports the load balancers stated in its
        // own member, so the two views are one set rather than two.
        let legacy: Vec<&str> = row
            .at_create
            .iter()
            .chain(row.attached_later.iter())
            .copied()
            .collect();
        let reported_legacy = reported_load_balancers(&router, row.case, &group).await;
        let carried: Vec<&str> = reported_legacy.iter().map(String::as_str).collect();
        assert_eq!(
            carried, legacy,
            "case {:?}: expected DescribeLoadBalancers to report {legacy:?}, got \
             {reported_legacy:?}",
            row.case
        );
    }
}

/// Detaching the traffic source detaches THE attachment: a load balancer named at create is
/// reported by neither read afterwards, so the group cannot report an attachment the detach
/// that removes it would refuse.
#[tokio::test]
async fn detaching_the_traffic_source_removes_the_load_balancer_from_both_reads() {
    let (router, engine) = emulator_with_classic_elb();
    let _ = seed_subnets(&engine, 1);
    create_launch_template(&router, TEMPLATE).await;
    for name in HELD {
        create_classic_load_balancer(&router, REGION, ZONE, name).await;
    }
    let case = "a load balancer named at create, detached as a traffic source";
    let group = "asg-elb-source-detach";
    create_group(&router, case, group, &[HELD[0], HELD[1]], &[]).await;

    let (status, body) = query(
        &router,
        "DetachTrafficSources",
        &[
            ("AutoScalingGroupName", group),
            ("TrafficSources.member.1.Identifier", HELD[0]),
            ("TrafficSources.member.1.Type", TYPE_ELB),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: detaching {:?} expected 200, got {status}: {body}",
        HELD[0]
    );

    let reported = reported_sources(&router, case, group, None).await;
    assert_eq!(
        identifiers_of(case, &reported, TYPE_ELB),
        vec![HELD[1].to_string()],
        "case {case:?}: the detached load balancer must be gone from the modern read, got \
         {reported:?}"
    );
    let legacy = reported_load_balancers(&router, case, group).await;
    assert_eq!(
        legacy,
        vec![HELD[1].to_string()],
        "case {case:?}: the detached load balancer must be gone from the legacy read, got \
         {legacy:?}"
    );
}
