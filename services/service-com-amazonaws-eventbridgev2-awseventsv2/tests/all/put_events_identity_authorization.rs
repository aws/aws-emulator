// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller of a publish put the events it sent onto the bus
//! it addressed, read where a client reads it: off the `rpcv2Cbor` wire, with IAM
//! and the token service mounted beside this service on ONE engine — the
//! arrangement `core/router/src/lib.rs` assembles them in.
//!
//! RULE: a publish is authorized against the policies in force on the calling
//! principal PER ENTRY, carrying that entry's own event-content condition keys
//! (`events:source`, `events:detail-type` and the members of the payload the
//! `events:detail.*` keys name), so a request holding one entry those keys exclude
//! is refused `AccessDeniedException` as a WHOLE and nothing of it is published —
//! not even an entry the statement covers.
//!
//! The rows span that class rather than the one recorded grant: they differ along
//! the OPERATOR a statement's condition is written with (`StringEquals`,
//! `StringLike`), the KEY it is written over (the source, the detail type, a
//! member of the payload), the entry the excluded value sits in (first, last, every
//! one), the `Effect` (an explicit deny conditioned on one source beside a wildcard
//! grant), the resource the grant names, and whether the principal holds a document
//! at all.
//!
//! That nothing is published is asserted from the bus's own log: a probe publish
//! made by the account's own credential — which this gate does not bound — takes
//! the bus's next sequence number, so two probes either side of a refused publish
//! answer consecutive numbers exactly when the refused call stored nothing.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to report
//! `ACTIVE`, polled for that CONDITION under a generous deadline by the harness
//! this suite shares with `create_subscriber_identity_authorization`.

use engine::InMemoryEngine;
use serde_json::{json, Value};

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::put_events::PutEvents;
use eventsv2::ops::put_raw_events::PutRawEvents;
use eventsv2::ops::types::{
    PutEventsInput, PutEventsRequestEntry, PutRawEventsInput, PutRawEventsRequestEntry,
    PutRawEventsSystemMetadata,
};

// The emulator this suite drives, the principals it signs as and the permission
// refusal it reads back are the ones
// `tests/all/create_subscriber_identity_authorization.rs` owns for this test
// binary, so one arrangement of IAM, the token service and this service serves
// every authorization suite of the crate.
use crate::create_subscriber_identity_authorization::{
    account, emulator, Emulator, ACCESS_DENIED_EXCEPTION, ACCESS_DENIED_MESSAGE, ACCOUNT_KEY,
};
use crate::modelled_input_refusal::{refusal, rendered, unminted_arn, REGION};

/// The status `AccessDeniedException` is rendered at.
/// Source: `smithy_query(query="shape",shape="AccessDeniedException")` —
/// `@httpError 403`.
const ACCESS_DENIED_STATUS: u16 = 403;

/// `SuccessCode::PUBLISHED` — what a served entry of a publish reports.
/// Source: `smithy_query(query="shape",shape="SuccessCode")`.
const PUBLISHED: &str = "PUBLISHED";

/// The `ContentType` a raw entry of this suite declares for its bytes: JSON, the
/// one form this service reads rather than carries opaquely.
const JSON_CONTENT_TYPE: &str = "application/json";

