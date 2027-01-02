// SPDX-License-Identifier: CC0-1.0

//! The EXPIRY CHOICE a `CreateKey` request has to make, end to end over the wire.
//!
//! RULE: `CreateKeyRequest`'s two expiry members are alternatives — "One of `NoExpiry` or
//! `ExpireTime` must be set"
//! (`smithy_query(query="doc",shape="CreateKeyRequest",member="ExpireTime")`, and the same
//! sentence on `NoExpiry`) — so a request that states NEITHER is refused 400
//! `ValidationException` as input that is missing, one that asks for no expiry while naming
//! an instant is refused as a member whose value is invalid, and an instant that has already
//! passed is refused the same way; each refusal carries the reason naming its class and a
//! `fieldList` entry naming the member and repeating the sentence, and writes NOTHING, so the
//! name it asked for still resolves to no key.
//!
//! Every call goes through the shared harness (`crate::harness`), so each one is a separate
//! HTTP request against one shared engine: a key a refused create had left behind would be
//! found by the read that follows it.
//!
//! The tables span what the rule generalises over: which of the two members the request
//! states and with what value, how far the named instant is from the instant of the call
//! (a day, a year and the earliest instant the wire's form can spell), what else the request
//! carries beside the expiry (a description, tags, broader restrictions), and — for the
//! accepted rows — each way a request can make the choice the service admits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refused, call, emulator, millis_of, wire_time, Answer, ACCOUNT, REGION};

/// Where the API keys of an account are bound (`CreateKey`'s own `@http` URI).
const KEYS_PATH: &str = "/metadata/v0/keys";

/// The refusal class every row below is answered with: `ValidationException`, `@httpError`
/// 400 (`smithy_query(query="operation",operation="CreateKey")`).
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The two `ValidationExceptionReason` members a refusal of these members names, from the
/// model's own enum: input that is present and invalid, and input the request never carried.
const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";
const MISSING: &str = "Missing";

/// The member the sentence of each of these refusals is stated about, as the model spells it.
const EXPIRE_TIME: &str = "ExpireTime";

/// The three sentences this service states about the expiry pair.
const NO_CHOICE_MADE: &str =
    "At least one of the following fields must be set: 'ExpireTime', 'NoExpiry'.";
const BOTH_STATED: &str = "'ExpireTime' must not be set when 'NoExpiry' has value true.";
const IN_THE_PAST: &str = "'ExpireTime' must not be in the past.";

/// The instant a key that never expires is reported at: the farthest instant the wire's ISO
/// 8601 `date-time` form can spell, which is what the REQUIRED `DescribeKeyResponse$ExpireTime`
/// answers for a key with none.
const NO_EXPIRY_INSTANT: &str = "9999-12-31T23:59:59Z";

/// The `Restrictions` a row states, one entry per allowed action and resource — the
/// `@required` member every create of a key carries.
fn restrictions(actions: &[&str], resources: &[&str]) -> Value {
    json!({
        "AllowActions": actions,
        "AllowResources": resources
            .iter()
            .map(|resource| format!("arn:aws:geo:{REGION}:{ACCOUNT}:{resource}"))
            .collect::<Vec<String>>(),
    })
}

/// The restrictions most rows carry: one map action on one map.
fn map_restrictions() -> Value {
    restrictions(&["geo:GetMap*"], &["map/ExampleMap"])
}

async fn create_key(router: &MultiServiceRouter, body: &Value) -> Answer {
    call(router, "POST", KEYS_PATH, Some(body.clone())).await
}

async fn describe_key(router: &MultiServiceRouter, name: &str) -> Answer {
    call(router, "GET", &format!("{KEYS_PATH}/{name}"), None).await
}

