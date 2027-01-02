// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHICH address the `MediaPlacement` of a MINTED meeting is
//! announced on.
//!
//! Each case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal return value.
//!
//! The rule under test: every member of a meeting's `MediaPlacement` is an address this
//! process ACCEPTS A CONNECTION at — the socket it is served on, or a spelling of that same
//! socket the request itself carried (the same port, on a host its listeners answer) — and
//! never an address the request merely states about itself. A client dials these values as
//! given, so a member composed on a port nothing of this process binds opens no session at
//! all. What is a function of the meeting alone is the rest of each value — its scheme, its
//! path and its query — so two addressings of one meeting differ in their authority and in
//! nothing else.
//!
//! What `meeting_projection.rs` pins is the FORM of each member and that the addresses are
//! SERVED; what is pinned here is that the MINT itself — the one place both creates build the
//! stored record, which stores no `MediaPlacement` at all — is held to the same reading, by
//! driving the create, its replay and the reads of one meeting through DIFFERENT addressings
//! in one row.
//!
//! The table spans what the rule generalises over: the base this emulator reports it is
//! served at (none at all, a loopback address with a port, an IPv6 literal with a port, a
//! name with a port), the address the request states about itself (the socket this process
//! accepts on, another spelling of it, a port nothing of this process binds, an IPv6 literal
//! of another interface, one of AWS's own hostnames, none at all), and which of the two
//! operations that mint a meeting was used.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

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

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// Served at `base` — the base URL `OperationContext::endpoint` reports — or, for
    /// `None`, on no port at all, which is the harness default.
    fn served_at(base: Option<&str>) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        if let Some(base) = base {
            router.set_url_base(
                smithy_server_runtime::EndpointUrl::parse(base)
                    .expect("the test endpoint base is a bare https URL"),
            );
        }
        Self { router }
    }

    /// Dispatch one request from a client that ADDRESSED `host`; `None` for a client that
    /// names no host of its own, where the request URI carries this service's published
    /// endpoint — which is what an SDK sends.
    async fn call_as(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        host: Option<&str>,
    ) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://meetings-chime.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGNED_FOR_CHIME)
            .header("content-type", "application/json");
        if let Some(host) = host {
            builder = builder.header("host", host);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }
}

/// Which of the two operations that mint a meeting a row goes through, and the route it is
/// reached at (`OPERATIONS.md`).
#[derive(Debug, Clone, Copy)]
enum Minter {
    CreateMeeting,
    CreateMeetingWithAttendees,
}

impl Minter {
    fn route(self) -> &'static str {
        match self {
            Self::CreateMeeting => "/meetings",
            Self::CreateMeetingWithAttendees => "/meetings?operation=create-attendees",
        }
    }

    /// The create request body, which differs only in the `Attendees` list
    /// `CreateMeetingWithAttendees` requires.
    fn request(self, token: &str, external_meeting_id: &str) -> Value {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": "ap-southeast-2",
            "ExternalMeetingId": external_meeting_id,
        });
        if matches!(self, Self::CreateMeetingWithAttendees) {
            request["Attendees"] = json!([{ "ExternalUserId": "user-announced-address" }]);
        }
        request
    }
}

/// One addressing of this emulator: the host the request carried and the `host[:port]` every
/// member announced to it must then name.
#[derive(Debug, Clone, Copy)]
struct Addressed {
    /// The host the request was addressed by, or `None` for an SDK client that names only
    /// this service's published endpoint on the request URI.
    host: Option<&'static str>,
    /// The authority every member of the answer must name: an address this process accepts a
    /// connection at, which is the one it is served on unless the request itself named that
    /// same socket.
    authority: &'static str,
}

