// SPDX-License-Identifier: CC0-1.0

//! Composing a URL out of the value a Classic load balancer publishes, for EACH of its
//! listeners.
//!
//! RULE: **`CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer" — the one
//! address a Classic client is handed, reported again on every `LoadBalancerDescription` — so it
//! is a DNS HOST NAME carrying NO PORT: a client resolves it and then connects to the
//! `LoadBalancerPort` of the listener it means to reach, which makes `http://<DNSName>/` and
//! `http://<DNSName>:<LoadBalancerPort>/` both well-formed URLs, and the port the client appends
//! is what decides which listener serves its request.**
//!
//! That is what a value carrying a port cannot do: appending a listener's port to an authority
//! that already ends in `:<port>` yields a string that is not a URL with a host at all, so a
//! client can address no second listener through it — the reason the member is a name and the
//! socket this emulator opens beside it ([`super::wire::dialled_authority`]) is a separate
//! address.
//!
//! Each row creates a load balancer with TWO HTTP listeners forwarding to two different
//! `InstancePort`s, exactly ONE of which the registered backend really serves, so which listener
//! a request reached is visible in the answer: the backend's own document through the listener
//! that forwards to the port it serves, and the load balancer's own "the connection to the
//! instance could not be established" through the one that forwards to a port nothing listens on.
//!
//! The rows span what the rule generalises over: which of the two listeners serves the backend
//! (the lower-numbered one and the higher-numbered one, so the port in the address decides rather
//! than the order the listeners were created in), the listener ports themselves (the default 80
//! beside 8080, and two ports neither of which is a default), and the `Scheme` (the default
//! internet-facing one and `internal`, whose published name carries the `internal-` prefix).
//!
//! Nothing here asserts on how long anything took: the health checks a registration owes are
//! placed in the past through the store and then POLLED for until a generous deadline, which is
//! the condition — a registered backend reporting `InService` — every row needs before its
//! traffic is relayed at all.

use std::time::Duration;

use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::service::data_plane::{
    INSTANCE_UNREACHABLE_STATUS, NO_IN_SERVICE_INSTANCE_STATUS,
};
use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::{
    HEALTH_CHECK_SPAN, HEALTH_IN_SERVICE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    age_registrations, assert_published_address, assert_published_name, call, dial_http,
    dialled_authority, emulator_with_ec2_served_at, kid_text, launch_backend, members, param,
    parse, serving_user_data, settle_ec2_transition, SERVED_BODY,
};

/// The region every call below is signed for, and the zone every load balancer and backend of
/// this suite is placed in: a node serves the instances of its own zone while
/// `CrossZoneLoadBalancing` is at its modelled default.
const REGION: &str = "us-east-1";
const ZONE: &str = "us-east-1a";

/// The address this emulator's own API is served at, which is the position a running emulator is
/// in: the name it publishes is served at this very endpoint, by the `Host` a client carries.
const ENDPOINT: &str = "https://127.0.0.1:9297";

/// The port each backend of this suite really serves, and the document it holds there: the port
/// one of the two listeners forwards traffic to, and the target every health check asks for.
const SERVED_PORT: i32 = 9000;
const SERVED_PATH: &str = "/ping";

/// A port NOTHING of this emulator listens on, which the other listener forwards traffic to: a
/// request that reaches that listener earns the load balancer's own
/// [`INSTANCE_UNREACHABLE_STATUS`] rather than a backend's answer.
const DEAD_PORT: i32 = 9100;

/// The thresholds every health check below is configured with, at the lower bound the two members
/// are modelled with (`@range(min: 2, max: 10)`).
const THRESHOLD: i32 = 2;

/// How long a row waits for the condition it needs — the registration reaching `InService` —
/// before failing. Generous: the verdict is owed as soon as the checks placed in the past have
/// fallen due, and this bound only has to outlast a loaded machine.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often the wait looks again. The wait is for the CONDITION, never for a span.
const POLL_EVERY: Duration = Duration::from_millis(50);

/// One row: a load balancer with two listeners, one of which forwards to the port its backend
/// serves.
struct Row {
    /// What this row exercises, as every assertion below names it.
    case: &'static str,
    /// The load balancer's own name, within what `AccessPointName` allows.
    name: &'static str,
    /// `Scheme`, or `None` for a create that names none (the documented `internet-facing`).
    scheme: Option<&'static str>,
    /// Whether the name this row publishes carries the `internal-` prefix, which is what the
    /// `internal` scheme puts in it.
    internal: bool,
    /// The `LoadBalancerPort` of the listener that forwards to [`SERVED_PORT`].
    serving_port: i32,
    /// The `LoadBalancerPort` of the listener that forwards to [`DEAD_PORT`].
    dead_port: i32,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "the lower-numbered listener serves the backend",
        name: "listener-low-serves",
        scheme: None,
        internal: false,
        serving_port: 80,
        dead_port: 8080,
    },
    Row {
        case: "the higher-numbered listener serves the backend",
        name: "listener-high-serves",
        scheme: Some("internet-facing"),
        internal: false,
        serving_port: 8080,
        dead_port: 80,
    },
    Row {
        case: "an internal load balancer on two non-default ports",
        name: "listener-internal-ports",
        scheme: Some("internal"),
        internal: true,
        serving_port: 8081,
        dead_port: 9090,
    },
];

