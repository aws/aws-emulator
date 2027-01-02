// SPDX-License-Identifier: CC0-1.0

//! The wire harness this crate's suites share: the emulator under test, one awsQuery
//! call, and a reader for the XML envelope it answers with.
//!
//! Every assertion in this crate's suites goes through the awsQuery wire protocol on the
//! multi-service router — the same path `core/router` serves — so what is checked is the
//! emulator's HTTP behaviour, not a handler called directly.
//!
//! What a health check of a registered instance observes is a fact Amazon EC2 owns, so the
//! harness also assembles the two services on ONE engine ([`emulator_with_ec2`]), sends an
//! ec2Query call ([`ec2_call`]), launches a backend through EC2's own API
//! ([`launch_instance`]), moves one through EC2's own API and waits out the move EC2 owes it
//! ([`move_instance`], [`settle_ec2_transition`]) and places a registration's stored instant
//! in the past ([`age_registration`], and [`age_registrations`] for every registration of
//! one load balancer) — once here, because every suite that drives an instance's health
//! needs the same ones.
//!
//! Declared in `tests/all.rs` alongside the suites that use it, so there is ONE request
//! builder and ONE envelope reader rather than a copy per suite.

use base64::Engine as _;
use bytes::Bytes;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;
use service_com_amazonaws_ec2_amazonec2::state::TRANSITION_DELAY;
use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::ComAmazonawsElasticloadbalancingElasticloadbalancingV7State as ElbState;
use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::HEALTH_CHECK_SPAN;
use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::Duration;

/// The service's model version, as every awsQuery request carries it.
pub(crate) const API_VERSION: &str = "2012-06-01";

/// The API version an ec2Query body names, as an EC2 client sends it.
pub(crate) const EC2_API_VERSION: &str = "2016-11-15";

/// The emulator under test: ONE shared engine with this service mounted on the
/// multi-service router, exactly as the production router assembles it.
pub(crate) fn emulator() -> MultiServiceRouter {
    emulator_with_engine().0
}

/// The same emulator, plus the shared engine it was mounted on — the handle a suite
/// needs to read this service's stored state, or to place a stored instant in the past so
/// a transition the clock owes is due without waiting for it.
pub(crate) fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router
        .set_request_authentication(false)
        .register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// The emulator with Amazon EC2 mounted BESIDE this service on the same engine, which is
/// how the production router assembles them: a load balancer's health checks read the EC2
/// inventory of that one engine, so a suite that drives an instance's health needs both
/// services behind one front door.
pub(crate) fn emulator_with_ec2() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router
        .set_request_authentication(false)
        .register_service(EmulatedService::new(Arc::clone(&engine)))
        .register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// POST one ec2Query action, signed for `region` and for the `ec2` service so the router