/// The `reason` and the `fieldList` of a refusal, as `(reason, [(name, message)])`.
fn reported_fields(answer: &Answer) -> (String, Vec<(String, String)>) {
    let body = answer.json();
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let entries = body
        .get("fieldList")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|entry| {
                    (
                        entry
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        entry
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (reason, entries)
}

/// One refused row: the create body it sends, and the refusal it must earn.
struct Refusal {
    case: &'static str,
    name: &'static str,
    /// The expiry members the request carries, beside the name and the restrictions.
    expiry: Value,
    /// What else the request carries, so the refusal is about the expiry pair rather than
    /// about the rest of the request.
    extra: Value,
    sentence: &'static str,
    reason: &'static str,
}

/// The refused table. The rows differ along which member is stated and with what value, how
/// far a named instant lies from the call, and what else the request carries.
fn refused() -> Vec<Refusal> {
    vec![
        Refusal {
            case: "neither expiry member stated",
            name: "no-choice.1",
            expiry: json!({}),
            extra: json!({}),
            sentence: NO_CHOICE_MADE,
            reason: MISSING,
        },
        Refusal {
            case: "neither expiry member stated, beside a description and tags",
            name: "no-choice.2",
            expiry: json!({}),
            extra: json!({ "Description": "a key nobody chose an expiry for",
                           "Tags": { "env": "staging" } }),
            sentence: NO_CHOICE_MADE,
            reason: MISSING,
        },
        Refusal {
            case: "NoExpiry true beside an instant still to come",
            name: "both-stated.1",
            expiry: json!({ "NoExpiry": true, "ExpireTime": wire_time("2031-01-02T03:04:05.678Z") }),
            extra: json!({}),
            sentence: BOTH_STATED,
            reason: FIELD_VALIDATION_FAILED,
        },
        Refusal {
            case: "NoExpiry true beside an instant that has passed",
            name: "both-stated.2",
            expiry: json!({ "NoExpiry": true, "ExpireTime": wire_time("2020-03-04T05:06:07.008Z") }),
            extra: json!({ "Description": "both at once" }),
            sentence: BOTH_STATED,
            reason: FIELD_VALIDATION_FAILED,
        },
        Refusal {
            case: "an instant a day before the call",
            name: "in-the-past.1",
            expiry: json!({ "ExpireTime": past_instant(ONE_DAY_MILLIS) }),
            extra: json!({}),
            sentence: IN_THE_PAST,
            reason: FIELD_VALIDATION_FAILED,
        },
        Refusal {
            case: "an instant a year before the call, beside NoExpiry stated false",
            name: "in-the-past.2",
            expiry: json!({ "NoExpiry": false, "ExpireTime": past_instant(365 * ONE_DAY_MILLIS) }),
            extra: json!({ "Tags": { "team": "maps" } }),
            sentence: IN_THE_PAST,
            reason: FIELD_VALIDATION_FAILED,
        },
        Refusal {
            case: "the earliest instant the wire's date-time form can spell",
            name: "in-the-past.3",
            expiry: json!({ "ExpireTime": wire_time("0001-01-01T00:00:00Z") }),
            extra: json!({}),
            sentence: IN_THE_PAST,
            reason: FIELD_VALIDATION_FAILED,
        },
    ]
}

/// A day, in the milliseconds this service's instants are carried in.
const ONE_DAY_MILLIS: i64 = 24 * 60 * 60 * 1_000;

/// The wire form of an instant `ago` milliseconds before now: a row about an expiry that has
/// already passed names one relative to the clock the call is made under, never a literal
/// date, so it stays in the past however long this suite lives.
fn past_instant(ago: i64) -> Value {
    let now = ::aws_smithy_types::DateTime::from(::std::time::SystemTime::now())
        .to_millis()
        .expect("the clock fits in epoch millis");
    let instant = ::aws_smithy_types::DateTime::from_millis(now - ago)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("the instant renders as ISO 8601");
    wire_time(&instant)
}

/// The body one refused row sends.
fn refused_body(row: &Refusal) -> Value {
    let mut body = json!({ "KeyName": row.name, "Restrictions": map_restrictions() });
    for source in [&row.expiry, &row.extra] {
        for (member, value) in source.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
    }
    body
}

/// RULE: a request that makes no expiry choice, one that contradicts itself about the choice,
/// and one naming an instant that has already passed are each refused 400 with this service's
/// own sentence, the reason naming the class of the failure and a `fieldList` entry naming the
/// member — and nothing is created, so the name still resolves to no key.
#[tokio::test]
async fn a_create_whose_expiry_pair_breaks_the_rule_is_refused_and_writes_nothing() {
    let router = emulator();
    for row in refused() {
        let case = row.case;
        let answer = create_key(&router, &refused_body(&row)).await;
        assert_refused(
            case,
            &answer,
            VALIDATION_STATUS,
            VALIDATION_EXCEPTION,
            row.sentence,
        );
        let (reason, entries) = reported_fields(&answer);
        assert_eq!(
            reason, row.reason,
            "case {case:?}: expected reason {:?}, got {reason:?}",
            row.reason
        );
        assert_eq!(
            entries,
            vec![(EXPIRE_TIME.to_string(), row.sentence.to_string())],
            "case {case:?}: expected one fieldList entry naming {EXPIRE_TIME} and repeating \
             the sentence, got {entries:?}"
        );

        // The refused create wrote nothing: the name it asked for resolves to no key.
        let read = describe_key(&router, row.name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: expected the refused name to hold no key, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.message(),
            format!("Api key not found: {}.", row.name),
            "case {case:?}: expected the not-found sentence, got {:?}",
            read.message()
        );
    }
}

/// RULE: every way a request CAN make the choice is served, and the key it creates carries the
/// expiry that choice names — an instant still to come, or none at all.
#[tokio::test]
async fn every_admitted_expiry_choice_is_served() {
    let router = emulator();
    // The rows are each form the rule admits: an instant to come (with and without the
    // explicit `NoExpiry` false beside it), `NoExpiry` true, and `NoExpiry` false alone,
    // which names no instant and so is a key that never stops.
    let rows: &[(&str, Value, &str)] = &[
        (
            "an instant still to come",
            json!({ "ExpireTime": wire_time("2031-01-02T03:04:05.678Z") }),
            "2031-01-02T03:04:05.678Z",
        ),
        (
            "an instant still to come beside NoExpiry stated false",
            json!({ "NoExpiry": false, "ExpireTime": wire_time("2032-05-06T07:08:09.010Z") }),
            "2032-05-06T07:08:09.010Z",
        ),
        (
            "NoExpiry stated true",
            json!({ "NoExpiry": true }),
            NO_EXPIRY_INSTANT,
        ),
        (
            "NoExpiry stated false beside no instant at all",
            json!({ "NoExpiry": false }),
            NO_EXPIRY_INSTANT,
        ),
    ];
    for (index, (case, expiry, expected)) in rows.iter().enumerate() {
        let name = format!("admitted-choice-{index}");
        let mut body = json!({
            "KeyName": &name,
            "Restrictions": restrictions(
                &["geo:GetMapTile", "geo:SearchPlaceIndexForText"],
                &["map/*", "place-index/ExampleIndex"],
            ),
        });
        for (member, value) in expiry.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
        let created = create_key(&router, &body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateKey must succeed, got {} {:?}",
            created.status, created.body
        );

        let read = describe_key(&router, &name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: DescribeKey must report the created key, got {} {:?}",
            read.status, read.body
        );
        let read = read.json();
        assert_eq!(
            millis_of(&read, "ExpireTime"),
            crate::harness::iso_millis(expected),
            "case {case:?}: expected the expiry {expected:?}, got {read}"
        );
    }
}
