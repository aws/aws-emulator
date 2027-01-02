// SPDX-License-Identifier: CC0-1.0

//! What `DescribeTargetHealth` reports for a registration whose Availability Zone the load
//! balancer forwarding to its group has not ENABLED.
//!
//! The rule asserted here: **a registration sits in the Availability Zone it was registered in,
//! and a zone no load balancer forwarding to its target group is attached to has no load
//! balancer node to reach it from — so such a registration is not health-checked at all and
//! reports the WIRING: `unused` / `Target.NotInUse`, described as the zone that is not enabled —
//! the one of that reason's two descriptions Elastic Load Balancing words THAT cause with. A
//! registration in a zone one of them IS attached to reports the finding of its own checks, and
//! a registration naming no zone of its own is never held against the enabled set.**
//!
//! `TargetHealth$Reason` gives the reason both readings: "`Target.NotInUse` - The target group is
//! not used by any load balancer **or** the target is in an Availability Zone that is not enabled
//! for its load balancer", and `TargetDescription$AvailabilityZone` says what the member decides:
//! "an Availability Zone or `all`. This determines whether the target receives traffic from the
//! load balancer nodes in the specified Availability Zone or from all enabled Availability Zones
//! for the load balancer"
//! (`smithy_query(query="doc",shape="TargetHealth",member="Reason")`,
//! `smithy_query(query="doc",shape="TargetDescription",member="AvailabilityZone")`). The
//! zone-enablement reading therefore comes BEFORE the health checking, so a health verdict is
//! never the answer for a target nothing routes to.
//!
//! The rows differ along what the rule generalises over: whether the registration's zone is one
//! the load balancer enabled, whether the registration names a zone AT ALL (an `instance`
//! registration is placed by its own resource and names none), and which zone of the pair the
//! load balancer was attached to — so no row can pass by preferring one zone name over the other.
//! The suite then takes the enabled set from under the targets through `SetSubnets`, and gives it
//! back, because the rule is derived from the CURRENT wiring at every read rather than latched at
//! registration.
//!
//! Everything is driven over the two services' own APIs on one engine
//! ([`crate::target_security_group_health_check::emulator_with_ec2_engine`]): the VPC and its
//! subnets are EC2's records, and the zone each `ip` registration sits in is the one its own
//! address resolves to in them. Nothing is timed by the wall clock.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// How long a wait gives the condition it looks for, and how long between two looks. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The network every row is built in: one VPC and two subnets of it, in the two zones the rows
/// are crossed over.
const VPC_CIDR: &str = "10.75.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.75.0.0/24", "us-west-2a"),
    ("10.75.1.0/24", "us-west-2b"),
];

/// The addresses registered, one inside each subnet of the pair — held by no network interface of
/// the account, so a zone that IS enabled reports the finding of checks nothing answers.
const ADDRESSES: [&str; 2] = ["10.75.0.40", "10.75.1.40"];

/// What a registration in a zone its load balancer has not ENABLED reports, as Elastic Load
/// Balancing words that cause of `Target.NotInUse`. The reason gives two causes — "the target group
/// is not used by any load balancer **or** the target is in an Availability Zone that is not
/// enabled for its load balancer" — and the description is the one of the group that IS forwarded
/// to, because every row below attaches a load balancer to the group: what the client has to act
/// on is the zone, not the wiring.
const NOT_IN_USE: (&str, &str, &str) = (
    "unused",
    "Target.NotInUse",
    "Target is in an Availability Zone that is not enabled for the load balancer",
);

/// One row: which subnet of the pair the load balancer is attached to, which registration is
/// asserted, and what that registration must read.
struct Row {
    case: &'static str,
    /// The index into [`SUBNETS`] the load balancer is attached to.
    enabled: usize,
    /// The index into [`ADDRESSES`] of the registration this row is about, and `None` for the
    /// row about the registration that names no zone at all.
    address: Option<usize>,
    /// Whether that registration must read [`NOT_IN_USE`]. A row that must not reports whatever
    /// its own checks found, which is asserted as "not `unused`".
    not_in_use: bool,
}

const ROWS: [Row; 6] = [
    Row {
        case: "a target in the zone the load balancer enabled",
        enabled: 0,
        address: Some(0),
        not_in_use: false,
    },
    Row {
        case: "a target in the zone the load balancer did not enable",
        enabled: 0,
        address: Some(1),
        not_in_use: true,
    },
    Row {
        case: "a target placed by its own resource, which names no zone",
        enabled: 0,
        address: None,
        not_in_use: false,
    },
    // The same three with the OTHER zone of the pair enabled, so the rule is read off the enabled
    // set rather than off one zone name.
    Row {
        case: "a target in the other zone, which the load balancer enabled",
        enabled: 1,
        address: Some(1),
        not_in_use: false,
    },
    Row {
        case: "a target in the first zone, which the load balancer did not enable",
        enabled: 1,
        address: Some(0),
        not_in_use: true,
    },
    Row {
        case: "a target placed by its own resource, with the other zone enabled",
        enabled: 1,
        address: None,
        not_in_use: false,
    },
];

