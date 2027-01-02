// SPDX-License-Identifier: CC0-1.0

//! The `MediaPlacement` a meeting announces, read off an emulator that is SERVED ON A REAL
//! SOCKET — and then DIALLED at the address it announced, whatever the request that asked for
//! it stated about where it was sent.
//!
//! The RULE asserted here: every member of an announced `MediaPlacement` carries a
//! `host[:port]` this process ACCEPTS A CONNECTION at — the socket it is served on, or a
//! spelling of that same socket the request itself carried — and never an address the request
//! merely states about itself. A client does exactly one thing with these values: it dials
//! them, so an address composed on a port nothing of this process binds opens no session at
//! all.
//!
//! What this suite adds to the in-process cover of the same rule
//! (`minted_media_placement_authority.rs`, over the addressings a call can carry and the bases
//! a process can be served at) is the one thing in-process dispatch cannot show: the announced
//! address is DIALLED here, on a socket the operating system assigned this process, so every
//! row's assertion is made at the CONNECTION rather than at a comparison of text. A row whose
//! request states some other address — a replayed or proxied request, or a front end's
//! statement — is the case the announcement must not follow, because nothing of this process
//! answers there.
//!
//! The rows differ along what the request states about where it was dialled: the socket's own
//! address, the loopback NAME a resolver answers with that interface, a port nothing of this
//! process binds, a front end stating an address of its own, and one of AWS's own endpoint
//! hosts. Nothing here waits a span out: every step is a call this suite makes.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name this
/// service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the router picks
/// the claiming service; the signature itself is never checked here, since the harness turns
/// request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A port nothing of this process binds, which the rows that state an address of their own
/// carry: the emulator's own documented default data port, which is below the range the
/// operating system assigns an ephemeral listener (Linux's `ip_local_port_range`, 32768
/// upwards), so it can never be the socket bound here. A request stating it is what a replayed
/// or proxied request looks like from inside this process.
const UNBOUND_PORT: u16 = 9297;

/// The header a forwarding front end states the host its client dialled it at in.
const FORWARDED_HOST: &str = "x-forwarded-host";

/// The RFC 6455 fields a client opening a WebSocket session sends, beside the join token it
/// presents. The key is any 16 base64-encoded bytes; this one is fixed so the case is
/// reproducible.
const HANDSHAKE_FIELDS: [(&str, &str); 4] = [
    ("connection", "Upgrade"),
    ("upgrade", "websocket"),
    ("sec-websocket-version", "13"),
    ("sec-websocket-key", "AAAAAAAAAAAAAAAAAAAAAA=="),
];

/// The status an authenticated handshake is answered with: no Amazon Chime SDK media service
/// runs in this process, so the session itself is a protocol this server does not implement.
const NO_MEDIA_SERVICE: u16 = 501;

/// The `MediaPlacement` members a client opens a SESSION on — the ones a dialled address is
/// resolved to a meeting from, each carrying the `MeetingId` in its path or in the viewer
/// endpoint's own query parameter.
const SESSION_MEMBERS: [&str; 5] = [
    "SignalingUrl",
    "AudioFallbackUrl",
    "ScreenDataUrl",
    "ScreenSharingUrl",
    "ScreenViewingUrl",
];

/// Every member of the modelled `MediaPlacement` shape, each of which carries an address
/// (`smithy_query(query="shape",shape="MediaPlacement",
/// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`).
const MEDIA_PLACEMENT_MEMBERS: &[&str] = &[
    "AudioHostUrl",
    "AudioFallbackUrl",
    "SignalingUrl",
    "TurnControlUrl",
    "ScreenDataUrl",
    "ScreenSharingUrl",
    "ScreenViewingUrl",
    "EventIngestionUrl",
];

/// How long one wire exchange may take before the test gives up: generous, because what is
/// waited for is the CONDITION (a response head on the socket) and not a duration — a loaded
/// host may take far longer than a fast one and still be correct.
const WIRE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// One answer read back off the socket: the status line's code and the body under the head.
struct Answered {
    status: u16,
    body: String,
}

/// The bytes read so far as a WHOLE answer, when they are one: a response head followed by as
/// many body bytes as its `content-length` declares. `None` while either is still outstanding,
/// which is the condition the read loop waits on.
///
/// Every answer this suite reads carries a `content-length` — the control plane's JSON and the
/// media plane's sentence alike — so a head with none is an answer with no body.
fn complete_answer(answered: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(answered);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let declared = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    (body.len() >= declared).then(|| text.to_string())
}

