// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the FORM this signaling endpoint names an error shape in, in the
//! `x-amzn-errortype` response header a `restJson1` client resolves that shape from.
//!
//! The rule these pin, over a TABLE of failures rather than one recorded request:
//!
//! > Every failure this endpoint answers names its error in `x-amzn-errortype`, as the
//! > modelled shape's name with no locator suffix after it, in the form the LAYER that
//! > answered writes: an operation's own modelled error by the BARE name `restJson1` defines
//! > for that header, and a body the validator AHEAD of the operations refused by that same
//! > modelled shape QUALIFIED with the API namespace this endpoint's wire declares its shapes
//! > under. A success names no error at all.
//!
//! The rows differ along what the rule generalises over: the error CLASS (a body outside a
//! modelled `@length`, a value outside an enumerated type's value set, an ARN the service
//! cannot parse, a channel nobody created, a member the request omits, a path no operation
//! names), the LAYER that renders it (the shared validator ahead of the operations, a handler's
//! own modelled error, the framework's constraint walk worded by this service, the definition's
//! routing failure), the ROUTE answering it and the shape each of them names.
//!
//! Requests go through the same `MultiServiceRouter` `core/router` builds, so routing, the
//! validator ahead of the service, `restJson1` (de)serialization, the handler and
//! serialization all run as they do in production.

use std::sync::Arc;

use bytes::Bytes;
use engine::InMemoryEngine;
use serde_json::Value;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::{
    ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState as SignalingState,
    SignalingChannel,
};
use smithy_server_runtime::MultiServiceRouter;

const GET_ICE_SERVER_CONFIG: &str = "/v1/get-ice-server-config";
const SEND_ALEXA_OFFER_TO_MASTER: &str = "/v1/send-alexa-offer-to-master";

/// What a header value may NOT carry beside the shape's name: a namespace separator, a path
/// separator, or the separator a locator would hang off. The API namespace this endpoint
/// qualifies a door-level refusal's shape with is dotted, so a value carrying any of these is
/// not a name a client generated from this model resolves a shape from — the Smithy shape-id
/// spelling included. Spelled out here rather than read off the implementation, so this suite
/// pins the wire form itself.
const NOT_IN_AN_ERROR_NAME: [char; 3] = [':', '/', '#'];

/// The channel the rows address, registered the way the Kinesis Video control plane's
/// `CreateSignalingChannel` registers one.
const ARN: &str = "arn:aws:kinesisvideo:us-east-1:123456789012:channel/named/1700000000";

/// A well-formed channel ARN this registry holds nothing under.
const ABSENT_ARN: &str = "arn:aws:kinesisvideo:us-east-1:123456789012:channel/absent/1700000001";

/// Upper bound of the modelled `@length` on `ClientId` and on `Username`
/// (`smithy_query(query="shape", shape="ClientId,Username")`: len 1..256).
const CLIENT_ID_MAX: usize = 256;

/// The error this endpoint names for a body it would not accept, whichever layer noticed the
/// value: the shape this MODEL declares for an invalid input value
/// (`smithy_query(query="shape", shape="InvalidArgumentException")`: errorKind client,
/// httpError 400, bound to both routes). Spelled out here rather than read off the
/// implementation, so this suite pins the wire identity too — bare as an operation's own error
/// carries it, and qualified with this endpoint's API namespace as the validator ahead of them
/// carries it.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";
const QUALIFIED_INVALID_ARGUMENT: &str =
    "com.amazon.kinesis.video.v20170930.InvalidArgumentException";

/// The API namespace, and the separator behind it, that the layer AHEAD of the operations
/// qualifies a shape with — written out from the recorded refusal, as the other constants of
/// this suite are, so a row reading the bare shape back out of an announced value does not
/// read it through the implementation.
const DOOR_API_NAMESPACE: &str = "com.amazon.kinesis.video.v20170930.";

/// The emulator a row drives: the shared engine, and a router carrying this one service.
fn emulator() -> (Arc<InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(signaling::EmulatedService::new(Arc::clone(&engine)));
    (engine, router)
}

/// A request addressed to this service the way an AWS SDK addresses it.
fn request(method: &str, path: &str, body: &str) -> http::Request<Bytes> {
    http::Request::builder()
        .method(method)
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

/// One answered call: the status, the whole `x-amzn-errortype` value, and the body document.
#[derive(Debug)]
struct Answered {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: &str) -> Answered {
    let response = router.dispatch(request(method, path, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(&bytes).to_string())
        })
    };
    Answered {
        status,
        error_type,
        body,
    }
}

