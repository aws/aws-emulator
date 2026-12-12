// SPDX-License-Identifier: CC0-1.0

//! Finding the INTERNAL load balancer of a VPC the way a client does: one unfiltered
//! `DescribeLoadBalancers`, the selection `LoadBalancers[?VpcId=='<vpc>' && Scheme=='internal']`,
//! and the `DNSName` that selection then reads.
//!
//! The rule under test: **a load balancer reports, in the create's own answer and in every later
//! read, the scheme-dependent DNS NAME Elastic Load Balancing's form gives a load balancer of its
//! family — carrying the fixed `internal-` prefix exactly when it is an INTERNAL Application Load
//! Balancer, then its own `Name`, the id generated for that name, the Region and the zone the name
//! sits in — beside the `Scheme` and the `VpcId` of its placement. So a client that selects a VPC's
//! internal load balancers out of an unfiltered read is handed names it can tell apart by that
//! prefix and resolve, and never a `<host>:<port>` address literal, which carries no name, no
//! Region and no scheme.**
//!
//! Why this suite sits beside `load_balancer_dns_name_form.rs`. That suite tables the FORM of the
//! published value per family, scheme and Region, reading each load balancer back by its own ARN.
//! This one drives the SELECTION a client performs instead: several load balancers of two VPCs in
//! one account, read with no identifiers at all, narrowed by the two members the selection filters
//! on, and judged on the value the narrowing yields — so the members a client filters by and the
//! name it is handed are asserted together, on the read that reports every load balancer at once.
//!
//! The rows differ along what the rule generalises over: the VPC the load balancer is placed in,
//! the `Scheme` it carries (`internal`, `internet-facing`, and a request that spells none out,
//! whose documented default is the public one), the family (`application`, and `network`, whose
//! published form states no scheme), the shape of the name and the number of subnets it is placed
//! across. Nothing asserts a literal port or a literal generated id: the core assigns the one and
//! the service mints the other.
//!
//! The account's network is EC2's, so both services are mounted on one engine. The wire harness
//! (`action`, `call`, `p`, `members`, `first_text`) comes from `provisioning_loop`, the EC2 front
//! door (`emulator_with_ec2`, `ec2_ok`, `reported`) from `target_security_group_health_check`, and
//! the reading of a published address (`is_reachable_authority`, `published_host_and_port`) from
//! `load_balancer_dns_name_form`; nothing here restates them.

use std::collections::BTreeSet;
use std::net::IpAddr;

use smithy_server_runtime::MultiServiceRouter;

use crate::load_balancer_dns_name_form::{is_reachable_authority, published_host_and_port};
use crate::provisioning_loop::{action, call, first_text, members, p, Reply, REGION};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};
use service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The fixed text an INTERNAL Application Load Balancer's name carries ahead of the load
/// balancer's own name, from the form that family's guide publishes
/// (`internal-my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`) — the very prefix a client
/// tells an internal load balancer from a public one by.
const INTERNAL_PREFIX: &str = "internal-";

/// The label every Elastic Load Balancing name carries ahead of its zone, from the same published
/// forms (`<name>-<id>.<region>.elb.…` for an Application Load Balancer and
/// `<name>-<id>.elb.<region>.…` for a Network or Gateway one).
const ELB_LABEL: &str = "elb";

/// The `Scheme` values the rows carry, as the model's `LoadBalancerSchemeEnum` names them.
const INTERNAL: &str = "internal";
const INTERNET_FACING: &str = "internet-facing";

/// One of the two networks the rows are placed in: a VPC, and two subnets of it in different
/// Availability Zones of the Region every request of this crate's suites is signed for — which is
/// what an Application Load Balancer is placed across. The second network's zones differ from the
/// first's, so no row depends on one pairing.
const NETWORKS: [(&str, [(&str, &str); 2]); 2] = [
    (
        "10.71.0.0/16",
        [
            ("10.71.1.0/24", "us-west-2a"),
            ("10.71.2.0/24", "us-west-2b"),
        ],
    ),
    (
        "10.72.0.0/16",
        [
            ("10.72.1.0/24", "us-west-2a"),
            ("10.72.2.0/24", "us-west-2c"),
        ],
    ),
];

