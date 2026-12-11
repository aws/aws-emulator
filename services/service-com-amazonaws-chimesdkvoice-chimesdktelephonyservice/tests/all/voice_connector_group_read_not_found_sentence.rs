// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ONE sentence `GetVoiceConnectorGroup` states when the group
//! id in its URI label resolves to no stored group.
//!
//! The rule pinned here: a read of a group id that names no stored group is refused 404
//! `NotFoundException` with `Code` `NotFound` and `Message`
//! `Could not find VoiceConnectorGroup for voice connector group id '<VoiceConnectorGroupId>'`
//! — the id named by the words the input member's own documentation uses for it, lower-cased,
//! with no colon, single-quoted — the requested id
//! its only variable part — whatever the id's form and however it came to be absent. A lookup
//! that finds nothing finds nothing: an id nothing ever minted, an id a delete removed, and an
//! id whose group had to be emptied before the delete was accepted are the same miss, so the
//! answer may not branch on which of them a caller is holding.
//!
//! The rows differ along what the rule generalises over: the id's FORM (the two lengths this
//! emulator mints, the UUID form the model's id pattern admits, a dashed word, a digits-only
//! id and the shortest id `NonEmptyString`/`\S` admits —
//! `smithy_query(query="operation", operation="GetVoiceConnectorGroup")`), and the HISTORY of
//! the id (never minted; minted and deleted straight away; minted with one member, refused a
//! delete, emptied and then deleted; minted with the per-group maximum of members and then
//! emptied and deleted; and an id whose former member connector was itself deleted
//! afterwards).
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it, so routing,
//! deserialization, the modelled constraints, the handler and the response envelope are all
//! exercised.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{create_group, seed_connectors};
use crate::voice_connector_lifecycle::{call, emulator};

/// The class the read is refused under (`smithy_query(query="operation",
/// operation="GetVoiceConnectorGroup")` lists `NotFoundException`, `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// The `Code` it carries: the `NotFound` value of the model's `ErrorCode` enum
/// (`smithy_query(query="shape", shape="ErrorCode")`).
const NOT_FOUND_CODE: &str = "NotFound";

/// The fixed halves of the read's sentence, kept apart so a case can check that what sits
/// between them is exactly the id the request asked about.
const MESSAGE_PREFIX: &str = "Could not find VoiceConnectorGroup for voice connector group id '";
const MESSAGE_SUFFIX: &str = "'";

/// The sentence a read of `voice_connector_group_id` is refused with.
fn expected_message(voice_connector_group_id: &str) -> String {
    format!("{MESSAGE_PREFIX}{voice_connector_group_id}{MESSAGE_SUFFIX}")
}

/// Read `id` and assert the whole refusal: the status, the class, the `x-amzn-errortype`
/// header, the `Code`, the sentence, and that the only thing between the sentence's fixed
/// halves is the requested id. Hands the sentence back so a case can compare two of them.
async fn assert_read_is_refused(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let path = format!("/voice-connector-groups/{id}");
    let reply = call(router, "GET", &path, None).await;
    assert_eq!(
        reply.status,
        404,
        "case {case:?}: expected HTTP 404, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let class = reply.error_code(case);
    assert_eq!(
        class, NOT_FOUND_CLASS,
        "case {case:?}: expected the {NOT_FOUND_CLASS} class, got {class:?}"
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some(NOT_FOUND_CLASS),
        "case {case:?}: expected x-amzn-errortype {NOT_FOUND_CLASS}, got {:?}",
        reply.error_type
    );
    let body = reply.json(case);
    assert_eq!(
        body["Code"],
        json!(NOT_FOUND_CODE),
        "case {case:?}: expected the {NOT_FOUND_CODE} code, got {body}"
    );
    let message = body["Message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Message member, got {body}"))
        .to_string();
    let expected = expected_message(id);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let slot = message
        .strip_prefix(MESSAGE_PREFIX)
        .and_then(|rest| rest.strip_suffix(MESSAGE_SUFFIX));
    assert_eq!(
        slot,
        Some(id),
        "case {case:?}: expected the sentence's only variable part to be the requested id \
         {id:?}, got {slot:?} in {message:?}"
    );
    message
}