/// Register the channel the rows address.
fn seed(engine: &InMemoryEngine, arn: &str) {
    let channel = SignalingChannel::from_arn(arn)
        .unwrap_or_else(|| panic!("{arn} must parse as a signaling channel ARN"));
    assert!(
        engine
            .state::<SignalingState>()
            .lock()
            .register_channel(channel),
        "the registry must accept the seeded channel"
    );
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

/// The shape `answer` names, asserted to be named in the form `restJson1` resolves one from
/// whatever the shape is: the name, with no locator suffix behind it.
///
/// Returned rather than compared here, so a row that knows which value it expects asserts
/// that too and a row whose shape the layer answering chooses still pins the form.
fn named_shape(case: &str, answer: &Answered) -> String {
    let header = answer
        .error_type
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a failure must name its error shape, got {answer:?}"));
    assert!(
        !header.is_empty() && !header.contains(NOT_IN_AN_ERROR_NAME),
        "case {case:?}: expected x-amzn-errortype to carry the shape's name alone, got {header:?}"
    );
    assert_eq!(
        service_common::error_type_locator::header_shape_named(&header),
        header,
        "case {case:?}: the shape a client resolves from {header:?} must be the whole value"
    );
    header
}

/// One failure row: the request, and the status and value the endpoint owes it.
struct Row {
    case: &'static str,
    route: &'static str,
    body: String,
    status: u16,
    /// The whole value a client must read from the header — the shape this model declares for
    /// the class the failure belongs to, in the form the layer that answers it writes.
    shape: &'static str,
}

/// RULE: every failure of this endpoint — whichever class, whichever layer answers it and
/// whichever shape that layer names — names that shape in `x-amzn-errortype` with no locator
/// suffix, bare where an operation answered and qualified with this endpoint's API namespace
/// where the validator ahead of them did, and the status and the sentence the layer chose are
/// untouched by that.
#[tokio::test]
async fn every_failure_names_its_shape_without_a_locator() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    let rows: Vec<Row> = vec![
        // ---- The layer AHEAD of the service: a body member outside its modelled `@length`,
        // and a value outside an enumerated type's value set, on both routes.
        Row {
            case: "a Username past its modelled maximum",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Username": "u".repeat(CLIENT_ID_MAX + 1),
            })
            .to_string(),
            status: 400,
            shape: QUALIFIED_INVALID_ARGUMENT,
        },
        Row {
            // The modelled `Service` enumeration admits `TURN` alone
            // (`smithy_query(query="shape", shape="Service")`).
            case: "a Service outside the modelled value set",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Service": "STUN",
            })
            .to_string(),
            status: 400,
            shape: QUALIFIED_INVALID_ARGUMENT,
        },
        Row {
            case: "an empty ClientId",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": ARN, "ClientId": "" }).to_string(),
            status: 400,
            shape: QUALIFIED_INVALID_ARGUMENT,
        },
        Row {
            case: "a SenderClientId past its modelled maximum",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(ARN, &"s".repeat(CLIENT_ID_MAX + 1), "eA=="),
            status: 400,
            shape: QUALIFIED_INVALID_ARGUMENT,
        },
        Row {
            case: "an empty MessagePayload",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(ARN, "alexa-1", ""),
            status: 400,
            shape: QUALIFIED_INVALID_ARGUMENT,
        },
        // ---- The service's OWN modelled errors: a value it cannot use, and a channel the
        // registry does not hold, on both routes.
        Row {
            case: "a ChannelARN the service cannot parse, on the viewer route",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": "not-an-arn", "ClientId": "viewer-1" })
                .to_string(),
            status: 400,
            shape: INVALID_ARGUMENT,
        },
        Row {
            case: "a ChannelARN the service cannot parse, on the offer route",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body("arn:aws:kinesis:us-east-1:123456789012:stream/demo/1", "a-1", "eA=="),
            status: 400,
            shape: INVALID_ARGUMENT,
        },
        Row {
            case: "a well-formed channel ARN the registry does not hold, on the viewer route",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": ABSENT_ARN, "ClientId": "viewer-1" })
                .to_string(),
            status: 404,
            shape: "ResourceNotFoundException",
        },
        Row {
            case: "a well-formed channel ARN the registry does not hold, on the offer route",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(ABSENT_ARN, "alexa-1", "eA=="),
            status: 404,
            shape: "ResourceNotFoundException",
        },
        // ---- The framework's constraint walk, worded by this service: a required member the
        // request omits, which the shared validator leaves to the layers behind it.
        Row {
            case: "a required member the request omits",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: serde_json::json!({ "ChannelARN": ARN, "SenderClientId": "alexa-1" })
                .to_string(),
            status: 400,
            shape: INVALID_ARGUMENT,
        },
    ];

    for row in &rows {
        let answered = call(&router, "POST", row.route, &row.body).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {}, got {:?}",
            row.case, row.status, answered
        );
        let named = named_shape(row.case, &answered);
        assert_eq!(
            named, row.shape,
            "case {:?}: expected the header to name {:?}, got {:?}",
            row.case, row.shape, answered.error_type
        );
    }
}

