// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: the FORM the value of an `EventId` lookup attribute must take.
//!
//! The rule under test: a lookup attribute's value must lie inside the domain the key carrying
//! it filters on, and the `EventId` key filters on the identifier one recorded event is named
//! by — a UUID written in the hyphenated (8-4-4-4-12) form, which is the form an `eventID` is
//! reported in. A value in any other spelling (braced, unhyphenated, URN-prefixed, padded,
//! truncated, re-grouped, or not hexadecimal at all) is outside that domain and is refused with
//! HTTP 400 `InvalidLookupAttributesException` and the fixed sentence that domain is stated
//! with, BEFORE the log is read. Letter case is not part of the form, so an upper-cased UUID is
//! accepted — and matching a record is exact, so it names no event and the lookup answers an
//! empty page, which is what keeps "not a UUID" and "a UUID nothing carries" two different
//! answers.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness, so what is
//! asserted is what a client sees: the HTTP status, the error code and the message.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_common::management_events::{ServedApiCall, PRINCIPAL_TYPE_IAM_USER};

use crate::emulator::{Emulator, HOME_REGION};

/// The operation under test.
const OPERATION: &str = "LookupEvents";

/// The lookup attribute key whose domain is under test: one of the keys the model's
/// `LookupAttributeKey` declares
/// (`smithy_query(query="shape",shape="LookupAttributeKey")`).
const EVENT_ID: &str = "EventId";

/// The HTTP status every refusal of this operation carries (the `@httpError` of each error
/// shape `LookupEvents` declares).
const REFUSED_STATUS: u16 = 400;

/// The error class a lookup attribute this service will not accept is refused with.
const REFUSED_CODE: &str = "InvalidLookupAttributesException";

/// CloudTrail's fixed sentence for an `EventId` value that is not a UUID: the whole message for
/// that class, carrying no part of the request.
const NOT_A_UUID: &str = "EventId must be a valid UUID.";

/// CloudTrail's fixed sentence for a lookup attribute whose VALUE it cannot read at all.
const UNREADABLE_VALUE: &str = "Lookup attribute value cannot be null or empty.";

/// A UUID this suite writes out once, so every malformed row below is a spelling OF one value
/// rather than of several unrelated ones.
const A_UUID: &str = "1a0abbc2-dfa0-46e6-885a-5ce09f2ee3ee";

/// A lookup on `value` under the key `key`, bounded to nothing else.
fn lookup_on(key: &str, value: &str) -> Value {
    json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": value}]})
}

/// `A_UUID` with its hyphens taken out: the "simple" rendering, 32 characters.
fn unhyphenated() -> String {
    A_UUID.chars().filter(|character| *character != '-').collect()
}

