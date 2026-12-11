// SPDX-License-Identifier: CC0-1.0

//! How `PutAuditEvents` refuses a call it cannot serve, driven over HTTP through the
//! same `MultiServiceRouter` the emulator serves with.
//!
//! Five rules, each asserted over a TABLE whose rows differ along what the rule
//! generalises over — the form of the channel reference, the account it names, whether
//! the channel it names is registered here, the fault class the request carries, and what
//! else the same request got wrong:
//!
//! 1. A refusal states the message AWS words for its class: the sentence the model
//!    documents, with nothing interpolated where that wording leaves no slot for a
//!    caller value, and the channel the request named where it does.
//! 2. A channel reference outside the modelled `@pattern` of `ChannelArn` is refused by
//!    the SERVICE, under the error its model declares for that fault, rather than by the
//!    generic constraint walk under a code this service's model does not contain.
//! 3. A channel ARN naming an account that is not the caller's, on a channel no attached
//!    resource policy grants this caller the ingest on, is refused by the authorization
//!    layer in FRONT of this service — HTTP 403 `AccessDeniedException`, naming the action
//!    and the resource the request carried — and never by the service under one of its own
//!    modelled shapes, so the answer states no verdict about what this emulator holds. (The
//!    table spanning the accounts, Regions and grants that rule generalises over is
//!    `identity_authorization.rs`, which owns the gate's wording; the one spanning what the
//!    channel's OWN policy grants is rule 6 below.)
//! 4. Both ways this service can state a refusal found before its handler ran — the
//!    wrapper that serves the operation, and the service's own refusal seam — take ONE
//!    decision about a channel reference, so the same violation set is answered the same
//!    way whichever of them answers it.
//! 5. Every fault this operation's model declares a shape for is answered under THAT
//!    shape — its code, its modelled status and its `message` member — so a generated
//!    client, which has a handler for those shapes and for nothing else, can read it.
//! 6. A cross-account channel whose OWN resource policy grants this caller the ingest is
//!    past the account boundary, so the SERVICE answers it: the modelled
//!    `ChannelInsufficientPermission`, because the caller's account is not the channel
//!    owner's. One nothing attached grants is still the gate's 403.
//! 7. A value this service resolves to no channel is ONE fault however it is spelled and
//!    whatever else the same request got wrong: it is answered under the error the model
//!    declares for it, so the class a caller meets never flips on an unrelated violation.
//! 8. Every fault answered under ONE modelled shape states that shape's one documented
//!    sentence, so the ownership fault and the external-id fault of
//!    `ChannelInsufficientPermission` are worded alike and neither reports what this
//!    emulator's registry holds for the channel.
//!
//! The client is this crate's one test harness, reached from the suite that owns it.

use std::sync::Arc;

use crate::put_audit_events::{channel_arn, ev, Ev, Harness, Reply, REGION};
use service_com_amazonaws_cloudtraildata_cloudtraildataservice::ops::put_audit_events::CHANNEL_ARN_PATTERN;
use service_com_amazonaws_cloudtraildata_cloudtraildataservice::state::{
    set_channel_resource_policy, Channel, EXTERNAL_ID_CONDITION_KEY,
};
use service_com_amazonaws_cloudtraildata_cloudtraildataservice::EmulatedService;
use smithy_server_runtime::{Refusal, Service, Violation, ViolationKind};

/// The sentence `InvalidChannelARN` carries, as the model documents the shape
/// (`smithy_query(query="shape", shape="InvalidChannelARN")`).
const INVALID_CHANNEL_ARN: &str = "The specified channel ARN is not a valid channel ARN.";

/// The sentence `ChannelNotFound` carries: the channel the request asked about, then the
/// fact the model documents for the shape ("The channel could not be found.").
pub fn channel_not_found(reference: &str) -> String {
    format!("The channel {reference} could not be found.")
}

/// The sentence `DuplicatedAuditEventId` carries, from the same place.
const DUPLICATED_AUDIT_EVENT_ID: &str =
    "Two or more entries in the request have the same event ID.";

/// The sentence `ChannelInsufficientPermission` carries, as the model documents the shape
/// (`smithy_query(query="shape", shape="ChannelInsufficientPermission")`).
///
/// The model documents ONE sentence for the shape, so it is what every fault answered
/// under it states: a channel this service RESOLVED whose registered owner is another
/// account, and an `externalId` the resolved channel's resource policy does not admit.
pub const CHANNEL_INSUFFICIENT_PERMISSION: &str =
    "The caller's account ID must be the same as the channel owner's account ID.";

/// A JSON audit event that passes per-event validation, so nothing but the channel
/// reference decides these calls: the one payload carrying the content CloudTrail's open
/// audit event schema requires, from the suite that owns this crate's test client.
const GOOD_EVENT: &str = crate::put_audit_events::AUDIT_EVENT;