/// hands it to the EC2 emulator.
pub(crate) async fn ec2_call(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> Wire {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (key, value) in params {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/ec2/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Wire {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: String::from_utf8(response.body().to_vec()).expect("a UTF-8 XML body"),
    }
}

/// The AMI a launch below names. Any well-formed image id: what a health check turns on is
/// the state EC2 reports for the instance and the server its own guest runs, not the image it
/// came from.
pub(crate) const AMI: &str = "ami-0123456789abcdef0";

/// The directory a backend launched by [`serving_user_data`] serves, and the body each
/// document it holds carries.
const SERVED_ROOT: &str = "/srv/site";
/// The document body a backend launched by [`serving_user_data`] serves, which is what a
/// client reaches that backend through a load balancer receives.
pub(crate) const SERVED_BODY: &str = "ok";

/// The user data a launch carries to leave its instance SERVING HTTP on `port`, with a
/// document at each path of `paths`.
///
/// A load balancer's health check connects to the port its `HealthCheck$Target` names and —
/// for an HTTP or HTTPS target — asks for that target's ping path there, so a backend that
/// ANSWERS its checks is an instance whose own program started a server on that port holding
/// that document. The program is a cloud-config `bootcmd`, the commands the init system runs
/// on EVERY boot, so an instance that is stopped and started again serves again: a user-data
/// SCRIPT would run on the first boot only, as cloud-init runs one
/// (`service_com_amazonaws_ec2_amazonec2::state::guest_user_data`). What it starts is the
/// interpreter's own HTTP server module over the directory holding those documents
/// (`…::state::guest_services`).
pub(crate) fn serving_user_data(port: i32, paths: &[&str]) -> String {
    let mut program = format!("#cloud-config\nbootcmd:\n  - mkdir -p {SERVED_ROOT}\n");
    for path in paths {
        let document = path.trim_start_matches('/');
        program.push_str(&format!(
            "  - echo {SERVED_BODY} > {SERVED_ROOT}/{document}\n"
        ));
    }
    program.push_str(&format!(
        "  - python3 -m http.server {port} --directory {SERVED_ROOT}\n"
    ));
    program
}

/// Launch ONE instance in `region` through EC2's OWN API and answer the id EC2 minted for
/// it, so a backend a suite registers is a real EC2 resource rather than an id made up here.
pub(crate) async fn launch_instance(
    router: &MultiServiceRouter,
    region: &str,
    label: &str,
) -> String {
    launch_backend(router, region, None, label, None).await
}

/// [`launch_instance`], carrying `user_data` — the program its guest runs when it comes up,
/// which is what leaves a backend serving ([`serving_user_data`]).
pub(crate) async fn launch_serving_instance(
    router: &MultiServiceRouter,
    region: &str,
    label: &str,
    user_data: &str,
) -> String {
    launch_backend(router, region, None, label, Some(user_data)).await
}

/// The ONE launch every helper above goes through: an instance of [`AMI`], optionally placed
/// in the Availability Zone `zone` names — the placement a launch asks for through
/// `Placement.AvailabilityZone`, which is what decides whether a load balancer node may send
/// it a request while cross-zone load balancing is off — and optionally carrying `user_data`.
pub(crate) async fn launch_backend(
    router: &MultiServiceRouter,
    region: &str,
    zone: Option<&str>,
    label: &str,
    user_data: Option<&str>,
) -> String {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    if let Some(zone) = zone {
        params.push(param("Placement.AvailabilityZone", zone));
    }
    if let Some(user_data) = user_data {
        // `RunInstances$UserData` is base64, as an SDK sends it.
        params.push(param(
            "UserData",
            &::base64::engine::general_purpose::STANDARD.encode(user_data),
        ));
    }
    let launched = ec2_call(router, region, "RunInstances", &params).await;
    assert_eq!(
        launched.status, 200,
        "case {label:?}: RunInstances must answer 200, got {}",
        launched.body
    );
    find(parse(&launched.body).root_element(), "instanceId")
        .and_then(Element::text)
        .unwrap_or_else(|| panic!("case {label:?}: RunInstances reported no instance"))
        .to_string()
}

/// Place the stored registration of `instance_id` with `load_balancer_name` so that exactly
/// `checks` of the health checks it owes have fallen due NOW, with half a cadence of margin
/// either side.
///
/// ABSOLUTE, where [`age_registration`] is relative: the instant is computed from the clock
/// at the moment of the call, so how many checks a following read settles does not depend on
/// how long the suite itself took to get here. That is what a suite asserting a verdict has
/// NOT been reached yet needs — one extra check of the same observation can reach it — and
/// nothing is slept for either way.
pub(crate) fn place_registration(
    engine: &engine::InMemoryEngine,
    region: &str,
    load_balancer_name: &str,
    instance_id: &str,
    checks: u32,
) {
    let state = engine.state::<ElbState>();
    let mut guard = state.lock();
    let record = guard
        .load_balancers_in_mut(region)
        .and_then(|records| records.get_mut(load_balancer_name))
        .unwrap_or_else(|| panic!("case {load_balancer_name:?}: no stored load balancer"));
    // A check falls due one cadence after the registration and one per cadence after that,
    // so `checks` of them are due for a registration made `checks` cadences and half of one
    // ago — and the half cadence is the margin on either side of that count.
    let behind = HEALTH_CHECK_SPAN
        .saturating_mul(checks)
        .saturating_add(HEALTH_CHECK_SPAN / 2);
    let at = std::time::SystemTime::now()
        .checked_sub(behind)
        .unwrap_or_else(|| panic!("case {load_balancer_name:?}: cannot place {instance_id}"));
    assert!(
        record.instances.restamp(instance_id, at),
        "case {load_balancer_name:?}: {instance_id} must still be registered"
    );
}

/// Move the stored registration of `instance_id` with `load_balancer_name` `back` into the
/// past, so the health checks the clock owes it are due without a suite waiting for them.
///
/// The registrations beside it are left where they are, which is how one answer comes to
/// carry registrations at different points of their timelines.
pub(crate) fn age_registration(
    engine: &engine::InMemoryEngine,
    region: &str,
    load_balancer_name: &str,
    instance_id: &str,
    back: Duration,
) {
    let state = engine.state::<ElbState>();
    let mut guard = state.lock();
    let record = guard
        .load_balancers_in_mut(region)
        .and_then(|records| records.get_mut(load_balancer_name))
        .unwrap_or_else(|| panic!("case {load_balancer_name:?}: no stored load balancer"));
    let at = record
        .instances
        .registered_at(instance_id)
        .unwrap_or_else(|| {
            panic!("case {load_balancer_name:?}: {instance_id} carries no registration")
        });
    let moved = at.checked_sub(back).unwrap_or_else(|| {
        panic!("case {load_balancer_name:?}: {instance_id} cannot be aged by {back:?}")
    });
    assert!(
        record.instances.restamp(instance_id, moved),
        "case {load_balancer_name:?}: {instance_id} must still be registered"
    );
}

/// [`age_registration`] for EVERY instance registered with one load balancer.
pub(crate) fn age_registrations(
    engine: &engine::InMemoryEngine,
    region: &str,
    load_balancer_name: &str,
    back: Duration,
) {
    let registered: Vec<String> = {
        let state = engine.state::<ElbState>();
        let guard = state.lock();
        guard
            .load_balancers_in(region)
            .and_then(|records| records.get(load_balancer_name))
            .unwrap_or_else(|| panic!("case {load_balancer_name:?}: no stored load balancer"))
            .instances
            .iter()
            .cloned()
            .collect()
    };
    for instance_id in registered {
        age_registration(engine, region, load_balancer_name, &instance_id, back);
    }
}

/// Drive one EC2 instance-state action over `instance_id` through EC2's OWN API and let the
/// move EC2 owes it fall due, so the state EC2 reports afterwards is the terminal one the
/// action asked for.
pub(crate) async fn move_instance(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    action: &str,
    instance_id: &str,
) {
    let moved = ec2_call(router, region, action, &[param("InstanceId.1", instance_id)]).await;
    assert_eq!(
        moved.status, 200,
        "case {case:?}: {action} must answer 200, got {}",
        moved.body
    );
    settle_ec2_transition().await;
}

/// Wait until a state change EC2 started before now has certainly fallen due. Derived from
/// EC2's own span, not a literal, so the two cannot drift.
pub(crate) async fn settle_ec2_transition() {
    ::tokio::time::sleep(TRANSITION_DELAY + Duration::from_millis(200)).await;
}

/// Send one unsigned HTTP request through the emulator's OWN front door, carrying `host` as the
/// request's `Host` — which is what a client that resolved a published DNS name does, since that
/// name leads to the address this emulator is reached at — and answer the status.
///
/// Here, once, because every suite that addresses a published name at the emulator's own
/// endpoint sends the same request.
pub(crate) async fn front_door_status(router: &MultiServiceRouter, host: &str) -> u16 {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{host}/"))
        .header("host", host)
        .body(Bytes::new())
        .expect("the data-plane request is well formed");
    router.dispatch(request).await.status().as_u16()
}

/// One answer a client read off a connection it DIALLED: the status line's status, the body
/// after the headers, and the `Set-Cookie` field the answer carried.
///
/// Here, once, because every suite that dials a load balancer's own socket reads the same
/// three things off it ([`dial_http`]).
pub(crate) struct Dialled {
    pub(crate) status: u16,
    pub(crate) body: String,
    pub(crate) set_cookie: Option<String>,
}

/// DIAL the socket `authority` answers at and speak ONE HTTP/1.1 request on it, carrying
/// `host` as the request's `Host` — the address the load balancer published — and the `Cookie`
/// field a client that holds a pin carries back. No AWS credential: this is the request a
/// client that holds nothing but `DNSName` sends.
///
/// The address dialled is THIS MACHINE's own: the port is read off `authority` and the host is
/// the loopback literal, which is the only interface a core-owned listener binds. The answer
/// closes the connection (`Connection: close`), so it is read to end of stream rather than
/// framed here.
pub(crate) async fn dial_http(
    authority: &str,
    host: &str,
    target: &str,
    cookie: Option<&str>,
) -> Dialled {
    use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let port = authority
        .parse::<std::net::SocketAddr>()
        .unwrap_or_else(|error| panic!("case dial {authority:?}: not an address: {error}"))
        .port();
    let mut stream = ::tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap_or_else(|error| panic!("case dial {authority:?}: cannot connect: {error}"));
    let mut request = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    if let Some(cookie) = cookie {
        request.push_str(&format!("Cookie: {cookie}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case dial {authority:?}: cannot write: {error}"));
    let mut answered = Vec::new();
    stream
        .read_to_end(&mut answered)
        .await
        .unwrap_or_else(|error| panic!("case dial {authority:?}: cannot read: {error}"));
    let text = String::from_utf8_lossy(&answered).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
    let body = body.to_string();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case dial {authority:?}: no status line in {text:?}"));
    let set_cookie = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, value)| value.trim().to_string());
    Dialled {
        status,
        body,
        set_cookie,
    }
}

/// One wire answer: the HTTP status, the `Content-Type` it was answered with, and the XML
/// body.
pub(crate) struct Wire {
    pub(crate) status: u16,
    /// The answer's `Content-Type` header, or an empty string when it carries none. An
    /// awsQuery answer — success or refusal — is XML, so a suite that asserts a refusal is
    /// readable by an awsQuery client asserts this too.
    pub(crate) content_type: String,
    pub(crate) body: String,
}

impl Wire {
    /// The `<Code>` of an `<ErrorResponse>` envelope.
    pub(crate) fn error_code(&self) -> String {
        let doc = parse(&self.body);
        find(doc.root_element(), "Code")
            .and_then(Element::text)
            .unwrap_or_default()
            .to_string()
    }

    /// The `<{Operation}Result>` element of a success envelope.
    pub(crate) fn result<'a>(&self, doc: &'a Element) -> &'a Element {
        assert_eq!(
            self.status, 200,
            "expected a success envelope, got {}",
            self.body
        );
        doc.root_element()
            .children()
            .find(|node| node.name.ends_with("Result"))
            .unwrap_or_else(|| panic!("no …Result element in {}", self.body))
    }
}

