// SPDX-License-Identifier: CC0-1.0

//! What a Lex V2 code hook's reply has to STATE before any door of the runtime applies it, and
//! whose `requestAttributes` the call then reports — across the three services that own the
//! halves of one code hook: the Lex Models V2 control plane holds the bot and the alias that
//! names a function, Lambda holds the function and the policy that admits an invocation of it,
//! and the Lex Runtime V2 data plane serves the call.
//!
//! The rules under test, each one level above the case that reported it:
//!
//! 1. A code hook's reply has to state the DIALOG the conversation is in once the function has
//!    run: `SessionState` is the shape Amazon Lex V2 builds its response around, so a reply that
//!    carries none cannot be deserialized into that response at all and the call is refused
//!    `DependencyFailedException` (HTTP 424, the error each of these operations models) with the
//!    reader's own sentence naming the member it found null. The rule is the READER's, not one
//!    door's: every operation whose call invokes a code hook refuses the same reply the same way
//!    — `RecognizeText` in a body, `RecognizeUtterance` as a payload with `x-amz-lex-*` headers,
//!    and `PutSession` seeding a dialog that delegates its next step to a fulfilment the intent
//!    hands to a function. A refused call settles nothing, so it leaves no session: a following
//!    `GetSession` finds none. The identical call whose function answers a well-formed reply is
//!    served, and the conversation then holds that reply's own dialog and message.
//! 2. The `requestAttributes` a call reports are the ones the FUNCTION answered with, where its
//!    reply carried a map of its own — a client reads them off the answer to pick up what the
//!    hook decided — and the ones the CALLER sent where the reply carried none. Again the rule
//!    is the reply reader's, so it holds at each door, whether the map travels back as a body
//!    member or under the gzip-then-base64 header encoding.
//!
//! Only these three services together can show any of it: the reply is a function's own run,
//! and the call is the runtime's. The reply reader itself is pinned as a unit in the runtime
//! crate (`state::code_hook` and `state::code_hook_reply`).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lexruntimev2_awsdeepsenseruntimeserviceapi2_0 as runtime;
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{authorization, dispatch, Answer};
use crate::lexv2_runtime_code_hook_refusals::create_granted_function;
use crate::lexv2_runtime_code_hook_reply_contract::{Bot, INTENT, UTTERANCE};

/// The message the fulfilment function answers with.
const HOOK_REPLY: &str = "Locker booked.";

/// The session attribute the well-formed reply sets, which is how a later read tells the
/// function's own dialog from the one the engine decided.
const HOOK_ATTRIBUTE: &str = "hookReply";
/// See [`HOOK_ATTRIBUTE`].
const HOOK_ATTRIBUTE_VALUE: &str = "well-formed";

/// The sentence Amazon Lex V2 refuses a reply that states no dialog with: fixed text for this
/// error class, naming the member the reader found null and the response it was constructing.
const NO_SESSION_STATE: &str = "Invalid Lambda Response: Received invalid response from Lambda: \
                                Cannot construct instance of `IntentResponse`, problem: \
                                SessionState must not be null at [Source: UNKNOWN; byte offset: \
                                #UNKNOWN]";

/// The modelled error such a refusal is answered as (`DependencyFailedException`, HTTP 424).
const DEPENDENCY_FAILED: &str = "DependencyFailedException";

/// The attribute a caller sends with a call, which the hook rewrites its own answer from.
const CALLER_ATTRIBUTE: &str = "marker";
/// The attribute the hook answers with.
const HOOK_ANSWER_ATTRIBUTE: &str = "answered";

/// The whole emulator over ONE engine, as `core/router/src/lib.rs` assembles it for the binary.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The suite signs nothing: the `Authorization` header carries only the credential scope,
    // which is where a service reads the caller's access key id and Region from.
    router.set_request_authentication(false);
    router
}

