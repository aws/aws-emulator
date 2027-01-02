// SPDX-License-Identifier: CC0-1.0

//! WHICH SEGMENT of a `ChannelARN` this signaling data plane resolves a channel by, on both
//! routes.
//!
//! The rule these cases assert, one level above the recorded exchange (one channel, one ARN
//! rewritten a segment at a time):
//!
//! > A request's `ChannelARN` resolves a channel by the CHANNEL-NAME segment of its resource
//! > part, in the account the ARN names — not by the verbatim ARN string. The Region field,
//! > the resource-type word and the trailing creation-time number are not matched, so an ARN
//! > differing from the channel's own in any of them is served the SAME answer as the
//! > channel's own ARN; an ARN whose channel name no registered channel carries is refused
//! > HTTP 404 `ResourceNotFoundException` with `"<channelName> channel does not exist !"`,
//! > the name out of the REQUEST's ARN; and a value that is not a Kinesis Video resource ARN
//! > at all is refused HTTP 400 `InvalidArgumentException` with the fixed `"Invalid Channel
//! > ARN !"`.
//!
//! That the variants reach the SAME channel is asserted on state, not on shape: a channel
//! issues ONE TURN credential set and re-serves it for its lifetime, so every variant being
//! answered with the credentials the channel's own ARN was answered with is what proves they
//! resolved to that channel and not to one of their own.
//!
//! The rows differ along what the rule generalises over: which segment is rewritten (and
//! several at once), the channel-name forms a name may take, the region/account/creation-id
//! values an ARN states, and both routes.

use std::sync::Arc;

use bytes::Bytes;
use engine::InMemoryEngine;
use serde_json::Value;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::{register_channel_of, ChannelRegistration, OFFERED_RELAYS};
use smithy_server_runtime::MultiServiceRouter;

const GET_ICE_SERVER_CONFIG: &str = "/v1/get-ice-server-config";
const SEND_ALEXA_OFFER_TO_MASTER: &str = "/v1/send-alexa-offer-to-master";

/// The emulator a case drives: the shared engine, and a router carrying this one service.
fn emulator() -> (Arc<InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(signaling::EmulatedService::new(Arc::clone(&engine)));
    (engine, router)
}

/// A request addressed to this service the way an AWS SDK addresses it.
fn request(path: &str, body: &str) -> http::Request<Bytes> {
    http::Request::builder()
        .method("POST")
        .uri(format!("https://kinesisvideo.us-east-1.amazonaws.com{path}"))
        .header("host", "kinesisvideo.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed")
}

/// One call: the HTTP status and the parsed JSON body, with the error shape the response
/// named folded in under `__type` so one accessor reads it whichever layer refused.
async fn call(router: &MultiServiceRouter, path: &str, body: &str) -> (u16, Value) {
    let response = router.dispatch(request(path, body)).await;
    let status = response.status().as_u16();
    let errortype = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let mut parsed: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "a response body must be JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    if let (Some(errortype), Some(object)) = (errortype, parsed.as_object_mut()) {
        object
            .entry("__type".to_string())
            .or_insert(Value::String(errortype));
    }
    (status, parsed)
}

/// The modelled error shape a refusal named, with the API namespace the layer that answered
/// may have qualified it with stripped — so a row compares the SHAPE whichever layer refused.
fn error_shape(body: &Value) -> String {
    let named = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    named
        .strip_prefix("com.amazon.kinesis.video.v20170930.")
        .unwrap_or(named)
        .to_string()
}

/// The sentence a refusal carries, under either casing the layers of this endpoint use.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A `GetIceServerConfig` body.
pub(crate) fn ice_body(arn: &str) -> String {
    serde_json::json!({ "ChannelARN": arn, "ClientId": "viewer-1" }).to_string()
}

/// A `SendAlexaOfferToMaster` body.
fn offer_body(arn: &str, sender: &str, payload: &str) -> String {
    serde_json::json!({
        "ChannelARN": arn,
        "SenderClientId": sender,
        "MessagePayload": payload,
    })
    .to_string()
}