/// Percent-encode one `application/x-www-form-urlencoded` component: every byte outside
/// RFC 3986's unreserved set (`A-Za-z0-9` and `-`, `_`, `.`, `~`) becomes `%XX`.
pub(crate) fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// POST one awsQuery action, signed for `region` so the service resolves that region
/// from the request's SigV4 credential scope.
///
/// The envelope names this model's own API version; a suite that drives the shared
/// endpoint's OTHER version uses [`call_at_version`].
pub(crate) async fn call(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> Wire {
    call_at_version(router, region, action, Some(API_VERSION), params).await
}

/// POST one awsQuery action at the API version its envelope names — or with no `Version`
/// field at all when `version` is `None`.
///
/// The version is the other half of an awsQuery routing key, and this endpoint serves two
/// API versions out of two models (`src/service/api_version.rs`), so a suite that pins
/// which model answers varies it. [`call`] is this call at this model's own version, which
/// is what every other suite sends.
pub(crate) async fn call_at_version(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    version: Option<&str>,
    params: &[(String, String)],
) -> Wire {
    post(router, region, &[], action, version, params).await
}

/// POST one awsQuery action carrying `headers` as well — the fields a request states the
/// address it REACHED this emulator at in (`Host`, and what a forwarding front end states).
///
/// A suite that varies where the caller reached this emulator sends its calls through this;
/// [`call`] is the same call stating nothing of its own address, which is how every other
/// suite's calls arrive.
pub(crate) async fn call_reaching(
    router: &MultiServiceRouter,
    region: &str,
    headers: &[(&str, &str)],
    action: &str,
    params: &[(String, String)],
) -> Wire {
    post(router, region, headers, action, Some(API_VERSION), params).await
}

/// The one request builder both of the above use: the signed awsQuery envelope, plus whatever
/// headers the caller states.
async fn post(
    router: &MultiServiceRouter,
    region: &str,
    headers: &[(&str, &str)],
    action: &str,
    version: Option<&str>,
    params: &[(String, String)],
) -> Wire {
    let mut body = format!("Action={}", form_encode(action));
    if let Some(version) = version {
        body.push_str(&format!("&Version={}", form_encode(version)));
    }
    for (key, value) in params {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/elasticloadbalancing/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .header("content-type", "application/x-www-form-urlencoded");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Wire {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: String::from_utf8(response.body().to_vec()).expect("a UTF-8 XML body"),
    }
}

/// The emulator with Amazon EC2 beside it, SERVED at `endpoint` — the base URL
/// `OperationContext::endpoint` reports, which is what a running emulator's data port records
/// through `EmulatorService::serving_at`.
///
/// A suite that varies the address this emulator's API is reached at builds its emulator here.
/// [`emulator_with_ec2`] is the same emulator served on no port at all, which is the position a
/// host that embeds it in its own process is in — and a load balancer publishes the address of
/// its OWN socket either way.
pub(crate) fn emulator_with_ec2_served_at(
    endpoint: &str,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = emulator_with_ec2();
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(endpoint)
            .unwrap_or_else(|| panic!("{endpoint:?} is an endpoint base URL")),
    );
    (router, engine)
}

/// The `host:port` a client of this emulator's own dials one load balancer at, read off this
/// service's own store.
///
/// Every load balancer is given a socket of its own BESIDE the name it publishes: this is the
/// address the CORE says that socket is dialable at, which a client dials while carrying the
/// published name as its `Host`. It is not what `DNSName` reports.
pub(crate) fn dialled_authority(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    load_balancer_name: &str,
) -> String {
    let state = engine.state::<ElbState>();
    let guard = state.lock();
    guard
        .endpoints
        .get(&(region.to_string(), load_balancer_name.to_string()))
        .and_then(|endpoint| endpoint.dialled_authority())
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!("case {load_balancer_name:?} in {region}: no socket of its own was opened")
        })
}