/// The prose member of a refusal: the modelled error shapes of this service spell it
/// `message`, and the authorization layer's `AccessDeniedException` — which is not one of
/// this service's shapes — spells it `Message`.
pub fn message_of(reply: &Reply) -> String {
    for member in ["message", "Message"] {
        if let Some(text) = reply.body.get(member).and_then(serde_json::Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

/// One refusal to assert.
struct Case {
    name: &'static str,
    channel: String,
    events: Vec<(&'static str, &'static str)>,
    status: u16,
    code: &'static str,
    /// What AWS words for this refusal, with whatever slots that wording has filled from
    /// THIS request.
    message: String,
    /// Whether that wording has no slot at all: the sentence the model documents for the
    /// shape, which must be stated verbatim with nothing from the request in it.
    fixed_sentence: bool,
}

/// A refusal states what AWS words for its class: the sentence the model documents, with
/// nothing from the request interpolated where that wording has no slot for one, and the
/// channel the request named where it does. The emulator never appends the offending
/// value to a sentence that has no room for it.
#[tokio::test]
async fn a_documented_refusal_states_its_sentence_and_echoes_no_request_value() {
    let harness = Harness::new();
    let registered = channel_arn("9a0b1c2d-3e4f-5061-7283-94a5b6c7d8e9");
    harness.register(Channel::from_arn(&registered, "Custom").expect("a channel ARN"));

    let unheld = channel_arn("0b1c2d3e-4f50-6172-8394-a5b6c7d8e9fa");
    let other_region = engine::emulator_arn(
        "cloudtrail",
        "eu-west-3",
        "channel/9a0b1c2d-3e4f-5061-7283-94a5b6c7d8e9",
    );

    let cases: Vec<Case> = vec![
        Case {
            name: "an arn: value that is not a channel ARN at all",
            channel: "arn:aws:cloudtrail:us-east-1:000000000000:not-a-channel-resource"
                .to_string(),
            events: vec![("evt-1", GOOD_EVENT)],
            status: 400,
            code: "InvalidChannelARN",
            message: INVALID_CHANNEL_ARN.to_string(),
            fixed_sentence: true,
        },
        Case {
            name: "another service's ARN",
            channel: "arn:aws:s3:::a-bucket-name".to_string(),
            events: vec![("evt-1", GOOD_EVENT)],
            status: 400,
            code: "InvalidChannelARN",
            message: INVALID_CHANNEL_ARN.to_string(),
            fixed_sentence: true,
        },
        Case {
            name: "a channel ARN whose channel id is empty",
            channel: engine::emulator_arn("cloudtrail", REGION, "channel/"),
            events: vec![("evt-1", GOOD_EVENT)],
            status: 400,
            code: "InvalidChannelARN",
            message: INVALID_CHANNEL_ARN.to_string(),
            fixed_sentence: true,
        },
        Case {
            name: "a value outside the member's modelled pattern",
            channel: "channel-reference-that-is-no-arn".to_string(),
            events: vec![("evt-1", GOOD_EVENT)],
            status: 400,
            code: "InvalidChannelARN",
            message: INVALID_CHANNEL_ARN.to_string(),
            fixed_sentence: true,
        },
        Case {
            name: "a well-formed channel ARN this emulator does not hold",
            channel: unheld.clone(),
            events: vec![("evt-1", GOOD_EVENT)],
            status: 400,
            code: "ChannelNotFound",
            message: channel_not_found(&unheld),
            fixed_sentence: false,
        },
        Case {
            name: "a channel ARN in a region this emulator holds no channel in",
            channel: other_region.clone(),
            events: vec![("evt-1", GOOD_EVENT)],
            status: 400,
            code: "ChannelNotFound",
            message: channel_not_found(&other_region),
            fixed_sentence: false,
        },
        Case {
            name: "two entries of a batch sharing one event id",
            channel: registered.clone(),
            events: vec![
                ("repeated-event-id", GOOD_EVENT),
                ("repeated-event-id", GOOD_EVENT),
            ],
            status: 400,
            code: "DuplicatedAuditEventId",
            message: DUPLICATED_AUDIT_EVENT_ID.to_string(),
            fixed_sentence: true,
        },
        Case {
            name: "a longer batch repeating its first event id last",
            channel: registered.clone(),
            events: vec![
                ("first-event", GOOD_EVENT),
                ("second-event", GOOD_EVENT),
                ("first-event", GOOD_EVENT),
            ],
            status: 400,
            code: "DuplicatedAuditEventId",
            message: DUPLICATED_AUDIT_EVENT_ID.to_string(),
            fixed_sentence: true,
        },
    ];

    for case in &cases {
        let events: Vec<_> = case
            .events
            .iter()
            .map(|(id, data)| ev(*id, *data))
            .collect();
        let reply = harness.put(&case.channel, None, &events).await;
        let name = case.name;
        assert_eq!(
            reply.status, case.status,
            "case {name:?}: expected HTTP {}, got {} with body {}",
            case.status, reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            case.code,
            "case {name:?}: expected error code {:?}, got body {}",
            case.code,
            reply.body
        );
        let stated = message_of(&reply);
        assert_eq!(
            stated, case.message,
            "case {name:?}: expected the message AWS words for this refusal ({:?}), got \
             {stated:?}",
            case.message
        );
        if case.fixed_sentence {
            // The point of a held-constant sentence: no value the caller sent reaches
            // it, neither the channel reference nor an event id.
            assert!(
                !stated.contains(&case.channel),
                "case {name:?}: the message must not echo the channel reference, got \
                 {stated:?}"
            );
            for (id, _) in &case.events {
                assert!(
                    !stated.contains(id),
                    "case {name:?}: the message must not echo the event id {id:?}, got \
                     {stated:?}"
                );
            }
        }
    }

    assert_eq!(
        harness.ingest_log(&registered).len(),
        0,
        "every call above was refused, so the registered channel must hold nothing: got \
         {:?}",
        harness.ingest_log(&registered)
    );
}

/// A channel reference the member's modelled `@pattern ^arn:.*$` rejects is refused by
/// the service under its own `InvalidChannelARN` — never under an error code this
/// service's model does not declare. Spans the forms such a value takes: a word, a
/// mis-cased ARN prefix, a bare channel id, a URL, an empty value and an oversized one.
#[tokio::test]
async fn a_channel_reference_outside_the_modelled_pattern_is_the_services_own_refusal() {
    let harness = Harness::new();
    let long = "c".repeat(400);

    // (case name, the channelArn value)
    let rows: Vec<(&str, String)> = vec![
        ("a bare word", "probe-value".to_string()),
        (
            "an upper-case ARN prefix",
            "ARN:aws:cloudtrail:us-east-1:000000000000:channel/abc".to_string(),
        ),
        ("the prefix without its colon", "arn".to_string()),
        (
            "a bare channel id (the ARN suffix the doc also names)",
            "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809".to_string(),
        ),
        (
            "a URL",
            "https://cloudtrail.us-east-1.amazonaws.com/channel".to_string(),
        ),
        ("an empty value", String::new()),
        ("a value far longer than any ARN", long),
    ];

    for (case, value) in &rows {
        let reply = harness.put(value, None, &[ev("evt-1", GOOD_EVENT)]).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidChannelARN",
            "case {case:?}: a channel reference this service cannot read is its own \
             modelled refusal, got body {}",
            reply.body
        );
        let stated = message_of(&reply);
        assert_eq!(
            stated, INVALID_CHANNEL_ARN,
            "case {case:?}: expected the documented sentence {INVALID_CHANNEL_ARN:?}, \
             got {stated:?}"
        );
    }
}

/// One channel of another account, named by a request this service must refuse.
struct ForeignChannel {
    case: &'static str,
    /// The account the ARN's own account segment names.
    account: &'static str,
    region: &'static str,
    channel_id: &'static str,
    /// Whether a channel is registered under that ARN before the call.
    registered: bool,
    external_id: Option<&'static str>,
}

/// A channel ARN naming an account that is not the caller's, on a channel no attached
/// resource policy grants this caller the ingest on, is refused by the authorization layer in
/// front of this service — HTTP 403 `AccessDeniedException`, naming the action asked for and
/// the resource it was asked on — and never by the service under one of its own modelled
/// shapes: no identity-based document of this account reaches another account's resource, and
/// whether such a channel exists here is not this caller's to observe.
///
/// The rows span what could make the service answer instead: which foreign account the ARN
/// names (one far from the caller's, one differing by a single digit), the Region it names,
/// whether a channel is registered under that very ARN, and whether the request also carries
/// an `externalId` a resolved channel's resource policy would be held against. None of the
/// registered rows carries a resource policy, which is what keeps every row on this side of
/// the account boundary (the rows whose channel policy DOES grant the call are
/// `a_cross_account_channel_its_own_policy_admits_is_the_services_modelled_refusal`). The
/// caller's own account is the control. The identity-policy grants the rule holds under, and
/// the gate's exact sentence, are tabled in `identity_authorization.rs`, which owns that
/// wording; this suite asserts only that the answer is not one of this service's modelled
/// refusals.
#[tokio::test]
async fn a_channel_arn_of_another_account_is_not_one_of_the_services_modelled_refusals() {
    let harness = Harness::new();

    let rows: Vec<ForeignChannel> = vec![
        ForeignChannel {
            case: "another account, nothing registered",
            account: "111122223333",
            region: REGION,
            channel_id: "11111111-2222-3333-4444-555555555555",
            registered: false,
            external_id: None,
        },
        ForeignChannel {
            case: "another account, a channel registered under that ARN",
            account: "111122223333",
            region: REGION,
            channel_id: "22222222-3333-4444-5555-666666666666",
            registered: true,
            external_id: None,
        },
        ForeignChannel {
            case: "another account in another region",
            account: "444455556666",
            region: "ap-southeast-2",
            channel_id: "33333333-4444-5555-6666-777777777777",
            registered: false,
            external_id: None,
        },
        ForeignChannel {
            case: "an account whose id differs from the caller's by one digit",
            account: "000000000001",
            region: REGION,
            channel_id: "44444444-5555-6666-7777-888888888888",
            registered: false,
            external_id: None,
        },
        ForeignChannel {
            case: "another account, the request carrying an external id",
            account: "111122223333",
            region: REGION,
            channel_id: "55555555-6666-7777-8888-99999999999a",
            registered: true,
            external_id: Some("a-passphrase"),
        },
    ];

    for row in &rows {
        let case = row.case;
        let arn = format!(
            "arn:aws:cloudtrail:{}:{}:channel/{}",
            row.region, row.account, row.channel_id
        );
        if row.registered {
            harness.register(Channel::from_arn(&arn, "Custom").expect("a channel ARN"));
        }
        let reply = harness
            .put(&arn, row.external_id, &[ev("evt-1", GOOD_EVENT)])
            .await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected the authorization denial, got {} with body {}",
            reply.status,
            reply.body
        );
        let stated = message_of(&reply);
        // The denial names the action asked for and the resource it was asked on.
        for named in ["cloudtrail-data:PutAuditEvents", arn.as_str()] {
            assert!(
                stated.contains(named),
                "case {case:?}: the denial must name {named:?}, got {stated:?}"
            );
        }
        // And states neither of the verdicts the SERVICE states about a channel it
        // resolved, neither of which this caller may observe.
        for withheld in ["could not be found", CHANNEL_INSUFFICIENT_PERMISSION] {
            assert!(
                !stated.contains(withheld),
                "case {case:?}: the denial must not state {withheld:?}, got {stated:?}"
            );
        }
        // The modelled shapes of this service spell their prose member `message`; the
        // authorization layer's `AccessDeniedException` — which is not one of them — spells
        // it `Message`, so the member's spelling is part of the answer not being a modelled
        // refusal.
        assert!(
            reply.body.get("message").is_none(),
            "case {case:?}: the denial is not one of this service's shapes, got body {}",
            reply.body
        );
        assert!(
            reply.body.get("successful").is_none() && reply.body.get("failed").is_none(),
            "case {case:?}: a denied call reports no per-event outcome, got {}",
            reply.body
        );
        assert!(
            harness.ingest_log(&arn).is_empty(),
            "case {case:?}: a refused call must persist nothing, got {:?}",
            harness.ingest_log(&arn)
        );
    }

    // The control: the SAME call in the caller's own account reaches the registry, which
    // does report that it holds no such channel — so the refusal above is keyed on the
    // account the ARN names.
    let own = channel_arn("55555555-6666-7777-8888-999999999999");
    let reply = harness.put(&own, None, &[ev("evt-1", GOOD_EVENT)]).await;
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "ChannelNotFound".to_string()),
        "case \"the caller's own account\": the refusal is keyed on the account the ARN \
         names, got {} with body {}",
        reply.status,
        reply.body
    );

    // And a channel the caller's account DOES own, registered here, is served: the
    // ownership refusal covers only an account that is not the caller's.
    let held = channel_arn("66666666-7777-8888-9999-aaaaaaaaaaaa");
    harness.register(Channel::from_arn(&held, "Custom").expect("a channel ARN"));
    let reply = harness.put(&held, None, &[ev("evt-1", GOOD_EVENT)]).await;
    assert_eq!(
        reply.status, 200,
        "case \"a channel the caller's account owns\": expected HTTP 200, got {} with \
         body {}",
        reply.status, reply.body
    );
}