/// One entry of a publish, as the rows state it: its `Source`, its `DetailType`
/// and the `Detail` payload it carries when it carries one.
type Entry = (&'static str, &'static str, Option<&'static str>);

/// The source a probe publish carries — its own, so no row's grant is about it
/// and nothing of it is deduplicated against a row's entry.
const PROBE_ENTRY: Entry = ("com.acme.probe", "Probe", None);

/// The publish one row drives: `entries` onto `bus`.
fn put_events(bus: &str, entries: &[Entry]) -> PutEventsInput {
    PutEventsInput {
        event_bus_arn: bus.to_string(),
        entries: entries
            .iter()
            .map(|(source, detail_type, detail)| PutEventsRequestEntry {
                source: (*source).to_string(),
                detail_type: (*detail_type).to_string(),
                detail: detail.map(ToString::to_string),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

/// One raw publish onto `bus`: a JSON document as bytes, which is the form its
/// own `ContentType` declares.
fn put_raw_events(bus: &str) -> PutRawEventsInput {
    PutRawEventsInput {
        event_bus_arn: bus.to_string(),
        entries: vec![PutRawEventsRequestEntry {
            data: br#"{"marker":"raw"}"#.to_vec(),
            system_metadata: PutRawEventsSystemMetadata {
                content_type: JSON_CONTENT_TYPE.to_string(),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// An identity-based document holding one statement: `effect` on `action` over
/// `resource`, carrying `condition` when a row states one.
fn document(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({ "Effect": effect, "Action": action, "Resource": resource });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// A grant of `events:PutEvents` on `bus`, scoped by `condition` when a row
/// states one.
fn grant(bus: &str, condition: Option<Value>) -> Value {
    document("Allow", "events:PutEvents", bus, condition)
}

/// A `StringEquals` (or any other operator) clause over one condition key.
fn clause(operator: &str, key: &str, value: Value) -> Value {
    json!({ operator: { key: value } })
}

/// The sequence number the bus's next event takes, read by publishing ONE probe
/// event as the account's own published credential — the caller this gate does
/// not bound.
///
/// Each call stores exactly one event, so two probes either side of another
/// publish answer consecutive numbers exactly when that publish stored nothing.
async fn probe(emulator: &Emulator, case: &str, bus: &str) -> u64 {
    let published = emulator
        .ok::<PutEvents<InMemoryEngine>>(case, ACCOUNT_KEY, &put_events(bus, &[PROBE_ENTRY]))
        .await;
    let entries = published
        .entries
        .unwrap_or_else(|| panic!("case {case:?}: the probe publish reports no Entries"));
    let sequence = entries
        .first()
        .and_then(|entry| entry.sequence_number.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the probe entry reports no SequenceNumber"));
    sequence.parse().unwrap_or_else(|error| {
        panic!("case {case:?}: a SequenceNumber must be a number, got {sequence:?}: {error}")
    })
}

/// Assert the publish `access_key_id` drives of `entries` onto `bus` ends as
/// `allowed` says, and that what it left behind matches: a permitted publish
/// reports every entry `PUBLISHED`, while a refused one is answered
/// `AccessDeniedException` and stores NOTHING — which the probes either side of it
/// prove by taking consecutive sequence numbers.
async fn assert_publish(
    emulator: &Emulator,
    case: &str,
    access_key_id: &str,
    bus: &str,
    entries: &[Entry],
    allowed: bool,
) {
    let before = probe(emulator, case, bus).await;
    let (status, body) = emulator
        .call::<PutEvents<InMemoryEngine>>(access_key_id, &put_events(bus, entries))
        .await;
    if !allowed {
        let (code, message) = refusal(case, &body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED_EXCEPTION,
                ACCESS_DENIED_MESSAGE
            ),
            "case {case:?}: a publish the policies in force do not permit must be refused \
             AccessDeniedException ({ACCESS_DENIED_STATUS}) with this service's permission \
             refusal, got {status} with {:?}",
            rendered(&body)
        );
        let after = probe(emulator, case, bus).await;
        assert_eq!(
            after,
            before + 1,
            "case {case:?}: a refused publish must store nothing, but the log advanced by {} \
             between the probes",
            after - before
        );
        return;
    }
    assert_eq!(
        status,
        200,
        "case {case:?}: a publish the policies in force permit must be served, got {status} with \
         {:?}",
        rendered(&body)
    );
    let published = emulator
        .ok::<PutEvents<InMemoryEngine>>(case, access_key_id, &put_events(bus, entries))
        .await;
    let reported = published.entries.clone().unwrap_or_default();
    assert_eq!(
        (
            published.failed_entry_count,
            reported.len(),
            reported
                .iter()
                .all(|entry| entry.success_code.as_deref() == Some(PUBLISHED))
        ),
        (0, entries.len(), true),
        "case {case:?}: every entry of a permitted publish must be PUBLISHED, got {published:?}"
    );
}

/// RULE: the publish is authorized per entry with that entry's own event-content
/// condition keys, so a batch holding ONE entry a statement's `Condition` excludes
/// is refused as a whole and nothing of it is published.
#[tokio::test(flavor = "current_thread")]
async fn one_entry_outside_the_condition_refuses_the_whole_publish() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "publication-bus").await;
    let other_bus = unminted_arn(REGION, "elsewhere-bus", &"z".repeat(25));

    // The two sources every row is written around: the one a narrowed grant
    // names, and one outside it.
    let allowed_source = "com.acme.orders";
    let other_source = "com.acme.payments";
    let entry = |source: &'static str| -> Entry { (source, "OrderPlaced", None) };

    // Each row: what the one statement in force says, the entries the publish
    // carries, and whether the publish is then served.
    let rows: [(&str, Option<Value>, Vec<Entry>, bool); 13] = [
        (
            "a grant conditioned on the one source the entry carries",
            Some(grant(
                &bus,
                Some(clause("StringEquals", "events:source", json!(allowed_source))),
            )),
            vec![entry(allowed_source)],
            true,
        ),
        (
            "a batch whose LAST entry's source falls outside the condition",
            Some(grant(
                &bus,
                Some(clause("StringEquals", "events:source", json!(allowed_source))),
            )),
            vec![entry(allowed_source), entry(other_source)],
            false,
        ),
        (
            "a batch whose FIRST entry's source falls outside the condition",
            Some(grant(
                &bus,
                Some(clause("StringEquals", "events:source", json!(allowed_source))),
            )),
            vec![entry(other_source), entry(allowed_source)],
            false,
        ),
        (
            "a batch every entry of which the condition names",
            Some(grant(
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:source",
                    json!([allowed_source, other_source]),
                )),
            )),
            vec![entry(other_source), entry(allowed_source)],
            true,
        ),
        (
            "a grant conditioned on a source PREFIX the entries match",
            Some(grant(
                &bus,
                Some(clause("StringLike", "events:source", json!("com.acme.*"))),
            )),
            vec![entry(allowed_source), entry(other_source)],
            true,
        ),
        (
            "a grant conditioned on a source prefix one entry is outside",
            Some(grant(
                &bus,
                Some(clause("StringLike", "events:source", json!("com.acme.ord*"))),
            )),
            vec![entry(allowed_source), entry(other_source)],
            false,
        ),
        (
            "a grant conditioned on the detail type the entries carry",
            Some(grant(
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:detail-type",
                    json!("OrderPlaced"),
                )),
            )),
            vec![entry(allowed_source), entry(other_source)],
            true,
        ),
        (
            "a grant conditioned on another detail type",
            Some(grant(
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:detail-type",
                    json!("OrderCancelled"),
                )),
            )),
            vec![entry(allowed_source)],
            false,
        ),
        (
            "a grant conditioned on a payload member the entries carry",
            Some(grant(
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:detail.service",
                    json!("ORDERS"),
                )),
            )),
            vec![
                ("com.acme.orders", "OrderPlaced", Some(r#"{"service":"ORDERS"}"#)),
                ("com.acme.payments", "OrderPlaced", Some(r#"{"service":"ORDERS"}"#)),
            ],
            true,
        ),
        (
            "a grant conditioned on a payload member one entry omits",
            Some(grant(
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:detail.service",
                    json!("ORDERS"),
                )),
            )),
            vec![
                ("com.acme.orders", "OrderPlaced", Some(r#"{"service":"ORDERS"}"#)),
                ("com.acme.orders", "OrderPlaced", Some(r#"{"marker":"none"}"#)),
            ],
            false,
        ),
        (
            "an explicit deny conditioned on one source beside a wildcard grant",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "events:*", "Resource": "*" },
                    {
                        "Effect": "Deny",
                        "Action": "events:PutEvents",
                        "Resource": "*",
                        "Condition": clause("StringEquals", "events:source", json!(other_source)),
                    },
                ],
            })),
            vec![entry(allowed_source), entry(other_source)],
            false,
        ),
        (
            "an unconditioned grant of the action on ANOTHER bus",
            Some(grant(&other_bus, None)),
            vec![entry(allowed_source)],
            false,
        ),
        ("no document at all", None, vec![entry(allowed_source)], false),
    ];

    for (index, (case, policy, entries, allowed)) in rows.into_iter().enumerate() {
        let key = emulator
            .role_session(case, &format!("publisher-{index}"), policy.as_ref())
            .await;
        assert_publish(&emulator, case, &key, &bus, &entries, allowed).await;
    }
}

/// RULE, the other half of where the decision is taken: authorization is decided
/// ahead of the bus the request names being resolved, so a caller the policies in
/// force do not permit reads the SAME refusal whether or not that bus exists.
#[tokio::test(flavor = "current_thread")]
async fn a_publisher_holding_no_grant_is_refused_before_the_bus_is_resolved() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "resolution-bus").await;
    // The one grant in force is conditioned on a source no entry below carries,
    // so no publish of this caller is permitted whatever bus it names.
    let key = emulator
        .role_session(
            "setup",
            "resolution-publisher",
            Some(&grant(
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:source",
                    json!("com.acme.elsewhere"),
                )),
            )),
        )
        .await;

    // Each row: the bus the publish names, and whether this emulator holds it.
    // The second is a well-formed `EventBusArn` carrying an identifier this
    // service never minted, which a permitted publish would be refused
    // `ResourceNotFoundException` (404) for.
    let rows: [(&str, String); 2] = [
        ("the bus the account holds", bus.clone()),
        (
            "a well-formed bus ARN this service never minted",
            unminted_arn(REGION, "resolution-bus", &"z".repeat(25)),
        ),
    ];
    for (case, event_bus_arn) in rows {
        let (status, body) = emulator
            .call::<PutEvents<InMemoryEngine>>(
                &key,
                &put_events(&event_bus_arn, &[("com.acme.orders", "OrderPlaced", None)]),
            )
            .await;
        let (code, message) = refusal(case, &body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED_EXCEPTION,
                ACCESS_DENIED_MESSAGE
            ),
            "case {case:?}: a caller the policies in force do not permit must read the same \
             permission refusal whether or not the bus it named exists, got {status} with {:?}",
            rendered(&body)
        );
    }
}

