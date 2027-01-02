// SPDX-License-Identifier: CC0-1.0

//! The value a Classic load balancer publishes as its `DNSName`, against the address the CREATE
//! REACHED this emulator at.
//!
//! RULE: **`CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer", the ONE
//! address a Classic client is ever handed, and what that client DOES with it is RESOLVE it and
//! then open a connection to each listener's own `LoadBalancerPort` — so what is published is a
//! port-free DNS HOST NAME of that load balancer, sitting in the zone this emulator may announce
//! a name of its own in, and a request carrying it as its `Host` is answered by the load balancer
//! that published it.**
//!
//! Why a name and not an authority: the member is typed as a name and carries no port, so a
//! client composes `http://<DNSName>/` for one listener and `http://<DNSName>:<port>/` for the
//! next; a value that already ends in `:<port>` yields a string that is not a URL at all once a
//! listener's port is appended, and no second listener can be addressed through it. The socket
//! this emulator opens BESIDE the name is where a client of its own opens the connection, and it
//! carries the published name as its `Host`.
//!
//! The composition of the name is the workspace's one reading of the zone this emulator may
//! announce in (`service_common::data_plane_addressing::announced_zone_of_authority`); what this
//! suite holds is that the SERVICE publishes through it, over the wire, for every address a
//! create can arrive at, and that a client carrying the published value as its `Host` — on the
//! load balancer's own socket, on the port of any of its listeners — is answered by the load
//! balancer that published it.
//!
//! The rows span what the rule generalises over: the address the create reached this emulator at
//! (none of its own, a loopback address, the loopback NAME, an address a front end states in
//! `X-Forwarded-Host`, and a host of somebody else's altogether) and the `Scheme` (absent, the
//! explicit `internet-facing`, the explicit `internal`), since a client of an internal load
//! balancer reaches this emulator at the same socket as any other. No row asserts a literal
//! generated id — the service mints it — so what is under test is that the value is a port-free
//! name of THIS load balancer, that no host a caller stated reaches a client inside it, that a
//! client carrying it is served, and that a later read reports the very same value.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    assert_published_address, assert_published_address_reaches, call, call_reaching, dial_http,
    dialled_authority, emulator_with_ec2_served_at, kid_text, members, param, parse,
};

/// The Region every row signs for.
const REGION: &str = "us-west-2";

/// The endpoint this emulator is served at, which is the position a running emulator is in.
const ENDPOINT: &str = "https://127.0.0.1:9297";

/// The status a load balancer with no registered instance it may send the request to answers,
/// from the Classic Load Balancer's own `HTTP 503: Service unavailable` — what every row below
/// reads as "this load balancer itself answered".
const NO_INSTANCE: u16 = 503;

/// One row: the case, the load balancer's name and scheme, the headers its create carries to say
/// where it reached this emulator, and a host the published value must never carry.
struct Row {
    case: &'static str,
    name: &'static str,
    /// `Scheme`, or `None` for a create that names none (the documented `internet-facing`).
    scheme: Option<&'static str>,
    headers: &'static [(&'static str, &'static str)],
    /// A host one of those headers states that the socket this emulator bound answers at NO
    /// address of — so under a bind that names one address (the core's here) the published value
    /// carries the socket's own host and never this one.
    never: Option<&'static str>,
}

/// The addresses a create can arrive at (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "a create that reached this emulator at no address of its own",
        name: "reached-none-clb",
        scheme: None,
        headers: &[],
        never: None,
    },
    Row {
        case: "a create that reached a loopback address of this emulator",
        name: "reached-loopback-clb",
        scheme: Some("internet-facing"),
        headers: &[("host", "127.0.0.1:9297")],
        never: None,
    },
    Row {
        case: "a create that reached this emulator by the loopback name",
        name: "reached-by-name-clb",
        scheme: Some("internal"),
        headers: &[("host", "localhost:9297")],
        never: None,
    },
    Row {
        case: "a create whose address a front end states",
        name: "reached-forwarded-clb",
        scheme: Some("internal"),
        headers: &[
            ("host", "127.0.0.1:9297"),
            ("x-forwarded-host", "localhost"),
            ("x-forwarded-port", "9297"),
        ],
        never: None,
    },
    Row {
        case: "a create carrying a host of somebody else's",
        name: "reached-elsewhere-clb",
        scheme: Some("internet-facing"),
        headers: &[("host", "clb.example.invalid:443")],
        never: Some("clb.example.invalid"),
    },
];