/// The handler every row here deploys: WHICH reply it answers with is selected by the SESSION
/// the call addresses, so one function serves every door and every row and nothing but the
/// reply differs between them.
///
/// The session id is "the identifier of the user session that is having the conversation", which
/// every door of the runtime carries and the event hands the function as `sessionId` — so a row
/// needs no request attribute to steer it, and `RecognizeUtterance` can send its utterance as a
/// bare payload.
fn handler_source() -> String {
    format!(
        r#"
def handler(event, context):
    session = event["sessionId"]
    name = event["sessionState"]["intent"]["name"]
    answered = {{"messages": [{{"contentType": "PlainText", "content": "{HOOK_REPLY}"}}]}}
    # A reply that states no dialog at all, and one that states it as null: two spellings of
    # the same missing member.
    if "stateless" in session:
        return answered
    if "nullstate" in session:
        answered["sessionState"] = None
        return answered
    answered["sessionState"] = {{
        "dialogAction": {{"type": "Close"}},
        "intent": {{"name": name, "state": "Fulfilled"}},
        "sessionAttributes": {{"{HOOK_ATTRIBUTE}": "{HOOK_ATTRIBUTE_VALUE}"}},
    }}
    # The attributes the hook decides for the call, computed from the one the caller sent.
    if "answers" in session:
        sent = (event.get("requestAttributes") or {{}}).get("{CALLER_ATTRIBUTE}", "")
        answered["requestAttributes"] = {{"{HOOK_ANSWER_ATTRIBUTE}": sent[::-1]}}
    return answered
"#
    )
}

/// The bot every row addresses: one built locale whose intent hands its FULFILMENT to the
/// function the alias names, which is the pass each of the three doors below reaches.
async fn fulfilment_bot(router: &MultiServiceRouter, bot_name: &str, function: &str) -> Bot {
    let arn = create_granted_function(router, function, &handler_source()).await;
    Bot::create(
        router,
        bot_name,
        &arn,
        json!({"fulfillmentCodeHook": {"enabled": true}}),
        false,
    )
    .await
}

/// The dialog a `PutSession` seeds to reach the intent's fulfilment: "`Delegate`: the next
/// action is determined by Amazon Lex V2" (`DialogAction$type`) over an intent that "has
/// elicited all the slot values ... and is ready to fulfill the intent" (`Intent$state`).
fn delegated_fulfilment() -> Value {
    json!({
        "dialogAction": {"type": "Delegate"},
        "intent": {"name": INTENT, "state": "ReadyForFulfillment"},
    })
}

/// WHICH door of the runtime a row calls: the three that invoke a code hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    /// `RecognizeText`, which carries the call as JSON in a body.
    Text,
    /// `RecognizeUtterance`, which carries it as a request payload under its content type.
    Utterance,
    /// `PutSession`, which sets the dialog and leaves its next step to this service.
    Session,
}

/// One answer of any door, reduced to what the rows assert on. The two doors that report the
/// turn on `x-amz-lex-*` headers rather than in a body are read for the one member the rows
/// assert on there — the attributes — while what the call LEFT is read back off the
/// conversation through `GetSession` for every door alike.
struct Served {
    status: u16,
    error_code: String,
    error_message: String,
    /// `requestAttributes`, as the door reported them: `Value::Null` where it reported none.
    request_attributes: Value,
}

