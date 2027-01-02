// SPDX-License-Identifier: CC0-1.0

//! The `Location` URI a create announces to a caller that reached this emulator THROUGH A
//! FORWARDING FRONT END, end to end over HTTP.
//!
//! RULE: the URI a create announces is rooted at the endpoint the CALLER reached this emulator
//! at, read in one order — the address a forwarding front end states the client dialled IT at,
//! over the scheme that front end presents; else the endpoint the request states about itself;
//! else this process's own host carrying the port the request was dialled at on one of AWS's
//! own endpoint hosts; else the address this process is SERVED at — with the new resource's own
//! path beneath it, ending at the identifier that same answer publishes for it. A front end that
//! re-addresses a request to the socket this process is served on REPLACES the `Host` the client
//! wrote with its own upstream, so its statement is then the only surviving account of the
//! address the client is holding: a URI rooted at the upstream socket instead names an authority
//! that client never dialled and cannot reach, and the resource the create just made is
//! unaddressable for it.
//!
//! [`crate::announced_location_uri`] and [`crate::announced_location_on_a_served_endpoint`] drive
//! that rule for a client talking to this emulator DIRECTLY. This suite drives the legs a hop in
//! front of it decides, on a router served at a known base whose port no row's client dialled, so
//! the announced authority is pinned against the address the client reached rather than against
//! the socket the request arrived on.
//!
//! The rows span what the rule generalises over: which leg answers (a front end's whole address,
//! its host and port stated apart, a chain of them, a front end stating an address this emulator
//! does not answer as — an endpoint host of another service's, and a hostname, which the front
//! door reads as the service it names — no front end at all, and a published host dialled at a
//! port of this emulator's front door), the scheme that hop is dialled over (`https` and a
//! plaintext hop), the form of the address it states (a loopback literal, a loopback name with
//! the port stated apart, a chain whose head is a literal) and the host the request itself
//! carries. They are crossed with the three
//! creates whose announced path carries an identifier BESIDE the new resource's own — an
//! invalidation nested under a distribution, an invalidation nested under a distribution TENANT,
//! and a connection function named by the ARN its create minted.
//!
//! Each announced path is then FOLLOWED back through the same hop it was announced to, which is
//! what a client holding that URI does: the resource the create just made answers there. Where
//! the announced identifier is an ARN (which carries a `/`, so the path is not one route label)
//! the record is read through its own describe route instead.
//!
//! The wire harness (the router, the request helper that takes the `Host` and the headers a
//! request carries, and the element scanner) is [`crate::distribution_lifecycle`]'s, the held
//! loopback ports are [`crate::announced_location_uri`]'s reading, the tenant is
//! [`crate::tenant_invalidations`]'s and the connection-function document and describe route are
//! [`crate::connection_function_lifecycle`]'s, so this suite states no second spelling of
//! anything it shares.

use smithy_server_runtime::EndpointUrl;

use crate::announced_location_uri::held_loopback_port;
use crate::connection_function_lifecycle::{
    describe_connection_function, Create as ConnectionFunctionCreate,
};
use crate::distribution_lifecycle::{
    batch_xml, call_from_host, config, create_distribution, emulator, Answer, ACCOUNT_ID,
    API_VERSION, HOST,
};
use crate::tenant_invalidations::distribution_with_tenant;

/// The header a forwarding front end states the HOST a client dialled it at in
/// (`service_common::data_plane_addressing::FORWARDED_HOST_HEADER`, the tree's one reading of
/// that statement, named here as a client writes it on the wire).
const FORWARDED_HOST: &str = "x-forwarded-host";

/// The header it states the PORT in, for a forwarded host that names none.
const FORWARDED_PORT: &str = "x-forwarded-port";

/// The header it states the SCHEME the client dialled it over in.
const FORWARDED_PROTO: &str = "x-forwarded-proto";

/// One way a caller reached this emulator, and the base the `Location` it is answered with has
/// to be rooted at.
struct Reached {
    case: &'static str,
    /// The `Host` the request carries when it arrives at this process.
    host: String,
    /// What a front end in front of this process states about the client's own hop.
    headers: Vec<(String, String)>,
    /// The `scheme://authority` the announced URI must be rooted at.
    base: String,
}

/// How the identifier the announced path ends at is proved to name the resource the create just
/// made.
enum ReadBack {
    /// The announced path is the resource's own read route, so FOLLOWING it — back through the
    /// same hop it was announced to — reaches the resource.
    Follow,
    /// The announced identifier is an ARN, which carries a `/` and so is not one path label: the
    /// record is read through its describe route by the id the create reported.
    ConnectionFunction,
}

/// One create a row issues.
struct Create {
    case: &'static str,
    /// The collection path the new resource lives under, between the API version and the
    /// identifier the announced path ends at.
    collection: String,
    /// The request document.
    body: String,
    /// The member of the answer that publishes that identifier.
    identifier_member: &'static str,
    read_back: ReadBack,
}

