// SPDX-License-Identifier: CC0-1.0

//! End-to-end behaviour of `UpdateProfileWithAgent` over the real awsJson1_0 wire,
//! read back through `GetDataTransformationProfile`.
//!
//! The rule under test: one call serves ONE TURN of a multi-turn agent conversation
//! over a stored data transformation profile. It resolves the profile (a 404 naming
//! the profile and the DRAFT the turn resolved when no record holds it), records the
//! turn against the conversation the request names — minting a `ConversationId` when
//! it names none — and answers HTTP 200 with an `application/vnd.amazon.eventstream`
//! body: the `initial-response` frame a client reads the output shape out of, then a
//! `ProgressEvent`, then the agent's `TextMessageEvent` (or an in-band
//! `ErrorEvent` for a confirmation the conversation is not waiting for), then an
//! `EndOfOutputEvent` carrying the final response, the conversation id, and the
//! `Options` the next turn may answer with. A `confirmation_response` turn that names
//! the APPLYING option is the only turn that writes: it stamps the profile's DRAFT
//! with the agent's `ChangeDescription` and the instant it ran, and leaves the DRAFT's
//! mapping files exactly as they were.
//!
//! The rows differ along what the rule generalises over: the message `Type`, whether
//! the call carries a `ConversationId` and whether that id is one the service minted
//! or one the caller chose, the published bounds of `ConversationId` and of the
//! message `Body` (and one past each), which option a confirmation answers, how many
//! mapping files the profile holds, and its source format.
//!
//! Every call below goes through `MultiServiceRouter::dispatch` — the same entry point
//! `core/router` serves — so routing, deserialization, the modelled constraints, the
//! event-stream framing and the error envelope are all exercised, not bypassed.

use std::sync::Arc;

use aws_smithy_eventstream::frame::read_message_from;
use aws_smithy_types::event_stream::HeaderValue;
use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_healthlake_healthlake::scaffolded::wire_http_status;
use service_com_amazonaws_healthlake_healthlake::state::{
    agent_change_description, agent_nothing_to_confirm_message, agent_unoffered_option_message,
    conversation_not_found_message, conversation_of_other_profile_message, datastore_arn,
    profile_arn, profile_version_not_found_message, AGENT_APPLY_OPTION, AGENT_DISCARD_OPTION,
    AGENT_ERROR_VALIDATION, AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE, AGENT_MESSAGE_TYPE_NORMAL,
    DRAFT_PROFILE_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::data_access_role_pass_role::{form_encode, xml_element};
use crate::data_transformation_profile::{mapping, mapping_of, modelled_message, reported_mapping};
use crate::fhir_datastore_lifecycle::{error_code, error_message, string_at};

/// The media type an event-stream body carries.
const EVENT_STREAM: &str = "application/vnd.amazon.eventstream";

/// The three frame headers an SDK's event-stream decoder reads.
const MESSAGE_TYPE: &str = ":message-type";
const EVENT_TYPE: &str = ":event-type";
const CONTENT_TYPE: &str = ":content-type";

/// The media type a protocol-serialized frame declares its payload in, under this
/// service's awsJson1_0 protocol.
const JSON_PAYLOAD: &str = "application/json";

/// The `AgentOutputMessageStream` members this operation frames, as
/// `smithy_query(query="shape",shape="AgentOutputMessageStream")` names them.
const PROGRESS_EVENT: &str = "ProgressEvent";
const TEXT_MESSAGE_EVENT: &str = "TextMessageEvent";
const ERROR_EVENT: &str = "ErrorEvent";
const END_OF_OUTPUT_EVENT: &str = "EndOfOutputEvent";

/// The frame an event-stream response OPENS with, before any frame of the union: a
/// client reads the output shape itself out of it, and treats a body that begins with
/// anything else as unparseable.
const INITIAL_RESPONSE_EVENT: &str = service_common::event_stream::INITIAL_RESPONSE_EVENT;

/// The emulated HealthLake service behind the production router, reached with the raw
/// response so an event-stream body can be decoded frame by frame.
struct Agent {
    router: MultiServiceRouter,
}

impl Agent {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(
            service_com_amazonaws_healthlake_healthlake::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Dispatch one awsJson1_0 call, returning the whole response.
    async fn call(&self, operation: &str, body: &Value) -> http::Response<Bytes> {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("HealthLake.{operation}"))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("the request builds");
        self.router.dispatch(request).await
    }

    /// Dispatch a JSON call that must succeed, returning its parsed body.
    async fn ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let response = self.call(operation, body).await;
        let status = response.status().as_u16();
        let payload: Value =
            serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        assert!(
            (200..300).contains(&status),
            "case {case:?}: {operation} must succeed, got {status}: {payload}"
        );
        payload
    }

    /// Create a profile holding `content` and return its `ProfileId`.
    async fn profile(
        &self,
        case: &str,
        name: &str,
        source_format: &str,
        content: &std::collections::BTreeMap<String, String>,
    ) -> String {
        let entries: Map<String, Value> = content
            .iter()
            .map(|(path, body)| (path.clone(), Value::String(body.clone())))
            .collect();
        let created = self
            .ok(
                case,
                "CreateDataTransformationProfile",
                &json!({
                    "ProfileName": name,
                    "SourceFormat": source_format,
                    "Source": { "ProfileMapping": { "ProfileMapping": Value::Object(entries) } },
                }),
            )
            .await;
        string_at(&created, "ProfileId")
    }

    /// The DRAFT `GetDataTransformationProfile` reports for `profile_id`.
    async fn draft(&self, case: &str, profile_id: &str) -> Value {
        self.ok(
            case,
            "GetDataTransformationProfile",
            &json!({ "ProfileId": profile_id, "ProfileVersion": DRAFT_PROFILE_VERSION }),
        )
        .await
    }

    /// One agent turn that must be served: returns its decoded frames.
    async fn turn(&self, case: &str, request: &Value) -> Vec<Frame> {
        let response = self.call("UpdateProfileWithAgent", request).await;
        let status = response.status().as_u16();
        assert_eq!(
            status,
            200,
            "case {case:?}: a served turn must answer 200, got {status}: {:?}",
            String::from_utf8_lossy(response.body())
        );
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            content_type, EVENT_STREAM,
            "case {case:?}: expected a {EVENT_STREAM} body, got {content_type:?}"
        );
        decode_frames(case, response.body())
    }

    /// One agent turn that must be refused: returns `(status, error code, body)`.
    async fn refused(&self, case: &str, request: &Value) -> (u16, String, Value) {
        let response = self.call("UpdateProfileWithAgent", request).await;
        let status = response.status().as_u16();
        let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        assert!(
            status >= 400,
            "case {case:?}: the turn must be refused, got {status}: {payload}"
        );
        (status, error_code(&payload), payload)
    }
}

/// One decoded frame of a response stream.
#[derive(Debug, Clone)]
struct Frame {
    event_type: String,
    /// The `:content-type` the frame declares its payload in, which an SDK's decoder
    /// reads the payload with.
    content_type: Option<String>,
    payload: Value,
}