/// RULE: a load balancer publishes, as its `DNSName`, the NAME Elastic Load Balancing's own
/// form gives it — "the DNS name of the load balancer", the one value a Classic client is handed,
/// which it RESOLVES and then connects to on each listener's own `LoadBalancerPort`. So the value
/// is a DNS HOST NAME: no scheme and no path, written in one case, dotted, one DNS label per
/// part, never an IP literal, never in a zone AWS serves (which resolves nowhere near this
/// process or, worse, at genuine AWS infrastructure) and carrying NO PORT, so that
/// `http://<DNSName>/` and `http://<DNSName>:<LoadBalancerPort>/` are both well-formed. The
/// socket opened BESIDE it ([`dialled_authority`]) is the address a client of this emulator's own
/// dials, and never what the member carries.
///
/// Asserted here, once, because every suite that reads a published address reads the same value:
/// `DNSName` on the create and on every `DescribeLoadBalancers`. [`assert_published_name`] adds
/// what the load balancer's own name and scheme put in it.
pub(crate) fn assert_published_address(case: &str, published: &str) {
    assert!(
        !published.contains("://") && !published.contains('/'),
        "case {case:?}: the published DNSName is a host name, not a URL, got {published:?}"
    );
    assert_eq!(
        published,
        published.to_ascii_lowercase(),
        "case {case:?}: the published DNSName is written in one case, got {published:?}"
    );
    for suffix in service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !published.ends_with(suffix),
            "case {case:?}: the published DNSName must not sit in a zone AWS serves, got \
             {published:?}"
        );
    }
    assert!(
        service_common::data_plane_addressing::addressed_port(Some(published)).is_none(),
        "case {case:?}: the published DNSName carries no port — a client completes it with the \
         listener's own port — got {published:?}"
    );
    assert!(
        published.parse::<std::net::IpAddr>().is_err(),
        "case {case:?}: the published DNSName is a name, not an address, got {published:?}"
    );
    assert_dns_labels(case, published);
}