/// The code the framework's own default names a constraint refusal with on this service's
/// JSON protocol, which is what a pre-handler refusal about anything BUT a channel
/// reference is answered under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// What one call of the wrapper path answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
struct WireAnswer {
    status: u16,
    code: String,
    message: String,
}

/// One row of the refusal seam's table: the refusal it is handed, and the answer it has
/// to take for it.
struct SeamRow {
    case: &'static str,
    refusal: Refusal,
    /// The code and the sentence the seam must answer with, or `None` when stating this
    /// refusal is not its decision to take.
    answer: Option<(String, String)>,
}

/// One violation as the framework's validating walk hands it to a refusal renderer: the
/// member it was found at, what the value failed, and the value it held.
fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
    Violation {
        path: path.to_string(),
        kind,
        value: Some(value.to_string()),
        sensitive: false,
    }
}

/// A pre-handler refusal of this service can be stated on either of two paths — the
/// wrapper that serves the operation (which re-reads the request) and the service's own
/// refusal seam (which is handed the violations alone) — and both take the SAME decision
/// about a channel reference: a violation set carrying a `ChannelArn` `@pattern` fault is
/// answered under this service's own `InvalidChannelARN` with the sentence its model
/// documents, and a set carrying none is left to the constraint envelope.
///
/// Driven through the operation on one path and through the seam on the other, over a
/// table whose rows differ along what ELSE the violation set carries and in which order,
/// so a decision taken in only one of the two places shows up as the two paths answering
/// one fault differently.
#[tokio::test]
async fn one_decision_answers_a_channel_reference_fault_on_both_refusal_paths() {
    let harness = Harness::new();
    let registered = channel_arn("3c4d5e6f-7081-4293-a4b5-c6d7e8f9a0b1");
    harness.register(Channel::from_arn(&registered, "Custom").expect("a channel ARN"));

    // Path one: the wrapper that serves this operation. (case, channelArn, externalId,
    // the batch) — every row carries a reference outside `ChannelArn`'s expression, and
    // the rows differ along what else the same request broke.
    let through_the_operation: Vec<(&str, &str, Option<&str>, Vec<Ev>)> = vec![
        (
            "a reference outside the expression, nothing else wrong",
            "probe-value",
            None,
            vec![ev("evt-1", GOOD_EVENT)],
        ),
        (
            "and a batch under the member's length minimum",
            "not-an-arn",
            None,
            Vec::new(),
        ),
        (
            // `ExternalId` is `len 2..1224`
            // (`smithy_query(query="shape", shape="ExternalId")`).
            "and an external id under its length minimum",
            "channel-reference-that-is-no-arn",
            Some("x"),
            vec![ev("evt-1", GOOD_EVENT)],
        ),
        (
            // `ExternalId`'s own expression is `^[\w+=,.@:\/-]*$`, from the same shape.
            "and an external id outside its own expression",
            "",
            Some("bad~id"),
            vec![ev("evt-1", GOOD_EVENT)],
        ),
        (
            // `AuditEvent$id` is `pattern ^[-_A-Za-z0-9]+$`
            // (`smithy_query(query="shape", shape="AuditEvent")`).
            "and an event id outside its own expression",
            "3c4d5e6f-7081-4293-a4b5-c6d7e8f9a0b1",
            None,
            vec![ev("bad id!", GOOD_EVENT)],
        ),
        (
            // `AuditEvents` is `len 1..100`, from the same model.
            "and a batch past the member's length maximum",
            "https://cloudtrail.us-east-1.amazonaws.com/channel",
            None,
            (0..101)
                .map(|i| ev(format!("evt-{i}"), GOOD_EVENT))
                .collect(),
        ),
    ];

    let mut on_the_wire: Vec<(&str, WireAnswer)> = Vec::new();
    for (case, channel, external_id, events) in &through_the_operation {
        let reply = harness.put(channel, *external_id, events).await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (400, "InvalidChannelARN"),
            "case {case:?}: a channel reference fault is answered under this service's \
             own error, got {} with body {}",
            reply.status,
            reply.body
        );
        let stated = message_of(&reply);
        assert_eq!(
            stated, INVALID_CHANNEL_ARN,
            "case {case:?}: expected the documented sentence {INVALID_CHANNEL_ARN:?}, \
             got {stated:?}"
        );
        on_the_wire.push((
            case,
            WireAnswer {
                status: reply.status,
                code: reply.error_code(),
                message: stated,
            },
        ));
    }

    // Every row carried the SAME answer: the decision does not depend on what else the
    // request broke, so the rows are compared to one another and not only to the
    // expectation each was asserted against.
    let (first_case, first_answer) = on_the_wire
        .first()
        .cloned()
        .expect("the wrapper path answered at least one row");
    for (case, answered) in &on_the_wire[1..] {
        assert_eq!(
            *answered, first_answer,
            "case {case:?}: expected the answer case {first_case:?} took \
             ({first_answer:?}), got {answered:?}"
        );
    }

    // The same wrapper, on requests whose only faults are elsewhere: the decision is
    // keyed to the expression a channel reference is modelled with, not to any
    // `@pattern` fault, so these are the constraint envelope instead.
    let elsewhere: Vec<(&str, Option<&str>, Vec<Ev>)> = vec![
        ("an external id outside its own expression", Some("bad~id"), vec![ev("evt-1", GOOD_EVENT)]),
        ("an event id outside its own expression", None, vec![ev("bad id!", GOOD_EVENT)]),
        ("a batch under the member's length minimum", None, Vec::new()),
    ];
    for (case, external_id, events) in &elsewhere {
        let reply = harness.put(&registered, *external_id, events).await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a request with no channel reference fault is the constraint \
             envelope, got {} with body {}",
            reply.status,
            reply.body
        );
    }

    // Path two: the service's own refusal seam, which answers a refusal that reaches it
    // without passing the wrapper. It is handed the violations alone, so it is driven
    // with violation sets built the way the validating walk builds them.
    let channel_fault = violation(
        "channelArn",
        ViolationKind::Pattern(CHANNEL_ARN_PATTERN.to_string()),
        "probe-value",
    );
    let short_batch = violation("auditEvents", ViolationKind::MinLength(1), "0 items");
    let long_batch = violation("auditEvents", ViolationKind::MaxLength(100), "101 items");
    let external_id_fault = violation(
        "externalId",
        ViolationKind::Pattern(r"^[\w+=,.@:\/-]*$".to_string()),
        "bad~id",
    );
    let absent_reference = Violation {
        path: "channelArn".to_string(),
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    };

    // The seam's answer must be the answer the wire carried above, so take it from there
    // rather than restating it.
    let on_the_wire_answer = Some((first_answer.code, first_answer.message));
    let through_the_seam: Vec<SeamRow> = vec![
        SeamRow {
            case: "the channel reference fault alone",
            refusal: Refusal::Invalid(vec![channel_fault.clone()]),
            answer: on_the_wire_answer.clone(),
        },
        SeamRow {
            case: "another fault listed before it",
            refusal: Refusal::Invalid(vec![short_batch.clone(), channel_fault.clone()]),
            answer: on_the_wire_answer.clone(),
        },
        SeamRow {
            case: "another fault listed after it",
            refusal: Refusal::Invalid(vec![channel_fault.clone(), external_id_fault.clone()]),
            answer: on_the_wire_answer.clone(),
        },
        SeamRow {
            case: "several other faults around it",
            refusal: Refusal::Invalid(vec![
                long_batch.clone(),
                channel_fault,
                external_id_fault.clone(),
            ]),
            answer: on_the_wire_answer,
        },
        SeamRow {
            case: "another member's expression fault only",
            refusal: Refusal::Invalid(vec![external_id_fault]),
            answer: None,
        },
        SeamRow {
            case: "a length fault only",
            refusal: Refusal::Invalid(vec![short_batch, long_batch]),
            answer: None,
        },
        SeamRow {
            case: "the same member absent rather than outside its expression",
            refusal: Refusal::Invalid(vec![absent_reference]),
            answer: None,
        },
        SeamRow {
            case: "no violations at all",
            refusal: Refusal::Invalid(Vec::new()),
            answer: None,
        },
        SeamRow {
            case: "a caller the request authentication refused",
            refusal: Refusal::Unauthenticated,
            answer: None,
        },
    ];

    let service = EmulatedService::new(Arc::clone(harness.engine()));
    for row in &through_the_seam {
        let answered = service.override_refusal(&row.refusal);
        let stated = answered
            .as_ref()
            .map(|refused| (refused.code.clone(), refused.message.clone()));
        let case = row.case;
        assert_eq!(
            stated, row.answer,
            "case {case:?}: the seam must take the same decision the wrapper takes, got \
             {answered:?}"
        );
    }
}