/// One answered data-plane request: the status the client was handed and the body with it.
#[derive(Debug)]
struct Answered {
    status: u16,
    body: String,
}

/// Send one request to `authority` — the value a client composed out of the published name, with
/// or without a listener's port — carrying it as the request's `Host` and no AWS credential, on
/// the endpoint this emulator is reached on.
async fn addressed(router: &MultiServiceRouter, authority: &str, path: &str) -> Answered {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{authority}{path}"))
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("the data-plane request is well formed");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).into_owned(),
    }
}

/// The same request over a real TCP connection to the socket opened beside the published name,
/// carrying the composed authority as its `Host` — what a client of this emulator's own does.
async fn dialled(socket: &str, authority: &str, path: &str) -> Answered {
    let answered = dial_http(socket, authority, path, None).await;
    Answered {
        status: answered.status,
        body: answered.body,
    }
}

/// Create the row's load balancer with its two listeners and answer the value it published as its
/// `DNSName`.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param(
            "Listeners.member.1.LoadBalancerPort",
            &row.serving_port.to_string(),
        ),
        param("Listeners.member.1.InstancePort", &SERVED_PORT.to_string()),
        param("Listeners.member.2.Protocol", "HTTP"),
        param(
            "Listeners.member.2.LoadBalancerPort",
            &row.dead_port.to_string(),
        ),
        param("Listeners.member.2.InstancePort", &DEAD_PORT.to_string()),
        param("AvailabilityZones.member.1", ZONE),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call(router, REGION, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.case, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, created.body))
}

/// What `DescribeLoadBalancers` reports as `DNSName` for the row's load balancer — what a client
/// that kept nothing of the create reads.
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

/// Configure the row's health check on the port its backend serves and register that backend.
async fn configure_and_register(router: &MultiServiceRouter, row: &Row, instance_id: &str) {
    let configured = call(
        router,
        REGION,
        "ConfigureHealthCheck",
        &[
            param("LoadBalancerName", row.name),
            param(
                "HealthCheck.Target",
                &format!("HTTP:{SERVED_PORT}{SERVED_PATH}"),
            ),
            param("HealthCheck.Interval", "5"),
            param("HealthCheck.Timeout", "2"),
            param("HealthCheck.HealthyThreshold", &THRESHOLD.to_string()),
            param("HealthCheck.UnhealthyThreshold", &THRESHOLD.to_string()),
        ],
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "case {:?}: ConfigureHealthCheck must answer 200, got {}",
        row.case, configured.body
    );
    let registered = call(
        router,
        REGION,
        "RegisterInstancesWithLoadBalancer",
        &[
            param("LoadBalancerName", row.name),
            param("Instances.member.1.InstanceId", instance_id),
        ],
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "case {:?}: RegisterInstancesWithLoadBalancer must answer 200, got {}",
        row.case, registered.body
    );
}

/// The `State` the load balancer reports for `instance_id` now.
async fn reported_state(router: &MultiServiceRouter, row: &Row, instance_id: &str) -> String {
    let answer = call(
        router,
        REGION,
        "DescribeInstanceHealth",
        &[
            param("LoadBalancerName", row.name),
            param("Instances.member.1.InstanceId", instance_id),
        ],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {:?}: DescribeInstanceHealth must answer 200, got {}",
        row.case, answer.body
    );
    let doc = parse(&answer.body);
    members(answer.result(&doc), "InstanceStates")
        .first()
        .and_then(|member| kid_text(member, "State"))
        .unwrap_or_default()
}

/// Look again until the registration reports the state a backend that ANSWERS its checks earns,
/// or the deadline passes. The wait is for that condition: how long it takes is the clock's, and
/// nothing here asserts on how long it took.
async fn wait_in_service(router: &MultiServiceRouter, row: &Row, instance_id: &str) {
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    let mut last = reported_state(router, row, instance_id).await;
    while last != HEALTH_IN_SERVICE.state {
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {:?}: the registered backend must reach {:?}, last read {last:?}",
            row.case,
            HEALTH_IN_SERVICE.state
        );
        tokio::time::sleep(POLL_EVERY).await;
        last = reported_state(router, row, instance_id).await;
    }
}