/// RULE: an `EventId` lookup value that is not a hyphenated UUID is refused with this class's
/// fixed sentence, whatever way it fails to be one.
///
/// The rows differ along what the rule generalises over: which part of the form is broken
/// (hyphens, delimiters, prefix, padding, length, alphabet), where in the value it is broken,
/// and how long the value is.
#[tokio::test]
async fn a_lookup_on_an_event_id_that_is_no_uuid_is_refused() {
    let simple = unhyphenated();
    let rows: Vec<(String, String)> = vec![
        ("the braced form".to_string(), format!("{{{A_UUID}}}")),
        ("the unhyphenated form".to_string(), simple.clone()),
        ("the URN form".to_string(), format!("urn:uuid:{A_UUID}")),
        ("a leading space".to_string(), format!(" {A_UUID}")),
        ("a trailing space".to_string(), format!("{A_UUID} ")),
        ("a trailing newline".to_string(), format!("{A_UUID}\n")),
        (
            "the last character cut".to_string(),
            A_UUID[..A_UUID.len() - 1].to_string(),
        ),
        ("one character too many".to_string(), format!("{A_UUID}e")),
        (
            // The right characters and the right length, grouped 4-8-4-4-12.
            "the groups re-divided".to_string(),
            format!(
                "{}-{}-{}-{}-{}",
                &simple[..4],
                &simple[4..12],
                &simple[12..16],
                &simple[16..20],
                &simple[20..]
            ),
        ),
        (
            "a non-hexadecimal character in the first group".to_string(),
            format!("z{}", &A_UUID[1..]),
        ),
        (
            "a non-hexadecimal character in the last group".to_string(),
            format!("{}z", &A_UUID[..A_UUID.len() - 1]),
        ),
        (
            "the hyphenated length in characters that are no UUID".to_string(),
            "q".repeat(A_UUID.len()),
        ),
        ("a single character".to_string(), "q".to_string()),
        (
            "an event name where a UUID belongs".to_string(),
            "CreateTrail".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    for (case, value) in &rows {
        let reply = emulator.call(OPERATION, &lookup_on(EVENT_ID, value)).await;
        reply.expect_error(case, REFUSED_STATUS, REFUSED_CODE);
        assert_eq!(
            reply.message(),
            NOT_A_UUID,
            "case {case:?} (value {value:?}): expected this class's sentence, got {:?}",
            reply.message()
        );
        assert!(
            // Only for a value long enough that a coincidental substring of the sentence is not
            // what is being read: a one-character value can sit inside any sentence.
            value.trim().len() < 8 || !reply.message().contains(value.trim()),
            "case {case:?}: the sentence carries no part of the request, got {:?}",
            reply.message()
        );
    }
}

/// RULE: a value that IS a hyphenated UUID is accepted whatever bits it sets and whatever case
/// it is written in — the lookup is SERVED, and answers the events that carry it, which for a
/// UUID no record carries is an empty page.
///
/// The rows differ along what the rule generalises over: letter case, the version and variant
/// nibbles, and whether any record carries the value at all.
#[tokio::test]
async fn a_lookup_on_a_well_formed_event_id_is_served() {
    let rows: Vec<(&str, String)> = vec![
        ("the hyphenated form", A_UUID.to_string()),
        ("the hyphenated form upper-cased", A_UUID.to_uppercase()),
        (
            "the hyphenated form in mixed case",
            format!("{}{}", A_UUID[..18].to_uppercase(), &A_UUID[18..]),
        ),
        // Every bit zero and every bit one: a UUID outside the version and variant values a
        // version-4 draw sets is still a UUID.
        (
            "the nil UUID",
            "00000000-0000-0000-0000-000000000000".to_string(),
        ),
        (
            "the max UUID",
            "ffffffff-ffff-ffff-ffff-ffffffffffff".to_string(),
        ),
        (
            "a version-1 UUID",
            "2c9f1b40-9e3a-11ee-b9d1-0242ac120002".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    for (case, value) in &rows {
        let reply = emulator.call(OPERATION, &lookup_on(EVENT_ID, value)).await;
        let answered = reply.expect_ok(case).clone();
        let events = answered.get("Events").and_then(Value::as_array);
        assert!(
            events.is_some_and(Vec::is_empty),
            "case {case:?} (value {value:?}): expected a served, empty page, got {answered:?}"
        );
    }
}

/// RULE: the form is the EVENT ID key's own domain — every other key filters on the text its
/// field holds, so the same spellings are read as filters there and the lookup is served.
#[tokio::test]
async fn another_key_filters_on_a_value_that_is_no_uuid() {
    let emulator = Emulator::new();
    for key in ["EventName", "EventSource", "Username", "AccessKeyId"] {
        for (shape, value) in [
            ("the braced form", format!("{{{A_UUID}}}")),
            ("the URN form", format!("urn:uuid:{A_UUID}")),
            ("the unhyphenated form", unhyphenated()),
        ] {
            let case = format!("{shape} under {key:?}");
            let reply = emulator.call(OPERATION, &lookup_on(key, &value)).await;
            reply.expect_ok(&case);
        }
    }
}

/// RULE: the floor of the value is read before any key's domain, so a value of no characters
/// keeps the absent-value sentence under this key too — a client can tell an attribute whose
/// value is MISSING from one whose value is the wrong shape.
#[tokio::test]
async fn an_absent_event_id_keeps_the_absent_value_sentence() {
    let emulator = Emulator::new();
    let reply = emulator.call(OPERATION, &lookup_on(EVENT_ID, "")).await;
    reply.expect_error("the empty value", REFUSED_STATUS, REFUSED_CODE);
    assert_eq!(
        reply.message(),
        UNREADABLE_VALUE,
        "the empty value: expected the absent-value sentence, got {:?}",
        reply.message()
    );
}

/// RULE: a well-formed value selects exactly the events that carry it, compared EXACTLY — so
/// the event id a record was given resolves to that one record, and an upper-cased spelling of
/// the same id resolves to none while still being accepted.
#[tokio::test]
async fn an_event_id_selects_its_own_record_and_nothing_else() {
    let emulator = Emulator::new();
    let at = whole_second_ago();
    let event_id = emulator
        .management_event_log()
        .lock()
        .record(served("CallUnderTest"), at);

    // Bounded to the instant the record was written: every lookup is itself a served call and
    // so is itself recorded, so an unbounded window would also hold this suite's own lookups.
    let window = |body: Value| {
        let mut body = body;
        body["EndTime"] = json!(epoch_seconds(at + Duration::from_secs(1)));
        body
    };

    for (case, value, expected) in [
        ("the record's own event id", event_id.clone(), 1_usize),
        ("that id upper-cased", event_id.to_uppercase(), 0),
        (
            "a well-formed id no record carries",
            "00000000-0000-4000-8000-000000000000".to_string(),
            0,
        ),
    ] {
        let reply = emulator
            .call(OPERATION, &window(lookup_on(EVENT_ID, &value)))
            .await;
        let answered = reply.expect_ok(case).clone();
        let events = answered
            .get("Events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            events.len(),
            expected,
            "case {case:?} (value {value:?}): expected {expected} events, got {answered:?}"
        );
        if expected == 1 {
            assert_eq!(
                events[0].get("EventId").and_then(Value::as_str),
                Some(event_id.as_str()),
                "case {case:?}: expected the record named by that id, got {answered:?}"
            );
        }
    }
}

/// A served call as a recorder reports one, which is what the log holds a record of.
fn served(event_name: &str) -> ServedApiCall {
    ServedApiCall {
        event_name: event_name.to_string(),
        event_source: "cloudtrail.amazonaws.com".to_string(),
        aws_region: HOME_REGION.to_string(),
        read_only: false,
        access_key_id: Some("AKIDEMULATOR".to_string()),
        user_name: Some("emulator".to_string()),
        principal_type: PRINCIPAL_TYPE_IAM_USER.to_string(),
        principal_id: None,
        identity_provider: None,
        invoked_by: None,
        session: None,
        account_id: engine::emulator_account_id().to_string(),
        user_agent: None,
        transport: None,
        resources: Vec::new(),
        request_parameters: json!({}),
        response_elements: None,
        additional_event_data: None,
        error_code: None,
        error_message: None,
    }
}

/// A whole-second instant an hour ago, so the record's time survives the wire (epoch seconds)
/// exactly and the window bound above is compared without rounding.
fn whole_second_ago() -> SystemTime {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch");
    UNIX_EPOCH + Duration::from_secs(now.as_secs() - 3_600)
}

/// `at` as the epoch seconds the wire carries a `Date` as.
fn epoch_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .expect("the instant is after the epoch")
        .as_secs() as i64
}