/// Every part of `published` is a DNS label, and there is more than one of them: the published
/// value is a dotted host name.
fn assert_dns_labels(case: &str, published: &str) {
    let labels: Vec<&str> = published.split('.').collect();
    assert!(
        labels.len() > 1,
        "case {case:?}: the published DNSName is a dotted host name, got {published:?}"
    );
    for label in labels {
        assert!(
            !label.is_empty()
                && label.len() <= service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
            "case {case:?}: every part of a published name is a DNS label, got \
             {label:?} in {published:?}"
        );
    }
}

/// RULE: the name a load balancer publishes is SERVED beside a socket of its own: the published
/// value is the port-free host name ([`assert_published_address`]) and the socket opened for that
/// load balancer is a real port of the interface the core binds its listeners on — an address a
/// client of this emulator's own dials while carrying the published name as its `Host`, and never
/// the value the member carries.
///
/// `published` is the value the create answered, `socket` the `host:port` the core says this
/// load balancer's socket is dialable at ([`dialled_authority`]).
pub(crate) fn assert_published_address_reaches(case: &str, published: &str, socket: &str) {
    assert_published_address(case, published);
    assert!(
        service_common::data_plane_addressing::addressed_port(Some(socket))
            .is_some_and(|port| port > 0),
        "case {case:?}: the load balancer {published:?} must be given a socket of its own, got \
         {socket:?}"
    );
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(
            service_common::data_plane_addressing::host_only(socket)
        ),
        "case {case:?}: the socket {socket:?} of {published:?} must be an address of the \
         interface this emulator binds its listeners on"
    );
    assert_ne!(
        published, socket,
        "case {case:?}: the published DNSName is the load balancer's NAME, not the socket \
         opened beside it"
    );
}