/// One row: the base this emulator reports it is served at, which operation minted the
/// meeting, the addressing the CREATE itself was sent through, and the addressings the
/// meeting is then read back through.
#[derive(Debug)]
struct Case {
    name: &'static str,
    /// The base `OperationContext::endpoint` reports, or `None` for an emulator served on
    /// no port at all.
    served_at: Option<&'static str>,
    minter: Minter,
    created_by: Addressed,
    /// The addressings the create is replayed and the meeting read through, each announced
    /// its own address.
    read_by: &'static [Addressed],
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "an unserved emulator, minted by a client on the loopback address",
            served_at: None,
            minter: Minter::CreateMeeting,
            created_by: Addressed {
                host: Some("127.0.0.1:40305"),
                // An emulator served on no port accepts a connection nowhere, so no address a
                // request states about itself is a socket of this process either: the one
                // base such a deployment has is announced.
                authority: "emulator.invalid",
            },
            read_by: &[
                Addressed {
                    host: Some("127.0.0.1:40305"),
                    authority: "emulator.invalid",
                },
                Addressed {
                    host: Some("meetings-chime.eu-west-1.amazonaws.com"),
                    authority: "emulator.invalid",
                },
                Addressed {
                    host: None,
                    authority: "emulator.invalid",
                },
            ],
        },
        Case {
            name: "an unserved emulator, minted with attendees by an SDK client",
            served_at: None,
            minter: Minter::CreateMeetingWithAttendees,
            created_by: Addressed {
                host: None,
                authority: "emulator.invalid",
            },
            read_by: &[
                Addressed {
                    host: Some("localhost:9297"),
                    authority: "emulator.invalid",
                },
                Addressed {
                    host: None,
                    authority: "emulator.invalid",
                },
            ],
        },
        Case {
            name: "served on a loopback port, minted by a client that resolves AWS's hosts",
            served_at: Some("https://127.0.0.1:40305"),
            minter: Minter::CreateMeeting,
            created_by: Addressed {
                host: Some("meetings-chime.us-east-1.amazonaws.com"),
                authority: "127.0.0.1:40305",
            },
            read_by: &[
                // The same socket under the name RFC 6761 reserves for that interface: this
                // process answers there, so the reader is handed the address it is talking to.
                Addressed {
                    host: Some("localhost:40305"),
                    authority: "localhost:40305",
                },
                // A port nothing of this process binds — what a replayed or proxied request
                // states about itself — leaves the socket this process is served on standing.
                Addressed {
                    host: Some("127.0.0.1:9297"),
                    authority: "127.0.0.1:40305",
                },
                Addressed {
                    host: Some("meetings-chime.eu-west-1.amazonaws.com"),
                    authority: "127.0.0.1:40305",
                },
                Addressed {
                    host: Some("[::1]:9443"),
                    authority: "127.0.0.1:40305",
                },
                Addressed {
                    host: None,
                    authority: "127.0.0.1:40305",
                },
            ],
        },
        Case {
            name: "served on a loopback port, minted with attendees by a client on localhost",
            served_at: Some("https://127.0.0.1:40305"),
            minter: Minter::CreateMeetingWithAttendees,
            created_by: Addressed {
                host: Some("localhost:9297"),
                authority: "127.0.0.1:40305",
            },
            read_by: &[
                Addressed {
                    host: Some("localhost:9297"),
                    authority: "127.0.0.1:40305",
                },
                Addressed {
                    host: None,
                    authority: "127.0.0.1:40305",
                },
            ],
        },
        Case {
            name: "served on an IPv6 port, minted by a client on another IPv6 literal",
            served_at: Some("https://[::1]:9443"),
            minter: Minter::CreateMeeting,
            created_by: Addressed {
                // An address of an interface this process does not answer on, at the port it
                // is served at: the host is as much of an address as the port is.
                host: Some("[fe80::1]:9443"),
                authority: "[::1]:9443",
            },
            read_by: &[
                Addressed {
                    host: Some("[::1]:9443"),
                    authority: "[::1]:9443",
                },
                Addressed {
                    host: None,
                    authority: "[::1]:9443",
                },
            ],
        },
        Case {
            name: "served at a name, minted with attendees by a client on the loopback",
            served_at: Some("https://emulator.test:8443"),
            minter: Minter::CreateMeetingWithAttendees,
            created_by: Addressed {
                // The loopback interface at the port this process is served on: an address
                // its listeners answer, so it is announced as reached.
                host: Some("127.0.0.1:8443"),
                authority: "127.0.0.1:8443",
            },
            read_by: &[
                Addressed {
                    host: Some("emulator.test:8443"),
                    authority: "emulator.test:8443",
                },
                Addressed {
                    host: None,
                    authority: "emulator.test:8443",
                },
            ],
        },
    ]
}

fn string_member(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("member `{member}` is not a string in {record:?}"))
        .to_string()
}

/// The `host[:port]` an announced member names: the value itself for the bare `host:port`
/// member, and everything between the scheme and the path or query for a URL. IPv6
/// literals keep their brackets, which is how both a URL and a bare authority carry one.
fn announced_authority_of(case: &str, member: &str, value: &str) -> String {
    let after_scheme = match value.split_once("://") {
        Some((_, rest)) => rest,
        None => value,
    };
    let authority = after_scheme
        .split_once(['/', '?'])
        .map_or(after_scheme, |(authority, _)| authority);
    assert!(
        !authority.is_empty(),
        "case {case:?}: expected {member} to name an address, got {value:?}"
    );
    authority.to_string()
}

/// One announced member with its authority replaced by a fixed label: the part of the value
/// that is a function of the MEETING alone — its scheme, its path and its query — which no
/// addressing may change.
fn member_without_its_authority(case: &str, member: &str, value: &str) -> String {
    let authority = announced_authority_of(case, member, value);
    value.replacen(&authority, "<authority>", 1)
}