/// One network of the account, as EC2's own operations wrote it.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    security_group: String,
}

/// Create one network through EC2's API, with an internet gateway attached so a public placement
/// in it is served too (that attachment is `internet_facing_placement.rs`'s own rule).
async fn seed_network(router: &MultiServiceRouter, index: usize) -> Network {
    let (cidr, subnets) = NETWORKS[index];
    let case = "setup";
    let created = ec2_ok(router, case, "CreateVpc", &[p("CidrBlock", cidr)]).await;
    let vpc = reported(case, &created, "vpcId");
    let mut placed: Vec<String> = Vec::new();
    for (subnet_cidr, zone) in subnets {
        let created = ec2_ok(
            router,
            case,
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", subnet_cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        placed.push(reported(case, &created, "subnetId"));
    }
    let created = ec2_ok(
        router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", &format!("selection-group-{index}")),
            // `CreateSecurityGroupRequest$Description` travels under its own `xmlName`,
            // `GroupDescription`.
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    let security_group = reported(case, &created, "groupId");
    let gateway = ec2_ok(router, case, "CreateInternetGateway", &[]).await;
    let gateway = reported(case, &gateway, "internetGatewayId");
    ec2_ok(
        router,
        case,
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    Network {
        vpc,
        subnets: placed,
        security_group,
    }
}

/// One load balancer of the account: the case name, the `Name` it is created with, its `Type`, the
/// `Scheme` it names (`None` where the request spells none out), which network it is placed in and
/// how many of that network's subnets it is placed across.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    network: usize,
    subnets: usize,
}

/// The load balancers the account holds while the selection runs: both schemes and a request that
/// names none, two families, two VPCs, names of different shapes and two placements.
const ROWS: &[Row] = &[
    Row {
        case: "the internal application load balancer of the first VPC",
        name: "selection-alb-private",
        lb_type: "application",
        scheme: Some(INTERNAL),
        network: 0,
        subnets: 2,
    },
    Row {
        case: "an internet-facing application load balancer of the first VPC",
        name: "selection-alb-public",
        lb_type: "application",
        scheme: Some(INTERNET_FACING),
        network: 0,
        subnets: 2,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`), so this row is no part of an internal selection.
        case: "an application load balancer of the first VPC naming no scheme",
        name: "selection-alb-default",
        lb_type: "application",
        scheme: None,
        network: 0,
        subnets: 2,
    },
    Row {
        case: "the internal network load balancer of the first VPC",
        name: "selection-nlb-private",
        lb_type: "network",
        scheme: Some(INTERNAL),
        network: 0,
        subnets: 1,
    },
    Row {
        case: "the internal application load balancer of the second VPC",
        name: "selection-7-alb-02",
        lb_type: "application",
        scheme: Some(INTERNAL),
        network: 1,
        subnets: 2,
    },
    Row {
        case: "an internet-facing application load balancer of the second VPC",
        name: "s",
        lb_type: "application",
        scheme: Some(INTERNET_FACING),
        network: 1,
        subnets: 2,
    },
];

impl Row {
    /// The `Scheme` this load balancer carries once created: what the request named, or the
    /// documented default for a request that named none.
    fn carried_scheme(&self) -> &'static str {
        self.scheme.unwrap_or(INTERNET_FACING)
    }

    /// Whether this row is one an internal selection of its own VPC must return.
    fn internal(&self) -> bool {
        self.carried_scheme() == INTERNAL
    }
}

/// Create the load balancer `row` describes in `networks`, and answer the reply.
async fn create(router: &MultiServiceRouter, networks: &[Network], row: &Row) -> Reply {
    let network = &networks[row.network];
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    for (index, subnet) in network.subnets.iter().take(row.subnets).enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("SecurityGroups.member.1", &network.security_group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
}

/// Judge the name `published` against the rule, for the load balancer `row` asked for.
fn assert_published_name(case: &str, row: &Row, published: &str) {
    assert!(
        is_reachable_authority(published),
        "case {case:?}: expected an address a client can dial, got {published:?}"
    );
    let (host, _port) = published_host_and_port(published);
    let lowered = host.to_ascii_lowercase();
    // The defect this suite pins: an address literal is no DNS name at all — it carries no name,
    // no Region and no scheme, so nothing in it tells an internal load balancer from a public one.
    assert!(
        lowered.parse::<IpAddr>().is_err(),
        "case {case:?}: expected a DNS name, got the address literal {published:?}"
    );

    // The name is one LABEL naming the load balancer on the zone its family's form puts it under:
    // the Region ahead of the `elb` label for an Application Load Balancer, and the other way
    // round for a Network one.
    let (label, zone) = lowered.split_once('.').unwrap_or_else(|| {
        panic!("case {case:?}: expected a name of several labels, got {published:?}")
    });
    let expected_zone = match row.lb_type {
        "application" => format!("{REGION}.{ELB_LABEL}.{LOOPBACK_ZONE}"),
        _ => format!("{ELB_LABEL}.{REGION}.{LOOPBACK_ZONE}"),
    };
    assert_eq!(
        zone, expected_zone,
        "case {case:?}: expected the name to sit under {expected_zone:?}, got {published:?}"
    );

    // Only an INTERNAL Application Load Balancer's name carries the fixed prefix, and the label
    // beside it is the load balancer's own name.
    let internal_application = row.lb_type == "application" && row.internal();
    assert_eq!(
        label.starts_with(INTERNAL_PREFIX),
        internal_application,
        "case {case:?}: expected the {INTERNAL_PREFIX:?} prefix exactly for an internal \
         application load balancer, got {published:?}"
    );
    let named = label.strip_prefix(INTERNAL_PREFIX).unwrap_or(label);
    let generated = named
        .strip_prefix(&format!("{}-", row.name.to_ascii_lowercase()))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the load balancer's own name {:?} in the published name, \
                 got {published:?}",
                row.name
            )
        });
    assert!(
        !generated.is_empty(),
        "case {case:?}: expected an id generated beside the name, got {published:?}"
    );
}

/// One load balancer as the unfiltered read reports it: the members a client selects on, and the
/// name the selection yields.
struct Reported {
    name: String,
    scheme: String,
    vpc_id: String,
    dns_name: String,
}

/// Every load balancer the unfiltered `DescribeLoadBalancers` reports — the read a client narrows
/// itself, which names no load balancer at all.
async fn reported_load_balancers(router: &MultiServiceRouter) -> Vec<Reported> {
    let read = call(router, &action("DescribeLoadBalancers")).await;
    assert_eq!(
        read.status, 200,
        "the unfiltered read must be served, got {} body {}",
        read.status, read.body
    );
    members(&read.body, "LoadBalancers")
        .into_iter()
        .map(|member| {
            let text = |tag: &str| first_text(&member, tag).unwrap_or_default();
            Reported {
                name: text("LoadBalancerName"),
                scheme: text("Scheme"),
                vpc_id: text("VpcId"),
                dns_name: text("DNSName"),
            }
        })
        .collect()
}

/// RULE: see the module docs — the unfiltered read reports every load balancer's `Scheme` and
/// `VpcId` beside the scheme-dependent DNS name of its family, so selecting one VPC's internal
/// load balancers yields exactly those, each identified by the fixed `internal-` prefix an
/// internal Application Load Balancer's name carries.
#[tokio::test]
async fn an_internal_load_balancer_is_selected_by_vpc_and_scheme_and_named_as_one() {
    let router = emulator_with_ec2();
    let mut networks: Vec<Network> = Vec::new();
    for index in 0..NETWORKS.len() {
        networks.push(seed_network(&router, index).await);
    }

    // What each create published, so the unfiltered read can be held against it.
    let mut published_by_name: Vec<(&'static str, String)> = Vec::new();
    for row in ROWS {
        let created = create(&router, &networks, row).await;
        let published = created
            .text("DNSName")
            .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, created.body));
        assert_published_name(row.case, row, &published);
        published_by_name.push((row.name, published));
    }

    let reported = reported_load_balancers(&router).await;
    assert_eq!(
        reported.len(),
        ROWS.len(),
        "the unfiltered read must report every load balancer of the account, got {} of {}",
        reported.len(),
        ROWS.len()
    );

    for (index, network) in networks.iter().enumerate() {
        // The selection a client performs: `LoadBalancers[?VpcId=='<vpc>' && Scheme=='internal']`.
        let selected: Vec<&Reported> = reported
            .iter()
            .filter(|held| held.vpc_id == network.vpc && held.scheme == INTERNAL)
            .collect();
        let expected: BTreeSet<&str> = ROWS
            .iter()
            .filter(|row| row.network == index && row.internal())
            .map(|row| row.name)
            .collect();
        let found: BTreeSet<&str> = selected.iter().map(|held| held.name.as_str()).collect();
        assert_eq!(
            found, expected,
            "case the internal selection of VPC {index}: expected {expected:?}, got {found:?}"
        );

        for held in selected {
            let row = ROWS.iter().find(|row| row.name == held.name).unwrap_or_else(|| {
                panic!("the read reported an unasked load balancer {:?}", held.name)
            });
            let case = row.case;
            // The read reports the value the create published: it is stored, not recomposed.
            let created = published_by_name
                .iter()
                .find(|(name, _)| *name == row.name)
                .map(|(_, published)| published.as_str())
                .unwrap_or_else(|| panic!("case {case:?}: nothing was published by the create"));
            assert_eq!(
                held.dns_name, created,
                "case {case:?}: the selection must read the value the create published, got {:?}",
                held.dns_name
            );
            assert_published_name(case, row, &held.dns_name);
            // The whole point of the selection: an internal APPLICATION load balancer is the one a
            // client identifies by the prefix, exactly as the lifecycle's own assertion does.
            if row.lb_type == "application" {
                assert!(
                    held.dns_name.to_ascii_lowercase().starts_with(INTERNAL_PREFIX),
                    "case {case:?}: an internal application load balancer's DNS name carries the \
                     {INTERNAL_PREFIX:?} prefix, got {:?}",
                    held.dns_name
                );
            }
        }

        // And nothing a client did NOT select carries that prefix, so the prefix is what tells the
        // two schemes apart rather than text every name happens to have.
        for held in reported
            .iter()
            .filter(|held| held.vpc_id == network.vpc && held.scheme != INTERNAL)
        {
            assert!(
                !held.dns_name.to_ascii_lowercase().starts_with(INTERNAL_PREFIX),
                "case the public load balancers of VPC {index}: {:?} carries the \
                 {INTERNAL_PREFIX:?} prefix of an internal one, got {:?}",
                held.name,
                held.dns_name
            );
        }
    }

    // Every row's own `Scheme` and `VpcId` are reported as the placement made them, which is what
    // makes the selection above a selection and not a scan of names.
    for row in ROWS {
        let held = reported
            .iter()
            .find(|held| held.name == row.name)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the read reported no such load balancer",
                    row.case
                )
            });
        assert_eq!(
            (held.scheme.as_str(), held.vpc_id.as_str()),
            (row.carried_scheme(), networks[row.network].vpc.as_str()),
            "case {:?}: expected the placement's scheme and VPC to be reported, got {:?}",
            row.case,
            (&held.scheme, &held.vpc_id)
        );
    }
}
