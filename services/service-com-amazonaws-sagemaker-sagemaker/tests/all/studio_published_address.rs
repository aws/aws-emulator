// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for WHERE the Studio addresses this service publishes point.
//!
//! `DescribeSpace$Url` "returns the URL of the space" and `DescribeDomain$Url` the URL of the
//! domain, and what the holder DOES with the space's is documented: "users can navigate to the
//! URL after appending the respective redirect parameter for the application type to be
//! federated through IAM Identity Center" — `&redirect=JupyterServer`, `&redirect=JupyterLab`,
//! `&redirect=CodeEditor`. So the value is an address a BROWSER opens, and everything keyed on
//! its HOST is keyed on the domain: Studio publishes one host per domain, in a zone of its own
//! (`<domain>.studio.<region>.<zone>`), so appending a redirect parameter federates inside that
//! same zone.
//!
//! The RULE under test:
//!
//! > Every Studio address this service publishes is a URL on the domain's own host in the
//! > Studio zone of THIS EMULATOR — the domain's id as the leading label, the label naming the
//! > Studio experience, the Region the request is signed for, and the zone this emulator may
//! > announce a name of its own in, read off the address the ANSWERING request reached it at
//! > (`service_common::data_plane_addressing::announced_zone_of_authority`) — carrying no port
//! > and no path of this emulator's own, and never a host in the zone AWS serves Studio or its
//! > own endpoints in. A space is reached through its domain, so its address is the domain's
//! > with the space's name in the query. The host is one this emulator ANSWERS FOR: it resolves,
//! > inside this emulator, to the interface the core binds its listeners on, and the landing is
//! > served there.
//!
//! The rows span what the rule generalises over: what the reading caller states about the
//! address it reached this emulator at (nothing, an endpoint of this emulator's as an address
//! literal with a port, that interface by name, in IPv6, a request re-addressed by a forwarding
//! front end, and a caller resolving one of AWS's own endpoint hosts), and the Region the read
//! is signed for.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, via the `Emulator`
//! harness `inference_deployment_lifecycle` owns, and states where it dialled the way a real
//! caller does: in `Host`, or in the fields a forwarding front end writes.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::studio_user_profiles::{minimal_domain_with_auth, wait_for_domain_in_service};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// The space every case reads, inside `SpaceName`'s modelled pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`.
const SPACE: &str = "team-space";

/// One redirect parameter the member's own doc names, which a holder APPENDS to the published
/// address to federate into an application.
const REDIRECT_PARAMETER: &str = "&redirect=JupyterLab";

/// One row of the published-address table: what the reading request states about the address
/// it dialled this emulator at, and the ZONE every address answered to it must therefore be
/// published in.
struct Row {
    case: &'static str,
    /// The headers the request carries, as a caller that reached that address writes them.
    stated: &'static [(&'static str, &'static str)],
    /// The zone every published address must sit in, or `None` for the zone of the base this
    /// process reports for itself.
    zone: Option<&'static str>,
}

/// The zone of the base this emulator reports for itself when it is served on no socket, which
/// is what a request that says nothing about where it dialled is answered in
/// (`smithy_server_runtime::UNSERVED_URL_BASE`).
pub(crate) fn unserved_zone() -> String {
    smithy_server_runtime::UNSERVED_URL_BASE
        .trim_start_matches("https://")
        .to_string()
}

/// The URL the Studio of the domain `domain_id` is published at for a request signed for
/// `region` and answered in `zone`: the host of the domain's own Studio zone, over the root
/// path, with no port.
///
/// Written out here rather than taken from the implementation, so what is asserted is the
/// address a client reads. Shared with the suites that read a domain's own `Url`.
pub(crate) fn studio_url_in(domain_id: &str, region: &str, zone: &str) -> String {
    format!("https://{domain_id}.studio.{region}.{zone}/")
}

/// [`studio_url_in`] for a caller that states nothing about where it dialled this emulator,
/// which is how the suites that do not vary the address read a published `Url`.
pub(crate) fn studio_url(domain_id: &str, region: &str) -> String {
    studio_url_in(domain_id, region, &unserved_zone())
}

