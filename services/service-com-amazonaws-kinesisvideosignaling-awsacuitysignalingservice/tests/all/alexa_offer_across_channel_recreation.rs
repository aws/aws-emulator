// SPDX-License-Identifier: CC0-1.0

//! What an Alexa offer is answered with across a channel's own LIFECYCLE: a channel that was
//! created, deleted, and created again under the same name.
//!
//! The rule these cases assert, one level above the recorded exchange:
//!
//! > A `ChannelARN` names one channel INSTANCE. A request is resolved by the ACCOUNT and the
//! > CHANNEL NAME its ARN carries and not by the verbatim ARN string — the Region field, the
//! > resource-type word and a creation time no instance of that name was minted with are not
//! > segments it resolves by — but an instance that has been DELETED stays deleted: the ARN it
//! > was minted as resolves to nothing for the rest of the emulator's life, even once a channel
//! > of the same name exists again under an ARN of its own. And the `Answer` of
//! > `SendAlexaOfferToMaster` carries ONLY what a master peer attached to that channel sent
//! > back for this sender ("this API returns the SDP answer from the connected master. If the
//! > master is not connected to the signaling channel, redelivery requests are made until the
//! > message expires" — `smithy_query(query="doc",shape="SendAlexaOfferToMaster")`). So an
//! > offer to a registered channel nothing is attached to as master is ACCEPTED with HTTP 200
//! > carrying no answer value, and an ARN that resolves to no channel — a name nothing was ever
//! > created under, or an instance that was deleted — is refused 404
//! > `ResourceNotFoundException` naming the channel by the NAME its own ARN carries.
//!
//! The rows span what the rule generalises over: the channel-name forms an ARN carries, the
//! region, account and creation id each ARN states, the retention the channel was created
//! with (both published bounds of `SingleMasterConfiguration$MessageTtlSeconds` and a value
//! between them), and whether a master is attached to the channel the live ARN names.
//!
//! The channels here are created and deleted through the seams the Kinesis Video CONTROL
//! plane calls (`register_channel_of` / `forget_channel_of`), so each case drives the same
//! registry a `CreateSignalingChannel` / `DeleteSignalingChannel` pair drives.

use std::sync::Arc;

use bytes::Bytes;
use engine::InMemoryEngine;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::session::PeerConnection;
use signaling::state::{
    forget_channel_of, knows_channel_of, register_channel_of, ChannelRegistration,
    ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState as SignalingState,
    MAX_MESSAGE_TTL_SECS, MIN_MESSAGE_TTL_SECS,
};
use smithy_server_runtime::MultiServiceRouter;

// A `GetIceServerConfig` body, and the credential a served answer carries, are read with the
// sibling suite's own helpers rather than with a second copy of them: `credential` asserts one
// entry per offered relay on the way past, and two answers carrying the same credential came
// from the same channel record.
use crate::channel_resolution_by_name::{credential, ice_body};

const SEND_ALEXA_OFFER_TO_MASTER: &str = "/v1/send-alexa-offer-to-master";
const GET_ICE_SERVER_CONFIG: &str = "/v1/get-ice-server-config";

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

/// One call: the HTTP status and the parsed JSON body.
///
/// The body is parsed with `serde_json`, which tells a member STATED as null from one the
/// document does not carry at all. The `x-amzn-errortype` header is folded into `__type` so
/// one accessor reads the error shape whichever path refused the request.
async fn call(router: &MultiServiceRouter, path: &str, body: &str) -> (u16, serde_json::Value) {
    let response = router.dispatch(request(path, body)).await;
    let status = response.status().as_u16();
    let errortype = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let mut parsed: serde_json::Value = if bytes.is_empty() {
        serde_json::Value::Null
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
            .or_insert(serde_json::Value::String(errortype));
    }
    (status, parsed)
}