/// The three creates of this suite, under identifiers of their own per `row` so no two rows
/// collide on a caller reference or a name.
fn creates(row: usize, distribution: &str, tenant: &str) -> Vec<Create> {
    vec![
        Create {
            case: "CreateInvalidation",
            collection: format!("distribution/{distribution}/invalidation"),
            body: batch_xml(&format!("forwarded-location-distribution-{row}"), &["/index.html"]),
            identifier_member: "Id",
            read_back: ReadBack::Follow,
        },
        Create {
            case: "CreateInvalidationForDistributionTenant",
            collection: format!("distribution-tenant/{tenant}/invalidation"),
            body: batch_xml(
                &format!("forwarded-location-tenant-{row}"),
                &["/assets/*", "/index.html"],
            ),
            identifier_member: "Id",
            read_back: ReadBack::Follow,
        },
        Create {
            case: "CreateConnectionFunction",
            collection: "connection-function".to_string(),
            body: ConnectionFunctionCreate {
                case: "the announced location through a front end",
                name: format!("forwarded-location-function-{row}"),
                comment: "announced location".to_string(),
                runtime: "cloudfront-js-2.0",
                code: b"function handler(event) { return event.request; }".to_vec(),
                associations: Vec::new(),
                tags: Vec::new(),
            }
            .xml(),
            identifier_member: "ConnectionFunctionArn",
            read_back: ReadBack::ConnectionFunction,
        },
    ]
}

/// The text of the member `name` the answer reports — the identifier the SERVICE published for
/// the new resource, read out of the same answer whose header is under test.
fn member(answer: &Answer, name: &str, case: &str) -> String {
    answer
        .root()
        .find_text(name)
        .unwrap_or_else(|| panic!("case {case}: the answer carries no {name}: {}", answer.raw))
        .to_string()
}