/// Decode a response body into its frames, asserting the frame headers an SDK decoder
/// requires of every one.
fn decode_frames(case: &str, body: &[u8]) -> Vec<Frame> {
    let mut buffer = Bytes::copy_from_slice(body);
    let mut frames = Vec::new();
    while !buffer.is_empty() {
        let message = read_message_from(&mut buffer).unwrap_or_else(|error| {
            panic!("case {case:?}: the body must decode as event-stream frames: {error}")
        });
        let read = |name: &str| {
            message
                .headers()
                .iter()
                .find(|header| header.name().as_str() == name)
                .map(|header| match header.value() {
                    HeaderValue::String(value) => value.as_str().to_string(),
                    other => format!("{other:?}"),
                })
        };
        assert_eq!(
            read(MESSAGE_TYPE).as_deref(),
            Some("event"),
            "case {case:?}: every frame of this union is a data event, got {:?}",
            read(MESSAGE_TYPE)
        );
        let event_type = read(EVENT_TYPE)
            .unwrap_or_else(|| panic!("case {case:?}: a frame named no {EVENT_TYPE}"));
        let payload: Value = serde_json::from_slice(message.payload()).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the {event_type} payload must be JSON ({error}), got {:?}",
                String::from_utf8_lossy(message.payload())
            )
        });
        frames.push(Frame {
            event_type,
            content_type: read(CONTENT_TYPE),
            payload,
        });
    }
    frames
}

/// The event types of a stream, in order.
fn event_types(frames: &[Frame]) -> Vec<&str> {
    frames.iter().map(|frame| frame.event_type.as_str()).collect()
}

/// The one frame of `event_type` a stream carries.
fn only(case: &str, frames: &[Frame], event_type: &str) -> Value {
    let matching: Vec<&Frame> = frames
        .iter()
        .filter(|frame| frame.event_type == event_type)
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: expected exactly one {event_type}, got {:?}",
        event_types(frames)
    );
    matching[0].payload.clone()
}

/// A string member of a frame payload.
fn frame_string(case: &str, payload: &Value, member: &str) -> String {
    payload[member]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the frame must carry a string {member}, got {payload}")
        })
        .to_string()
}

/// The `Options` of an `EndOfOutputEvent`, or an empty list when it carries none.
fn options(payload: &Value) -> Vec<String> {
    payload["Options"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One `UpdateProfileWithAgent` request body.
fn turn_request(profile_id: &str, message_type: &str, body: &str, conversation: Option<&str>) -> Value {
    let mut request = json!({
        "ProfileId": profile_id,
        "InputMessage": { "Body": body, "Type": message_type },
    });
    if let Some(conversation) = conversation {
        request["ConversationId"] = json!(conversation);
    }
    request
}

/// One row of the turn table: how the profile is shaped and how the conversation is
/// addressed.
struct Row {
    case: &'static str,
    source_format: &'static str,
    content: std::collections::BTreeMap<String, String>,
    /// The caller's first message. The modelled `AgentMessageString` bound is
    /// 1..40960 characters, so a single character and a 40 960-character message are
    /// both at a published edge.
    body: String,
    /// Which option the confirmation answers, and whether it is the applying one.
    answer: &'static str,
    applies: bool,
}

/// The turn table. Every row must run the same loop: a `normal` turn offers both
/// options, and the `confirmation_response` turn that answers the APPLYING option is
/// the only one that stamps the DRAFT.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a minted conversation, the applying option, one mapping file",
            source_format: "CSV",
            content: mapping(&[("patients.csv.map", "Patient.id <- patient_id")]),
            body: "map the patient name columns".to_string(),
            answer: AGENT_APPLY_OPTION,
            applies: true,
        },
        Row {
            case: "a minted conversation, the discarding option, many mapping files",
            source_format: "CCDA",
            content: mapping_of(12),
            body: "drop the vitals section".to_string(),
            answer: AGENT_DISCARD_OPTION,
            applies: false,
        },
        Row {
            case: "a one-file C-CDA profile, the applying option, a one-character message",
            source_format: "CCDA",
            content: mapping(&[("sections/problems.map", "Condition.code <- problem/code")]),
            body: "c".to_string(),
            answer: AGENT_APPLY_OPTION,
            applies: true,
        },
        Row {
            case: "a message at the modelled 40960-character maximum",
            source_format: "CSV",
            content: mapping_of(3),
            body: "b".repeat(40_960),
            answer: AGENT_APPLY_OPTION,
            applies: true,
        },
        Row {
            case: "the applying option answered in a different ASCII case",
            source_format: "CSV",
            content: mapping(&[("encounters.csv.map", "Encounter.id <- encounter_id")]),
            body: "normalise the encounter ids".to_string(),
            answer: "YES, RECORD THIS CHANGE ON THE DRAFT",
            applies: true,
        },
    ]
}