/// The error codes this operation's model declares, which are the only codes a fault it
/// models may reach a caller under: the shapes bound to the operation
/// (`smithy_query(query="operation", operation="PutAuditEvents")` — its `errors` are
/// `ChannelInsufficientPermission`, `ChannelNotFound`, `ChannelUnsupportedSchema`,
/// `DuplicatedAuditEventId`, `InvalidChannelARN` and `UnsupportedOperationException`, and
/// the same six are this service's `common_errors`). A generated client has a handler for
/// these and for nothing else.
const MODELLED_ERROR_CODES: &[&str] = &[
    "ChannelInsufficientPermission",
    "ChannelNotFound",
    "ChannelUnsupportedSchema",
    "DuplicatedAuditEventId",
    "InvalidChannelARN",
    "UnsupportedOperationException",
];

/// The status every one of those shapes is modelled with (`httpError` 400 on each, from
/// the same query), so a fault the model declares is answered with 400 whichever shape it
/// is.
const MODELLED_ERROR_STATUS: u16 = 400;

/// One fault the model declares a shape for.
struct ModelledFault {
    case: &'static str,
    /// The channel reference the request carries.
    channel: String,
    /// A channel to register before the call, with the external id its resource policy
    /// requires when it has one.
    register: Option<(String, Option<&'static str>)>,
    external_id: Option<&'static str>,
    events: Vec<Ev>,
    code: &'static str,
}

/// A fault this operation's model declares an error shape for is answered under THAT
/// shape — its own code and the HTTP 400 the model gives it — never under a code the model
/// does not declare, and the answer carries the shape's `message` member.
/// The rows span the fault CLASSES the model declares a shape for, and the spellings each
/// class arrives in: a reference the member's expression rejects and one that passes it
/// but names no channel, a channel this emulator does not hold, a channel whose resource
/// policy requires an external id the request does not carry, a batch repeating an event
/// id and an event declaring no schema. One fault class per row, so a class answered under
/// a code the model does not declare — or under the wrong status — fails on its own row.
///
/// A channel ARN naming another ACCOUNT is NOT one of these rows: unless the policy attached
/// to that channel grants this caller the ingest, it is refused by the authorization layer in
/// front of this service, under a shape this model does not declare (the table for it is
/// `a_channel_arn_of_another_account_is_not_one_of_the_services_modelled_refusals`), and
/// where that policy DOES grant it the service answers the ownership fault the model
/// documents `ChannelInsufficientPermission` for (the table for that is
/// `a_cross_account_channel_its_own_policy_admits_is_the_services_modelled_refusal`); the
/// `externalId` row below covers the shape on a channel of the caller's own account.
#[tokio::test]
async fn a_fault_the_model_declares_is_answered_under_the_shape_it_declares() {
    let harness = Harness::new();

    let held = channel_arn("7d8e9f01-1223-4344-8556-677889900aab");
    let guarded = channel_arn("8e9f0112-2334-4455-8667-78899a00bbcc");
    // An `eventData` payload that declares no audit event schema: the base payload with
    // its `version` member removed.
    let no_schema = crate::put_audit_events::audit_event_with(serde_json::json!({
        "version": serde_json::Value::Null
    }));

    let rows: Vec<ModelledFault> = vec![
        ModelledFault {
            case: "a reference outside the member's modelled expression",
            channel: "no-arn-at-all".to_string(),
            register: None,
            external_id: None,
            events: vec![ev("evt-1", GOOD_EVENT)],
            code: "InvalidChannelARN",
        },
        ModelledFault {
            case: "an arn: value that names no channel",
            channel: "arn:aws:s3:::a-bucket-name".to_string(),
            register: None,
            external_id: None,
            events: vec![ev("evt-1", GOOD_EVENT)],
            code: "InvalidChannelARN",
        },
        ModelledFault {
            case: "a channel ARN this emulator does not hold",
            channel: channel_arn("1223344a-5566-4778-8899-aabbccddeeff"),
            register: None,
            external_id: None,
            events: vec![ev("evt-1", GOOD_EVENT)],
            code: "ChannelNotFound",
        },
        ModelledFault {
            case: "a channel whose policy requires an external id the request omits",
            channel: guarded.clone(),
            register: Some((guarded.clone(), Some("a-passphrase"))),
            external_id: None,
            events: vec![ev("evt-1", GOOD_EVENT)],
            code: "ChannelInsufficientPermission",
        },
        ModelledFault {
            case: "a batch repeating an event id",
            channel: held.clone(),
            register: Some((held.clone(), None)),
            external_id: None,
            events: vec![ev("evt-1", GOOD_EVENT), ev("evt-1", GOOD_EVENT)],
            code: "DuplicatedAuditEventId",
        },
        ModelledFault {
            case: "an event whose payload declares no audit event schema",
            channel: held.clone(),
            register: Some((held.clone(), None)),
            external_id: None,
            events: vec![ev("evt-1", no_schema.as_str())],
            code: "ChannelUnsupportedSchema",
        },
    ];

    for row in &rows {
        let case = row.case;
        if let Some((arn, external_id)) = &row.register {
            let channel = Channel::from_arn(arn, "Custom").expect("a channel ARN");
            harness.register(match external_id {
                Some(required) => channel.requiring_external_id(*required),
                None => channel,
            });
        }
        let reply = harness.put(&row.channel, row.external_id, &row.events).await;
        assert!(
            MODELLED_ERROR_CODES.contains(&reply.error_code().as_str()),
            "case {case:?}: a fault this model declares must be answered under one of \
             {MODELLED_ERROR_CODES:?}, got body {}",
            reply.body
        );
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (MODELLED_ERROR_STATUS, row.code),
            "case {case:?}: expected the modelled ({MODELLED_ERROR_STATUS}, {:?}), got {} \
             with body {}",
            row.code,
            reply.status,
            reply.body
        );
        // The modelled shapes spell their prose member `message`; the layer that answers
        // an unmodelled refusal spells it `Message`, so the member's own spelling is part
        // of the answer being the modelled shape.
        let stated = reply
            .body
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        assert!(
            !stated.is_empty(),
            "case {case:?}: the modelled shape states its sentence in `message`, got body \
             {}",
            reply.body
        );
    }
}