/// Id forms a group id can take that no group in a fresh store holds, as `(case, id)`. The
/// member is `NonEmptyString` with pattern `\S`
/// (`smithy_query(query="operation", operation="GetVoiceConnectorGroup")`), so any non-blank
/// string is well formed.
const NEVER_MINTED_IDS: [(&str, &str); 6] = [
    ("the 21-character minted form", "mn4p6r8t0v2x4z6b8d0f2"),
    ("the 22-character minted form", "mn4p6r8t0v2x4z6b8d0f2h"),
    ("the uuid form", "9a8b7c6d-5e4f-3a2b-1c0d-9e8f7a6b5c4d"),
    ("a dashed word", "no-group-answers-to-this"),
    ("a digits-only id", "908070605040302010908"),
    ("the shortest id the pattern admits", "q"),
];

/// Mint a group, bring it to the state `history` describes and delete it; hands back the id the
/// emulator minted for it, which by then names no stored group.
///
/// The histories mirror the ways a group id stops resolving: a group that never routed
/// anywhere and is deleted at once, a group whose delete is first REFUSED because it still
/// routes to a connector and is accepted once an update has emptied it, the same with the
/// per-group maximum of members, and one whose former member connector is deleted after the
/// group is.
async fn absent_after(
    router: &MultiServiceRouter,
    case: &str,
    members: usize,
    drop_connectors: bool,
) -> String {
    let connectors = seed_connectors(router, members).await;
    let items: Vec<Value> = connectors
        .iter()
        .enumerate()
        .map(|(index, id)| json!({ "VoiceConnectorId": id, "Priority": (index as i64) + 3 }))
        .collect();
    let (id, _) = create_group(
        router,
        case,
        json!({
            "Name": format!("read-miss-{members}-{drop_connectors}"),
            "VoiceConnectorItems": items,
        }),
    )
    .await;
    let path = format!("/voice-connector-groups/{id}");

    if members > 0 {
        // A group that still routes to a connector is refused the delete, and survives it.
        let refused = call(router, "DELETE", &path, None).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected the delete of a group with {members} member(s) to be \
             refused with HTTP 400, got {} with body {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        let still_there = call(router, "GET", &path, None).await;
        assert_eq!(
            still_there.status,
            200,
            "case {case:?}: expected the refused delete to leave the group readable, got {}",
            still_there.status
        );

        let emptied = call(
            router,
            "PUT",
            &path,
            Some(json!({ "Name": "read-miss-emptied", "VoiceConnectorItems": [] })),
        )
        .await;
        assert_eq!(
            emptied.status,
            202,
            "case {case:?}: expected the emptying update to answer HTTP 202, got {} with body \
             {:?}",
            emptied.status,
            String::from_utf8_lossy(&emptied.body)
        );
    }

    let deleted = call(router, "DELETE", &path, None).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: expected the delete of the emptied group to answer HTTP 204, got {} \
         with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );

    if drop_connectors {
        for connector in &connectors {
            let path = format!("/voice-connectors/{connector}");
            let gone = call(router, "DELETE", &path, None).await;
            assert_eq!(
                gone.status,
                204,
                "case {case:?}: expected the former member connector {connector:?} to delete, \
                 got {}",
                gone.status
            );
        }
    }

    id
}

/// Every way a group id can resolve to nothing is refused with the SAME sentence, the
/// requested id its only variable part.
#[tokio::test]
async fn the_group_read_states_one_sentence_however_the_id_became_absent() {
    let router = emulator();

    for (case, id) in NEVER_MINTED_IDS {
        let case = format!("a never-minted id: {case}");
        let message = assert_read_is_refused(&router, &case, id).await;
        // A refused read writes nothing, so asking again states the same sentence.
        let repeated = assert_read_is_refused(&router, &case, id).await;
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second read to state {message:?}, got {repeated:?}"
        );
    }

    // `(case, members the group held, whether its connectors were deleted afterwards)` — the
    // per-group maximum is 3 (`DeleteVoiceConnectorGroup`'s documented limit, pinned by
    // `crate::voice_connector_group_deletion`).
    let histories = [
        ("minted and deleted with no members", 0, false),
        ("minted with one member, emptied, deleted", 1, false),
        (
            "minted with the per-group maximum, emptied, deleted",
            3,
            false,
        ),
        (
            "minted with one member, deleted, then the member deleted",
            1,
            true,
        ),
    ];
    for (history, members, drop_connectors) in histories {
        let case = format!("an id the emulator minted: {history}");
        let id = absent_after(&router, &case, members, drop_connectors).await;
        let message = assert_read_is_refused(&router, &case, &id).await;
        let repeated = assert_read_is_refused(&router, &case, &id).await;
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second read to state {message:?}, got {repeated:?}"
        );
    }
}