/// RULE: every address this service publishes for a caller to follow is a URL on the domain's
/// own host in the Studio zone of this emulator, read off the address this emulator is reached
/// on FOR THE REQUEST BEING ANSWERED — never a zone frozen when the resource was created, and
/// never a zone AWS serves.
#[tokio::test]
async fn every_published_studio_address_is_a_host_in_this_emulators_studio_zone() {
    let emulator = Emulator::new();

    // The domain and the space are created by a request that states NOTHING about where it
    // dialled: whatever zone the creates resolved, every read below must answer with its
    // OWN caller's.
    let (status, created) = emulator
        .call_in(REGION, "CreateDomain", &minimal_domain_with_auth("published", "IAM"))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateDomain, got {status} {created}"
    );
    let domain_id = str_field(&created, "DomainId");
    // A domain admits members only once its own provisioning has settled, which is the
    // clock's: wait for the CONDITION rather than for a span.
    wait_for_domain_in_service(&emulator, REGION, &domain_id).await;
    let (status, space) = emulator
        .call_in(
            REGION,
            "CreateSpace",
            &json!({ "DomainId": domain_id, "SpaceName": SPACE }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateSpace, got {status} {space}"
    );

    let served = unserved_zone();
    // The rows differ along what the reading caller states about the address it reached: a
    // caller that states nothing, one configured with an endpoint of this emulator's (an IP
    // literal with a port, and that interface by its name), a request re-addressed by a
    // forwarding front end (the host and the port stated separately), and a caller that
    // resolves one of AWS's own endpoint hosts (with a front-door port of this emulator's,
    // and with none at all).
    let rows = [
        Row {
            case: "a caller that states nothing about where it dialled",
            stated: &[],
            zone: None,
        },
        Row {
            case: "a caller configured with a loopback endpoint and a port",
            stated: &[("host", "127.0.0.1:34569")],
            // The address literal names the loopback interface, whose zone is the one RFC 6761
            // reserves for it; the port is no part of a zone.
            zone: Some("localhost"),
        },
        Row {
            case: "a caller that named the loopback interface",
            stated: &[("host", "localhost:8443")],
            zone: Some("localhost"),
        },
        Row {
            case: "a caller that named the loopback interface in IPv6",
            stated: &[("host", "[::1]:9443")],
            zone: Some("localhost"),
        },
        Row {
            case: "a request a front end re-addressed, stating the host and the port apart",
            stated: &[
                ("host", "127.0.0.1:9297"),
                ("x-forwarded-host", "127.0.0.1"),
                ("x-forwarded-port", "4443"),
            ],
            zone: Some("localhost"),
        },
        Row {
            // A zone of AWS's own is never published back: a client that resolves a name in it
            // leaves the emulated environment. (A deployment SERVED on a socket publishes in
            // the zone it is served under; this in-process emulator is served on none, so the
            // base it reports for itself stands.)
            case: "a caller resolving an endpoint host of AWS's at a front-door port",
            stated: &[("host", "api.sagemaker.us-east-1.amazonaws.com:34570")],
            zone: None,
        },
        Row {
            case: "a caller resolving an endpoint host of AWS's at its own port",
            stated: &[("host", "api.sagemaker.us-east-1.amazonaws.com")],
            zone: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let zone = row.zone.map_or_else(|| served.clone(), str::to_string);
        let domain_url = studio_url_in(&domain_id, REGION, &zone);
        // A space is reached through its domain, so its address is the domain's own with the
        // space named in the query (`state::studio_space_url`), which is also what lets a
        // holder APPEND the documented redirect parameter to it.
        let space_url = format!("{domain_url}?spaceName={SPACE}");

        // One pair per address this service publishes: the domain's own `Url` through both
        // readers that report it, and the space's own under it.
        let reads: [(&str, Value, &str, &str); 3] = [
            (
                "DescribeDomain",
                json!({ "DomainId": domain_id }),
                "/Url",
                domain_url.as_str(),
            ),
            (
                "ListDomains",
                json!({}),
                "/Domains/0/Url",
                domain_url.as_str(),
            ),
            (
                "DescribeSpace",
                json!({ "DomainId": domain_id, "SpaceName": SPACE }),
                "/Url",
                space_url.as_str(),
            ),
        ];
        for (operation, request, pointer, expected) in reads {
            let (status, read) = emulator
                .call_with_headers(REGION, operation, &request, row.stated)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from {operation}, got {status} {read}"
            );
            let reported = read.pointer(pointer).and_then(Value::as_str);
            assert_eq!(
                reported,
                Some(expected),
                "case {case:?}: {operation}{pointer} must be published in the Studio zone of \
                 the address this request reached ({expected}), got {read}"
            );
            let reported = reported.expect("the address was just compared");
            assert!(
                !reported.contains("amazonaws.com") && !reported.contains("sagemaker.aws"),
                "case {case:?}: {operation}{pointer} must name no host AWS serves, got \
                 {reported:?}"
            );
            // The host is a NAME of three or more labels and carries no port: a browser
            // resolves it, and an authority with an embedded port is no name to resolve.
            let host = reported
                .trim_start_matches("https://")
                .split('/')
                .next()
                .unwrap_or_default();
            assert!(
                !host.contains(':') && host.split('.').count() >= 3,
                "case {case:?}: {operation}{pointer} must name a host of the domain's Studio \
                 zone with no port, got {host:?} in {reported:?}"
            );
            // Nothing of this emulator's own path layout is in it: the domain is named by the
            // HOST, which is what a client keys a per-domain allow-list or origin scope on.
            assert!(
                !reported.contains("_aws"),
                "case {case:?}: {operation}{pointer} must carry no path of this emulator's \
                 own, got {reported:?}"
            );
            // `String1024`'s modelled length, which both members target.
            assert!(
                reported.len() <= 1024,
                "case {case:?}: {operation}{pointer} must stay inside len 0..1024, got {} \
                 bytes in {reported:?}",
                reported.len()
            );
        }
    }
}