/// The NAME minted for one load balancer, read off this service's own store: the value it
/// publishes as its `DNSName`, which `CanonicalHostedZoneName` reports for a load balancer whose
/// scheme gives it an alias target.
///
/// Read from the store because an `internal` load balancer reports no alias target at all, so
/// there is no member on the wire that carries the name for every row.
pub(crate) fn published_name(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    load_balancer_name: &str,
) -> String {
    let state = engine.state::<ElbState>();
    let guard = state.lock();
    guard
        .load_balancers_in(region)
        .and_then(|records| records.get(load_balancer_name))
        .map(|record| record.dns_name.clone())
        .unwrap_or_else(|| {
            panic!("case {load_balancer_name:?} in {region}: no load balancer of that name")
        })
}

/// RULE: the name a load balancer publishes — the value its `DNSName` carries, which
/// `CanonicalHostedZoneName` reports and a Route 53 alias record is pointed at — is a DNS
/// HOST NAME: port-less and dotted, one DNS label per part, written in one case, never in a
/// zone AWS serves, and carrying the fixed `internal-` text ahead of the load balancer's own
/// name when and only when `Scheme` is `internal`.
///
/// Stated here, once, so every suite that reads that name holds it to the same rule.
pub(crate) fn assert_published_name(
    case: &str,
    name: &str,
    load_balancer_name: &str,
    internal: bool,
) {
    assert!(
        !name.contains("://") && !name.contains('/'),
        "case {case:?}: a published name is a host name, not a URL, got {name:?}"
    );
    assert_eq!(
        name,
        name.to_ascii_lowercase(),
        "case {case:?}: a published name is written in one case, got {name:?}"
    );
    assert!(
        service_common::data_plane_addressing::addressed_port(Some(name)).is_none(),
        "case {case:?}: a published name carries no port, got {name:?}"
    );
    assert!(
        name.parse::<std::net::IpAddr>().is_err(),
        "case {case:?}: a published name is a name, not an IP address, got {name:?}"
    );
    for suffix in service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !name.ends_with(suffix),
            "case {case:?}: a published name must not sit in a zone AWS serves, got {name:?}"
        );
    }
    let labels: Vec<&str> = name.split('.').collect();
    assert!(
        labels.len() > 1,
        "case {case:?}: a published name is a dotted host name, got {name:?}"
    );
    for label in labels {
        assert!(
            !label.is_empty()
                && label.len() <= service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
            "case {case:?}: every part of a published name is a DNS label, got {label:?} in \
             {name:?}"
        );
    }
    // The `internal-` text is the SCHEME's, so it sits ahead of the load balancer's own name
    // and is carried by the `internal` scheme alone.
    let label = service_common::data_plane_addressing::dns_label(load_balancer_name);
    let expected_start = match internal {
        true => format!("internal-{label}-"),
        false => format!("{label}-"),
    };
    assert!(
        name.starts_with(&expected_start),
        "case {case:?}: expected a name beginning {expected_start:?}, got {name:?}"
    );
    if !internal {
        assert!(
            !name.starts_with(&format!("internal-{expected_start}")),
            "case {case:?}: only an internal load balancer carries the \"internal-\" prefix, \
             got {name:?}"
        );
    }
}

/// One form field.
pub(crate) fn param(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One element of a parsed response envelope: its local name, its own character data and
/// its child elements, which is everything these suites assert on.
///
/// The reader below is deliberately tiny and test-only. awsQuery response envelopes are
/// flat element trees with one default `xmlns` and no attributes, comments, CDATA or
/// namespace prefixes, so reading them needs no XML library — and no crates.io XML parser
/// is pulled in for test-only use of it. It is NOT a general XML parser and nothing
/// outside `tests/` uses it.
#[derive(Debug, Default)]
pub(crate) struct Element {
    pub(crate) name: String,
    text: String,
    kids: Vec<Element>,
}

impl Element {
    /// The document's root element, so a caller reads like the envelope it holds.
    pub(crate) fn root_element(&self) -> &Element {
        self
    }

    /// This element's own character data, or `None` when it carries none.
    pub(crate) fn text(&self) -> Option<&str> {
        Some(self.text.as_str()).filter(|text| !text.is_empty())
    }

    pub(crate) fn children(&self) -> impl Iterator<Item = &Element> {
        self.kids.iter()
    }

    /// This element and every element below it, outermost first.
    fn descendants<'a>(&'a self, into: &mut Vec<&'a Element>) {
        into.push(self);
        for kid in &self.kids {
            kid.descendants(into);
        }
    }
}