/// The IAM action this operation is performed under, as a policy statement spells it: this
/// service's own namespace (`sigv4Name` `cloudtrail-data`) and the operation's name.
const INGEST_ACTION: &str = "cloudtrail-data:PutAuditEvents";

/// The external id a channel policy written below conditions its grant of the ingest on.
const REQUIRED_EXTERNAL_ID: &str = "a-passphrase";

/// A channel resource policy, as the CloudTrail control plane's `PutResourcePolicy` attaches
/// one: the statements a row needs, under the policy language version AWS writes.
fn policy_of(statements: serde_json::Value) -> String {
    serde_json::json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// A policy granting the ingest on `arn` to EVERY principal, which is the broadest grant a
/// channel's owner can attach to it.
fn grant_to_everyone(arn: &str) -> String {
    policy_of(serde_json::json!([{
        "Sid": "ChannelPolicy",
        "Effect": "Allow",
        "Principal": "*",
        "Action": INGEST_ACTION,
        "Resource": arn,
    }]))
}

/// A policy granting the ingest on `arn` to the CALLER'S ACCOUNT, named by its account root —
/// the spelling a resource policy delegates the decision to that account's own policies with.
fn grant_to_the_callers_account(arn: &str) -> String {
    policy_of(serde_json::json!([{
        "Sid": "ChannelPolicy",
        "Effect": "Allow",
        "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()) },
        "Action": INGEST_ACTION,
        "Resource": arn,
    }]))
}

/// A policy whose grant is conditional on the external id, written by hand rather than
/// through the state API's builder so the CONDITION and the grant can be read in one place.
fn grant_under_an_external_id(arn: &str) -> String {
    policy_of(serde_json::json!([{
        "Sid": "ChannelPolicy",
        "Effect": "Allow",
        "Principal": "*",
        "Action": INGEST_ACTION,
        "Resource": arn,
        "Condition": { "StringEquals": { EXTERNAL_ID_CONDITION_KEY: REQUIRED_EXTERNAL_ID } },
    }]))
}

/// A policy granting the CloudTrail control plane's own action instead of this service's: a
/// namespace disjoint from `cloudtrail-data:`, so it grants this call nothing.
fn grant_of_another_namespace(arn: &str) -> String {
    policy_of(serde_json::json!([{
        "Sid": "ChannelPolicy",
        "Effect": "Allow",
        "Principal": "*",
        "Action": "cloudtrail:PutAuditEvents",
        "Resource": arn,
    }]))
}

/// A policy that grants the ingest and then denies it: an explicit deny no grant lifts.
fn grant_then_deny(arn: &str) -> String {
    policy_of(serde_json::json!([
        {
            "Sid": "ChannelPolicy",
            "Effect": "Allow",
            "Principal": "*",
            "Action": INGEST_ACTION,
            "Resource": arn,
        },
        {
            "Sid": "ChannelPolicyDeny",
            "Effect": "Deny",
            "Principal": "*",
            "Action": INGEST_ACTION,
            "Resource": arn,
        },
    ]))
}

/// What this emulator holds for the channel a row names.
enum Attached {
    /// No registration at all, so nothing is attached to it either.
    NoChannel,
    /// Registered, carrying no resource policy.
    NoPolicy,
    /// Registered, carrying the policy this function writes for the row's own ARN.
    Policy(fn(&str) -> String),
    /// Registered, carrying the policy the state API's own builder writes for a channel whose
    /// ingest is conditional on an external id
    /// (`Channel::requiring_external_id`).
    PolicyRequiringExternalId,
}

/// Seed the channel `arn` names with what `attached` says this emulator holds for it: the
/// ONE path these tables register a row's channel by, so no two of them can differ in how
/// a registration or the policy on it was written.
fn seed_channel(harness: &Harness, arn: &str, attached: &Attached, case: &str) {
    let channel = Channel::from_arn(arn, "Custom").expect("a channel ARN");
    match attached {
        Attached::NoChannel => {}
        Attached::NoPolicy => harness.register(channel),
        Attached::PolicyRequiringExternalId => {
            harness.register(channel.requiring_external_id(REQUIRED_EXTERNAL_ID));
        }
        Attached::Policy(write) => {
            harness.register(channel);
            assert_eq!(
                set_channel_resource_policy(&**harness.engine(), arn, Some(write(arn).as_str())),
                Some(true),
                "case {case:?}: the row's policy must be attached to its channel"
            );
        }
    }
}

/// What the answer's prose member has to state.
enum Stated {
    /// The sentence the model documents for `ChannelInsufficientPermission`, verbatim —
    /// which is what every fault answered under that shape states.
    TheShapesSentence,
    /// IAM's refusal closed by the clause naming the document that could have allowed the
    /// call across the account boundary.
    NoResourcePolicyAllows,
    /// IAM's refusal closed by the clause naming an explicit deny in that document.
    AnExplicitResourceDeny,
}

/// One cross-account request: the channel it names, what this emulator holds for that
/// channel, the external id the request presents, and the answer the rule gives it.
struct CrossAccount {
    case: &'static str,
    /// The ARN's account segment — never the caller's.
    account: &'static str,
    region: &'static str,
    channel_id: &'static str,
    attached: Attached,
    external_id: Option<&'static str>,
    status: u16,
    code: &'static str,
    message: Stated,
}

/// THE RULE: a resource of another account is reachable only from the policy ATTACHED TO THAT
/// RESOURCE, so a cross-account channel reference is refused by the authorization layer in
/// front of this service only while no such policy grants this caller the ingest; one that
/// DOES grant it carries the call past the account boundary, and the service then answers the
/// fault its model declares a shape for — `ChannelInsufficientPermission` (HTTP 400) with the
/// sentence the model documents, "The caller's account ID must be the same as the channel
/// owner's account ID." — since the registration that channel resolved to is another
/// account's.
///
/// The rows differ along what the rule generalises over: whether the channel is registered
/// here at all, whether it carries a policy, WHO that policy names (every principal, the
/// caller's own account root), which action it grants (this service's, the CloudTrail control
/// plane's), whether its grant is conditional on an external id and what the request then
/// carries for it, whether a deny stands beside the grant, and which foreign account and
/// Region the ARN names. Nothing is persisted on any of them, refused either way.
#[tokio::test]
async fn a_cross_account_channel_its_own_policy_admits_is_the_services_modelled_refusal() {
    let rows: Vec<CrossAccount> = vec![
        CrossAccount {
            case: "no channel registered under that ARN",
            account: "111122223333",
            region: REGION,
            channel_id: "11111111-2222-3333-4444-555555555555",
            attached: Attached::NoChannel,
            external_id: None,
            status: 403,
            code: "AccessDeniedException",
            message: Stated::NoResourcePolicyAllows,
        },
        CrossAccount {
            case: "registered, carrying no resource policy",
            account: "111122223333",
            region: REGION,
            channel_id: "22222222-3333-4444-5555-666666666666",
            attached: Attached::NoPolicy,
            external_id: None,
            status: 403,
            code: "AccessDeniedException",
            message: Stated::NoResourcePolicyAllows,
        },
        CrossAccount {
            case: "a policy granting the ingest to every principal",
            account: "111122223333",
            region: REGION,
            channel_id: "33333333-4444-5555-6666-777777777777",
            attached: Attached::Policy(grant_to_everyone),
            external_id: None,
            status: 400,
            code: "ChannelInsufficientPermission",
            message: Stated::TheShapesSentence,
        },
        CrossAccount {
            case: "a policy granting the ingest to the caller's own account",
            account: "444455556666",
            region: "ap-southeast-2",
            channel_id: "44444444-5555-6666-7777-888888888888",
            attached: Attached::Policy(grant_to_the_callers_account),
            external_id: None,
            status: 400,
            code: "ChannelInsufficientPermission",
            message: Stated::TheShapesSentence,
        },
        CrossAccount {
            case: "a conditional grant, the request carrying the external id it names",
            account: "000000000001",
            region: REGION,
            channel_id: "55555555-6666-7777-8888-99999999999a",
            attached: Attached::Policy(grant_under_an_external_id),
            external_id: Some(REQUIRED_EXTERNAL_ID),
            status: 400,
            code: "ChannelInsufficientPermission",
            message: Stated::TheShapesSentence,
        },
        CrossAccount {
            case: "the builder's own conditional grant, the request carrying that id",
            account: "111122223333",
            region: REGION,
            channel_id: "6666666a-7777-8888-9999-aaaaaaaaaaaa",
            attached: Attached::PolicyRequiringExternalId,
            external_id: Some(REQUIRED_EXTERNAL_ID),
            status: 400,
            code: "ChannelInsufficientPermission",
            message: Stated::TheShapesSentence,
        },
        CrossAccount {
            case: "a conditional grant, the request carrying no external id",
            account: "111122223333",
            region: REGION,
            channel_id: "77777777-8888-9999-aaaa-bbbbbbbbbbbb",
            attached: Attached::Policy(grant_under_an_external_id),
            external_id: None,
            status: 403,
            code: "AccessDeniedException",
            message: Stated::NoResourcePolicyAllows,
        },
        CrossAccount {
            case: "a conditional grant, the request carrying another external id",
            account: "111122223333",
            region: REGION,
            channel_id: "88888888-9999-aaaa-bbbb-cccccccccccc",
            attached: Attached::Policy(grant_under_an_external_id),
            external_id: Some("another-passphrase"),
            status: 403,
            code: "AccessDeniedException",
            message: Stated::NoResourcePolicyAllows,
        },
        CrossAccount {
            case: "a policy granting another namespace's action of the same name",
            account: "111122223333",
            region: REGION,
            channel_id: "99999999-aaaa-bbbb-cccc-dddddddddddd",
            attached: Attached::Policy(grant_of_another_namespace),
            external_id: None,
            status: 403,
            code: "AccessDeniedException",
            message: Stated::NoResourcePolicyAllows,
        },
        CrossAccount {
            case: "a policy denying the ingest beside its grant",
            account: "111122223333",
            region: REGION,
            channel_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            attached: Attached::Policy(grant_then_deny),
            external_id: None,
            status: 403,
            code: "AccessDeniedException",
            message: Stated::AnExplicitResourceDeny,
        },
    ];

    for row in &rows {
        let case = row.case;
        // A fresh engine per row: no row can pass on another's write.
        let harness = Harness::new();
        let arn = format!(
            "arn:aws:cloudtrail:{}:{}:channel/{}",
            row.region, row.account, row.channel_id
        );
        assert_ne!(
            row.account,
            engine::emulator_account_id(),
            "case {case:?}: the row must name an account that is not the caller's"
        );
        seed_channel(&harness, &arn, &row.attached, case);

        let reply = harness
            .put(&arn, row.external_id, &[ev("evt-1", GOOD_EVENT)])
            .await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (row.status, row.code),
            "case {case:?}: expected ({}, {:?}), got {} with body {}",
            row.status,
            row.code,
            reply.status,
            reply.body
        );
        let stated = message_of(&reply);
        match row.message {
            Stated::TheShapesSentence => {
                assert_eq!(
                    stated, CHANNEL_INSUFFICIENT_PERMISSION,
                    "case {case:?}: expected the sentence the model documents \
                     ({CHANNEL_INSUFFICIENT_PERMISSION:?}), got {stated:?}"
                );
                // The modelled shapes of this service spell their prose member `message`;
                // the authorization layer's unmodelled `AccessDeniedException` spells it
                // `Message`, so the spelling is part of the answer being the modelled shape.
                assert!(
                    reply.body.get("message").is_some(),
                    "case {case:?}: the modelled shape states its sentence in `message`, \
                     got body {}",
                    reply.body
                );
            }
            Stated::NoResourcePolicyAllows | Stated::AnExplicitResourceDeny => {
                let clause = match row.message {
                    Stated::AnExplicitResourceDeny => {
                        "with an explicit deny in a resource-based policy".to_string()
                    }
                    _ => format!("because no resource-based policy allows the {INGEST_ACTION} action"),
                };
                assert!(
                    stated.ends_with(&clause),
                    "case {case:?}: the denial must close with {clause:?}, got {stated:?}"
                );
                for named in [INGEST_ACTION, arn.as_str()] {
                    assert!(
                        stated.contains(named),
                        "case {case:?}: the denial must name {named:?}, got {stated:?}"
                    );
                }
                // Neither of the service's own verdicts about a channel it resolved is this
                // caller's to observe.
                for withheld in ["could not be found", CHANNEL_INSUFFICIENT_PERMISSION] {
                    assert!(
                        !stated.contains(withheld),
                        "case {case:?}: the denial must not state {withheld:?}, got \
                         {stated:?}"
                    );
                }
            }
        }
        assert!(
            reply.body.get("successful").is_none() && reply.body.get("failed").is_none(),
            "case {case:?}: a refused call reports no per-event outcome, got {}",
            reply.body
        );
        assert!(
            harness.ingest_log(&arn).is_empty(),
            "case {case:?}: a refused call must persist nothing, got {:?}",
            harness.ingest_log(&arn)
        );
    }

    // The control, holding everything but the ARN's ACCOUNT segment fixed: the SAME policy on
    // a channel of the caller's OWN account is a channel it owns, which is served and whose
    // ingest log holds what it accepted — so the refusals above are keyed on the account the
    // ARN names and not on the policy attached to it.
    let harness = Harness::new();
    let own = channel_arn("bbbbbbbb-cccc-dddd-eeee-ffffffffffff");
    harness.register(Channel::from_arn(&own, "Custom").expect("a channel ARN"));
    assert_eq!(
        set_channel_resource_policy(&**harness.engine(), &own, Some(grant_to_everyone(&own).as_str())),
        Some(true),
        "case \"the caller's own account\": the control's policy must be attached"
    );
    let reply = harness.put(&own, None, &[ev("evt-1", GOOD_EVENT)]).await;
    assert_eq!(
        reply.status, 200,
        "case \"the caller's own account\": expected HTTP 200, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        harness.ingest_log(&own).len(),
        1,
        "case \"the caller's own account\": the accepted event must be in the ingest log, \
         got {:?}",
        harness.ingest_log(&own)
    );
}