/// `headers` as the request helper takes them.
fn borrowed(headers: &[(String, String)]) -> Vec<(&str, &str)> {
    headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// Every create announces the address the CALLER reached this emulator at — what a forwarding
/// front end states the client dialled, ahead of the socket the request arrived on — and
/// following the announced path back through that same hop reaches the resource the create just
/// made.
#[tokio::test]
async fn a_create_reached_through_a_front_end_announces_the_address_the_client_dialled() {
    // Three ports of this machine's loopback interface, HELD by this process for the whole
    // test: the one this emulator is served at, the one a front end states the client dialled
    // it at, and another of this emulator's own addresses. Holding them keeps every listener
    // this emulator opens off them, so no row's authority becomes a distribution's edge.
    let (_served_socket, served_port) = held_loopback_port();
    let (_dialled_socket, dialled_port) = held_loopback_port();
    let (_own_socket, own_port) = held_loopback_port();
    let served_authority = format!("127.0.0.1:{served_port}");
    let own_authority = format!("127.0.0.1:{own_port}");
    let mut router = emulator();
    router.set_url_base(
        EndpointUrl::parse(&format!("https://{served_authority}"))
            .expect("the suite's served base is a usable endpoint"),
    );

    let header = |name: &str, value: String| (name.to_string(), value);
    let rows = [
        Reached {
            case: "no front end, the endpoint the request states itself",
            host: own_authority.clone(),
            headers: Vec::new(),
            base: format!("https://{own_authority}"),
        },
        Reached {
            case: "a front end stating the whole address the client dialled it at",
            host: served_authority.clone(),
            headers: vec![header(FORWARDED_HOST, format!("127.0.0.1:{dialled_port}"))],
            base: format!("https://127.0.0.1:{dialled_port}"),
        },
        Reached {
            case: "a front end stating the port apart from the host",
            host: served_authority.clone(),
            headers: vec![
                header(FORWARDED_HOST, "localhost".to_string()),
                header(FORWARDED_PORT, dialled_port.to_string()),
            ],
            base: format!("https://localhost:{dialled_port}"),
        },
        Reached {
            case: "a front end stating a plaintext hop",
            host: served_authority.clone(),
            headers: vec![
                header(FORWARDED_HOST, format!("localhost:{dialled_port}")),
                header(FORWARDED_PROTO, "http".to_string()),
            ],
            base: format!("http://localhost:{dialled_port}"),
        },
        Reached {
            case: "a chain of front ends, the client's own hop at its head",
            host: served_authority.clone(),
            headers: vec![header(
                FORWARDED_HOST,
                format!("127.0.0.1:{dialled_port}, 10.0.0.5"),
            )],
            base: format!("https://127.0.0.1:{dialled_port}"),
        },
        Reached {
            // A statement naming a HOSTNAME is no address of this emulator either — the front
            // door reads a named host as the service it names — so the endpoint the request
            // states about itself stands.
            case: "a front end under a hostname an operator points a client at",
            host: own_authority.clone(),
            headers: vec![header(FORWARDED_HOST, "edge.example:8443".to_string())],
            base: format!("https://{own_authority}"),
        },
        Reached {
            // A statement naming an endpoint host of ANOTHER service is no address of this
            // deployment, so the endpoint the request states about itself stands.
            case: "a front end pointed at another service's endpoint host",
            host: own_authority.clone(),
            headers: vec![header(
                FORWARDED_HOST,
                "kms.us-east-1.amazonaws.com".to_string(),
            )],
            base: format!("https://{own_authority}"),
        },
        Reached {
            // The client resolves this service's published host onto a front end of this
            // deployment: what that front end states is the address the client is holding.
            case: "this service's published host, reached through a front end",
            host: HOST.to_string(),
            headers: vec![header(FORWARDED_HOST, format!("127.0.0.1:{dialled_port}"))],
            base: format!("https://127.0.0.1:{dialled_port}"),
        },
        Reached {
            // AWS answers a host of its own at its scheme's default port, so any other port on
            // such a host is the front door of THIS emulator the client reached through its own
            // resolution of that name.
            case: "this service's published host, dialled at a port of this emulator",
            host: format!("{HOST}:{dialled_port}"),
            headers: Vec::new(),
            base: format!("https://127.0.0.1:{dialled_port}"),
        },
        Reached {
            // The leg behind all of them: a caller that resolves AWS's own hostnames and states
            // nothing about where it dialled is announced the address this process is served at.
            case: "this service's published host",
            host: HOST.to_string(),
            headers: Vec::new(),
            base: format!("https://{served_authority}"),
        },
    ];

    // The resources the two nested creates hang their collections under, made once: what the
    // rows vary is how the create under test reached this emulator, not the holder it names.
    let holder = create_distribution(
        &router,
        &config(
            "the distribution an invalidation belongs to",
            "ref-forwarded-location-holder",
        )
        .xml(),
    )
    .await;
    assert_eq!(
        holder.status, 201,
        "case the holder: expected the distribution to be created, got {} with {}",
        holder.status, holder.raw
    );
    let distribution = member(&holder, "Id", "the holder");
    let tenant = distribution_with_tenant(&router, "forwarded-location").await;

    for (row, reached) in rows.iter().enumerate() {
        let headers = borrowed(&reached.headers);
        for create in creates(row, &distribution, &tenant) {
            let case = format!("{} / {}", reached.case, create.case);
            let answer = call_from_host(
                &router,
                &reached.host,
                "POST",
                &format!("/{API_VERSION}/{}", create.collection),
                Some(&create.body),
                &headers,
            )
            .await;
            assert_eq!(
                answer.status, 201,
                "case {case}: expected the create to be accepted with HTTP 201, got {} with {}",
                answer.status, answer.raw
            );

            let identifier = member(&answer, create.identifier_member, &case);
            let path = format!("/{API_VERSION}/{}/{identifier}", create.collection);
            let location = answer.header("location").to_string();
            assert_eq!(
                location,
                format!("{}{path}", reached.base),
                "case {case}: expected the new resource's path rooted at the address the caller \
                 reached this emulator at ({}), got {location:?}",
                reached.base
            );

            match create.read_back {
                ReadBack::Follow => {
                    // Followed back through the same hop the URI was announced to, which is what
                    // the client holding it does: the resource the create just made answers
                    // there, under the identifier that create published.
                    let followed =
                        call_from_host(&router, &reached.host, "GET", &path, None, &headers).await;
                    assert_eq!(
                        followed.status, 200,
                        "case {case}: following {location:?} must reach the resource, got {} \
                         with {}",
                        followed.status, followed.raw
                    );
                    let read = member(&followed, "Id", &case);
                    assert_eq!(
                        read, identifier,
                        "case {case}: following the announced URI must reach {identifier:?}, got \
                         {read:?}"
                    );
                }
                ReadBack::ConnectionFunction => {
                    let id = member(&answer, "Id", &case);
                    assert_eq!(
                        identifier,
                        format!("arn:aws:cloudfront::{ACCOUNT_ID}:connection-function/{id}"),
                        "case {case}: expected the ARN the create minted for the connection \
                         function {id:?}, got {identifier:?}"
                    );
                    let described = describe_connection_function(&router, &id, None).await;
                    assert_eq!(
                        described.status, 200,
                        "case {case}: expected the describe of {id} to answer 200, got {} with {}",
                        described.status, described.raw
                    );
                    let stored = member(&described, "ConnectionFunctionArn", &case);
                    assert_eq!(
                        stored, identifier,
                        "case {case}: the announced URI must name the connection function by the \
                         ARN its record reports, got {identifier:?} against {stored:?}"
                    );
                }
            }
        }
    }
}