/// Read a response envelope. Panics with the body when it is not the well-formed element
/// tree the emulator is supposed to answer with.
pub(crate) fn parse(xml: &str) -> Element {
    let mut at = 0usize;
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;

    while at < xml.len() {
        let Some(open) = xml[at..].find('<').map(|offset| at + offset) else {
            break;
        };
        // Character data between two tags belongs to the element that encloses it.
        if open > at {
            if let Some(current) = stack.last_mut() {
                current.text.push_str(&unescape(&xml[at..open]));
            }
        }
        let Some(close) = xml[open..].find('>').map(|offset| open + offset) else {
            panic!("unterminated tag in {xml}");
        };
        let tag = &xml[open + 1..close];
        at = close + 1;

        // `<?xml ...?>` declarations and comments carry nothing these suites read.
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let Some(mut finished) = stack.pop() else {
                panic!("closing tag </{name}> with no open element in {xml}");
            };
            assert_eq!(
                finished.name,
                local_name(name),
                "mismatched closing tag in {xml}"
            );
            finished.text = finished.text.trim().to_string();
            match stack.last_mut() {
                Some(parent) => parent.kids.push(finished),
                None => root = Some(finished),
            }
            continue;
        }
        let self_closing = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        // Attributes (only the envelope's `xmlns`) are not read: the name ends at the
        // first whitespace.
        let name = local_name(tag.split_whitespace().next().unwrap_or_default());
        let element = Element {
            name,
            ..Element::default()
        };
        if self_closing {
            match stack.last_mut() {
                Some(parent) => parent.kids.push(element),
                None => root = Some(element),
            }
        } else {
            stack.push(element);
        }
    }

    assert!(stack.is_empty(), "unclosed element in {xml}");
    root.unwrap_or_else(|| panic!("no element in {xml}"))
}

/// The local part of an element name: the envelope carries one default `xmlns`, so a
/// prefix is dropped rather than resolved.
fn local_name(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

/// The five XML predefined entities, the only escapes an awsQuery envelope carries.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The first descendant whose local name is `tag` (the envelope carries a default
/// xmlns, so only the local name is compared).
pub(crate) fn find<'a>(node: &'a Element, tag: &str) -> Option<&'a Element> {
    let mut all: Vec<&Element> = Vec::new();
    node.descendants(&mut all);
    all.into_iter().find(|candidate| candidate.name == tag)
}

/// The direct child whose local name is `tag`.
pub(crate) fn kid<'a>(node: &'a Element, tag: &str) -> Option<&'a Element> {
    node.children().find(|candidate| candidate.name == tag)
}

/// The `<Message>` of an answer's `<Error>`, or an empty string.
///
/// Here, once, because every suite that asserts a refusal reads it.
pub(crate) fn error_message(answer: &Wire) -> String {
    let doc = parse(&answer.body);
    find(doc.root_element(), "Message")
        .and_then(Element::text)
        .unwrap_or_default()
        .to_string()
}

/// The `<Message>` of an answer's `<Error>` read from the RAW body, byte for byte.
///
/// [`parse`] trims each element's character data, which is what a suite comparing a
/// sentence wants — and exactly what a suite asserting the message's own TEXT must not do:
/// a refusal whose wording ends in a space is a different message to a client matching on
/// it, and a trimming reader cannot tell the two apart. So this reads between the tags
/// instead, changing nothing about what the serializer wrote.
pub(crate) fn error_message_bytes(answer: &Wire) -> String {
    let (_, after) = answer
        .body
        .split_once("<Message>")
        .unwrap_or_else(|| panic!("no <Message> element in {}", answer.body));
    let (text, _) = after
        .split_once("</Message>")
        .unwrap_or_else(|| panic!("unterminated <Message> in {}", answer.body));
    unescape(text)
}

pub(crate) fn kid_text(node: &Element, tag: &str) -> Option<String> {
    kid(node, tag).and_then(Element::text).map(str::to_string)
}

/// Whether `id` has the 8-4-4-4-12 hexadecimal form every AWS request id carries.
///
/// Here, once, because a suite that reads an id a response MINTS asserts its form rather
/// than a value: the id names one call and nothing else.
pub(crate) fn is_request_id(id: &str) -> bool {
    let mut groups = id.split('-');
    for width in [8usize, 4, 4, 4, 12] {
        let Some(group) = groups.next() else {
            return false;
        };
        if group.len() != width || !group.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return false;
        }
    }
    groups.next().is_none()
}