/// One spelling of "this value names no channel of this service".
struct NoChannel {
    case: &'static str,
    value: String,
}

/// One other thing the same request got wrong: a constraint of this operation the
/// validating walk reports, at the member it names.
struct AlsoWrong {
    case: &'static str,
    external_id: Option<&'static str>,
    events: Vec<Ev>,
}

/// The spellings of a `channelArn` that names no channel of this service, which is ONE
/// fault however it is written: a value outside the member's modelled `@pattern ^arn:.*$`,
/// and the `arn:` values that expression admits while this service still resolves them to
/// no channel — another vendor, another CloudTrail resource type, a channel resource with
/// no id or an id that is no channel id, and an account segment that is no account id
/// (`smithy_query(query="shape", shape="ChannelArn")` for the expression; the forms are the
/// ones `state::parse_channel_ref` rejects). Every ARN below names the CALLER's own
/// account, so none of them is the authorization layer's to answer.
fn values_naming_no_channel() -> Vec<NoChannel> {
    vec![
        NoChannel {
            case: "outside the member's modelled expression",
            value: "not-an-arn".to_string(),
        },
        NoChannel {
            case: "the ARN prefix and nothing after it",
            value: "arn:".to_string(),
        },
        NoChannel {
            case: "another vendor's ARN",
            value: "arn:aws:s3:::a-bucket-name".to_string(),
        },
        NoChannel {
            case: "another CloudTrail resource type",
            value: engine::emulator_arn("cloudtrail", REGION, "trail/my-trail"),
        },
        NoChannel {
            case: "a channel resource with no id",
            value: engine::emulator_arn("cloudtrail", REGION, "channel/"),
        },
        NoChannel {
            case: "a channel id that is no channel id",
            value: engine::emulator_arn("cloudtrail", REGION, "channel/not-a-channel-id"),
        },
        NoChannel {
            case: "an account segment that is no account id",
            value: format!(
                "arn:aws:cloudtrail:{REGION}:12345:channel/7f8091a2-b3c4-45d6-8e7f-90a1b2c3d4e5"
            ),
        },
    ]
}