/// Call `door` on the session `session_id` of `bot`, carrying `request_attributes` where the row
/// sends any.
async fn call(
    router: &MultiServiceRouter,
    bot: &Bot,
    door: Door,
    session_id: &str,
    request_attributes: Option<Value>,
) -> Served {
    let path = bot.session_path(session_id);
    match door {
        Door::Text => {
            let mut body = json!({"text": UTTERANCE});
            if let Some(attributes) = request_attributes {
                body["requestAttributes"] = attributes;
            }
            let answer = dispatch(router, "POST", &format!("{path}/text"), &body.to_string()).await;
            Served {
                status: answer.status,
                error_code: answer.error_code.clone(),
                error_message: error_message(&answer.body),
                request_attributes: answer.body["requestAttributes"].clone(),
            }
        }
        // The utterance travels as the request PAYLOAD under the content type it declares, and
        // the attributes come back on a header.
        Door::Utterance => {
            let mut request = ::http::Request::builder()
                .method("POST")
                .uri(format!("https://emulator.local{path}/utterance"))
                .header("host", "emulator.local")
                .header("content-type", "text/plain; charset=utf-8")
                .header("authorization", authorization());
            if let Some(attributes) = request_attributes {
                request = request.header("x-amz-lex-request-attributes", encoded(&attributes));
            }
            let response = router
                .dispatch(
                    request
                        .body(::bytes::Bytes::from(UTTERANCE.to_string()))
                        .expect("the test request builds"),
                )
                .await;
            served_on_headers(response)
        }
        Door::Session => {
            let mut body = json!({"sessionState": delegated_fulfilment()});
            if let Some(attributes) = request_attributes {
                body["requestAttributes"] = attributes;
            }
            let response = router
                .dispatch(
                    ::http::Request::builder()
                        .method("POST")
                        .uri(format!("https://emulator.local{path}"))
                        .header("host", "emulator.local")
                        .header("content-type", "application/json")
                        .header("authorization", authorization())
                        .body(::bytes::Bytes::from(body.to_string()))
                        .expect("the test request builds"),
                )
                .await;
            served_on_headers(response)
        }
    }
}

/// The answer of a door that reports the call on the `x-amz-lex-*` HEADERS.
fn served_on_headers(response: ::http::Response<::bytes::Bytes>) -> Served {
    let status = response.status().as_u16();
    let attributes = response
        .headers()
        .get("x-amz-lex-request-attributes")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    // A refusal answers restJson1 JSON in the body, where the shape and the sentence live.
    let refusal = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
    Served {
        status,
        error_code: refusal
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        error_message: error_message(&refusal),
        request_attributes: decoded_attributes(&attributes),
    }
}