/// The `IceServerList` of a served answer, asserted to carry one entry per relay this service
/// offers, each with its `Uris`, `Username` and `Password`.
pub(crate) fn ice_servers(case: &str, body: &Value) -> Vec<Value> {
    let servers = body
        .get("IceServerList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an IceServerList, got {body}"));
    assert_eq!(
        servers.len(),
        OFFERED_RELAYS,
        "case {case:?}: expected one entry per offered relay, got {body}"
    );
    for server in &servers {
        for member in ["Uris", "Username", "Password"] {
            assert!(
                server.get(member).is_some_and(|value| !value.is_null()),
                "case {case:?}: expected every entry to carry {member}, got {server}"
            );
        }
        assert!(
            server
                .get("Uris")
                .and_then(Value::as_array)
                .is_some_and(|uris| !uris.is_empty()),
            "case {case:?}: expected a non-empty Uris, got {server}"
        );
    }
    servers
}

/// The credential a served answer carries, which is the CHANNEL's: two answers carrying the
/// same one came from the same channel record.
pub(crate) fn credential(case: &str, body: &Value) -> (String, String) {
    let servers = ice_servers(case, body);
    let first = &servers[0];
    (
        first["Username"].as_str().unwrap_or_default().to_string(),
        first["Password"].as_str().unwrap_or_default().to_string(),
    )
}

/// One channel a case runs on: its own ARN, and the ARNs a client might rebuild for it.
struct Row {
    case: &'static str,
    /// The ARN the control plane created the channel under.
    arn: &'static str,
    /// Rewritten ARNs AWS still resolves to that channel: one per segment it does not match,
    /// and one with all of them rewritten at once.
    resolving: &'static [(&'static str, &'static str)],
    /// Rewritten ARNs that name no channel: the name, or the owning account.
    refused: &'static [(&'static str, &'static str, &'static str)],
}

/// RULE: a channel is resolved by the channel-NAME segment of the request's ARN; the Region,
/// the resource type and the creation time are not matched, and only a name nothing is
/// registered under is refused — named by the NAME the request's own ARN carries.
#[tokio::test]
async fn a_channel_resolves_by_the_channel_name_segment_of_the_requests_arn() {
    let rows: &[Row] = &[
        Row {
            case: "a plain channel name",
            arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/demo-channel/1700000000",
            resolving: &[
                (
                    "the Region segment naming another Region",
                    "arn:aws:kinesisvideo:eu-west-1:123456789012:channel/demo-channel/1700000000",
                ),
                (
                    "the resource type reading stream",
                    "arn:aws:kinesisvideo:us-east-1:123456789012:stream/demo-channel/1700000000",
                ),
                (
                    "the creation time reading 1",
                    "arn:aws:kinesisvideo:us-east-1:123456789012:channel/demo-channel/1",
                ),
                (
                    "every unmatched segment rewritten at once",
                    "arn:aws:kinesisvideo:ap-northeast-1:123456789012:stream/demo-channel/1",
                ),
            ],
            refused: &[
                (
                    "a channel name never created",
                    "arn:aws:kinesisvideo:us-east-1:123456789012:channel/never-created/1700000000",
                    "never-created",
                ),
                (
                    "the channel name in another account",
                    "arn:aws:kinesisvideo:us-east-1:210987654321:channel/demo-channel/1700000000",
                    "demo-channel",
                ),
            ],
        },
        Row {
            case: "a name carrying every character the name pattern admits",
            arn: "arn:aws:kinesisvideo:eu-west-2:000000000001:channel/a.b_c-D9/42",
            resolving: &[
                (
                    "another Region",
                    "arn:aws:kinesisvideo:sa-east-1:000000000001:channel/a.b_c-D9/42",
                ),
                (
                    "the creation time reading 1",
                    "arn:aws:kinesisvideo:eu-west-2:000000000001:channel/a.b_c-D9/1",
                ),
            ],
            refused: &[(
                "one character of the name changed",
                "arn:aws:kinesisvideo:eu-west-2:000000000001:channel/a.b_c-D8/42",
                "a.b_c-D8",
            )],
        },
        Row {
            case: "a one-character name",
            arn: "arn:aws:kinesisvideo:ap-southeast-1:999999999999:channel/a/1",
            resolving: &[(
                "the resource type reading stream and another Region",
                "arn:aws:kinesisvideo:us-west-1:999999999999:stream/a/7",
            )],
            refused: &[(
                "a two-character name",
                "arn:aws:kinesisvideo:ap-southeast-1:999999999999:channel/ab/1",
                "ab",
            )],
        },
    ];

    let (engine, router) = emulator();
    for row in rows {
        assert_eq!(
            register_channel_of(&*engine, row.arn, 60),
            ChannelRegistration::Registered,
            "case {:?}: the control plane's create must register the channel",
            row.case
        );
    }

    for row in rows {
        // The channel's own ARN: served, and the credential it is answered with is the
        // channel's for its whole lifetime.
        let case = format!("{}: the channel's own ARN", row.case);
        let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(row.arn)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the channel's own ARN must be served, got {status} with {body}"
        );
        let held = credential(&case, &body);

        for (segment, variant) in row.resolving {
            let case = format!("{}: {segment}", row.case);
            let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(variant)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: an ARN differing only in a segment this plane does not match \
                 must be served, got {status} with {body}"
            );
            assert_eq!(
                credential(&case, &body),
                held,
                "case {case:?}: expected the credential the channel's own ARN was answered \
                 with, which is what proves the same channel answered, got {body}"
            );
        }

        for (variant_case, variant, missing_name) in row.refused {
            let case = format!("{}: {variant_case}", row.case);
            let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(variant)).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404, got {status} with {body}"
            );
            assert_eq!(
                error_shape(&body),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("{missing_name} channel does not exist !"),
                "case {case:?}: expected the name out of the REQUEST's ARN, got {body}"
            );
        }
    }

    // A value that is not a Kinesis Video resource ARN at all stays the service's own 400,
    // worded with nothing of the request in it: the split between the two refusals is kept.
    for (case, malformed) in [
        ("not an ARN at all", "not-an-arn"),
        (
            "an ARN of another AWS service",
            "arn:aws:kinesis:us-east-1:123456789012:stream/demo/1",
        ),
        (
            "a channel ARN in another partition",
            "arn:aws-us-gov:kinesisvideo:us-gov-west-1:123456789012:channel/demo-channel/1",
        ),
        (
            "a creation time that is not a number",
            "arn:aws:kinesisvideo:us-east-1:123456789012:channel/demo-channel/17000000x",
        ),
    ] {
        let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(malformed)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_shape(&body),
            "InvalidArgumentException",
            "case {case:?}: expected InvalidArgumentException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "Invalid Channel ARN !",
            "case {case:?}: expected the service's fixed sentence, got {body}"
        );
    }
}

