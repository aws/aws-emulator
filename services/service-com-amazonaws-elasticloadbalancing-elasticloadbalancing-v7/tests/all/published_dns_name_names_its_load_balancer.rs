// SPDX-License-Identifier: CC0-1.0

//! WHAT the value a Classic load balancer publishes as its `DNSName` is, and what the NAME kept
//! beside it is MADE OF.
//!
//! RULE: `CreateAccessPointOutput$DNSName` — "the DNS name of the load balancer", reported again
//! under `LoadBalancerDescription$DNSName` — carries the ONE address the client that was handed
//! it can reach the load balancer at, which for every load balancer this emulator opens a socket
//! for is that socket's own `host:port`. The DNS name Elastic Load Balancing's own form gives the
//! load balancer is kept BESIDE it — the value `CanonicalHostedZoneName` reports and every
//! resolver of this emulator answers — and THAT name NAMES the load balancer: it carries the fixed
//! `internal-` text ahead of the load balancer's own name when and only when `Scheme` is
//! `internal` ("an Internet-facing load balancer ... has a DNS name that resolves to public IP
//! addresses" against one whose "DNS name ... resolves to private IP addresses"), then its own
//! name, a generated id, the region and the `elb` label, in a zone this emulator may announce in
//! and never one AWS serves, and it carries no port at all — a name is what a client resolves and
//! points an alias target at.
//!
//! The rows span what the rule generalises over: how `Scheme` was named (absent, the explicit
//! `internet-facing`, the explicit `internal`), the FORM of `LoadBalancerName` (short,
//! hyphenated, mixed case, the 32 characters `AccessPointName` allows at most, and one that
//! itself begins with the `internal-` text, so the prefix is shown to come from the scheme and
//! not from the name), and the region. One test varies the address this emulator's own API is
//! reached at: an emulator reached at a name of its OWN mints the load balancer's name under
//! that name's zone, and still publishes the address of the socket it opened.
//!
//! What a client then DOES with the value — carry it as the `Host` of its traffic, through this
//! emulator's front door and on a connection to the load balancer's own socket — is
//! `published_load_balancer_address.rs`; the full data plane behind it is `classic_data_plane.rs`.

use super::wire::{
    assert_published_address, assert_published_address_reaches, assert_published_name, call,
    dialled_authority, emulator_with_ec2_served_at, emulator_with_engine, front_door_status,
    kid_text, members, param, parse, published_name,
};

/// The status a load balancer with no registered instance to send a request to answers, which
/// is how a case reads "this load balancer itself answered".
const NO_INSTANCE: u16 = 503;

/// The fixed text an `internal` load balancer's name begins with, and the label every Elastic
/// Load Balancing name carries ahead of its zone — the service's own form, which
/// `crate::state` states once.
const INTERNAL_PREFIX: &str = "internal-";

/// See [`INTERNAL_PREFIX`].
const ELB_LABEL: &str = "elb";

/// The zone a name of this emulator's own sits in when the address it was reached at names no
/// zone: the loopback zone RFC 6761 reserves.
const LOOPBACK_ZONE: &str = "localhost";

/// One case: the region, the name and the scheme of the load balancer it creates, and whether
/// that scheme is the one whose name resolves to private addresses.
#[derive(Debug, Clone, Copy)]
struct Row {
    what: &'static str,
    region: &'static str,
    name: &'static str,
    /// The `Scheme` the create states, or `None` for a create that states none.
    scheme: Option<&'static str>,
    /// Whether the load balancer the row creates is an `internal` one, which is what decides
    /// the fixed prefix — read from the scheme the row states rather than from its name.
    internal: bool,
}

const ROWS: &[Row] = &[
    Row {
        what: "a create that states no scheme",
        region: "us-east-1",
        name: "default-scheme-elb",
        scheme: None,
        internal: false,
    },
    Row {
        what: "an explicitly internet-facing load balancer with a short name",
        region: "eu-west-1",
        name: "clb",
        scheme: Some("internet-facing"),
        internal: false,
    },
    Row {
        what: "an internal load balancer",
        region: "us-west-2",
        name: "private-order-service",
        scheme: Some("internal"),
        internal: true,
    },
    Row {
        what: "an internal load balancer with the longest name a create accepts",
        region: "us-gov-west-1",
        name: "a-load-balancer-name-of-32-chars",
        scheme: Some("internal"),
        internal: true,
    },
    Row {
        what: "a mixed-case name",
        region: "ap-southeast-2",
        name: "Mixed-Case-CLB",
        scheme: Some("internal"),
        internal: true,
    },
    Row {
        what: "an internet-facing load balancer whose own name begins with the internal- text",
        region: "us-east-2",
        name: "internal-named-elb",
        scheme: Some("internet-facing"),
        internal: false,
    },
];

/// Create the load balancer of `row` and answer the `DNSName` it published.
async fn create(router: &::smithy_server_runtime::MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param(
            "AvailabilityZones.member.1",
            &format!("{}a", row.region),
        ),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call(router, row.region, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.what, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create must answer a DNSName, got {}",
            row.what, created.body
        )
    })
}

/// What `DescribeLoadBalancers` reports as `DNSName` for `name` in `region`.
async fn described(
    router: &::smithy_server_runtime::MultiServiceRouter,
    region: &str,
    name: &str,
) -> Option<String> {
    let read = call(
        router,
        region,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {name:?}: DescribeLoadBalancers must answer 200, got {}",
        read.body
    );
    let doc = parse(&read.body);
    members(read.result(&doc), "LoadBalancerDescriptions")
        .into_iter()
        .find(|description| kid_text(description, "LoadBalancerName").as_deref() == Some(name))
        .and_then(|description| kid_text(description, "DNSName"))
}