/// Write one request onto the socket this emulator is served on and read the answer back.
///
/// The read loops until the CONDITION it waits for holds — the response head has arrived and
/// the body the head declares a length for is complete — or the peer closed, which would mean
/// nothing answered it. Nothing here sleeps or bounds the wait by anything but the deadline
/// above.
async fn exchange(case: &str, port: u16, request: String) -> Answered {
    let talk = async {
        let mut stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: port {port} must accept a connection, got {error}")
            });
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the request must be sent, got {error}"));
        let mut answered = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            if let Some(whole) = complete_answer(&answered) {
                return whole;
            }
            let read = stream.read(&mut chunk).await.unwrap_or_else(|error| {
                panic!("case {case:?}: the answer must be readable, got {error}")
            });
            assert!(
                read > 0,
                "case {case:?}: expected an HTTP/1.1 answer on port {port}, got a closed \
                 connection after {:?}",
                String::from_utf8_lossy(&answered)
            );
            answered.extend_from_slice(&chunk[..read]);
        }
    };
    let whole = tokio::time::timeout(WIRE_DEADLINE, talk)
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: port {port} answered nothing in {WIRE_DEADLINE:?}"));
    let (head, body) = whole
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case:?}: expected an answer with a head, got {whole:?}"));
    let status_line = head.lines().next().unwrap_or_default();
    assert!(
        status_line.starts_with("HTTP/1.1 "),
        "case {case:?}: expected an HTTP/1.1 status line, got {status_line:?}"
    );
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a status code, got {status_line:?}"));
    Answered {
        status,
        body: body.to_string(),
    }
}

/// One control-plane call written onto the socket by a client that reached this process at
/// `host`, carrying whatever a front end `stated` about where its own client dialled.
async fn call_on_the_socket(
    case: &str,
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    stated: &[(String, String)],
    body: Option<&Value>,
) -> Value {
    let payload = body.map_or_else(String::new, |value| value.to_string());
    let mut request = format!("{method} {path} HTTP/1.1\r\nhost: {host}\r\n");
    request.push_str(&format!("authorization: {SIGNED_FOR_CHIME}\r\n"));
    request.push_str("content-type: application/json\r\n");
    for (name, value) in stated {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!(
        "content-length: {}\r\nconnection: close\r\n\r\n{payload}",
        payload.len()
    ));
    let answered = exchange(case, port, request).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected HTTP 200 on the socket for {method} {path}, got {} with {:?}",
        answered.status, answered.body
    );
    serde_json::from_str(&answered.body).unwrap_or_else(|error| {
        panic!("case {case:?}: the answer must be JSON ({error}), got {:?}", answered.body)
    })
}

fn string_member(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("member `{member}` is not a string in {record:?}"))
        .to_string()
}

/// The `host[:port]` an announced member names: the value itself for the bare `host:port`
/// member, and everything between the scheme and the path or query for a URL.
fn announced_authority_of(case: &str, member: &str, value: &str) -> String {
    let after_scheme = value.split_once("://").map_or(value, |(_, rest)| rest);
    let authority = after_scheme
        .split_once(['/', '?'])
        .map_or(after_scheme, |(authority, _)| authority);
    assert!(
        !authority.is_empty(),
        "case {case:?}: expected {member} to name an address, got {value:?}"
    );
    authority.to_string()
}

/// This service over one engine, SERVED on a socket the operating system assigns, with the
/// base this process reports for itself naming that same socket — which is what the long-lived
/// serve path does, announcing the POST-BIND address its data listener accepted on
/// (`emulator_server::EmulatorService::serving_at`).
///
/// Returns the port the socket really accepts on, and the router, which the caller keeps alive
/// for as long as the socket is to answer.
async fn served_on_a_socket() -> (u16, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    let (endpoint, mut served) = emulator_server::serve_on_ephemeral_port(router).await;
    let port: u16 = endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("setup: an endpoint with a port, got {endpoint:?}"));
    assert_ne!(
        port, UNBOUND_PORT,
        "setup: the port the rows state about themselves must be one nothing here binds"
    );
    served.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(&format!("https://127.0.0.1:{port}"))
            .expect("a base URL the router accepts"),
    );
    (port, served)
}

/// One row: what the request states about where it was dialled, and the authority every
/// announced member must then name — which every row dials, because every row's answer is an
/// address this process accepts a connection at.
struct Row {
    case: &'static str,
    /// The `Host` the request carries, with `{port}` standing for the port bound here and
    /// `{unbound}` for a port nothing here binds.
    host: &'static str,
    /// What a front end states about the address its client dialled it at, if anything.
    stated: &'static [(&'static str, &'static str)],
    /// The authority every member must name, with the same substitutions.
    announced: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a client that dialled this socket by address",
        host: "127.0.0.1:{port}",
        stated: &[],
        announced: "127.0.0.1:{port}",
    },
    Row {
        case: "a client that dialled this socket by its loopback name",
        host: "localhost:{port}",
        stated: &[],
        announced: "localhost:{port}",
    },
    Row {
        // A replayed or proxied request: the address it states about itself is one nothing of
        // this process accepts on, so the socket this process is served on stands.
        case: "a client stating a port nothing of this process binds",
        host: "127.0.0.1:{unbound}",
        stated: &[],
        announced: "127.0.0.1:{port}",
    },
    Row {
        // A front end's statement is a statement about where ITS client dialled IT, and this
        // process accepts no connection there either.
        case: "a front end stating an address of its own",
        host: "127.0.0.1:{port}",
        stated: &[(FORWARDED_HOST, "localhost:{unbound}")],
        announced: "127.0.0.1:{port}",
    },
    Row {
        // Such a caller states no address of this emulator at all; the socket this process is
        // served on is what it is handed, as every caller is.
        case: "a caller that resolves AWS's own endpoint hosts",
        host: "meetings-chime.us-east-1.amazonaws.com",
        stated: &[],
        announced: "127.0.0.1:{port}",
    },
];