/// RULE, over the whole table: a `normal` turn asks and offers the options, and the
/// `confirmation_response` that answers the applying option is the one that stamps the
/// DRAFT — leaving its mapping files untouched either way.
#[tokio::test]
async fn an_agent_turn_asks_then_the_confirmed_turn_stamps_the_draft() {
    let healthlake = Agent::new();

    for row in rows() {
        let case = row.case;
        let profile_id = healthlake
            .profile(case, "agent-profile", row.source_format, &row.content)
            .await;
        let before = healthlake.draft(case, &profile_id).await;
        assert!(
            before["ChangeDescription"].is_null(),
            "case {case:?}: a created DRAFT carries no change description, got {before}"
        );
        let created_at = before["LastUpdatedAt"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: the DRAFT must report LastUpdatedAt"));

        // Turn one: the agent asks, and offers exactly the two options. A conversation
        // is OPENED by the turn that names none, which is every row here.
        let asked = healthlake
            .turn(
                case,
                &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, &row.body, None),
            )
            .await;
        assert_eq!(
            event_types(&asked),
            vec![
                INITIAL_RESPONSE_EVENT,
                PROGRESS_EVENT,
                TEXT_MESSAGE_EVENT,
                END_OF_OUTPUT_EVENT
            ],
            "case {case:?}: a served turn opens with the initial response, then frames \
             progress, text and end-of-output"
        );
        let end = only(case, &asked, END_OF_OUTPUT_EVENT);
        let conversation_id = frame_string(case, &end, "ConversationId");
        assert_eq!(
            conversation_id.len(),
            36,
            "case {case:?}: a minted ConversationId fills the modelled 36-character \
             maximum, got {conversation_id:?}"
        );
        assert_eq!(
            options(&end),
            vec![
                AGENT_APPLY_OPTION.to_string(),
                AGENT_DISCARD_OPTION.to_string()
            ],
            "case {case:?}: the proposal offers both options, got {end}"
        );
        let expected_question = {
            // The question is composed from the stored profile, so it is read back
            // from the service's own state rather than written out here.
            let draft = healthlake.draft(case, &profile_id).await;
            assert!(
                draft["ChangeDescription"].is_null(),
                "case {case:?}: an unanswered proposal writes nothing, got {draft}"
            );
            frame_string(case, &end, "FinalResponseMessage")
        };
        assert_eq!(
            frame_string(case, &only(case, &asked, TEXT_MESSAGE_EVENT), "Message"),
            expected_question,
            "case {case:?}: the text event carries the turn's whole answer"
        );
        assert!(
            expected_question.contains(AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE),
            "case {case:?}: the question says how to answer it, got {expected_question:?}"
        );
        assert!(
            // Only a message long enough to be distinctive proves anything here: a
            // one-character body at the modelled minimum occurs in English prose by
            // coincidence, so it is checked by the bound rows instead.
            row.body.len() < 8 || !expected_question.contains(row.body.as_str()),
            "case {case:?}: the agent must not quote the @sensitive message back"
        );

        // Turn two: the confirmation.
        let answered = healthlake
            .turn(
                case,
                &turn_request(
                    &profile_id,
                    AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                    row.answer,
                    Some(&conversation_id),
                ),
            )
            .await;
        assert_eq!(
            event_types(&answered),
            vec![
                INITIAL_RESPONSE_EVENT,
                PROGRESS_EVENT,
                TEXT_MESSAGE_EVENT,
                END_OF_OUTPUT_EVENT
            ],
            "case {case:?}: an answered turn frames progress, text and end-of-output"
        );
        let answered_end = only(case, &answered, END_OF_OUTPUT_EVENT);
        assert_eq!(
            frame_string(case, &answered_end, "ConversationId"),
            conversation_id,
            "case {case:?}: the answer stays in the same conversation"
        );
        assert!(
            options(&answered_end).is_empty(),
            "case {case:?}: an answered question offers nothing more, got {answered_end}"
        );

        let after = healthlake.draft(case, &profile_id).await;
        assert_eq!(
            reported_mapping(case, &after),
            row.content,
            "case {case:?}: an agent turn never rewrites the DRAFT's mapping files"
        );
        if row.applies {
            assert_eq!(
                after["ChangeDescription"].as_str(),
                Some(agent_change_description(&conversation_id).as_str()),
                "case {case:?}: the confirmed turn stamps the agent's change description, \
                 got {after}"
            );
            let stamped = after["LastUpdatedAt"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: the DRAFT must report LastUpdatedAt"));
            assert!(
                stamped >= created_at,
                "case {case:?}: expected LastUpdatedAt at or after the create's \
                 {created_at}, got {stamped}"
            );
        } else {
            assert!(
                after["ChangeDescription"].is_null(),
                "case {case:?}: a declined turn writes nothing, got {after}"
            );
            assert_eq!(
                after["LastUpdatedAt"].as_f64(),
                Some(created_at),
                "case {case:?}: a declined turn stamps no instant, got {after}"
            );
        }
    }
}

/// The agent's sentences are composed from the STORED profile and the STORED
/// conversation, so each turn's answer is the one its own state names — never a
/// constant independent of what is held.
#[tokio::test]
async fn the_agent_answers_from_the_stored_profile_and_conversation() {
    let healthlake = Agent::new();
    let case = "two profiles, one conversation each";

    for (name, source_format, content) in [
        ("agent-one", "CSV", mapping(&[("a.map", "Patient.id <- id")])),
        ("agent-two", "CCDA", mapping_of(5)),
    ] {
        let profile_id = healthlake
            .profile(case, name, source_format, &content)
            .await;
        let asked = healthlake
            .turn(
                case,
                &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "please help", None),
            )
            .await;
        let end = only(case, &asked, END_OF_OUTPUT_EVENT);
        let conversation_id = frame_string(case, &end, "ConversationId");
        let question = frame_string(case, &end, "FinalResponseMessage");
        assert!(
            question.contains(name),
            "case {case:?}: the question names the profile it read, got {question:?}"
        );
        assert!(
            question.contains(&content.len().to_string()),
            "case {case:?}: the question states how many files the DRAFT holds, got \
             {question:?}"
        );
        let progress = frame_string(case, &only(case, &asked, PROGRESS_EVENT), "Message");
        assert!(
            progress.contains(&profile_id),
            "case {case:?}: the progress event names the profile it read, got {progress:?}"
        );
        assert!(
            progress.contains("Turn 1"),
            "case {case:?}: the first turn of a conversation reports itself as turn 1, got \
             {progress:?}"
        );

        // The second turn of the SAME conversation reports itself as turn 2, which is
        // what makes the conversation multi-turn rather than stateless.
        let again = healthlake
            .turn(
                case,
                &turn_request(
                    &profile_id,
                    AGENT_MESSAGE_TYPE_NORMAL,
                    "and one more thing",
                    Some(&conversation_id),
                ),
            )
            .await;
        let progress = frame_string(case, &only(case, &again, PROGRESS_EVENT), "Message");
        assert!(
            progress.contains("Turn 2"),
            "case {case:?}: the second turn of a conversation reports itself as turn 2, got \
             {progress:?}"
        );
    }
}