/// Every member of `placement` names `authority`, which is the address this process accepts a
/// connection at for this addressing.
fn assert_announced_on(case: &str, placement: &Value, authority: &str) {
    for member in MEDIA_PLACEMENT_MEMBERS {
        let value = string_member(placement, member);
        let announced = announced_authority_of(case, member, &value);
        assert_eq!(
            announced, authority,
            "case {case:?}: expected {member} to name an address this process accepts a \
             connection at ({authority:?}), got authority {announced:?} in {value:?}"
        );
    }
}

/// Every member of `placement` carries the same scheme, path and query as the member of
/// `announced` beside it: the two were composed for callers at different addresses, and only
/// the authority may differ.
fn assert_same_endpoints(case: &str, placement: &Value, announced: &Value) {
    for member in MEDIA_PLACEMENT_MEMBERS {
        let read = string_member(placement, member);
        let created = string_member(announced, member);
        assert_eq!(
            member_without_its_authority(case, member, &read),
            member_without_its_authority(case, member, &created),
            "case {case:?}: expected {member} to keep the scheme, path and query the create \
             announced ({created:?}), got {read:?}"
        );
    }
}

/// The rule: a minted meeting's `MediaPlacement` is composed on an address this process
/// accepts a connection at, so the create, a replay of that create and every read each name a
/// socket this emulator answers on — with the scheme, path and query of every member
/// unchanged.
#[tokio::test]
async fn a_minted_meetings_endpoints_name_a_socket_this_process_accepts_on() {
    for (index, case) in cases().into_iter().enumerate() {
        let Case {
            name,
            served_at,
            minter,
            created_by,
            read_by,
        } = case;
        let emulator = Emulator::served_at(served_at);
        let token = format!("tok-announced-address-{index}");
        let request = minter.request(&token, &format!("ext-announced-address-{index}"));

        // The MINT, addressed by a host of the create's own.
        let created = emulator
            .call_as("POST", minter.route(), Some(&request), created_by.host)
            .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: expected the create to answer HTTP 200, got {} with {:?}",
            created.status, created.body
        );
        let meeting = created.body["Meeting"].clone();
        let meeting_id = string_member(&meeting, "MeetingId");
        let announced = meeting["MediaPlacement"].clone();
        assert!(
            announced.is_object(),
            "case {name:?}: expected the create to announce a MediaPlacement, got {meeting:?}"
        );
        assert_announced_on(
            &format!("{name} (the create)"),
            &announced,
            created_by.authority,
        );

        // The same create REPLAYED, and the meeting READ, each through an addressing of its
        // own: every one of them is told a socket this process answers on, on the same
        // endpoints.
        for addressed in read_by {
            let replay_case = format!("{name} (replayed, addressed by {:?})", addressed.host);
            let replayed = emulator
                .call_as("POST", minter.route(), Some(&request), addressed.host)
                .await;
            assert_eq!(
                replayed.status, 200,
                "case {replay_case:?}: expected HTTP 200, got {} with {:?}",
                replayed.status, replayed.body
            );
            let replayed_placement = replayed.body["Meeting"]["MediaPlacement"].clone();
            assert_announced_on(&replay_case, &replayed_placement, addressed.authority);
            assert_same_endpoints(&replay_case, &replayed_placement, &announced);
            assert_eq!(
                string_member(&replayed.body["Meeting"], "MeetingId"),
                meeting_id,
                "case {replay_case:?}: a replayed create reports the meeting it minted"
            );

            let read_case = format!("{name} (read, addressed by {:?})", addressed.host);
            let read = emulator
                .call_as("GET", &format!("/meetings/{meeting_id}"), None, addressed.host)
                .await;
            assert_eq!(
                read.status, 200,
                "case {read_case:?}: expected HTTP 200, got {} with {:?}",
                read.status, read.body
            );
            let read_placement = read.body["Meeting"]["MediaPlacement"].clone();
            assert_announced_on(&read_case, &read_placement, addressed.authority);
            assert_same_endpoints(&read_case, &read_placement, &announced);
        }

        // A second read through the create's own addressing is byte-identical to what the
        // create announced: the reads above changed nothing for the caller that minted it.
        let again = emulator
            .call_as("GET", &format!("/meetings/{meeting_id}"), None, created_by.host)
            .await;
        assert_eq!(
            again.body["Meeting"]["MediaPlacement"], announced,
            "case {name:?}: expected a read through the create's own addressing to report \
             what the create announced, got {:?}",
            again.body["Meeting"]["MediaPlacement"]
        );
    }
}