/// `{port}` and `{unbound}` filled in: the socket bound for this run, and a port nothing here
/// binds.
fn filled(template: &str, port: u16) -> String {
    template
        .replace("{port}", &port.to_string())
        .replace("{unbound}", &UNBOUND_PORT.to_string())
}

/// RULE, end to end over a bound socket: every member of an announced `MediaPlacement` carries
/// an address this process ACCEPTS A CONNECTION at — never a port a request merely states — and
/// every session address it announces is ANSWERED there by this service's media plane when its
/// attendee's join token is presented.
#[tokio::test]
async fn every_announced_media_address_names_a_socket_this_process_accepts_on() {
    let (port, _served) = served_on_a_socket().await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let host = filled(row.host, port);
        let expected = filled(row.announced, port);
        let stated: Vec<(String, String)> = row
            .stated
            .iter()
            .map(|(name, value)| ((*name).to_string(), filled(value, port)))
            .collect();

        // The create, written onto the socket by a client addressing it this way.
        let created = call_on_the_socket(
            case,
            port,
            "POST",
            "/meetings",
            &host,
            &stated,
            Some(&json!({
                "ClientRequestToken": format!("tok-bound-socket-{index}"),
                "MediaRegion": "us-east-1",
                "ExternalMeetingId": format!("ext-bound-socket-{index}"),
            })),
        )
        .await;
        let meeting = created["Meeting"].clone();
        let meeting_id = string_member(&meeting, "MeetingId");
        let placement = meeting["MediaPlacement"].clone();
        assert!(
            placement.is_object(),
            "case {case:?}: expected the create to announce a MediaPlacement, got {meeting:?}"
        );

        for member in MEDIA_PLACEMENT_MEMBERS {
            let value = string_member(&placement, member);
            let announced = announced_authority_of(case, member, &value);
            assert_eq!(
                announced, expected,
                "case {case:?}: expected {member} to name an address this process accepts a \
                 connection at ({expected:?}), got authority {announced:?} in {value:?}"
            );
        }

        // The read reports the same set to the same addressing, which is what a client that
        // cached the create's answer and then re-read the meeting relies on.
        let read = call_on_the_socket(
            case,
            port,
            "GET",
            &format!("/meetings/{meeting_id}"),
            &host,
            &stated,
            None,
        )
        .await;
        assert_eq!(
            read["Meeting"]["MediaPlacement"], placement,
            "case {case:?}: expected the read to report the endpoints the create announced, \
             got {:?}",
            read["Meeting"]["MediaPlacement"]
        );

        // What the values are FOR: the attendee dials them, and every row's announcement is an
        // address this process accepts a connection at, so every row dials. The join token is
        // the credential the plane authenticates a media session with.
        let attendee = call_on_the_socket(
            case,
            port,
            "POST",
            &format!("/meetings/{meeting_id}/attendees"),
            &host,
            &stated,
            Some(&json!({ "ExternalUserId": format!("user-bound-socket-{index}") })),
        )
        .await;
        let join_token = string_member(&attendee["Attendee"], "JoinToken");

        for member in SESSION_MEMBERS {
            let url = string_member(&placement, member);
            let after_scheme = url.strip_prefix("wss://").unwrap_or_else(|| {
                panic!("case {case:?}: {member} is announced as a wss:// URL, got {url:?}")
            });
            let (authority, target) = match after_scheme.find('/') {
                Some(end) => (&after_scheme[..end], &after_scheme[end..]),
                None => (after_scheme, "/"),
            };
            let dialled_port = authority
                .rsplit(':')
                .next()
                .and_then(|port| port.parse::<u16>().ok())
                .unwrap_or_else(|| panic!("case {case:?}: {authority:?} names no port to dial"));
            assert_eq!(
                dialled_port, port,
                "case {case:?}: expected {member} to name the port this process is served on \
                 ({port}), got {url:?}"
            );
            let mut request = format!("GET {target} HTTP/1.1\r\nhost: {authority}\r\n");
            for (name, value) in HANDSHAKE_FIELDS {
                request.push_str(&format!("{name}: {value}\r\n"));
            }
            // The join token travels in the subprotocols a client offers, which is one of the
            // two places a WebSocket handshake can carry a credential.
            request.push_str(&format!("sec-websocket-protocol: {join_token}\r\n\r\n"));
            let dialled = exchange(&format!("{case} ({member})"), dialled_port, request).await;
            assert_eq!(
                dialled.status, NO_MEDIA_SERVICE,
                "case {case:?}: expected the announced {member} {url:?} to be answered by this \
                 service's media plane with HTTP {NO_MEDIA_SERVICE}, got {} with {:?}",
                dialled.status, dialled.body
            );
        }
    }
}