/// A `confirmation_response` the conversation is not waiting for is reported IN BAND:
/// the request and the profile were both fine, so the stream begins and carries an
/// `ErrorEvent` with the modelled `AgentErrorType` value instead of the agent's text —
/// and nothing is written.
#[tokio::test]
async fn an_unexpected_confirmation_is_reported_in_band() {
    let healthlake = Agent::new();
    let case = "confirmations the conversation is not waiting for";
    let content = mapping(&[("a.map", "Patient.id <- id")]);
    let profile_id = healthlake
        .profile(case, "agent-in-band", "CSV", &content)
        .await;

    // A conversation that has served a turn but was never asked for a change: its
    // first turn is the confirmation itself, so nothing is pending in it.
    let unasked = healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_APPLY_OPTION,
                None,
            ),
        )
        .await;
    let unasked_conversation = frame_string(
        case,
        &only(case, &unasked, END_OF_OUTPUT_EVENT),
        "ConversationId",
    );
    // A proposal on the profile under test, in its own conversation, ANSWERED with the
    // discarding option — so the conversation goes back to waiting for nothing and the
    // DRAFT is left alone.
    let answered = healthlake
        .turn(
            case,
            &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
        )
        .await;
    let answered_conversation = frame_string(
        case,
        &only(case, &answered, END_OF_OUTPUT_EVENT),
        "ConversationId",
    );
    healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_DISCARD_OPTION,
                Some(&answered_conversation),
            ),
        )
        .await;
    // A proposal still waiting for its answer, for the row that answers none of the
    // options it offered.
    let own = healthlake
        .turn(
            case,
            &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
        )
        .await;
    let own_conversation =
        frame_string(case, &only(case, &own, END_OF_OUTPUT_EVENT), "ConversationId");

    // (row, request, the sentence the in-band error must carry, the options it must
    // re-offer)
    let offered = vec![
        AGENT_APPLY_OPTION.to_string(),
        AGENT_DISCARD_OPTION.to_string(),
    ];
    let rows: Vec<(&str, Value, String, Vec<String>)> = vec![
        (
            "a confirmation in a conversation nothing was proposed in",
            turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_APPLY_OPTION,
                Some(&unasked_conversation),
            ),
            agent_nothing_to_confirm_message(&profile_id, &unasked_conversation),
            Vec::new(),
        ),
        (
            "a second confirmation of a proposal already answered",
            turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_APPLY_OPTION,
                Some(&answered_conversation),
            ),
            agent_nothing_to_confirm_message(&profile_id, &answered_conversation),
            Vec::new(),
        ),
        (
            "a confirmation naming none of the options offered",
            turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                "maybe later",
                Some(&own_conversation),
            ),
            agent_unoffered_option_message(&offered),
            offered.clone(),
        ),
    ];

    for (row, request, expected, reoffered) in rows {
        let frames = healthlake.turn(row, &request).await;
        assert_eq!(
            event_types(&frames),
            vec![
                INITIAL_RESPONSE_EVENT,
                PROGRESS_EVENT,
                ERROR_EVENT,
                END_OF_OUTPUT_EVENT
            ],
            "case {row:?}: an in-band failure frames an ErrorEvent instead of the text"
        );
        let error = only(row, &frames, ERROR_EVENT);
        assert_eq!(
            frame_string(row, &error, "Error"),
            AGENT_ERROR_VALIDATION,
            "case {row:?}: the in-band error names the modelled AgentErrorType, got {error}"
        );
        assert_eq!(
            frame_string(row, &error, "Message"),
            expected,
            "case {row:?}: the in-band error says why the turn could not be acted on"
        );
        let end = only(row, &frames, END_OF_OUTPUT_EVENT);
        assert_eq!(
            frame_string(row, &end, "FinalResponseMessage"),
            expected,
            "case {row:?}: the final response carries the same sentence"
        );
        assert_eq!(
            options(&end),
            reoffered,
            "case {row:?}: a conversation still waiting re-offers its options, got {end}"
        );
        let draft = healthlake.draft(row, &profile_id).await;
        assert!(
            draft["ChangeDescription"].is_null(),
            "case {row:?}: an in-band failure writes nothing, got {draft}"
        );
        assert_eq!(
            reported_mapping(row, &draft),
            content,
            "case {row:?}: an in-band failure leaves the DRAFT's files alone"
        );
    }

    // The proposal survived every in-band failure above, so answering it still works.
    let case = "the confirmation after the in-band failures";
    healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_APPLY_OPTION,
                Some(&own_conversation),
            ),
        )
        .await;
    let draft = healthlake.draft(case, &profile_id).await;
    assert_eq!(
        draft["ChangeDescription"].as_str(),
        Some(agent_change_description(&own_conversation).as_str()),
        "case {case:?}: the proposal is still answerable, got {draft}"
    );
}

/// Every turn this service refuses BEFORE the stream begins, and what each is refused
/// with. A row whose expected code is `None` is refused by the modelled constraints,
/// where only the status is this slice's to assert.
fn refusal_rows(profile_id: &str) -> Vec<(&'static str, Value, u16, Option<&'static str>)> {
    vec![
        (
            "a well-formed ProfileId no profile has",
            turn_request(
                "ffffffffffffffffffffffffffffffff",
                AGENT_MESSAGE_TYPE_NORMAL,
                "a change",
                None,
            ),
            wire_http_status(404),
            Some("ResourceNotFoundException"),
        ),
        (
            "a ProfileId that is not 32 hexadecimal characters",
            turn_request("not-a-profile-id", AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
            400,
            None,
        ),
        (
            "a ProfileId in uppercase hexadecimal, outside the modelled pattern",
            turn_request(
                "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
                AGENT_MESSAGE_TYPE_NORMAL,
                "a change",
                None,
            ),
            400,
            None,
        ),
        (
            "no InputMessage at all, the modelled required member",
            json!({ "ProfileId": profile_id }),
            400,
            None,
        ),
        (
            "an InputMessage with no Type, the modelled required member",
            json!({ "ProfileId": profile_id, "InputMessage": { "Body": "a change" } }),
            400,
            None,
        ),
        (
            "a message Type outside the modelled AgentInputMessageType value set",
            turn_request(profile_id, "shout", "a change", None),
            400,
            None,
        ),
        (
            "an empty message Body, below the modelled 1-character minimum",
            turn_request(profile_id, AGENT_MESSAGE_TYPE_NORMAL, "", None),
            400,
            None,
        ),
        (
            "a message Body one character past the modelled 40960-character maximum",
            turn_request(
                profile_id,
                AGENT_MESSAGE_TYPE_NORMAL,
                &"b".repeat(40_961),
                None,
            ),
            400,
            None,
        ),
        (
            "an empty ConversationId, below the modelled 1-character minimum",
            turn_request(profile_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", Some("")),
            400,
            None,
        ),
        (
            "a ConversationId one character past the modelled 36-character maximum",
            turn_request(
                profile_id,
                AGENT_MESSAGE_TYPE_NORMAL,
                "a change",
                Some(&"c".repeat(37)),
            ),
            400,
            None,
        ),
    ]
}

/// Every refused turn is refused with the modelled status and a JSON error envelope —
/// not an event stream — and writes nothing.
#[tokio::test]
async fn refused_turns_never_begin_a_stream() {
    let healthlake = Agent::new();
    let case = "refusals";
    let content = mapping(&[("a.map", "Patient.id <- id")]);
    let profile_id = healthlake
        .profile(case, "agent-refusals", "CSV", &content)
        .await;

    for (row, request, expected_status, expected_code) in refusal_rows(&profile_id) {
        let (status, code, payload) = healthlake.refused(row, &request).await;
        assert_eq!(
            status, expected_status,
            "case {row:?}: expected HTTP {expected_status}, got {status}: {payload}"
        );
        if let Some(expected_code) = expected_code {
            assert_eq!(
                code.as_str(),
                expected_code,
                "case {row:?}: expected {expected_code}, got {payload}"
            );
        }
        assert!(
            modelled_message(&payload).is_some(),
            "case {row:?}: a refusal carries the modelled Message member, got {payload}"
        );
        if expected_code == Some("ResourceNotFoundException") {
            let named = string_at(&request, "ProfileId");
            assert_eq!(
                modelled_message(&payload),
                Some(
                    profile_version_not_found_message(&named, DRAFT_PROFILE_VERSION).as_str()
                ),
                "case {row:?}: an unknown profile is named beside the DRAFT the turn \
                 resolved, got {payload}"
            );
        }
        let draft = healthlake.draft(row, &profile_id).await;
        assert!(
            draft["ChangeDescription"].is_null(),
            "case {row:?}: a refused turn writes nothing, got {draft}"
        );
    }

    // A turn still works after every refusal above.
    let case = "the turn after the refusals";
    let frames = healthlake
        .turn(
            case,
            &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
        )
        .await;
    assert_eq!(
        event_types(&frames),
        vec![
            INITIAL_RESPONSE_EVENT,
            PROGRESS_EVENT,
            TEXT_MESSAGE_EVENT,
            END_OF_OUTPUT_EVENT
        ],
        "case {case:?}: the turn after the refusals is served"
    );
}

/// Each of the three outcomes a served turn can have answers with its OWN sentence,
/// and every one of them names the profile and the version it is about — so a caller
/// reading the stream can tell the outcomes apart and sees the state each answer was
/// computed from.
#[tokio::test]
async fn the_three_turn_outcomes_answer_three_distinct_state_naming_sentences() {
    let healthlake = Agent::new();
    let case = "the proposal, declined and applied sentences";
    let name = "agent-wording";
    let content = mapping_of(4);
    let profile_id = healthlake.profile(case, name, "CCDA", &content).await;

    let asked = healthlake
        .turn(
            case,
            &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
        )
        .await;
    let end = only(case, &asked, END_OF_OUTPUT_EVENT);
    let conversation_id = frame_string(case, &end, "ConversationId");
    let proposal = frame_string(case, &end, "FinalResponseMessage");

    let declined = healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_DISCARD_OPTION,
                Some(&conversation_id),
            ),
        )
        .await;
    let declined = frame_string(
        case,
        &only(case, &declined, END_OF_OUTPUT_EVENT),
        "FinalResponseMessage",
    );

    // Ask again in the SAME conversation, then answer the applying option.
    healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_NORMAL,
                "a change",
                Some(&conversation_id),
            ),
        )
        .await;
    let applied = healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
                AGENT_APPLY_OPTION,
                Some(&conversation_id),
            ),
        )
        .await;
    let applied = frame_string(
        case,
        &only(case, &applied, END_OF_OUTPUT_EVENT),
        "FinalResponseMessage",
    );

    let answers = [
        ("the proposal", &proposal),
        ("the declined answer", &declined),
        ("the applied answer", &applied),
    ];
    for (step, sentence) in answers {
        assert!(
            sentence.contains(name),
            "case {case:?}: {step} must name the profile it is about, got {sentence:?}"
        );
        assert!(
            sentence.contains(&DRAFT_PROFILE_VERSION.to_string()),
            "case {case:?}: {step} must name the version it is about, got {sentence:?}"
        );
    }
    for (left_step, left) in answers {
        for (right_step, right) in answers {
            assert!(
                left_step == right_step || left != right,
                "case {case:?}: {left_step} and {right_step} must not read the same, got \
                 {left:?}"
            );
        }
    }

    // The applied answer is the one the DRAFT backs: only that turn stamped it.
    let draft = healthlake.draft(case, &profile_id).await;
    assert_eq!(
        draft["ChangeDescription"].as_str(),
        Some(agent_change_description(&conversation_id).as_str()),
        "case {case:?}: the applied turn is the one whose change the DRAFT carries, got \
         {draft}"
    );
    assert_eq!(
        reported_mapping(case, &draft),
        content,
        "case {case:?}: no turn of the conversation rewrote the DRAFT's mapping files"
    );
}