/// The modelled error shape a failure answered with: the shape named in `x-amzn-errortype`,
/// asserted to be the WHOLE value the answer carried with no locator suffix behind it
/// (`src/service/error_type_header.rs` owns that form; the `error_type_header_form` suite pins
/// it over a table of failures).
fn error_code(body: &serde_json::Value) -> String {
    let Some(named) = body.get("__type").and_then(serde_json::Value::as_str) else {
        return format!("no __type in {body}");
    };
    let resolved = service_common::error_type_locator::header_shape_named(named);
    assert_eq!(
        named, resolved,
        "an error shape must be named without a locator suffix, got {named:?}"
    );
    resolved.to_string()
}

/// The message a refusal carries.
fn error_message(body: &serde_json::Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Base64, the encoding `MessagePayload` and `Answer` carry SDP in: the SDK's own
/// standard-alphabet codec, the one the wire serializer uses for a blob.
fn b64(text: &str) -> String {
    aws_smithy_types::base64::encode(text)
}

/// The offer request body of one call.
fn offer_body(arn: &str, sender: &str, payload: &str) -> String {
    serde_json::json!({
        "ChannelARN": arn,
        "SenderClientId": sender,
        "MessagePayload": payload,
    })
    .to_string()
}

/// Attach a MASTER peer to `arn` that answers every offer delivered to it with `answer`,
/// addressed to whoever sent the offer.
///
/// The peer is driven through the SAME session a real master's socket task drives: its
/// bounded queue is read, the sender of each delivered offer is taken out of the frame, and
/// the answer is handed back through the channel's session, so an `Answer` a call reports is
/// one this device supplied.
fn attach_master(engine: &InMemoryEngine, arn: &str, answer: &str) -> tokio::task::JoinHandle<()> {
    let (peer, mut queued) = PeerConnection::new();
    let state = engine.state::<SignalingState>();
    {
        let mut store = state.lock();
        let channel = store
            .resolve_channel_mut(arn)
            .unwrap_or_else(|error| panic!("case {arn:?}: {error:?}"));
        assert!(
            channel.session.attach_master(peer).is_some(),
            "case {arn:?}: the channel must take a master"
        );
    }
    let answer = answer.to_string();
    let arn = arn.to_string();
    tokio::spawn(async move {
        while let Some(frame) = queued.recv().await {
            let parsed: serde_json::Value = serde_json::from_str(&frame).unwrap_or_else(|error| {
                panic!("a delivered frame must be JSON ({error}): {frame}")
            });
            let sender = parsed
                .get("senderClientId")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let mut store = state.lock();
            if let Ok(channel) = store.resolve_channel_mut(&arn) {
                channel.session.deliver_answer(&sender, &answer);
            }
        }
    })
}

/// One row: a channel name, the ARNs of its first and its recreated incarnation, the
/// retention it is created with, and what (if anything) masters the recreated channel.
struct Row {
    case: &'static str,
    /// The channel name both ARNs carry — the name a refusal has to report.
    name: &'static str,
    /// The ARN of the channel that is created and then deleted.
    stale_arn: &'static str,
    /// The ARN of the channel created afterwards under the same name, with its own
    /// creation id.
    live_arn: &'static str,
    /// An ARN of the live channel's name carrying a creation time NO instance of it was ever
    /// minted with: the segment this plane does not resolve by, so it reaches the live
    /// channel.
    unminted_arn: &'static str,
    /// `SingleMasterConfiguration$MessageTtlSeconds` the live channel is created with.
    message_ttl_secs: i32,
    /// The answer a master attached to the live channel sends, if one is attached at all.
    master_answer: Option<String>,
}

/// RULE: a `ChannelARN` names one channel INSTANCE. An offer to a registered channel with no
/// master attached is accepted with no answer value; an ARN that resolves to no channel — a
/// name nothing is registered under, or an instance that was DELETED, even while a later
/// channel of that name is live — is 404 `ResourceNotFoundException` named by the channel name
/// out of that very ARN; and a creation time no instance of the name was minted with is not a
/// segment this plane resolves by, so such an ARN reaches the live channel.
#[tokio::test]
async fn an_offer_answers_the_channel_instance_its_arn_names() {
    let sdp_answer = b64("v=0\r\no=- 7 7 IN IP4 198.51.100.21\r\ns=-\r\nt=0 0\r\na=recvonly\r\n");
    let rows = vec![
        Row {
            case: "a plain channel name, recreated with a later creation id",
            name: "demo-channel",
            stale_arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/demo-channel/1700000001",
            live_arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/demo-channel/1700000002",
            unminted_arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/demo-channel/1",
            // The lowest retention the control plane's own member admits.
            message_ttl_secs: MIN_MESSAGE_TTL_SECS,
            master_answer: Some(sdp_answer.clone()),
        },
        Row {
            case: "a name carrying every character the name pattern admits",
            name: "a.b_c-D9",
            stale_arn: "arn:aws:kinesisvideo:eu-west-1:210987654321:channel/a.b_c-D9/42",
            live_arn: "arn:aws:kinesisvideo:eu-west-1:210987654321:channel/a.b_c-D9/43",
            // A rebuilt ARN of the live channel: another Region and a placeholder creation
            // time, neither of them a segment this plane resolves by.
            unminted_arn: "arn:aws:kinesisvideo:sa-east-1:210987654321:channel/a.b_c-D9/7",
            message_ttl_secs: 30,
            master_answer: None,
        },
        Row {
            case: "a one-character name at the highest retention",
            name: "a",
            stale_arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/a/1",
            live_arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/a/2",
            unminted_arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/a/3",
            // The highest retention that member admits.
            message_ttl_secs: MAX_MESSAGE_TTL_SECS,
            master_answer: Some("x".to_string()),
        },
    ];

    let (engine, router) = emulator();

    for row in &rows {
        let case = row.case;
        let sender = "alexa-1";
        let offer = b64("v=0\r\no=- 1 1 IN IP4 203.0.113.1\r\ns=-\r\nt=0 0\r\na=sendrecv\r\n");
        let expected_message = format!("{} channel does not exist !", row.name);

        // The first incarnation is created and then deleted, the way the control plane
        // creates and deletes one.
        assert_eq!(
            register_channel_of(&*engine, row.stale_arn, row.message_ttl_secs),
            ChannelRegistration::Registered,
            "case {case:?}: the first incarnation must be registered"
        );
        assert!(
            forget_channel_of(&*engine, row.stale_arn),
            "case {case:?}: the first incarnation must have been deleted"
        );

        // An offer to the deleted channel's ARN is refused, named by the channel name that
        // ARN carries.
        let (status, body) = call(
            &router,
            SEND_ALEXA_OFFER_TO_MASTER,
            &offer_body(row.stale_arn, sender, &offer),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a deleted channel's ARN must be refused 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {body}"
        );

        // A channel of the SAME NAME is created again, with its own creation id.
        assert_eq!(
            register_channel_of(&*engine, row.live_arn, row.message_ttl_secs),
            ChannelRegistration::Registered,
            "case {case:?}: the recreated channel must be registered"
        );
        assert!(
            knows_channel_of(&*engine, row.live_arn),
            "case {case:?}: the recreated channel's ARN must resolve"
        );
        assert!(
            !knows_channel_of(&*engine, row.stale_arn),
            "case {case:?}: the earlier incarnation's ARN was never re-minted, so no channel \
             exists AS that ARN — which is the control plane's question, not the one a request \
             addressed to a channel asks"
        );

        // The recreated channel is live and has no master: the offer is ACCEPTED and carries
        // no answer, because no peer described a session for it.
        let (status, body) = call(
            &router,
            SEND_ALEXA_OFFER_TO_MASTER,
            &offer_body(row.live_arn, sender, &offer),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an offer to the live channel must be accepted, got {status} with \
             {body}"
        );
        let stated = body.get("Answer").unwrap_or_else(|| {
            panic!("case {case:?}: the Answer member must be stated, got {body}")
        });
        assert!(
            stated.is_null(),
            "case {case:?}: no master is attached, so Answer must carry no value, got {stated}"
        );
        // The channel's own record of that offer holds no answer either, so the response is
        // what the data plane kept and not a value composed for the reply.
        {
            let state = engine.state::<SignalingState>();
            let store = state.lock();
            let channel = store
                .resolve_channel(row.live_arn)
                .unwrap_or_else(|error| panic!("case {case:?}: {error:?}"));
            let logged: Vec<_> = channel.offers_from(sender).collect();
            assert_eq!(
                logged.len(),
                1,
                "case {case:?}: the accepted offer must be logged once, got {:?}",
                channel.offers
            );
            assert_eq!(
                logged.first().and_then(|offer| offer.answer.as_deref()),
                None,
                "case {case:?}: the logged offer must record no answer, got {:?}",
                channel.offers
            );
        }

        // The earlier incarnation's ARN names an instance that was DELETED, so it keeps
        // resolving to nothing: a channel of the same name existing again does not revive it.
        let (status, body) = call(
            &router,
            SEND_ALEXA_OFFER_TO_MASTER,
            &offer_body(row.stale_arn, sender, &offer),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the deleted instance's ARN must stay refused once a channel of \
             that name exists again, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {body}"
        );

        // An ARN of that name carrying a creation time NO instance of it was minted with is
        // not the deleted instance's: the creation time is not a segment this plane resolves
        // by, so it reaches the live channel and is logged on it.
        let (status, body) = call(
            &router,
            SEND_ALEXA_OFFER_TO_MASTER,
            &offer_body(row.unminted_arn, sender, &offer),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an ARN carrying a creation time no instance of that name was \
             minted with must reach the live channel, got {status} with {body}"
        );
        {
            let state = engine.state::<SignalingState>();
            let store = state.lock();
            let channel = store
                .resolve_channel(row.live_arn)
                .unwrap_or_else(|error| panic!("case {case:?}: {error:?}"));
            assert_eq!(
                channel.offers_from(sender).count(),
                2,
                "case {case:?}: only the two offers that resolved must be logged on the live \
                 channel, and the refused one must not be, got {:?}",
                channel.offers
            );
        }

        // Positive control: a master attached to the recreated channel answers this sender,
        // and that peer's own payload is what the member carries.
        if let Some(answer) = &row.master_answer {
            let _attached = attach_master(&engine, row.live_arn, answer);
            let (status, body) = call(
                &router,
                SEND_ALEXA_OFFER_TO_MASTER,
                &offer_body(row.live_arn, "alexa-2", &offer),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: an answered offer must be 200, got {status} with {body}"
            );
            assert_eq!(
                body.get("Answer").and_then(serde_json::Value::as_str),
                Some(answer.as_str()),
                "case {case:?}: Answer must be the attached master's own payload, got {body}"
            );
        }
    }
}

/// One row of the lifecycle table: a channel name and the identities an ARN of it can carry.
struct Lifecycle {
    case: &'static str,
    /// The channel name every ARN of the row carries.
    name: &'static str,
    /// The instance created first and then deleted.
    stale_arn: &'static str,
    /// The instance created afterwards under the same name.
    live_arn: &'static str,
    /// The DELETED instance's identity addressed through a rebuilt ARN: the same account,
    /// name and creation time, in another Region.
    stale_arn_rebuilt: &'static str,
    /// An ARN of that name carrying a creation time no instance of it was ever minted with.
    unminted_arn: &'static str,
}

/// RULE, on the ICE route and on the state the registry keeps: the identity of a DELETED
/// channel instance is remembered, so the ARN it was minted as resolves to nothing for good,
/// while an ARN carrying a creation time no instance of that name was minted with still
/// reaches the live channel — proven on the channel's own TURN credential, which one channel
/// issues once and re-serves, so two answers carrying it came from one record.
#[tokio::test]
async fn a_deleted_channel_instance_stays_unresolvable_on_the_ice_route() {
    let rows: &[Lifecycle] = &[
        Lifecycle {
            case: "a plain channel name",
            name: "ice-lifecycle",
            stale_arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/ice-lifecycle/1700000001",
            live_arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/ice-lifecycle/1700000002",
            stale_arn_rebuilt: "arn:aws:kinesisvideo:eu-central-1:123456789012:channel/ice-lifecycle/1700000001",
            unminted_arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/ice-lifecycle/1",
        },
        Lifecycle {
            case: "a name carrying every character the name pattern admits, another account",
            name: "a.b_c-D9",
            stale_arn: "arn:aws:kinesisvideo:eu-west-1:210987654321:channel/a.b_c-D9/42",
            live_arn: "arn:aws:kinesisvideo:eu-west-1:210987654321:channel/a.b_c-D9/43",
            stale_arn_rebuilt: "arn:aws:kinesisvideo:us-west-2:210987654321:stream/a.b_c-D9/42",
            // Another Region and the resource-type word as well: none of the three is a
            // segment this plane resolves by.
            unminted_arn: "arn:aws:kinesisvideo:sa-east-1:210987654321:stream/a.b_c-D9/7",
        },
        Lifecycle {
            case: "a one-character name",
            name: "a",
            stale_arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/a/1",
            live_arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/a/2",
            stale_arn_rebuilt: "arn:aws:kinesisvideo:ap-south-1:999999999999:channel/a/1",
            unminted_arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/a/3",
        },
    ];

    let (engine, router) = emulator();
    for row in rows {
        let case = row.case;
        let expected_message = format!("{} channel does not exist !", row.name);

        // The first instance is created, served, and deleted.
        assert_eq!(
            register_channel_of(&*engine, row.stale_arn, 60),
            ChannelRegistration::Registered,
            "case {case:?}: the first instance must be registered"
        );
        let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(row.stale_arn)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the live instance's own ARN must be served, got {status} with {body}"
        );
        let retired_credential = credential(case, &body);
        assert!(
            forget_channel_of(&*engine, row.stale_arn),
            "case {case:?}: the first instance must have been deleted"
        );

        // A channel of the SAME NAME is created again, under an ARN of its own.
        assert_eq!(
            register_channel_of(&*engine, row.live_arn, 60),
            ChannelRegistration::Registered,
            "case {case:?}: the recreated instance must be registered"
        );

        // The deleted instance's ARN resolves to nothing, whatever is held under that name.
        for (variant, arn) in [
            ("the deleted instance's own ARN", row.stale_arn),
            (
                // The same instance identity, addressed through a rebuilt ARN: the INSTANCE
                // is what is gone, not one spelling of its ARN.
                "the deleted instance's ARN rebuilt in another Region",
                row.stale_arn_rebuilt,
            ),
        ] {
            let case = format!("{case}: {variant}");
            let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(arn)).await;
            assert_eq!(
                status, 404,
                "case {case:?}: a deleted instance's ARN must be refused 404, got {status} with \
                 {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                expected_message,
                "case {case:?}: expected {expected_message:?}, got {body}"
            );
        }

        // The live instance is served, and its credential is not the retired instance's: this
        // is a different channel record, not the deleted one under a new name.
        let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(row.live_arn)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the recreated instance's own ARN must be served, got {status} with \
             {body}"
        );
        let held = credential(case, &body);
        assert_ne!(
            held, retired_credential,
            "case {case:?}: the recreated channel is its own record, so it issues its own \
             credential, got {held:?}"
        );

        // An ARN carrying a creation time no instance of that name was minted with reaches the
        // live channel, and is answered with the credential that channel is serving.
        let (status, body) = call(&router, GET_ICE_SERVER_CONFIG, &ice_body(row.unminted_arn)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an ARN carrying an unminted creation time must reach the live \
             channel, got {status} with {body}"
        );
        assert_eq!(
            credential(case, &body),
            held,
            "case {case:?}: expected the live channel's own credential, which is what proves \
             that channel answered, got {body}"
        );

        // And the registry reports the same thing about EXISTENCE on both ARNs.
        assert!(
            knows_channel_of(&*engine, row.live_arn),
            "case {case:?}: the recreated instance must exist"
        );
        assert!(
            !knows_channel_of(&*engine, row.stale_arn),
            "case {case:?}: the deleted instance must not exist"
        );
    }
}