/// Create the load balancer `row` describes and answer the value it published as its `DNSName`.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param("AvailabilityZones.member.1", &format!("{REGION}a")),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call_reaching(router, REGION, row.headers, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.case, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create must answer a DNSName, got {}",
            row.case, created.body
        )
    })
}

/// What `DescribeLoadBalancers` reports as `DNSName` for one row's load balancer.
async fn described(router: &MultiServiceRouter, row: &Row) -> Option<String> {
    let read = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", row.name)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {:?}: DescribeLoadBalancers must answer 200, got {}",
        row.case, read.body
    );
    let doc = parse(&read.body);
    members(read.result(&doc), "LoadBalancerDescriptions")
        .into_iter()
        .find(|description| kid_text(description, "LoadBalancerName").as_deref() == Some(row.name))
        .and_then(|description| kid_text(description, "DNSName"))
}

/// RULE: see the module docs — whatever address a create reached this emulator at, the value it
/// publishes is a port-free DNS name of that load balancer, a client carrying that value as its
/// `Host` is answered by that load balancer, and a later read reports the very same value.
#[tokio::test]
async fn the_published_dns_name_is_an_address_the_client_can_reach() {
    let (router, engine) = emulator_with_ec2_served_at(ENDPOINT);
    let mut published_values: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let published = create(&router, row).await;

        // A DNS host name: no scheme, no path, one case, no port, never a zone AWS serves — and
        // a socket of its own opened beside it.
        let socket = dialled_authority(&engine, REGION, row.name);
        assert_published_address_reaches(case, &published, &socket);

        // The host a caller wrote is never published as the load balancer's own.
        if let Some(never) = row.never {
            assert!(
                !published.contains(never),
                "case {case:?}: no host a caller stated may be published, got {published:?}"
            );
        }

        // A client that was handed the value carries it as its `Host` and is answered by the load
        // balancer that published it: nothing is registered, so what it answers is its own "no
        // instance to send this to", which a load balancer the value named otherwise could not
        // answer at all. Both the value as it stands and the value completed with the listener's
        // own port reach that listener, which is what makes a second listener addressable.
        for addressed in [published.clone(), format!("{published}:80")] {
            let dialled = dial_http(&socket, &addressed, "/", None).await;
            assert_eq!(
                dialled.status, NO_INSTANCE,
                "case {case:?}: a request carrying {addressed:?} as its Host must be answered by \
                 the load balancer that published it, got {}",
                dialled.status
            );
        }

        // And a client that kept nothing of the create reads the same name back.
        let reported = described(&router, row).await;
        assert_eq!(
            reported.as_deref(),
            Some(published.as_str()),
            "case {case:?}: a describe must report the name the create published, got \
             {reported:?}"
        );
        published_values.push(published);
    }

    // The name names ONE load balancer, so no two of them share it.
    let distinct: std::collections::BTreeSet<&String> = published_values.iter().collect();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "each load balancer must publish a name of its own, got {published_values:?}"
    );
}

/// RULE, the unserved half: an emulator served on no endpoint of its own publishes the same
/// port-free name for the load balancer — the name sits in the zone a resolver answers with the
/// interface the core binds on — and the socket it opened beside it answers for it.
#[tokio::test]
async fn an_emulator_served_on_no_endpoint_publishes_the_socket_it_opened() {
    const CASE: &str = "an emulator served on no endpoint of its own";
    const NAME: &str = "unserved-endpoint-clb";

    let (router, engine) = super::wire::emulator_with_ec2();
    let row = Row {
        case: CASE,
        name: NAME,
        scheme: Some("internal"),
        headers: &[],
        never: None,
    };
    let published = create(&router, &row).await;
    assert_published_address(CASE, &published);
    let socket = dialled_authority(&engine, REGION, NAME);
    assert_ne!(
        published, socket,
        "case {CASE:?}: the published value is the load balancer's name, not the socket opened \
         beside it"
    );
    let dialled = dial_http(&socket, &published, "/", None).await;
    assert_eq!(
        dialled.status, NO_INSTANCE,
        "case {CASE:?}: a request carrying {published:?} as its Host must be answered by the load \
         balancer that published it, got {}",
        dialled.status
    );
}