/// The `AgentOutputMessageStream` members a served turn may frame after the opening
/// one, as `smithy_query(query="shape",shape="AgentOutputMessageStream")` names them.
const UNION_EVENTS: &[&str] = &[
    TEXT_MESSAGE_EVENT,
    PROGRESS_EVENT,
    "HeartbeatEvent",
    ERROR_EVENT,
    END_OF_OUTPUT_EVENT,
];

/// RULE: the body of EVERY served turn opens with the frame a client reads the output
/// shape itself out of — `:event-type: initial-response`, its payload the output's
/// non-stream members, of which `UpdateProfileWithAgentResponse` has none, so the
/// payload is the empty JSON document — and only then the frames of the `@streaming`
/// union. A client's decoder reads that frame FIRST and cannot parse a body that begins
/// with anything else, so none of the events behind it would be delivered.
///
/// The rows span the KINDS of turn this operation serves, which is what the rule
/// generalises over: a turn that opens a conversation, a further turn in the same one,
/// the confirmation that writes the DRAFT, the confirmation that discards the proposal,
/// and a confirmation the conversation is not waiting for — which is reported IN BAND
/// and so is a 200 stream too.
#[tokio::test]
async fn every_served_stream_opens_with_the_initial_response_frame() {
    let healthlake = Agent::new();
    let case = "the opening frame of a served stream";
    let content = mapping(&[("mapping-config.yaml", "tableName: patients")]);
    let profile_id = healthlake
        .profile(case, "agent-initial-response", "CSV", &content)
        .await;

    let mut streams: Vec<(&str, Vec<Frame>)> = Vec::new();

    let opened = healthlake
        .turn(
            case,
            &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "map the names", None),
        )
        .await;
    let conversation_id = frame_string(
        case,
        &only(case, &opened, END_OF_OUTPUT_EVENT),
        "ConversationId",
    );
    streams.push(("a turn that opens a conversation", opened));

    for (kind, message_type, body) in [
        (
            "a further turn of the same conversation",
            AGENT_MESSAGE_TYPE_NORMAL,
            "and the identifiers",
        ),
        (
            "the confirmation that writes the DRAFT",
            AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
            AGENT_APPLY_OPTION,
        ),
        (
            "a confirmation the conversation is not waiting for",
            AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
            AGENT_APPLY_OPTION,
        ),
        (
            "the turn that asks again",
            AGENT_MESSAGE_TYPE_NORMAL,
            "once more",
        ),
        (
            "the confirmation that discards the proposal",
            AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
            AGENT_DISCARD_OPTION,
        ),
    ] {
        let frames = healthlake
            .turn(
                case,
                &turn_request(&profile_id, message_type, body, Some(&conversation_id)),
            )
            .await;
        streams.push((kind, frames));
    }

    for (kind, frames) in streams {
        let first = frames
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: {kind} answered no frame at all"));
        assert_eq!(
            first.event_type, INITIAL_RESPONSE_EVENT,
            "case {case:?}: {kind} must open with {INITIAL_RESPONSE_EVENT}, got {:?}",
            event_types(&frames)
        );
        assert_eq!(
            first.payload,
            json!({}),
            "case {case:?}: {kind} must carry the output's non-stream members, of which \
             there are none, got {}",
            first.payload
        );
        assert_eq!(
            first.content_type.as_deref(),
            Some(JSON_PAYLOAD),
            "case {case:?}: {kind} must declare its payload as {JSON_PAYLOAD}, got {:?}",
            first.content_type
        );
        assert_eq!(
            frames
                .iter()
                .filter(|frame| frame.event_type == INITIAL_RESPONSE_EVENT)
                .count(),
            1,
            "case {case:?}: {kind} must carry exactly one opening frame, got {:?}",
            event_types(&frames)
        );
        for frame in frames.iter().skip(1) {
            assert!(
                UNION_EVENTS.contains(&frame.event_type.as_str()),
                "case {case:?}: {kind} must frame only the union's members after the \
                 opening one, got {:?}",
                frame.event_type
            );
        }
        assert_eq!(
            frames.last().map(|frame| frame.event_type.as_str()),
            Some(END_OF_OUTPUT_EVENT),
            "case {case:?}: {kind} must end with {END_OF_OUTPUT_EVENT}, got {:?}",
            event_types(&frames)
        );
    }
}