/// The other violations one request may carry beside its channel reference: the external
/// id's own `@length 2..1224` and `@pattern ^[\w+=,.@:\/-]*$`
/// (`smithy_query(query="shape", shape="ExternalId")`), the batch's `@length 1..100` at
/// both ends (`shape="AuditEvents"`), and an element's `AuditEvent$id`
/// `@pattern ^[-_A-Za-z0-9]+$` (`shape="AuditEvent"`). The first row is the control: the
/// same reference with nothing else wrong.
fn other_violations() -> Vec<AlsoWrong> {
    vec![
        AlsoWrong {
            case: "nothing else wrong",
            external_id: None,
            events: vec![ev("evt-1", GOOD_EVENT)],
        },
        AlsoWrong {
            case: "an external id under its length minimum",
            external_id: Some("x"),
            events: vec![ev("evt-1", GOOD_EVENT)],
        },
        AlsoWrong {
            case: "an external id outside its own expression",
            external_id: Some("bad~id"),
            events: vec![ev("evt-1", GOOD_EVENT)],
        },
        AlsoWrong {
            case: "an empty batch, under the member's length minimum",
            external_id: None,
            events: Vec::new(),
        },
        AlsoWrong {
            case: "a batch one past the member's length maximum",
            external_id: None,
            events: (0..101).map(|i| ev(format!("evt-{i}"), GOOD_EVENT)).collect(),
        },
        AlsoWrong {
            case: "an event id outside its own expression",
            external_id: None,
            events: vec![ev("bad id!", GOOD_EVENT)],
        },
    ]
}

/// A `channelArn` this service resolves to no channel is answered under the error its model
/// declares for that fault — whichever spelling the fault takes and whatever ELSE the same
/// request got wrong — so the error class a caller meets for it never flips on an unrelated
/// violation.
///
/// Driven as a cross product: every spelling of the fault
/// ([`values_naming_no_channel`]) against every other violation one request can carry
/// beside it ([`other_violations`], whose first row is the same reference with nothing else
/// wrong), plus the request's `@required` batch member absent altogether — a body the
/// codec cannot build this operation's input from at all. Each answer is asserted against
/// the modelled one AND against the answer the other rows took, so a class stated on only
/// one of the two readings of a reference shows up as two rows answering one fault
/// differently.
#[tokio::test]
async fn a_reference_that_names_no_channel_is_one_error_whatever_else_the_request_broke() {
    let harness = Harness::new();

    let mut answers: Vec<(String, WireAnswer)> = Vec::new();
    for spelling in values_naming_no_channel() {
        for also in other_violations() {
            let case = format!("{} / {}", spelling.case, also.case);
            let reply = harness
                .put(&spelling.value, also.external_id, &also.events)
                .await;
            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (400, "InvalidChannelARN"),
                "case {case:?}: a reference naming no channel is this service's own \
                 modelled refusal, got {} with body {}",
                reply.status,
                reply.body
            );
            let stated = message_of(&reply);
            assert_eq!(
                stated, INVALID_CHANNEL_ARN,
                "case {case:?}: expected the documented sentence {INVALID_CHANNEL_ARN:?}, \
                 got {stated:?}"
            );
            // The sentence has no slot for a caller value, so neither the reference nor
            // the other value this request got wrong may appear in it.
            for echoed in [spelling.value.as_str()]
                .into_iter()
                .chain(also.external_id)
            {
                assert!(
                    !stated.contains(echoed),
                    "case {case:?}: the message must not echo {echoed:?}, got {stated:?}"
                );
            }
            answers.push((
                case,
                WireAnswer {
                    status: reply.status,
                    code: reply.error_code(),
                    message: stated,
                },
            ));
        }

        // The same reference on a request whose `auditEvents` member is absent
        // altogether: the walk has no member of the payload to report a violation at, and
        // the reference is still what the request is answered on.
        let case = format!("{} / the batch member absent", spelling.case);
        let reply = harness.put_body(&spelling.value, "{}").await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (400, "InvalidChannelARN"),
            "case {case:?}: a reference naming no channel is this service's own modelled \
             refusal, got {} with body {}",
            reply.status,
            reply.body
        );
        answers.push((
            case,
            WireAnswer {
                status: reply.status,
                code: reply.error_code(),
                message: message_of(&reply),
            },
        ));
    }

    // Every row carried the same answer, so the rows are compared to one another and not
    // only to the expectation each was asserted against.
    let (first_case, first_answer) = answers
        .first()
        .cloned()
        .expect("the table drove at least one request");
    for (case, answered) in &answers[1..] {
        assert_eq!(
            *answered, first_answer,
            "case {case:?}: expected the answer case {first_case:?} took \
             ({first_answer:?}), got {answered:?}"
        );
    }

    // The control, holding everything but the channel reference fixed: the SAME other
    // violations on a reference this service DOES resolve are the constraint envelope, so
    // the answers above are keyed on the reference naming no channel and not on the
    // request carrying a violation at all.
    let registered = channel_arn("5e6f7081-9203-4415-8627-384950617283");
    harness.register(Channel::from_arn(&registered, "Custom").expect("a channel ARN"));
    for also in other_violations().into_iter().skip(1) {
        let case = format!("a registered channel / {}", also.case);
        let reply = harness
            .put(&registered, also.external_id, &also.events)
            .await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a request whose reference resolves is answered on what it \
             broke, got {} with body {}",
            reply.status,
            reply.body
        );
    }
    assert!(
        harness.ingest_log(&registered).is_empty(),
        "every call above was refused, so the registered channel must hold nothing: got \
         {:?}",
        harness.ingest_log(&registered)
    );
}

