// SPDX-License-Identifier: CC0-1.0

//! The value a load balancer publishes as its `DNSName`, over the wire.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load
//! balancer", and Elastic Load Balancing DERIVES that name from the load balancer's own
//! `Name`, an id generated for the name, the Region it was created in and — for an Application
//! Load Balancer — its `Scheme`: `internal-<name>-<id>.<region>.elb.<zone>` for an internal
//! one and the same form without that fixed prefix for an internet-facing one, while a Network
//! or Gateway Load Balancer's name puts the `elb` label ahead of the Region and states no
//! scheme at all. So the value a load balancer publishes carries that NAME, for every family
//! and scheme, and never a bare address literal.**
//!
//! Two things about the value are this emulator's and are asserted as such. The ZONE the name
//! is written over is the one this emulator may announce a name of its own in — the loopback
//! zone RFC 6761 reserves for the interface the core binds its listeners on — and never the
//! `amazonaws.com` zone Elastic Load Balancing's guides publish, which resolves nowhere near
//! this process or, worse, at genuine AWS infrastructure. And the name is published ON the
//! PORT of the socket this emulator opened for that load balancer, because the core assigns
//! every port it binds and the value a client is handed is dialled as it stands.
//!
//! The rows span what the rule generalises over: every family the model's
//! `LoadBalancerTypeEnum` names, both schemes its `LoadBalancerSchemeEnum` names for the
//! families that carry one, a request that names no scheme at all (whose documented default is
//! the public one), names of different shapes and lengths, and two Regions — each of which the
//! published name has to carry. Every assertion is made on what a later
//! `DescribeLoadBalancers` reports as well as on what the create answered, and no row asserts a
//! literal port or a literal generated id: the core assigns the one and the service mints the
//! other, so what is under test is the FORM of the name, that the value is DIALABLE, that the
//! two reads agree on it, and that no two load balancers publish the same one.
//!
//! The wire harness (`emulator`, `call_in_region`, `action`, `p`) comes from
//! `provisioning_loop`; nothing here restates it. That a published value really ANSWERS — a
//! client dialling it, completing the handshake and being served — is
//! `published_address_by_family_and_scheme.rs` and `alb_https_listener_tls.rs`.

use crate::provisioning_loop::{action, call_in_region, emulator, p, Reply};
use service_common::data_plane_addressing::{
    addressed_port, host_only, names_the_loopback_interface, AWS_ENDPOINT_DNS_SUFFIXES,
    LOOPBACK_ZONE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The two Regions the rows run in: the one every other suite signs for, and a second one,
/// so a host that hard-coded a Region would fail a row.
const REGIONS: [&str; 2] = ["us-west-2", "eu-west-1"];

/// The HOST and the PORT a published value spells: the name a client resolves and the port it
/// dials it on, which a published value of this emulator carries because the core assigns it.
///
/// `pub(crate)` so every suite that reads a published address reads it one way.
pub(crate) fn published_host_and_port(published: &str) -> (&str, Option<u16>) {
    let port = addressed_port(Some(published)).and_then(|port| u16::try_from(port).ok());
    (host_only(published), port)
}

/// Whether `published` is a value a client DIALS as it stands: a host that names the LOOPBACK
/// interface this emulator's listeners are bound on — the tree's one reading of that question
/// ([`names_the_loopback_interface`]), which admits a loopback address, the literal `localhost`
/// and the names RFC 6761 reserves under it for that same interface — on the port that socket
/// answers at.
///
/// `pub(crate)` so every suite that asserts on a published address reads "an address a client
/// can dial" from one definition.
pub(crate) fn is_reachable_authority(published: &str) -> bool {
    let (host, port) = published_host_and_port(published);
    port.is_some_and(|port| port > 0) && names_the_loopback_interface(host)
}

/// The port of a published address, which is the port a case dials on loopback.
///
/// `pub(crate)` for the same reason: one reading of a published value for the whole crate.
pub(crate) fn published_port(published: &str) -> u16 {
    let (_host, port) = published_host_and_port(published);
    port.unwrap_or_else(|| {
        panic!("the published address {published:?} carries no port the socket answers on")
    })
}

/// One row: the case name, the load balancer's `Name`, the `Type` it is created with, the
/// `Scheme` it names (`None` for a family that carries none, and for a request that spells
/// none out), and how many subnets it is placed in.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    subnets: usize,
}