/// The `(State, Reason, Description)` the group `group` reports for the target `id`.
async fn health_of(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    id: &str,
) -> (String, String, String) {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    let description = members(&reply.body, "TargetHealthDescriptions")
        .into_iter()
        .find(|description| first_text(description, "Id").as_deref() == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: no description of {id} in {}", reply.body));
    // The health's own element, because the override beside it carries members of the same names.
    let block = health_block(&description);
    (
        first_text(&block, "State").unwrap_or_default(),
        first_text(&block, "Reason").unwrap_or_default(),
        first_text(&block, "Description").unwrap_or_default(),
    )
}

/// Look at `id` until the triple it reads satisfies `wanted`, and answer it — or panic once the
/// budget is spent. The wait is for the CONDITION, never for a span.
async fn until(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    id: &str,
    what: &str,
    wanted: impl Fn(&(String, String, String)) -> bool,
) -> (String, String, String) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = health_of(router, case, group, id).await;
        if wanted(&read) || Instant::now() >= deadline {
            assert!(
                wanted(&read),
                "case {case:?}: expected {id} to read {what}, got {read:?}"
            );
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Attach the load balancer `arn` to exactly `subnets`.
async fn set_subnets(router: &MultiServiceRouter, case: &str, arn: &str, subnets: &[&String]) {
    let mut form = action("SetSubnets");
    form.push(p("LoadBalancerArn", arn));
    for (index, subnet) in subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from SetSubnets, got {} body {}",
        reply.status, reply.body
    );
}

/// RULE: a registration whose zone its load balancer has not enabled reports the wiring, not a
/// health — and one whose zone it has, or that names no zone, reports what its checks found.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_target_outside_the_enabled_zones_is_not_in_use() {
    let (router, _engine) = emulator_with_ec2_engine();

    let created = ec2_ok(&router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            &router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }

    // One group per zone the rows enable, each holding the SAME registrations, so the state each
    // one reports is a fact of its own load balancer's enabled set.
    let mut groups: Vec<String> = Vec::new();
    let mut balancers: Vec<String> = Vec::new();
    for (enabled, subnet) in subnets.clone().iter().enumerate() {
        let mut form = action("CreateTargetGroup");
        form.push(p("Name", &format!("zone-{enabled}-tg")));
        form.push(p("Protocol", "TCP"));
        form.push(p("Port", "80"));
        form.push(p("TargetType", "ip"));
        form.push(p("VpcId", &vpc));
        form.push(p("HealthyThresholdCount", "2"));
        form.push(p("UnhealthyThresholdCount", "2"));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateTargetGroup, got {} body {}",
            reply.status, reply.body
        );
        let group = reply
            .text("TargetGroupArn")
            .unwrap_or_else(|| panic!("setup: no TargetGroupArn in {}", reply.body));

        let mut form = action("RegisterTargets");
        form.push(p("TargetGroupArn", &group));
        for (index, address) in ADDRESSES.iter().enumerate() {
            form.push(p(&format!("Targets.member.{}.Id", index + 1), address));
            form.push(p(&format!("Targets.member.{}.Port", index + 1), "80"));
        }
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from RegisterTargets, got {} body {}",
            reply.status, reply.body
        );

        let mut form = action("CreateLoadBalancer");
        form.push(p("Name", &format!("zone-{enabled}-nlb")));
        form.push(p("Type", "network"));
        form.push(p("Scheme", "internal"));
        form.push(p("Subnets.member.1", subnet));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateLoadBalancer, got {} body {}",
            reply.status, reply.body
        );
        let balancer = reply
            .text("LoadBalancerArn")
            .unwrap_or_else(|| panic!("setup: no LoadBalancerArn in {}", reply.body));

        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", &balancer));
        form.push(p("Protocol", "TCP"));
        form.push(p("Port", "80"));
        form.push(p("DefaultActions.member.1.Type", "forward"));
        form.push(p("DefaultActions.member.1.TargetGroupArn", &group));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateListener, got {} body {}",
            reply.status, reply.body
        );
        groups.push(group);
        balancers.push(balancer);
    }

    // A registration of a target type whose targets are placed by their own resource names no
    // zone of its own ("this parameter is not supported if the target type of the target group is
    // instance or alb", `TargetDescription$AvailabilityZone`), so it is never held against the
    // enabled set — one group holding one is enough for both rows that assert it.
    let created = ec2_ok(
        &router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", "zone-placed-sg"),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    let security_group = reported("setup", &created, "groupId");
    let mut placed: Vec<(String, String)> = Vec::new();
    for (index, balancer) in balancers.iter().enumerate() {
        let mut form = action("CreateLoadBalancer");
        form.push(p("Name", &format!("zone-placed-{index}-alb")));
        form.push(p("Type", "application"));
        form.push(p("Scheme", "internal"));
        form.push(p("Subnets.member.1", &subnets[0]));
        form.push(p("Subnets.member.2", &subnets[1]));
        form.push(p("SecurityGroups.member.1", &security_group));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateLoadBalancer, got {} body {}",
            reply.status, reply.body
        );
        let placed_target = reply
            .text("LoadBalancerArn")
            .unwrap_or_else(|| panic!("setup: no LoadBalancerArn in {}", reply.body));
        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", &placed_target));
        form.push(p("Protocol", "HTTP"));
        form.push(p("Port", "80"));
        form.push(p("DefaultActions.member.1.Type", "fixed-response"));
        form.push(p(
            "DefaultActions.member.1.FixedResponseConfig.StatusCode",
            "200",
        ));
        form.push(p(
            "DefaultActions.member.1.FixedResponseConfig.ContentType",
            "text/plain",
        ));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateListener, got {} body {}",
            reply.status, reply.body
        );
        let mut form = action("CreateTargetGroup");
        form.push(p("Name", &format!("zone-placed-{index}-tg")));
        form.push(p("Protocol", "TCP"));
        form.push(p("Port", "80"));
        form.push(p("TargetType", "alb"));
        form.push(p("VpcId", &vpc));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateTargetGroup, got {} body {}",
            reply.status, reply.body
        );
        let placed_group = reply
            .text("TargetGroupArn")
            .unwrap_or_else(|| panic!("setup: no TargetGroupArn in {}", reply.body));
        let mut form = action("RegisterTargets");
        form.push(p("TargetGroupArn", &placed_group));
        form.push(p("Targets.member.1.Id", &placed_target));
        form.push(p("Targets.member.1.Port", "80"));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from RegisterTargets, got {} body {}",
            reply.status, reply.body
        );
        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", balancer));
        form.push(p("Protocol", "TCP"));
        form.push(p("Port", "8080"));
        form.push(p("DefaultActions.member.1.Type", "forward"));
        form.push(p("DefaultActions.member.1.TargetGroupArn", &placed_group));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "setup: expected 200 from CreateListener, got {} body {}",
            reply.status, reply.body
        );
        placed.push((placed_group, placed_target));
    }

    for row in &ROWS {
        let (group, id) = match row.address {
            Some(address) => (groups[row.enabled].clone(), ADDRESSES[address].to_string()),
            None => placed[row.enabled].clone(),
        };
        let read = until(
            &router,
            row.case,
            &group,
            &id,
            if row.not_in_use {
                "unused/Target.NotInUse"
            } else {
                "a state its own checks decided"
            },
            |read| {
                if row.not_in_use {
                    read.0 == NOT_IN_USE.0
                } else {
                    read.0 != NOT_IN_USE.0
                }
            },
        )
        .await;
        if row.not_in_use {
            assert_eq!(
                (read.0.as_str(), read.1.as_str(), read.2.as_str()),
                NOT_IN_USE,
                "case {:?}: expected {id} to read the reason nothing routes to it, got {read:?}",
                row.case
            );
        } else {
            assert_ne!(
                read.1, NOT_IN_USE.1,
                "case {:?}: expected {id} not to be reported out of use, got {read:?}",
                row.case
            );
        }
    }

    // The enabled set is read at EVERY read, not latched at registration: taking the zone away
    // from under a registration that was in service puts it out of use, and giving it back brings
    // it into service again.
    let in_service = &ADDRESSES[0];
    set_subnets(
        &router,
        "the enabled zone taken away",
        &balancers[0],
        &[&subnets[1]],
    )
    .await;
    let read = until(
        &router,
        "the enabled zone taken away",
        &groups[0],
        in_service,
        "unused/Target.NotInUse",
        |read| read.0 == NOT_IN_USE.0,
    )
    .await;
    assert_eq!(
        (read.0.as_str(), read.1.as_str(), read.2.as_str()),
        NOT_IN_USE,
        "case {:?}: expected {in_service} to read the reason nothing routes to it, got {read:?}",
        "the enabled zone taken away"
    );
    set_subnets(
        &router,
        "the enabled zone given back",
        &balancers[0],
        &[&subnets[0], &subnets[1]],
    )
    .await;
    until(
        &router,
        "the enabled zone given back",
        &groups[0],
        in_service,
        "a state its own checks decided",
        |read| read.0 != NOT_IN_USE.0,
    )
    .await;
}