/// RULE: a turn that NAMES a `ConversationId` continues the conversation held under
/// that id for the profile it names. An id no record holds — one never served or one
/// whose retention has run out — resolves nothing and is refused with
/// `ResourceNotFoundException` naming it; an id held for ANOTHER profile names a
/// conversation this turn may not continue and is refused with `ValidationException`
/// naming it. Neither opens a conversation behind the id the caller sent, and only a
/// turn that names NO `ConversationId` opens one.
///
/// The rows span what the rule generalises over: the FORM of the unknown id (one
/// character, the modelled 36-character maximum, a service-shaped uuid), a
/// conversation the service really minted for another profile, and the message `Type`
/// the turn carries, since a confirmation resolves its conversation exactly as a
/// normal turn does.
#[tokio::test]
async fn a_turn_naming_a_conversation_the_profile_does_not_hold_is_refused() {
    let healthlake = Agent::new();
    let case = "a conversation this profile does not hold";
    let content = mapping(&[("mapping-config.yaml", "tableName: patients")]);
    let profile_id = healthlake
        .profile(case, "agent-conversation-scope", "CSV", &content)
        .await;
    let other_id = healthlake
        .profile(case, "agent-conversation-neighbour", "CSV", &content)
        .await;

    // A conversation the service really minted — for the OTHER profile.
    let neighbour = healthlake
        .turn(
            case,
            &turn_request(&other_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
        )
        .await;
    let neighbours = frame_string(
        case,
        &only(case, &neighbour, END_OF_OUTPUT_EVENT),
        "ConversationId",
    );
    // And one this profile does hold, as the positive control.
    let own = healthlake
        .turn(
            case,
            &turn_request(&profile_id, AGENT_MESSAGE_TYPE_NORMAL, "a change", None),
        )
        .await;
    let own_conversation =
        frame_string(case, &only(case, &own, END_OF_OUTPUT_EVENT), "ConversationId");

    // (row, the id the turn names, the status, the code and the sentence it is
    // refused with)
    let rows: Vec<(&str, String, u16, &str, String)> = vec![
        (
            "one character, the modelled minimum",
            "c".to_string(),
            wire_http_status(404),
            "ResourceNotFoundException",
            conversation_not_found_message("c"),
        ),
        (
            "the modelled 36-character maximum",
            "c".repeat(36),
            wire_http_status(404),
            "ResourceNotFoundException",
            conversation_not_found_message(&"c".repeat(36)),
        ),
        (
            "a uuid of the form the service mints",
            "f46555a9-229e-4f0a-9b2c-3d4e5f607182".to_string(),
            wire_http_status(404),
            "ResourceNotFoundException",
            conversation_not_found_message("f46555a9-229e-4f0a-9b2c-3d4e5f607182"),
        ),
        (
            "a conversation of another profile",
            neighbours.clone(),
            400,
            "ValidationException",
            conversation_of_other_profile_message(&profile_id),
        ),
    ];

    for (row, conversation_id, expected_status, expected_code, expected_message) in rows {
        for message_type in [
            AGENT_MESSAGE_TYPE_NORMAL,
            AGENT_MESSAGE_TYPE_CONFIRMATION_RESPONSE,
        ] {
            let row = format!("{row}, a {message_type} turn");
            let (status, code, payload) = healthlake
                .refused(
                    &row,
                    &turn_request(
                        &profile_id,
                        message_type,
                        AGENT_APPLY_OPTION,
                        Some(&conversation_id),
                    ),
                )
                .await;
            assert_eq!(
                (status, code.as_str(), modelled_message(&payload)),
                (
                    expected_status,
                    expected_code,
                    Some(expected_message.as_str())
                ),
                "case {row:?}: a turn naming a conversation this profile does not hold must \
                 be refused stating why, got {status}: {payload}"
            );
        }
    }

    // No refusal above opened a conversation: the ids they named still resolve to
    // nothing, and the conversation this profile does hold still serves its next turn
    // as the SAME conversation.
    let (_, _, again) = healthlake
        .refused(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_NORMAL,
                "a change",
                Some("c"),
            ),
        )
        .await;
    assert_eq!(
        modelled_message(&again),
        Some(conversation_not_found_message("c").as_str()),
        "case {case:?}: a refused turn must open no conversation behind the id it named, \
         got {again}"
    );
    let continued = healthlake
        .turn(
            case,
            &turn_request(
                &profile_id,
                AGENT_MESSAGE_TYPE_NORMAL,
                "and one more thing",
                Some(&own_conversation),
            ),
        )
        .await;
    let progress = frame_string(case, &only(case, &continued, PROGRESS_EVENT), "Message");
    assert!(
        progress.contains("Turn 2"),
        "case {case:?}: the conversation this profile holds must continue, got {progress:?}"
    );
    // And the neighbour's conversation is still the neighbour's, served under the
    // profile it belongs to.
    let neighbours_turn = healthlake
        .turn(
            case,
            &turn_request(
                &other_id,
                AGENT_MESSAGE_TYPE_NORMAL,
                "a change",
                Some(&neighbours),
            ),
        )
        .await;
    let progress = frame_string(
        case,
        &only(case, &neighbours_turn, PROGRESS_EVENT),
        "Message",
    );
    assert!(
        progress.contains("Turn 2") && progress.contains(&other_id),
        "case {case:?}: the neighbour's conversation must continue under its own profile, \
         got {progress:?}"
    );
}

// ---------------------------------------------------------------------------
// The IAM decision an operation of this service takes before it does any work.
// ---------------------------------------------------------------------------
//
// RULE: every action this service models is IAM-authorized — a request is served only
// where the policies in force on the principal its credentials name allow
// `healthlake:<OperationName>` on the ARN of the resource the request addresses, and a
// request they do not cover is refused with the modelled `AccessDeniedException` (HTTP
// 403) in IAM's own implicit-deny sentence, before anything of this service's store is
// read or written.
//
// The rows differ along what the rule generalises over: the operation (the agent turn,
// the profile reads, the profile writes, the profile-scoped job start, and the data
// store writes and job listings — both resource families and both reporting and
// mutating calls), the document in force (none at all, a grant of another action of this
// service, a grant of every action of it), and the principal (an assumed-role session
// and the account's own published credential).

/// The Region every signed call below names in its credential scope, and so the Region
/// of every resource ARN the decision is taken on.
const AUTHORIZED_REGION: &str = "us-east-1";

/// The access key id the ACCOUNT's own published credential presents: a key neither the
/// token service nor IAM holds a record for, which is the position AWS account root
/// credentials are in.
const ACCOUNT_CREDENTIAL: &str = "AKIDTEST";