/// Who the ARN a row names belongs to.
enum Owner {
    /// The caller's own account, read off the emulator rather than written out.
    Caller,
    /// Another account, named by its id.
    Foreign(&'static str),
}

/// One request the modelled `ChannelInsufficientPermission` refuses: the channel it names,
/// who owns that channel, the policy attached to it, and the external id the request
/// presents.
struct Insufficient {
    case: &'static str,
    owner: Owner,
    region: &'static str,
    channel_id: &'static str,
    attached: Attached,
    external_id: Option<&'static str>,
}

/// THE RULE: a fault answered under one of this operation's modelled error shapes states
/// the message the model documents for THAT SHAPE — one sentence per shape, stated verbatim
/// where its wording leaves no slot for a caller value — so both faults
/// `ChannelInsufficientPermission` carries (a channel another account owns, and an
/// `externalId` the resolved channel's resource policy does not admit) are worded alike,
/// and neither answer reports which of them this emulator's registry decided.
///
/// The rows differ along what the rule generalises over: which of the two faults the
/// request carries, which account and Region the ARN names, whether the channel's policy
/// was attached by the state API's own builder or written statement by statement, and how
/// the external id the request presents differs from the one that policy admits (absent,
/// another value, the same value in another case, a prefix of it, one carrying a suffix).
/// Each answer is asserted against the documented sentence AND against the answer the other
/// rows took, so a sentence stated for only one of the two faults shows up as two rows
/// answering one shape differently.
#[tokio::test]
async fn every_fault_of_the_insufficient_permission_shape_states_the_models_sentence() {
    let rows: Vec<Insufficient> = vec![
        // The ownership fault: a channel registered to another account, reached by the
        // service only because the policy attached to that channel grants this caller the
        // ingest.
        Insufficient {
            case: "another account's channel, its policy granting every principal",
            owner: Owner::Foreign("111122223333"),
            region: REGION,
            channel_id: "1c2d3e4f-5061-7283-94a5-b6c7d8e9fa0b",
            attached: Attached::Policy(grant_to_everyone),
            external_id: None,
        },
        Insufficient {
            case: "another account and Region, its policy granting the caller's account",
            owner: Owner::Foreign("444455556666"),
            region: "ap-southeast-2",
            channel_id: "2d3e4f50-6172-8394-a5b6-c7d8e9fa0b1c",
            attached: Attached::Policy(grant_to_the_callers_account),
            external_id: None,
        },
        Insufficient {
            case: "another account's channel, its conditional policy and the id it names",
            owner: Owner::Foreign("111122223333"),
            region: REGION,
            channel_id: "3e4f5061-7283-94a5-b6c7-d8e9fa0b1c2d",
            attached: Attached::PolicyRequiringExternalId,
            external_id: Some(REQUIRED_EXTERNAL_ID),
        },
        // The external-id fault: the caller's OWN channel, whose policy conditions the
        // ingest on an external id the request does not present.
        Insufficient {
            case: "the caller's channel, its conditional policy, no external id",
            owner: Owner::Caller,
            region: REGION,
            channel_id: "4f506172-8394-a5b6-c7d8-e9fa0b1c2d3e",
            attached: Attached::PolicyRequiringExternalId,
            external_id: None,
        },
        Insufficient {
            case: "the caller's channel, another external id",
            owner: Owner::Caller,
            region: REGION,
            channel_id: "50617283-94a5-b6c7-d8e9-fa0b1c2d3e4f",
            attached: Attached::PolicyRequiringExternalId,
            external_id: Some("another-passphrase"),
        },
        Insufficient {
            case: "the caller's channel, the required value in another case",
            owner: Owner::Caller,
            region: REGION,
            channel_id: "617283a4-b5c6-d7e8-f90a-1b2c3d4e5f60",
            attached: Attached::PolicyRequiringExternalId,
            external_id: Some("A-PASSPHRASE"),
        },
        Insufficient {
            case: "the caller's channel, a prefix of the required value",
            owner: Owner::Caller,
            region: REGION,
            channel_id: "7283a4b5-c6d7-e8f9-0a1b-2c3d4e5f6071",
            attached: Attached::PolicyRequiringExternalId,
            external_id: Some("a-pass"),
        },
        Insufficient {
            case: "the caller's channel, the required value carrying a suffix",
            owner: Owner::Caller,
            region: REGION,
            channel_id: "83a4b5c6-d7e8-f90a-1b2c-3d4e5f607182",
            attached: Attached::PolicyRequiringExternalId,
            external_id: Some("a-passphrase-2"),
        },
        Insufficient {
            case: "the caller's channel, a hand-written conditional grant, no external id",
            owner: Owner::Caller,
            region: REGION,
            channel_id: "a4b5c6d7-e8f9-0a1b-2c3d-4e5f60718293",
            attached: Attached::Policy(grant_under_an_external_id),
            external_id: None,
        },
        Insufficient {
            case: "the caller's channel in another Region, a hand-written grant, another id",
            owner: Owner::Caller,
            region: "eu-west-3",
            channel_id: "b5c6d7e8-f90a-1b2c-3d4e-5f6071829304",
            attached: Attached::Policy(grant_under_an_external_id),
            external_id: Some("wrong-passphrase"),
        },
    ];

    let mut answers: Vec<(&str, WireAnswer)> = Vec::new();
    for row in &rows {
        let case = row.case;
        // A fresh engine per row: no row can pass on another's write.
        let harness = Harness::new();
        let account: &str = match row.owner {
            Owner::Caller => engine::emulator_account_id(),
            Owner::Foreign(id) => {
                assert_ne!(
                    id,
                    engine::emulator_account_id(),
                    "case {case:?}: an ownership row must name an account that is not the \
                     caller's"
                );
                id
            }
        };
        let arn = format!(
            "arn:aws:cloudtrail:{}:{account}:channel/{}",
            row.region, row.channel_id
        );
        seed_channel(&harness, &arn, &row.attached, case);

        let reply = harness
            .put(&arn, row.external_id, &[ev("evt-1", GOOD_EVENT)])
            .await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (MODELLED_ERROR_STATUS, "ChannelInsufficientPermission"),
            "case {case:?}: expected the modelled ({MODELLED_ERROR_STATUS}, \
             \"ChannelInsufficientPermission\"), got {} with body {}",
            reply.status,
            reply.body
        );
        // The modelled shapes of this service state their prose in `message`; the
        // authorization layer's unmodelled refusal spells it `Message`.
        assert!(
            reply.body.get("message").is_some(),
            "case {case:?}: the modelled shape states its sentence in `message`, got body {}",
            reply.body
        );
        let stated = message_of(&reply);
        assert_eq!(
            stated, CHANNEL_INSUFFICIENT_PERMISSION,
            "case {case:?}: expected the sentence the model documents for the shape \
             ({CHANNEL_INSUFFICIENT_PERMISSION:?}), got {stated:?}"
        );
        // That sentence has no slot for a caller value, and none for a fact of this
        // emulator's registry either: neither the reference, the account holding the
        // registration, the external id the request presented nor the one its policy
        // admits may appear in it.
        for withheld in [arn.as_str(), account, REQUIRED_EXTERNAL_ID]
            .into_iter()
            .chain(row.external_id)
        {
            assert!(
                !stated.contains(withheld),
                "case {case:?}: the message must not state {withheld:?}, got {stated:?}"
            );
        }
        // Nor may it report that the registration carries a policy conditioning the
        // ingest on an external id, which is what tells the two faults apart.
        for disclosed in ["externalId", "external ID", "resource policy"] {
            assert!(
                !stated.contains(disclosed),
                "case {case:?}: the message must not report {disclosed:?}, got {stated:?}"
            );
        }
        assert!(
            harness.ingest_log(&arn).is_empty(),
            "case {case:?}: a refused call must persist nothing, got {:?}",
            harness.ingest_log(&arn)
        );
        answers.push((
            case,
            WireAnswer {
                status: reply.status,
                code: reply.error_code(),
                message: stated,
            },
        ));
    }

    // Every row carried the same answer, so the rows are compared to one another and not
    // only to the expectation each was asserted against: the fault that reached the shape
    // changes nothing a caller can read.
    let (first_case, first_answer) = answers
        .first()
        .cloned()
        .expect("the table drove at least one request");
    for (case, answered) in &answers[1..] {
        assert_eq!(
            *answered, first_answer,
            "case {case:?}: expected the answer case {first_case:?} took ({first_answer:?}), \
             got {answered:?}"
        );
    }

    // The control, holding everything but the external id fixed: the caller's own channel
    // under the same conditional policy, with the id that policy admits, is SERVED and
    // holds what it accepted — so the refusals above are keyed on the external id the
    // request carried and not on the channel carrying a policy at all.
    let harness = Harness::new();
    let guarded = channel_arn("c6d7e8f9-0a1b-2c3d-4e5f-607182930415");
    harness.register(
        Channel::from_arn(&guarded, "Custom")
            .expect("a channel ARN")
            .requiring_external_id(REQUIRED_EXTERNAL_ID),
    );
    let reply = harness
        .put(&guarded, Some(REQUIRED_EXTERNAL_ID), &[ev("evt-1", GOOD_EVENT)])
        .await;
    assert_eq!(
        reply.status, 200,
        "case \"the external id the policy admits\": expected HTTP 200, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        harness.ingest_log(&guarded).len(),
        1,
        "case \"the external id the policy admits\": the accepted event must be in the \
         ingest log, got {:?}",
        harness.ingest_log(&guarded)
    );
}