/// RULE, carried to the other publish of this service: a raw publish is
/// authorized the same way, as the action IT performs on the bus it addresses —
/// and a raw entry provides no value for any event-content condition key, so a
/// grant scoped by one of them covers no raw publish at all.
#[tokio::test(flavor = "current_thread")]
async fn a_raw_publish_is_authorized_as_the_action_it_performs() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "raw-publication-bus").await;

    // Each row: the one statement in force, and whether the raw publish is served.
    let rows: [(&str, Option<Value>, bool); 5] = [
        (
            "a grant of this operation on the bus",
            Some(document("Allow", "events:PutRawEvents", &bus, None)),
            true,
        ),
        (
            "a grant of every action of this service",
            Some(document("Allow", "events:*", "*", None)),
            true,
        ),
        (
            "a grant of the STRUCTURED publish alone",
            Some(grant(&bus, None)),
            false,
        ),
        (
            "a grant of this operation conditioned on an event source",
            Some(document(
                "Allow",
                "events:PutRawEvents",
                &bus,
                Some(clause(
                    "StringEquals",
                    "events:source",
                    json!("com.acme.orders"),
                )),
            )),
            false,
        ),
        ("no document at all", None, false),
    ];

    for (index, (case, policy, allowed)) in rows.into_iter().enumerate() {
        let key = emulator
            .role_session(case, &format!("raw-publisher-{index}"), policy.as_ref())
            .await;
        let (status, body) = emulator
            .call::<PutRawEvents<InMemoryEngine>>(&key, &put_raw_events(&bus))
            .await;
        if allowed {
            assert_eq!(
                status,
                200,
                "case {case:?}: a raw publish the policies in force permit must be served, got \
                 {status} with {:?}",
                rendered(&body)
            );
            continue;
        }
        let (code, message) = refusal(case, &body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED_EXCEPTION,
                ACCESS_DENIED_MESSAGE
            ),
            "case {case:?}: a raw publish the policies in force do not permit must be refused \
             AccessDeniedException ({ACCESS_DENIED_STATUS}), got {status} with {:?}",
            rendered(&body)
        );
    }
}