/// The URL a client composes out of the published name for the listener on `port`, asserted to be
/// a URL with that very host and port — which is what a published value carrying a port of its own
/// could not be.
fn composed_url(case: &str, published: &str, port: i32, path: &str) -> String {
    let url = format!("http://{published}:{port}{path}");
    let parsed = url
        .parse::<http::Uri>()
        .unwrap_or_else(|error| panic!("case {case:?}: {url:?} must be a URL: {error}"));
    assert_eq!(
        parsed.host(),
        Some(published),
        "case {case:?}: {url:?} must be a URL whose host is the published name"
    );
    assert_eq!(
        parsed.port_u16().map(i32::from),
        Some(port),
        "case {case:?}: {url:?} must address the listener's own port"
    );
    url
}

/// RULE: see the module docs — the published `DNSName` carries no port, a client composes one URL
/// per listener out of it, and the port it appends decides which listener serves the request.
#[tokio::test]
async fn the_published_dns_name_addresses_each_listener_by_its_own_port() {
    let (router, engine) = emulator_with_ec2_served_at(ENDPOINT);
    for row in ROWS {
        let case = row.case;
        let published = create(&router, row).await;

        // The value is the load balancer's own NAME: port-free, dotted, in this emulator's own
        // zone, carrying the `internal-` text for the `internal` scheme alone — and the socket
        // opened beside it is a separate address, not the published value.
        assert_published_address(case, &published);
        assert_published_name(case, &published, row.name, row.internal);
        let socket = dialled_authority(&engine, REGION, row.name);
        assert_ne!(
            published, socket,
            "case {case:?}: the socket opened beside the name is not the published value"
        );
        // A client that kept nothing of the create reads the very same value.
        let reported = described(&router, row).await;
        assert_eq!(
            reported.as_deref(),
            Some(published.as_str()),
            "case {case:?}: a describe must report the name the create published, got {reported:?}"
        );

        // Nothing is registered yet: every listener answers the load balancer's own "no instance
        // to send this to", which is the load balancer answering on that address at all.
        for port in [row.serving_port, row.dead_port] {
            let url = composed_url(case, &published, port, SERVED_PATH);
            let answered = addressed(&router, &format!("{published}:{port}"), SERVED_PATH).await;
            assert_eq!(
                answered.status, NO_IN_SERVICE_INSTANCE_STATUS,
                "case {case:?}: {url:?} must be answered by the load balancer before anything is \
                 registered, got {answered:?}"
            );
        }

        // One backend, serving on ONE of the two ports the listeners forward to, registered and
        // checked until the load balancer reports it in service.
        let instance_id = launch_backend(
            &router,
            REGION,
            Some(ZONE),
            case,
            Some(&serving_user_data(SERVED_PORT, &[SERVED_PATH])),
        )
        .await;
        settle_ec2_transition().await;
        configure_and_register(&router, row, &instance_id).await;
        // The checks the registration owes, placed in the past rather than waited for.
        age_registrations(&engine, REGION, row.name, HEALTH_CHECK_SPAN * 4);
        wait_in_service(&router, row, &instance_id).await;

        // The port the client appended decides the listener: the one forwarding to the port the
        // backend serves relays that backend's own document, and the one forwarding to a port
        // nothing listens on answers the load balancer's own "connection could not be
        // established".
        let relayed = composed_url(case, &published, row.serving_port, SERVED_PATH);
        let answered = addressed(
            &router,
            &format!("{published}:{}", row.serving_port),
            SERVED_PATH,
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: {relayed:?} must relay the backend's own answer, got {answered:?}"
        );
        assert!(
            answered.body.contains(SERVED_BODY),
            "case {case:?}: {relayed:?} must carry the backend's own document, got {answered:?}"
        );
        let unreachable = composed_url(case, &published, row.dead_port, SERVED_PATH);
        let answered = addressed(
            &router,
            &format!("{published}:{}", row.dead_port),
            SERVED_PATH,
        )
        .await;
        assert_eq!(
            answered.status, INSTANCE_UNREACHABLE_STATUS,
            "case {case:?}: {unreachable:?} must reach the listener forwarding to a port nothing \
             serves, got {answered:?}"
        );

        // The value AS IT STANDS, with no port at all, reaches the load balancer's
        // lowest-numbered listener — which is the listener a client that composed
        // `http://<DNSName>/` addressed.
        let lowest = row.serving_port.min(row.dead_port);
        let expected = match lowest == row.serving_port {
            true => 200,
            false => INSTANCE_UNREACHABLE_STATUS,
        };
        let answered = addressed(&router, &published, SERVED_PATH).await;
        assert_eq!(
            answered.status, expected,
            "case {case:?}: http://{published}{SERVED_PATH} must reach the listener on {lowest}, \
             got {answered:?}"
        );

        // And the same composed address over a real connection to the socket opened beside the
        // name: a client of this emulator's own dials that socket and carries the composed value
        // as its `Host`.
        let answered = dialled(
            &socket,
            &format!("{published}:{}", row.serving_port),
            SERVED_PATH,
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: {relayed:?} dialled on the load balancer's own socket must relay the \
             backend's answer, got {answered:?}"
        );
    }
}