/// The IAM action namespace of this service, which is also its signing name.
const ACTION_PREFIX: &str = "healthlake";

/// This service, IAM and the token service over ONE engine, exactly as the assembled
/// router mounts them, so the role, the inline policy and the session a row seeds are
/// the records those services' own handlers hold.
struct Authorized {
    router: MultiServiceRouter,
}

impl Authorized {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(
            service_com_amazonaws_healthlake_healthlake::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                engine,
            ),
        );
        Self { router }
    }

    /// One awsJson1_0 call to this service signed as the principal `access_key_id`
    /// names, answered as its status and its parsed body (`Null` for an event-stream
    /// body, which is not JSON).
    async fn call_as(&self, operation: &str, body: &Value, access_key_id: &str) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("HealthLake.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={access_key_id}/20260101/{AUTHORIZED_REGION}/{ACTION_PREFIX}/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, payload)
    }

    /// One call as the account's own published credential, which must succeed.
    async fn as_account(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, payload) = self.call_as(operation, body, ACCOUNT_CREDENTIAL).await;
        assert!(
            (200..300).contains(&status),
            "case {case:?}: {operation} as the account must succeed, got {status}: {payload}"
        );
        payload
    }

    /// One awsQuery form call to `signing_name` as the account's own credential,
    /// answering the XML body it served.
    async fn query(&self, case: &str, signing_name: &str, body: String) -> String {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={ACCOUNT_CREDENTIAL}/20260101/{AUTHORIZED_REGION}/\
                     {signing_name}/aws4_request, SignedHeaders=host, Signature=0000"
                ),
            )
            .body(Bytes::from(body))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: the {signing_name} call must answer 200, got {status} with {text}"
        );
        text
    }

    /// A role of this account whose only inline grant covers `actions` on every
    /// resource (none at all when `actions` is empty), assumed under the session name
    /// `session`: answered as the access key id of the session and the principal ARN
    /// `sts:GetCallerIdentity` reports for it.
    async fn role_session(
        &self,
        case: &str,
        role: &str,
        session: &str,
        actions: &[&str],
    ) -> (String, String) {
        let created = self
            .query(
                case,
                "iam",
                format!(
                    "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
                    form_encode(role),
                    form_encode(&account_trust_policy())
                ),
            )
            .await;
        let role_arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole answers an Arn, got {created}"));
        if !actions.is_empty() {
            self.query(
                case,
                "iam",
                format!(
                    "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=inline&\
                     PolicyDocument={}",
                    form_encode(role),
                    form_encode(&grant(actions))
                ),
            )
            .await;
        }
        let assumed = self
            .query(
                case,
                "sts",
                format!(
                    "Action=AssumeRole&Version=2011-06-15&RoleArn={}&RoleSessionName={}",
                    form_encode(&role_arn),
                    form_encode(session)
                ),
            )
            .await;
        let access_key_id = xml_element(&assumed, "AccessKeyId").unwrap_or_else(|| {
            panic!("case {case:?}: AssumeRole answers an AccessKeyId, got {assumed}")
        });
        let principal = xml_element(&assumed, "Arn").unwrap_or_else(|| {
            panic!("case {case:?}: AssumeRole answers the assumed-role Arn, got {assumed}")
        });
        (access_key_id, principal)
    }

    /// A profile holding one mapping file, answered as its `ProfileId`.
    async fn profile_of(&self, case: &str, name: &str) -> String {
        let created = self
            .as_account(
                case,
                "CreateDataTransformationProfile",
                &json!({
                    "ProfileName": name,
                    "SourceFormat": "CCDA",
                    "Source": { "ProfileMapping": { "ProfileMapping": {
                        "sections/allergies.map": "AllergyIntolerance <- allergy",
                    } } },
                }),
            )
            .await;
        string_at(&created, "ProfileId")
    }

    /// A FHIR data store, answered as its `DatastoreId`.
    async fn datastore_of(&self, case: &str) -> String {
        let created = self
            .as_account(case, "CreateFHIRDatastore", &json!({ "DatastoreTypeVersion": "R4" }))
            .await;
        string_at(&created, "DatastoreId")
    }
}

/// The trust policy a role carries so the account's own credential may assume it: the
/// account root named as the principal of `sts:AssumeRole`.
fn account_trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// An identity-based policy allowing `actions` on every resource.
fn grant(actions: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }],
    })
    .to_string()
}

/// IAM's implicit-deny sentence: who was refused, which action, which resource, and
/// which of IAM's rules refused it. Spelled out here rather than read back from the
/// helper the gate calls, so the wording is pinned independently of it.
fn implicit_deny(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// One row of the authorization table: the operation, the request body it is driven
/// with, and the ARN of the resource that request addresses.
struct Addressed {
    operation: &'static str,
    body: Value,
    resource: String,
}

/// Every operation of this service that addresses one resource by the id its request
/// carries, each with a body the model accepts.
fn addressed_operations(profile_id: &str, datastore_id: &str) -> Vec<Addressed> {
    let profile = profile_arn(AUTHORIZED_REGION, profile_id);
    let datastore = datastore_arn(AUTHORIZED_REGION, datastore_id);
    let row = |operation: &'static str, body: Value, resource: &str| Addressed {
        operation,
        body,
        resource: resource.to_string(),
    };
    vec![
        row(
            "UpdateProfileWithAgent",
            json!({
                "ProfileId": profile_id,
                "InputMessage": {
                    "Body": "List the FHIR resource types this mapping emits.",
                    "Type": AGENT_MESSAGE_TYPE_NORMAL,
                },
            }),
            &profile,
        ),
        row(
            "GetDataTransformationProfile",
            json!({ "ProfileId": profile_id }),
            &profile,
        ),
        row(
            "ListDataTransformationProfileVersions",
            json!({ "ProfileId": profile_id }),
            &profile,
        ),
        row(
            "UpdateDataTransformationProfile",
            json!({
                "ProfileId": profile_id,
                "ProfileMapping": { "sections/allergies.map": "AllergyIntolerance <- allergy" },
            }),
            &profile,
        ),
        row(
            "PublishDataTransformationProfile",
            json!({ "ProfileId": profile_id, "SourceFormat": "CCDA" }),
            &profile,
        ),
        row(
            "DeleteDataTransformationProfile",
            json!({ "ProfileId": profile_id }),
            &profile,
        ),
        row(
            "StartDataTransformationJob",
            json!({
                "ProfileId": profile_id,
                "ClientToken": "authorization-row",
                "DataAccessRoleArn": format!(
                    "arn:aws:iam::{}:role/transformation", engine::emulator_account_id()
                ),
                "InputDataConfig": { "S3Uri": "s3://transform-in-bucket" },
                "OutputDataConfig": { "S3Configuration": {
                    "S3Uri": "s3://transform-out-bucket",
                    "KmsKeyId": "1234abcd-12ab-34cd-56ef-1234567890ab",
                } },
            }),
            &profile,
        ),
        row(
            "UpdateFHIRDatastore",
            json!({ "DatastoreId": datastore_id, "DatastoreName": "renamed" }),
            &datastore,
        ),
        row(
            "DeleteFHIRDatastore",
            json!({ "DatastoreId": datastore_id }),
            &datastore,
        ),
        row(
            "ListFHIRImportJobs",
            json!({ "DatastoreId": datastore_id }),
            &datastore,
        ),
        row(
            "ListFHIRExportJobs",
            json!({ "DatastoreId": datastore_id }),
            &datastore,
        ),
    ]
}