/// Every family against both schemes it can carry, with names of different shapes and
/// lengths — the name is carried into the host verbatim, so a row with hyphens and digits in
/// it is a different input from a plain one.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer",
        name: "alb-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer",
        name: "alb-private",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`), so this row publishes no prefix either.
        case: "an application load balancer naming no scheme",
        name: "alb-default",
        lb_type: "application",
        scheme: None,
        subnets: 2,
    },
    Row {
        case: "an application load balancer with digits and hyphens in its name",
        name: "alb-7-edge-01",
        lb_type: "application",
        scheme: Some("internet-facing"),
        subnets: 3,
    },
    Row {
        case: "an internal application load balancer with a one-character name",
        name: "a",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        case: "an internet-facing network load balancer",
        name: "nlb-public",
        lb_type: "network",
        scheme: Some("internet-facing"),
        subnets: 1,
    },
    Row {
        case: "an internal network load balancer",
        name: "nlb-private",
        lb_type: "network",
        scheme: Some("internal"),
        subnets: 3,
    },
    Row {
        // A Gateway Load Balancer carries no scheme at all, so neither gateway row names
        // one; what they vary is the name and the placement.
        case: "a gateway load balancer in one subnet",
        name: "gwlb-public",
        lb_type: "gateway",
        scheme: None,
        subnets: 1,
    },
    Row {
        case: "a gateway load balancer in two subnets",
        name: "gwlb-private",
        lb_type: "gateway",
        scheme: None,
        subnets: 2,
    },
];

impl Row {
    /// How many subnets this row places its load balancer in, read where the create needs it.
    fn placed_in(&self) -> usize {
        self.subnets
    }
}

/// The fixed text of the name an INTERNAL Application Load Balancer publishes, from the form
/// that family's guide publishes (`internal-my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`).
const INTERNAL_PREFIX: &str = "internal-";

/// The label every Elastic Load Balancing name carries ahead of its zone, from the same forms
/// (`<name>-<id>.<region>.elb.…`, `<name>-<id>.elb.<region>.…`).
const ELB_LABEL: &str = "elb";

/// How many DECIMAL digits the id in an Application Load Balancer's name has, from the form its
/// guide publishes (`my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`).
const APPLICATION_ID_DIGITS: usize = 10;

/// Judge one published value against the rule this suite states, whatever `row` asked for.
///
/// `arn` is the ARN the same create answered: a Network or Gateway Load Balancer's name carries
/// the very id its ARN does, which is what pins that half of the form.
fn assert_published_form(case: &str, row: &Row, region: &str, arn: &str, published: &str) {
    assert!(
        is_reachable_authority(published),
        "case {case:?}: expected an address a client can dial, got {published:?}"
    );
    let (host, _port) = published_host_and_port(published);
    let lowered = host.to_ascii_lowercase();
    // And never a host AWS publishes its own endpoints at: such a value resolves nowhere near
    // this process, or worse at genuine AWS infrastructure.
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !lowered.ends_with(suffix),
            "case {case:?}: expected no host of AWS's own, got one under {suffix:?}: \
             {published:?}"
        );
    }

    // The name is one LABEL naming the load balancer on the zone its family's form puts it
    // under: the Region ahead of the `elb` label for an Application Load Balancer, and the
    // other way round for a Network or Gateway one.
    let (label, zone) = lowered.split_once('.').unwrap_or_else(|| {
        panic!("case {case:?}: expected a name of several labels, got {published:?}")
    });
    let expected_zone = match row.lb_type {
        "application" => format!("{region}.{ELB_LABEL}.{LOOPBACK_ZONE}"),
        _ => format!("{ELB_LABEL}.{region}.{LOOPBACK_ZONE}"),
    };
    assert_eq!(
        zone, expected_zone,
        "case {case:?}: expected the name to sit under {expected_zone:?}, got {published:?}"
    );

    // The label is the SCHEME's fixed prefix, the load balancer's own Name and the id generated
    // for the name: only an INTERNAL Application Load Balancer's name carries that prefix.
    let internal_application = row.lb_type == "application" && row.scheme == Some("internal");
    assert_eq!(
        label.starts_with(INTERNAL_PREFIX),
        internal_application,
        "case {case:?}: expected the {INTERNAL_PREFIX:?} prefix exactly for an internal \
         application load balancer, got {published:?}"
    );
    let named = match internal_application {
        true => label.trim_start_matches(INTERNAL_PREFIX),
        false => label,
    };
    let id = named
        .strip_prefix(&format!("{}-", row.name.to_ascii_lowercase()))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the load balancer's own name {:?} in the published \
                 name, got {published:?}",
                row.name
            )
        });
    match row.lb_type {
        // An Application Load Balancer's id is a decimal number minted for the name alone,
        // never the hexadecimal id its ARN carries.
        "application" => {
            assert!(
                id.len() == APPLICATION_ID_DIGITS && id.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: expected {APPLICATION_ID_DIGITS} decimal digits beside the \
                 name, got {id:?} in {published:?}"
            );
            assert_ne!(
                Some(id),
                arn.rsplit('/').next(),
                "case {case:?}: expected an id generated for the name rather than the ARN's, \
                 got {published:?} for {arn}"
            );
        }
        // A Network or Gateway Load Balancer's name carries the very id its ARN does.
        _ => assert_eq!(
            Some(id),
            arn.rsplit('/').next(),
            "case {case:?}: expected the id the ARN {arn} carries, got {published:?}"
        ),
    }
}

/// Create the load balancer `row` describes in `region`, and answer what the create replied.
async fn create(router: &MultiServiceRouter, region: &str, row: &Row) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    if row.lb_type == "gateway" {
        // A Gateway Load Balancer carries IPv4 addresses alone.
        form.push(p("IpAddressType", "ipv4"));
    }
    for index in 1..=row.placed_in() {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let reply = call_in_region(router, region, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?} in {region}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
}

/// RULE: see the module docs — every family and scheme publishes the name Elastic Load
/// Balancing's form gives it, on a port a client can dial; a later read reports the very value
/// the create answered, and no two load balancers publish the same one.
#[tokio::test]
async fn the_published_value_carries_the_name_of_its_family_and_scheme() {
    // Every value seen, so no two load balancers publish the same one.
    let mut seen: Vec<String> = Vec::new();

    for region in REGIONS {
        let (router, _engine) = emulator();
        for row in ROWS {
            let case = row.case;
            let created = create(&router, region, row).await;
            let published = created
                .text("DNSName")
                .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));
            let arn = created
                .text("LoadBalancerArn")
                .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));

            assert_published_form(case, row, region, &arn, &published);

            // The read reports the value the create answered: it is stored, not recomposed.
            let mut form = action("DescribeLoadBalancers");
            form.push(p("LoadBalancerArns.member.1", &arn));
            let read = call_in_region(&router, region, &form).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} in {region}: expected 200 from the read, got {} body {}",
                read.status, read.body
            );
            assert_eq!(
                read.text("DNSName").as_deref(),
                Some(published.as_str()),
                "case {case:?} in {region}: a read must report the value the create published, \
                 got body {}",
                read.body
            );

            assert!(
                !seen.contains(&published),
                "case {case:?} in {region}: every load balancer publishes a value of its own, \
                 {published:?} repeated"
            );
            seen.push(published);
        }
    }
}