/// RULE, the half a client BRANCHES on: the two refusals one route answers with HTTP 400 are
/// told apart by the value this header carries — the layer AHEAD of the operations names the
/// modelled shape QUALIFIED with this endpoint's API namespace, an operation's own refusal of
/// a value it cannot use names that same shape BARE — so a caller reading the whole value
/// distinguishes a door-level body refusal from a service-level invalid-argument refusal on
/// one status, while both still resolve to the one shape this model declares for the class.
///
/// The rows are the two routes, each with one refusal from each layer, since a client that
/// cannot make the distinction on either route cannot make it at all.
#[tokio::test]
async fn the_two_400_refusals_of_a_route_announce_different_values_for_one_shape() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    let routes = [
        (
            "the viewer route",
            GET_ICE_SERVER_CONFIG,
            // A body member outside its modelled `@length`: the class the layer ahead of the
            // operations answers for.
            serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "c".repeat(CLIENT_ID_MAX + 1),
            })
            .to_string(),
            // A value this service's own code cannot parse: the class an operation answers.
            serde_json::json!({ "ChannelARN": "not-an-arn", "ClientId": "viewer-1" }).to_string(),
        ),
        (
            "the offer route",
            SEND_ALEXA_OFFER_TO_MASTER,
            offer_body(ARN, "", "eA=="),
            offer_body("not-an-arn", "alexa-1", "eA=="),
        ),
    ];

    for (case, route, door_refused, operation_refused) in routes {
        let at_the_door = call(&router, "POST", route, &door_refused).await;
        let at_the_operation = call(&router, "POST", route, &operation_refused).await;
        assert_eq!(
            (at_the_door.status, at_the_operation.status),
            (400, 400),
            "case {case:?}: both refusals are answered with the modelled 400, got {at_the_door:?} \
             and {at_the_operation:?}"
        );

        let announced_at_the_door = named_shape(case, &at_the_door);
        let announced_at_the_operation = named_shape(case, &at_the_operation);
        assert_eq!(
            (
                announced_at_the_door.as_str(),
                announced_at_the_operation.as_str()
            ),
            (QUALIFIED_INVALID_ARGUMENT, INVALID_ARGUMENT),
            "case {case:?}: expected the door's refusal qualified and the operation's bare, got \
             {announced_at_the_door:?} and {announced_at_the_operation:?}"
        );
        assert_ne!(
            announced_at_the_door, announced_at_the_operation,
            "case {case:?}: a caller matching the whole value must tell the two 400s apart, got \
             {announced_at_the_door:?} twice"
        );
        assert_eq!(
            announced_at_the_door.strip_prefix(DOOR_API_NAMESPACE),
            Some(announced_at_the_operation.as_str()),
            "case {case:?}: both must name the one shape this model declares for the class, got \
             {announced_at_the_door:?} and {announced_at_the_operation:?}"
        );
    }
}

/// RULE, the half NO operation answers: a request this endpoint claims but no modelled
/// operation names is answered by the definition's own renderer, and it names its shape the
/// same way — whatever shape that renderer names, since no handler chose it.
#[tokio::test]
async fn a_failure_no_operation_answered_names_its_shape_the_same_way() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    for (case, method, path) in [
        ("a path no operation of this endpoint names", "POST", "/v1/no-such-route"),
        (
            "a method no operation binds on a modelled path",
            "GET",
            GET_ICE_SERVER_CONFIG,
        ),
    ] {
        let answered = call(&router, method, path, "{}").await;
        assert!(
            answered.status >= 400,
            "case {case:?}: expected a failure, got {answered:?}"
        );
        let named = named_shape(case, &answered);
        assert!(
            !named.is_empty(),
            "case {case:?}: expected the header to name a shape, got {answered:?}"
        );
    }
}

/// RULE, the SUCCESS half: an answer below 400 carries no `x-amzn-errortype` at all — the
/// header is not invented where there is no shape to name, on either route, and the served
/// document keeps its modelled members.
#[tokio::test]
async fn a_success_names_no_error_shape() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    for (case, route, body, member) in [
        (
            "the viewer route, with every optional member at its bound",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "c".repeat(CLIENT_ID_MAX),
                "Service": "TURN",
                "Username": "u".repeat(CLIENT_ID_MAX),
            })
            .to_string(),
            "IceServerList",
        ),
        (
            "the offer route, whose master no peer is connected as",
            SEND_ALEXA_OFFER_TO_MASTER,
            offer_body(ARN, "alexa-1", "eA=="),
            "Answer",
        ),
    ] {
        let answered = call(&router, "POST", route, &body).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the request to be served, got {answered:?}"
        );
        assert_eq!(
            answered.error_type, None,
            "case {case:?}: a success names no error shape, got {answered:?}"
        );
        assert!(
            answered.body.get(member).is_some(),
            "case {case:?}: the served document must state {member:?}, got {answered:?}"
        );
    }
}