/// RULE: a principal whose identity-based policies do not allow the action is refused
/// with the modelled `AccessDeniedException`, and one whose policies allow every action
/// of this service is never refused on authorization — for every operation that
/// addresses a resource by the id its request carries, in both resource families.
#[tokio::test]
async fn identity_policies_decide_every_resource_addressed_operation() {
    let case = "the identity-based decision";
    let healthlake = Authorized::new();
    let profile_id = healthlake.profile_of(case, "authorization").await;
    let datastore_id = healthlake.datastore_of(case).await;

    // A session whose only grant is ONE read of this service: every other action falls
    // to IAM's implicit deny, and that read itself is served.
    let (reader_key, reader) = healthlake
        .role_session(
            case,
            "profile-reader-role",
            "profile-reader",
            &["healthlake:GetDataTransformationProfile"],
        )
        .await;
    // A session granted every action of this service, which authorization never refuses.
    let (operator_key, _) = healthlake
        .role_session(case, "operator-role", "operator", &["healthlake:*"])
        .await;
    // A session carrying no policy at all: nothing grants it anything.
    let (stranger_key, stranger) = healthlake
        .role_session(case, "stranger-role", "stranger", &[])
        .await;

    for addressed in addressed_operations(&profile_id, &datastore_id) {
        let action = format!("{ACTION_PREFIX}:{}", addressed.operation);
        let granted_to_reader = addressed.operation == "GetDataTransformationProfile";

        for (who, key, principal) in [
            ("the reader session", &reader_key, &reader),
            ("a session with no policy", &stranger_key, &stranger),
        ] {
            let case = format!("{} as {who}", addressed.operation);
            let (status, payload) = healthlake
                .call_as(addressed.operation, &addressed.body, key)
                .await;
            if granted_to_reader && who == "the reader session" {
                assert!(
                    !error_code(&payload).contains("AccessDenied"),
                    "case {case:?}: the granted action must not be refused on authorization, \
                     got {status}: {payload}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&payload).as_str()),
                (wire_http_status(403), "AccessDeniedException"),
                "case {case:?}: an action no policy allows must be refused 403 \
                 AccessDeniedException, got {status}: {payload}"
            );
            assert_eq!(
                error_message(&payload),
                implicit_deny(principal, &action, &addressed.resource),
                "case {case:?}: expected IAM's implicit-deny sentence, got {payload}"
            );
        }

        // The same call under a grant of every action of this service reaches the
        // operation's own answer, whatever that answer is: no authorization refusal.
        let case = format!("{} as the operator session", addressed.operation);
        let (status, payload) = healthlake
            .call_as(addressed.operation, &addressed.body, &operator_key)
            .await;
        assert!(
            !error_message_of(&payload).contains("is not authorized to perform"),
            "case {case:?}: a grant of every action of this service must not be refused on \
             authorization, got {status}: {payload}"
        );
    }
}

/// The `message` of an error envelope, or the empty string for a body carrying none —
/// what a row asserts on when the answer may legitimately be a success.
fn error_message_of(payload: &Value) -> String {
    for member in ["Message", "message"] {
        if let Some(text) = payload.get(member).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

/// RULE: a refused agent turn is INERT — the profile's content and its version are
/// exactly what they were before the call, and no conversation is opened for it.
#[tokio::test]
async fn a_refused_agent_turn_leaves_the_profile_untouched() {
    let case = "a refused agent turn";
    let healthlake = Authorized::new();
    let profile_id = healthlake.profile_of(case, "inert").await;
    let (reader_key, reader) = healthlake
        .role_session(
            case,
            "profile-reader-role",
            "profile-reader",
            &["healthlake:GetDataTransformationProfile"],
        )
        .await;

    // The grant IS live for the action it names, which is how the session is known to
    // reach the emulator with its identity resolved.
    let before = healthlake
        .as_account(case, "GetDataTransformationProfile", &json!({ "ProfileId": profile_id }))
        .await;
    let (status, read_back) = healthlake
        .call_as(
            "GetDataTransformationProfile",
            &json!({ "ProfileId": profile_id }),
            &reader_key,
        )
        .await;
    assert_eq!(
        (status, string_at(&read_back, "ProfileId").as_str()),
        (200, profile_id.as_str()),
        "case {case:?}: the granted read must be served, got {status}: {read_back}"
    );

    let (status, refused) = healthlake
        .call_as(
            "UpdateProfileWithAgent",
            &json!({
                "ProfileId": profile_id,
                "InputMessage": {
                    "Body": "List the FHIR resource types this mapping emits.",
                    "Type": AGENT_MESSAGE_TYPE_NORMAL,
                },
            }),
            &reader_key,
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (wire_http_status(403), "AccessDeniedException"),
        "case {case:?}: the turn must be refused 403 AccessDeniedException, got {status}: \
         {refused}"
    );
    assert_eq!(
        error_message(&refused),
        implicit_deny(
            &reader,
            &format!("{ACTION_PREFIX}:UpdateProfileWithAgent"),
            &profile_arn(AUTHORIZED_REGION, &profile_id)
        ),
        "case {case:?}: expected IAM's implicit-deny sentence, got {refused}"
    );

    let after = healthlake
        .as_account(case, "GetDataTransformationProfile", &json!({ "ProfileId": profile_id }))
        .await;
    assert_eq!(
        (after["ProfileMapping"].clone(), after["Version"].clone()),
        (before["ProfileMapping"].clone(), before["Version"].clone()),
        "case {case:?}: a refused turn must leave the profile's mapping and version \
         untouched, got {after}"
    );
    assert_eq!(
        after["ChangeDescription"], before["ChangeDescription"],
        "case {case:?}: a refused turn must record no change description, got {after}"
    );
}

/// RULE: the account's own published credential holds no IAM policies and owns its
/// resources, so the agent turn it asks for is served.
#[tokio::test]
async fn the_accounts_own_credential_is_served_the_turn() {
    let case = "the account's own credential";
    let healthlake = Authorized::new();
    let profile_id = healthlake.profile_of(case, "account").await;
    let (status, payload) = healthlake
        .call_as(
            "UpdateProfileWithAgent",
            &json!({
                "ProfileId": profile_id,
                "InputMessage": { "Body": "a change", "Type": AGENT_MESSAGE_TYPE_NORMAL },
            }),
            ACCOUNT_CREDENTIAL,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the account's own credential must be served the turn, got {status}: \
         {payload}"
    );
}