/// RULE: the decision is taken on the policies in force on the principal the
/// request's access key id speaks for, whichever kind of principal that is — and
/// the account's own published credential, which holds no IAM policies, is not
/// bounded by it.
#[tokio::test(flavor = "current_thread")]
async fn every_kind_of_publisher_is_judged_on_its_own_policies() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "publisher-kinds-bus").await;
    let scoped = grant(
        &bus,
        Some(clause(
            "StringEquals",
            "events:source",
            json!("com.acme.orders"),
        )),
    );

    let session = emulator
        .role_session("a role session", "kinds-session", Some(&scoped))
        .await;
    let user = emulator
        .user_key("an IAM user", "kinds-user", Some(&scoped))
        .await;

    // Each row: the credential the publish presents, the source its entry
    // carries, and whether the publish is served. The account ARN is read off the
    // harness so the principals are this account's own.
    assert!(
        !account().is_empty(),
        "setup: the emulator must report an account id to hold these principals under"
    );
    let rows: [(&str, String, Entry, bool); 5] = [
        (
            "a role session publishing the source its grant names",
            session.clone(),
            ("com.acme.orders", "OrderPlaced", None),
            true,
        ),
        (
            "a role session publishing a source outside its grant",
            session,
            ("com.acme.payments", "OrderPlaced", None),
            false,
        ),
        (
            "an IAM user publishing the source its grant names",
            user.clone(),
            ("com.acme.orders", "OrderPlaced", None),
            true,
        ),
        (
            "an IAM user publishing a source outside its grant",
            user,
            ("com.acme.payments", "OrderPlaced", None),
            false,
        ),
        (
            "the account's own published credential",
            ACCOUNT_KEY.to_string(),
            ("com.acme.payments", "OrderPlaced", None),
            true,
        ),
    ];

    for (case, key, entry, allowed) in rows {
        assert_publish(&emulator, case, &key, &bus, &[entry], allowed).await;
    }
}