/// RULE: the host a published Studio address names is one this emulator ANSWERS FOR — it
/// resolves, inside this emulator, to the interface the core binds its listeners on, and the
/// landing is served at that host, including for the address a holder builds by appending the
/// documented redirect parameter to the space's `Url`.
///
/// The rows span the two addresses published per domain (the domain's own and a space's under
/// it) and the forms a holder opens them in (as published, and with the redirect parameter
/// appended).
#[tokio::test]
async fn the_published_studio_host_resolves_here_and_serves_the_landing() {
    let emulator = Emulator::new();
    let (status, created) = emulator
        .call_in(REGION, "CreateDomain", &minimal_domain_with_auth("answered", "IAM"))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateDomain, got {status} {created}"
    );
    let domain_id = str_field(&created, "DomainId");
    wait_for_domain_in_service(&emulator, REGION, &domain_id).await;
    let (status, space) = emulator
        .call_in(
            REGION,
            "CreateSpace",
            &json!({ "DomainId": domain_id, "SpaceName": SPACE }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateSpace, got {status} {space}"
    );

    let domain_url = studio_url(&domain_id, REGION);
    let host = domain_url
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_string();

    // The name resolves inside this emulator to the interface the core binds its listeners on,
    // through the register every resolver of this emulator asks
    // (`state::register_published_studio_names`).
    let register = ::service_common::published_resource_names::PublishedResourceNameRegister::of(
        &*emulator.engine,
    )
    .expect("the engine vends the published-name register");
    assert_eq!(
        register.addresses_of(&host),
        vec![::emulator_server::DEFAULT_BIND_ADDRESS],
        "case \"the published host\": expected {host:?} to resolve to the interface the \
         listeners are bound on, got {:?}",
        register.addresses_of(&host)
    );
    // A host of a domain this account does not hold resolves to nothing.
    let absent = studio_url("d-000000000000", REGION)
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_string();
    assert!(
        register.addresses_of(&absent).is_empty(),
        "case \"a host of no stored domain\": expected {absent:?} to resolve to nothing, got \
         {:?}",
        register.addresses_of(&absent)
    );

    // The landing is SERVED at that host: a fetch carrying no sign-in grant is answered the
    // sign-in reason by the Studio landing itself — which a host this emulator did not claim
    // could not answer at all.
    let space_url = format!("{domain_url}?spaceName={SPACE}");
    for (case, address) in [
        ("the domain's own address", domain_url.clone()),
        ("a space's address under it", space_url.clone()),
        (
            "a space's address with the documented redirect parameter appended",
            format!("{space_url}{REDIRECT_PARAMETER}"),
        ),
    ] {
        let (status, body) = emulator.fetch(&address).await;
        assert_eq!(
            status, 403,
            "case {case:?}: expected the Studio landing at {address:?} to answer the sign-in \
             reason, got {status} with {body:?}"
        );
        assert!(
            body.contains("CreatePresignedDomainUrl"),
            "case {case:?}: expected the sign-in reason from the landing, got {body:?}"
        );
    }

    // The same landing is also served at the path form of the address, for a client that
    // resolves no name and reaches this emulator's front door instead.
    let path = state::studio_domain_path(&domain_id);
    let (status, body) = emulator.fetch(&path).await;
    assert_eq!(
        status, 403,
        "case \"the path form of the landing\": expected the sign-in reason at {path:?}, got \
         {status} with {body:?}"
    );
}