/// RULE: the published `DNSName` is the NAME Elastic Load Balancing's own form gives the load
/// balancer: the `internal-` prefix for the `internal` scheme alone, the
/// load balancer's own name, a generated id, the region and the `elb` label, under the zone this
/// emulator announces in, carrying no port at all — while the socket opened BESIDE it is where a
/// client of this emulator's own opens its connection.
#[tokio::test]
async fn the_published_address_names_its_load_balancer() {
    let (router, engine) = emulator_with_engine();
    let mut published_values: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.what;
        let published = create(&router, row).await;
        let socket = dialled_authority(&engine, row.region, row.name);
        // The value is a port-free host name, and the socket opened beside it is an address of
        // this emulator a client of its own can reach.
        assert_published_address_reaches(case, &published, &socket);

        // The published value NAMES this load balancer, and is the value reported as
        // `CanonicalHostedZoneName` for a load balancer whose scheme gives it an alias target.
        let host = published_name(&engine, row.region, row.name);
        assert_published_name(case, &host, row.name, row.internal);
        assert_eq!(
            host, published,
            "case {case:?}: the name the store holds is the value the create published"
        );

        // And that name is Elastic Load Balancing's own form: the prefix for the scheme whose
        // name resolves to private addresses, the load balancer's own name, then the region and
        // the `elb` label ahead of the zone this emulator announces in.
        let label = service_common::data_plane_addressing::dns_label(row.name);
        let expected_start = match row.internal {
            true => format!("{INTERNAL_PREFIX}{label}-"),
            false => format!("{label}-"),
        };
        assert!(
            host.starts_with(&expected_start),
            "case {case:?}: expected a host beginning {expected_start:?}, got {host:?}"
        );
        if !row.internal {
            assert!(
                !host.starts_with(&format!("{INTERNAL_PREFIX}{expected_start}")),
                "case {case:?}: only an internal load balancer carries the \
                 {INTERNAL_PREFIX:?} prefix, got {host:?}"
            );
        }
        let expected_end = format!(".{}.{ELB_LABEL}.{LOOPBACK_ZONE}", row.region);
        assert!(
            host.ends_with(&expected_end),
            "case {case:?}: expected a host ending {expected_end:?}, got {host:?}"
        );

        // A client that carries the published value as the `Host` of its traffic reaches this
        // load balancer, on the value as it stands and with a listener's own port appended:
        // nothing is registered, so it answers its own "no instance to send this to".
        for addressed in [published.clone(), format!("{published}:80")] {
            let answered = front_door_status(&router, &addressed).await;
            assert_eq!(
                answered, NO_INSTANCE,
                "case {case:?}: the published value {addressed:?} must be served by the load \
                 balancer, got {answered}"
            );
        }

        // And a client that kept nothing of the create reads the same value back.
        let reported = described(&router, row.region, row.name).await;
        assert_eq!(
            reported.as_deref(),
            Some(published.as_str()),
            "case {case:?}: a describe must report the name the create published, got \
             {reported:?}"
        );
        published_values.push(published);
    }
    let distinct: ::std::collections::BTreeSet<&String> = published_values.iter().collect();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "each load balancer must publish a name of its own, got {published_values:?}"
    );
}

/// RULE: the published value is the name minted for the load balancer whatever
/// address this emulator's own API is reached at, and it sits under the
/// zone of the name this emulator was reached at — a name this emulator answers for, and never a
/// zone AWS serves.
#[tokio::test]
async fn an_emulator_reached_at_its_own_name_publishes_its_name_in_that_zone() {
    const CASE: &str = "an emulator served at a name of its own";
    const NAME: &str = "named-endpoint-elb";
    const REGION: &str = "us-east-1";

    let (router, engine) = emulator_with_ec2_served_at("https://emulator.example:9297");
    let row = Row {
        what: CASE,
        region: REGION,
        name: NAME,
        scheme: Some("internal"),
        internal: true,
    };
    let published = create(&router, &row).await;
    assert_published_address(CASE, &published);
    let socket = dialled_authority(&engine, REGION, NAME);
    assert_ne!(
        published, socket,
        "case {CASE:?}: the published value is the load balancer's name, not the socket opened \
         beside it"
    );
    // The name is minted under the zone the emulator was reached at: the value
    // `CanonicalHostedZoneName` reports and what the resolvers of this emulator answer.
    let minted = published_name(&engine, REGION, NAME);
    assert_eq!(
        published, minted,
        "case {CASE:?}: the name the store holds is the value the create published"
    );
    assert!(
        minted.starts_with(&format!("{INTERNAL_PREFIX}{NAME}-"))
            && minted.ends_with(&format!(".{REGION}.{ELB_LABEL}.emulator.example")),
        "case {CASE:?}: the name is minted under the zone the emulator was reached at, got \
         {minted:?}"
    );
    // And it is served: a request carrying it as its host is answered by that load balancer.
    let answered = front_door_status(&router, &published).await;
    assert_eq!(
        answered, NO_INSTANCE,
        "case {CASE:?}: the published value {published:?} must be served by the load \
         balancer, got {answered}"
    );
}