/// The sentence is the id's and nothing else's: two groups that differed in name and in what
/// they routed to are, once gone, reported with sentences that differ ONLY where their ids do.
#[tokio::test]
async fn two_absent_ids_are_reported_with_the_same_fixed_text() {
    let router = emulator();

    let plain = absent_after(&router, "a group that routed nowhere", 0, false).await;
    let populated = absent_after(&router, "a group that routed to two connectors", 2, false).await;
    let hand_written = NEVER_MINTED_IDS[0].1;

    let plain_message =
        assert_read_is_refused(&router, "a group that routed nowhere", &plain).await;
    let populated_message =
        assert_read_is_refused(&router, "a group that routed to two connectors", &populated).await;
    let hand_written_message =
        assert_read_is_refused(&router, "an id nothing ever minted", hand_written).await;

    for (case, message, id) in [
        (
            "a group that routed nowhere",
            &plain_message,
            plain.as_str(),
        ),
        (
            "a group that routed to two connectors",
            &populated_message,
            populated.as_str(),
        ),
        (
            "an id nothing ever minted",
            &hand_written_message,
            hand_written,
        ),
    ] {
        let normalised = message.replace(id, "<id>");
        let template = expected_message("<id>");
        assert_eq!(
            normalised, template,
            "case {case:?}: expected the fixed text {template:?} with the id substituted, got \
             {message:?}"
        );
    }
}

/// The read's fixed text is the one the wire answers this operation with: the id named by the
/// words the input member's own documentation uses for it
/// (`smithy_query(query="operation", operation="GetVoiceConnectorGroup")` documents
/// `VoiceConnectorGroupId` as "The Voice Connector group ID"), lower-cased, with no colon, and
/// single-quoted.
///
/// Written out here rather than built from [`MESSAGE_PREFIX`], so the sentence itself is
/// pinned and not merely this suite's own constant; and checked against the SIBLING refusals
/// of the same resource, whose update and delete word the same miss each in their own way, so
/// the read's sentence is none of theirs.
#[tokio::test]
async fn the_read_names_the_id_by_the_input_members_prose_words() {
    let router = emulator();

    // The hand-written id forms, plus an id this emulator minted and a delete removed, so no
    // row is the shape of one recorded request.
    let minted = absent_after(&router, "an id minted with one member and deleted", 1, false).await;
    let mut rows: Vec<(String, String)> = NEVER_MINTED_IDS
        .iter()
        .map(|(case, id)| ((*case).to_string(), (*id).to_string()))
        .collect();
    rows.push((
        "an id minted with one member, emptied and deleted".to_string(),
        minted,
    ));

    for (case, id) in rows {
        let path = format!("/voice-connector-groups/{id}");
        let read = call(&router, "GET", &path, None).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: expected HTTP 404, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let message = read.json(&case)["Message"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a Message member, got {}",
                    read.json(&case)
                )
            })
            .to_string();
        let expected =
            format!("Could not find VoiceConnectorGroup for voice connector group id '{id}'");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        for (sibling, method, body) in [
            (
                "the group update",
                "PUT",
                Some(json!({ "Name": "read-sentence-probe", "VoiceConnectorItems": [] })),
            ),
            ("the group delete", "DELETE", None),
        ] {
            let sibling_case = format!("{case}, compared with {sibling}");
            let reply = call(&router, method, &path, body).await;
            assert_eq!(
                reply.status,
                404,
                "case {sibling_case:?}: expected HTTP 404, got {} with body {:?}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
            let other = reply.json(&sibling_case)["Message"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {sibling_case:?}: expected a Message member, got {}",
                        reply.json(&sibling_case)
                    )
                })
                .to_string();
            assert_ne!(
                other, message,
                "case {sibling_case:?}: expected {sibling} to word the miss its own way, got the \
                 read's sentence {other:?}"
            );
        }
    }
}