/// RULE, on the OFFER route: the same resolution, so an offer addressed with a rebuilt ARN
/// reaches the channel that name resolves to — the one its own log records the offer on — and
/// a name nothing is registered under is the one refusal.
#[tokio::test]
async fn an_alexa_offer_resolves_the_channel_its_arn_names_the_same_way() {
    const ARN: &str = "arn:aws:kinesisvideo:us-west-2:123456789012:channel/offer-resolved/1700000000";
    // The same channel, addressed as a client that rebuilt the ARN would address it.
    const REWRITTEN: &str = "arn:aws:kinesisvideo:eu-central-1:123456789012:stream/offer-resolved/1";
    // A name nobody created.
    const ABSENT: &str = "arn:aws:kinesisvideo:us-west-2:123456789012:channel/offer-absent/1700000000";

    let (engine, router) = emulator();
    assert_eq!(
        register_channel_of(&*engine, ARN, 60),
        ChannelRegistration::Registered,
        "the control plane's create must register the channel"
    );

    let payload = aws_smithy_types::base64::encode("v=0\r\no=- 1 1 IN IP4 203.0.113.1\r\n");
    let case = "an offer addressed with a rebuilt ARN";
    let (status, body) = call(
        &router,
        SEND_ALEXA_OFFER_TO_MASTER,
        &offer_body(REWRITTEN, "alexa-1", &payload),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body}"
    );

    // The channel the NAME resolves to is where that offer was recorded, read back through
    // the channel's own ARN.
    {
        let state = engine
            .state::<signaling::state::ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState>(
            );
        let store = state.lock();
        let channel = store
            .resolve_channel(ARN)
            .unwrap_or_else(|error| panic!("case {case:?}: {error:?}"));
        let logged: Vec<&str> = channel
            .offers_from("alexa-1")
            .map(|offer| offer.message_payload.as_str())
            .collect();
        assert_eq!(
            logged,
            vec![payload.as_str()],
            "case {case:?}: the offer must be recorded on the channel that name resolves to"
        );
    }

    let case = "an offer for a channel name nobody created";
    let (status, body) = call(
        &router,
        SEND_ALEXA_OFFER_TO_MASTER,
        &offer_body(ABSENT, "alexa-1", &payload),
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        "offer-absent channel does not exist !",
        "case {case:?}: expected the name out of the request's ARN, got {body}"
    );
}