/// The sentence a refusal carries.
fn error_message(body: &Value) -> String {
    ["message", "Message"]
        .iter()
        .find_map(|name| body.get(*name).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

/// One structured header payload, under the encoding each of them documents ("compressed with
/// gzip and then base64 encoded") — written through the runtime's own encoder, so the test
/// spells no second copy of it.
fn encoded(attributes: &Value) -> String {
    runtime::state::headers::encode_text(&attributes.to_string()).expect("the payload encodes")
}

/// The `requestAttributes` header as the string map the model declares it to be, read through
/// the runtime's own decoder; `Value::Null` where the door reported no such header at all.
fn decoded_attributes(value: &str) -> Value {
    if value.is_empty() {
        return Value::Null;
    }
    json!(
        runtime::state::headers::decode_string_map("requestAttributes", value)
            .expect("the attributes header decodes")
    )
}

/// The conversation `session_id` holds, as `GetSession` reports it.
async fn read_session(router: &MultiServiceRouter, bot: &Bot, session_id: &str) -> Answer {
    dispatch(router, "GET", &bot.session_path(session_id), "").await
}

/// One row of the table below.
struct Row {
    case: &'static str,
    door: Door,
    /// The session the row addresses, which is what selects the reply its function answers.
    session_id: &'static str,
    /// Whether the call is refused as a reply the reader could not construct the response from.
    refused: bool,
}

/// RULE 1: a code-hook reply that states no dialog is refused at every door that invokes a hook,
/// with the reader's own sentence and no session left behind; the same call whose function states
/// one is served, and the conversation then holds what that reply said.
#[tokio::test]
async fn a_reply_that_states_no_dialog_is_refused_at_every_door() {
    let router = build_router();
    let bot = fulfilment_bot(&router, "StatelessReplyBot", "lex-stateless-reply-hook").await;

    let rows: [Row; 8] = [
        Row {
            case: "RecognizeText, a reply carrying no sessionState member",
            door: Door::Text,
            session_id: "text-stateless",
            refused: true,
        },
        Row {
            // The other spelling of the same missing member, which is the only thing this row
            // differs from the one above in.
            case: "RecognizeText, a reply whose sessionState is null",
            door: Door::Text,
            session_id: "text-nullstate",
            refused: true,
        },
        Row {
            case: "RecognizeText, a well-formed reply",
            door: Door::Text,
            session_id: "text-well-formed",
            refused: false,
        },
        Row {
            case: "RecognizeUtterance, a reply carrying no sessionState member",
            door: Door::Utterance,
            session_id: "utterance-stateless",
            refused: true,
        },
        Row {
            case: "RecognizeUtterance, a reply whose sessionState is null",
            door: Door::Utterance,
            session_id: "utterance-nullstate",
            refused: true,
        },
        Row {
            case: "RecognizeUtterance, a well-formed reply",
            door: Door::Utterance,
            session_id: "utterance-well-formed",
            refused: false,
        },
        Row {
            case: "PutSession delegating to a fulfilment, a reply carrying no sessionState",
            door: Door::Session,
            session_id: "session-stateless",
            refused: true,
        },
        Row {
            case: "PutSession delegating to a fulfilment, a well-formed reply",
            door: Door::Session,
            session_id: "session-well-formed",
            refused: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let served = call(&router, &bot, row.door, row.session_id, None).await;
        let read = read_session(&router, &bot, row.session_id).await;
        if row.refused {
            assert_eq!(
                (served.status, served.error_code.as_str()),
                (424, DEPENDENCY_FAILED),
                "case {case:?}: expected the modelled dependency failure, got {} {:?}",
                served.status,
                served.error_code
            );
            assert_eq!(
                served.error_message, NO_SESSION_STATE,
                "case {case:?}: the sentence the refusal carries"
            );
            // A refused call settled nothing, so it created no conversation: "Amazon Lex V2
            // creates a session when the user starts a conversation", and this one never
            // started.
            assert_eq!(
                read.status, 404,
                "case {case:?}: a refused call must leave no session, GetSession answered {} \
                 {:?}: {}",
                read.status, read.error_code, read.raw_body
            );
            continue;
        }
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the call to be served, got {} {:?}: {:?}",
            served.status, served.error_code, served.error_message
        );
        assert_eq!(
            read.status, 200,
            "case {case:?}: the conversation the call left must read back, got {} {:?}: {}",
            read.status, read.error_code, read.raw_body
        );
        let messages: Vec<&str> = read.body["messages"]
            .as_array()
            .map(|messages| {
                messages
                    .iter()
                    .map(|message| message["content"].as_str().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            messages,
            vec![HOOK_REPLY],
            "case {case:?}: the conversation must hold the function's own message, got {}",
            read.raw_body
        );
        assert_eq!(
            (
                read.body["sessionState"]["intent"]["state"].as_str(),
                read.body["sessionState"]["sessionAttributes"][HOOK_ATTRIBUTE].as_str(),
            ),
            (Some("Fulfilled"), Some(HOOK_ATTRIBUTE_VALUE)),
            "case {case:?}: the conversation must hold the dialog the function stated, got {}",
            read.body["sessionState"]
        );
    }
}

/// One row of the attributes table below.
struct AttributeRow {
    case: &'static str,
    door: Door,
    session_id: &'static str,
    /// The attributes the CALLER sends, where it sends any.
    sent: Option<&'static str>,
    /// Whether the function answers with attributes of its own for this session.
    hook_answers: bool,
}

/// RULE 2: the attributes a call reports are the ones the FUNCTION answered with where its reply
/// carried a map, and the caller's own where it did not — at every door that invokes a hook.
#[tokio::test]
async fn a_call_reports_the_request_attributes_its_code_hook_answered_with() {
    let router = build_router();
    let bot = fulfilment_bot(&router, "HookAttributesBot", "lex-hook-attributes-hook").await;

    let rows: [AttributeRow; 7] = [
        AttributeRow {
            case: "RecognizeText, the hook answers with its own map",
            door: Door::Text,
            session_id: "text-answers",
            sent: Some("kf1b50f8dd31d"),
            hook_answers: true,
        },
        AttributeRow {
            // Another value of the same attribute: what the hook answers is computed from what
            // the caller sent, so the rows are the rule rather than one recorded marker.
            case: "RecognizeText, another marker the hook rewrites",
            door: Door::Text,
            session_id: "text-answers-2",
            sent: Some("locker-desk-7"),
            hook_answers: true,
        },
        AttributeRow {
            case: "RecognizeText, the hook answers with a map while the caller sent none",
            door: Door::Text,
            session_id: "text-answers-3",
            sent: None,
            hook_answers: true,
        },
        AttributeRow {
            case: "RecognizeText, a reply carrying no attributes leaves the caller's",
            door: Door::Text,
            session_id: "text-well-formed",
            sent: Some("kept-as-sent"),
            hook_answers: false,
        },
        AttributeRow {
            case: "RecognizeUtterance, the hook answers with its own map",
            door: Door::Utterance,
            session_id: "utterance-answers",
            sent: Some("heard-marker"),
            hook_answers: true,
        },
        AttributeRow {
            case: "RecognizeUtterance, a reply carrying no attributes leaves the caller's",
            door: Door::Utterance,
            session_id: "utterance-well-formed",
            sent: Some("heard-as-sent"),
            hook_answers: false,
        },
        AttributeRow {
            case: "PutSession delegating to a fulfilment, the hook answers with its own map",
            door: Door::Session,
            session_id: "session-answers",
            sent: Some("seeded-marker"),
            hook_answers: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let sent = row.sent.map(|marker| json!({CALLER_ATTRIBUTE: marker}));
        let served = call(&router, &bot, row.door, row.session_id, sent).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the call to be served, got {} {:?}: {:?}",
            served.status, served.error_code, served.error_message
        );
        let expected = match (row.hook_answers, row.sent) {
            // The hook's own answer, which it computed from what the caller sent.
            (true, sent) => json!({
                HOOK_ANSWER_ATTRIBUTE: sent
                    .unwrap_or_default()
                    .chars()
                    .rev()
                    .collect::<String>(),
            }),
            // No function said anything about them, so the caller's own stand.
            (false, Some(marker)) => json!({CALLER_ATTRIBUTE: marker}),
            (false, None) => Value::Null,
        };
        assert_eq!(
            served.request_attributes, expected,
            "case {case:?}: the attributes the call reports"
        );
    }
}

/// RULE 2, read back on the conversation: the `sessionAttributes` a fulfilment hook returned are
/// the session's, so the next turn of that conversation is handed them — while the request
/// attributes of one call, "request-specific information", outlive nothing.
#[tokio::test]
async fn the_attributes_a_hook_returned_carry_into_the_next_turn() {
    let router = build_router();
    let bot = fulfilment_bot(&router, "HookCarryBot", "lex-hook-carry-hook").await;

    let session_id = "carry-answers";
    let first = call(
        &router,
        &bot,
        Door::Text,
        session_id,
        Some(json!({CALLER_ATTRIBUTE: "first-marker"})),
    )
    .await;
    assert_eq!(
        first.status, 200,
        "the first turn must be served, got {} {:?}: {:?}",
        first.status, first.error_code, first.error_message
    );

    let read = read_session(&router, &bot, session_id).await;
    assert_eq!(
        read.status, 200,
        "the conversation the turn left must read back, got {} {:?}: {}",
        read.status, read.error_code, read.raw_body
    );
    assert_eq!(
        read.body["sessionState"]["sessionAttributes"][HOOK_ATTRIBUTE].as_str(),
        Some(HOOK_ATTRIBUTE_VALUE),
        "the attributes the hook set are the session's, got {}",
        read.body["sessionState"]
    );
    assert!(
        read.body["sessionState"]["sessionAttributes"]
            .get(CALLER_ATTRIBUTE)
            .is_none(),
        "a request attribute outlives the call that carried it in nothing, got {}",
        read.body["sessionState"]
    );
}