/// The `<member>` elements of the list child named `tag`.
pub(crate) fn members<'a>(node: &'a Element, tag: &str) -> Vec<&'a Element> {
    kid(node, tag)
        .map(|list| {
            list.children()
                .filter(|candidate| candidate.name == "member")
                .collect()
        })
        .unwrap_or_default()
}

/// One sample policy as a `DescribeLoadBalancerPolicies` describe reported it.
///
/// Here, beside the envelope reader, because TWO suites read that catalog — one asserting
/// what it describes (`super::sample_policy_catalog`) and one asserting that the whole of it
/// reaches the wire (`super::sample_policy_catalog_on_the_wire`) — so there is ONE reader
/// for it rather than a copy per suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reported {
    pub(crate) policy_name: String,
    pub(crate) policy_type_name: String,
    /// The attribute names, in the order the description carried them.
    pub(crate) attribute_names: Vec<String>,
    /// Each attribute's value, by name.
    pub(crate) values: Vec<(String, Option<String>)>,
}

impl Reported {
    /// The value this description gave the attribute named `attribute`, failing the test
    /// when the description left the attribute out.
    pub(crate) fn value(&self, attribute: &str) -> &str {
        self.values
            .iter()
            .find(|(name, _)| name == attribute)
            .map(|(_, value)| value.as_deref().unwrap_or_default())
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the description carries no {attribute:?} attribute, got {:?}",
                    self.policy_name, self.attribute_names
                )
            })
    }

    /// The POSITION this description reported the attribute named `attribute` at, failing
    /// the test when the description left the attribute out. `PolicyAttributeDescriptions`
    /// is a list, so a position is part of what a caller reads.
    pub(crate) fn position(&self, attribute: &str) -> usize {
        self.attribute_names
            .iter()
            .position(|name| name == attribute)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the description carries no {attribute:?} attribute, got {:?}",
                    self.policy_name, self.attribute_names
                )
            })
    }
}

/// Ask `DescribeLoadBalancerPolicies` about `policy_names` (empty leaving the list out of
/// the request) and NO load balancer, which is the sample-policy form of the call.
pub(crate) async fn describe_samples(
    router: &MultiServiceRouter,
    region: &str,
    policy_names: &[&str],
) -> Wire {
    describe_samples_at(router, region, Some(API_VERSION), policy_names).await
}

/// The same call in an envelope naming `version` — or naming no `Version` field at all when
/// it is `None`. The shared endpoint routes on that field ([`call_at_version`]), so a suite
/// that pins which model answers the catalog form varies it.
pub(crate) async fn describe_samples_at(
    router: &MultiServiceRouter,
    region: &str,
    version: Option<&str>,
    policy_names: &[&str],
) -> Wire {
    let params: Vec<(String, String)> = policy_names
        .iter()
        .enumerate()
        .map(|(index, policy_name)| {
            param(&format!("PolicyNames.member.{}", index + 1), policy_name)
        })
        .collect();
    call_at_version(
        router,
        region,
        "DescribeLoadBalancerPolicies",
        version,
        &params,
    )
    .await
}

/// The `PolicyDescriptions` of a success envelope, in the order it reported them.
pub(crate) fn reported(answer: &Wire) -> Vec<Reported> {
    let doc = parse(&answer.body);
    let result = answer.result(&doc);
    members(result, "PolicyDescriptions")
        .into_iter()
        .map(|description| {
            let values: Vec<(String, Option<String>)> =
                members(description, "PolicyAttributeDescriptions")
                    .into_iter()
                    .map(|attribute| {
                        (
                            kid_text(attribute, "AttributeName").unwrap_or_default(),
                            kid_text(attribute, "AttributeValue"),
                        )
                    })
                    .collect();
            Reported {
                policy_name: kid_text(description, "PolicyName").unwrap_or_default(),
                policy_type_name: kid_text(description, "PolicyTypeName").unwrap_or_default(),
                attribute_names: values.iter().map(|(name, _)| name.clone()).collect(),
                values,
            }
        })
        .collect()
}

/// The text of each `<member>` of the list child named `tag`.
pub(crate) fn member_texts(node: &Element, tag: &str) -> Vec<String> {
    members(node, tag)
        .into_iter()
        .map(|member| member.text().unwrap_or_default().to_string())
        .collect()
}
