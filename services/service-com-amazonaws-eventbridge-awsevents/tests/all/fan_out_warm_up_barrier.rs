// SPDX-License-Identifier: CC0-1.0

//! The WARM-UP BARRIER a fan-out subscriber opens with: one publication of two
//! values confirms the queue target of every rule of the bus, across the matcher
//! families a fan-out is partitioned by.
//!
//! The RULE asserted here: **a published event is delivered to the queue target of
//! every ENABLED rule of its bus whose `EventPattern` selects it, and to no other,
//! by the `PutEvents` request that accepted it — so one request carrying one value
//! inside and one value outside a complementary `prefix`/`anything-but` split
//! confirms all four matcher families at once, each with exactly the entries its own
//! predicate selects, and a second look at the same queue has nothing left to hand
//! over.**
//!
//! Why that is worth its own suite. A client that fans one bus out to several
//! consumers cannot read a later absence as a filter decision until it has
//! established that every consumer's target is live, and EventBridge gives it no
//! error to read instead — `PutEvents` answers `FailedEntryCount` 0 with an
//! `EventId` per entry whether or not a delivery was made. So a fan-out consumer
//! opens with exactly this barrier: publish the smallest set of values that between
//! them reach every rule, and wait until each queue has proved it received one. A
//! rule whose matcher silently selects nothing, or one whose deliveries are made
//! only on some later call, never lets that barrier close — and the barrier is a
//! stage no sibling suite drives: `tests/all/bulk_fan_out.rs` publishes a
//! thousand-event workload and reads the SETS the four rules received, which says
//! nothing about whether ONE two-entry publication already reaches all four, and
//! `tests/all/bulk_profile.rs` is about what one queue receives when a request hands
//! it more messages than one batched send carries.
//!
//! The rows span the matcher families the partition is built from — `prefix` on a
//! detail string, a `numeric` range on a detail number, a plain value list over
//! `detail-type`, and `anything-but` on that same detail string — and they differ in
//! WHICH of the two published values each selects: one row takes only the value
//! inside the split, one takes only the value outside it, and two take both. The
//! complementary pair is the point: no single entry can reach all four rules, so a
//! barrier that closes proves the fan-out is live for each consumer and not merely
//! for the one whose predicate the first entry happened to satisfy.
//!
//! Each look names a wait, as the recorded consumer's does
//! ("the duration (in seconds) for which the call waits for a message to arrive in
//! the queue before returning. If a message is available, the call returns sooner
//! than `WaitTimeSeconds`" — `ReceiveMessageRequest$WaitTimeSeconds`); nothing here
//! is asserted about how long an answer took.
//!
//! The harness is the crate's shared one (`tests/all/target_dispatch.rs`).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::target_dispatch::{
    emulator, events, given_queue_with_policy, sqs, Emulator, DETAIL_TYPE, REGION, SOURCE,
};

/// The two values one warm-up publication carries: the one INSIDE the
/// `prefix`/`anything-but` split and the one outside it. Between them they reach
/// every rule below, and neither reaches all of them on its own.
const INSIDE: &str = "t-000";
const OUTSIDE: &str = "t-001";

/// The number every warm-up entry carries, above the `numeric` rule's bound so both
/// entries are selected by it.
const WARM_UP_NUMBER: i64 = 999;

/// The bound the `numeric` rule compares against.
const NUMERIC_BOUND: i64 = 500;

/// The wait one look names, which is what a fan-out consumer's barrier poll names:
/// "valid values: 0 to 20" seconds (`ReceiveMessageRequest$WaitTimeSeconds`).
const WAIT: u32 = 2;

/// The policy a fan-out subscriber's queue carries: this service's principal allowed
/// `sqs:SendMessage` on that queue, scoped by `aws:SourceArn` under `ArnLike` to the
/// rules of `bus` — the form a subscriber of one bus is granted by.
fn granting_the_rules_of(bus: &str) -> impl Fn(&str) -> String + '_ {
    move |queue_arn: &str| {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "AllowEventBridge",
                "Effect": "Allow",
                "Principal": {
                    "Service": service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL
                },
                "Action": "sqs:SendMessage",
                "Resource": queue_arn,
                "Condition": {"ArnLike": {"aws:SourceArn": format!(
                    "arn:aws:events:{REGION}:{}:rule/{bus}/*",
                    engine::emulator_account_id()
                )}},
            }],
        })
        .to_string()
    }
}

/// An ENABLED rule called `rule` on `bus` carrying `pattern`, whose only target is
/// the queue `arn`.
async fn given_rule(emulator: &Emulator, bus: &str, rule: &str, pattern: &Value, arn: &str) {
    let (status, body) = events(
        emulator,
        "PutRule",
        &json!({
            "Name": rule,
            "EventBusName": bus,
            "EventPattern": pattern.to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {rule:?}: PutRule answered {status}, expected 200: {body}"
    );
    let (status, body) = events(
        emulator,
        "PutTargets",
        &json!({
            "Rule": rule,
            "EventBusName": bus,
            "Targets": [{ "Id": "q", "Arn": arn }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {rule:?}: PutTargets answered {status}, expected 200: {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {rule:?}: expected PutTargets to report no failed entry, got {body}"
    );
}

/// One look at the queue at `url` naming [`WAIT`]: the `detail.tenant` of every
/// message it was handed, each deleted as it is read.
async fn look(emulator: &Emulator, case: &str, url: &str) -> Vec<String> {
    let (status, body) = sqs(
        emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": WAIT,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status}, expected 200: {body}"
    );
    let messages = body["Messages"].as_array().cloned().unwrap_or_default();
    let mut seen = Vec::with_capacity(messages.len());
    for message in messages {
        let text = message["Body"].as_str().unwrap_or_default();
        let envelope: Value = serde_json::from_str(text).unwrap_or_else(|error| {
            panic!("case {case:?}: a delivered body is not JSON ({error}): {text}")
        });
        seen.push(
            envelope["detail"]["tenant"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a delivered envelope names no tenant: {envelope}")
                })
                .to_string(),
        );
        let receipt = message["ReceiptHandle"].as_str().unwrap_or_default();
        let (status, body) = sqs(
            emulator,
            "DeleteMessage",
            &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteMessage answered {status}, expected 200: {body}"
        );
    }
    seen
}

/// RULE: one publication of the two values a complementary split is built from
/// confirms the queue target of every matcher family, each carrying exactly the
/// entries its own pattern selects and nothing else.
#[tokio::test]
async fn a_two_value_publication_confirms_every_matcher_familys_queue() {
    let emulator = emulator();
    let bus = "warm-up-barrier-bus";
    let (status, body) = events(&emulator, "CreateEventBus", &json!({ "Name": bus })).await;
    assert_eq!(
        status, 200,
        "case \"the bus\": CreateEventBus answered {status}, expected 200: {body}"
    );

    // Each row: the rule, the pattern it selects events with, and which of the two
    // published values that pattern selects. Sources: the EventBridge event-pattern
    // reference for `prefix`, `numeric` and `anything-but`, and a member's plain
    // value list for `detail-type`.
    type Row = (&'static str, Value, &'static [&'static str]);
    let rows: [Row; 4] = [
        (
            "prefix",
            json!({"source": [SOURCE], "detail": {"tenant": [{"prefix": INSIDE}]}}),
            &[INSIDE],
        ),
        (
            "numeric",
            json!({"source": [SOURCE], "detail": {"n": [{"numeric": [">=", NUMERIC_BOUND]}]}}),
            &[INSIDE, OUTSIDE],
        ),
        (
            "detail-type",
            json!({"source": [SOURCE], "detail-type": [DETAIL_TYPE]}),
            &[INSIDE, OUTSIDE],
        ),
        (
            "anything-but",
            json!({"source": [SOURCE], "detail": {"tenant": [{"anything-but": [INSIDE]}]}}),
            &[OUTSIDE],
        ),
    ];

    let granting = granting_the_rules_of(bus);
    let mut subscribers: Vec<(&str, String, &[&str])> = Vec::new();
    for (rule, pattern, selects) in &rows {
        let (url, arn) =
            given_queue_with_policy(&emulator, &format!("barrier-{rule}"), Some(&granting)).await;
        given_rule(&emulator, bus, rule, pattern, &arn).await;
        subscribers.push((rule, url, selects));
    }

    // ONE publication carrying the two values: the request answers an `EventId` per
    // entry and reports no failure, which is all a publisher can read off it.
    let entries: Vec<Value> = [INSIDE, OUTSIDE]
        .into_iter()
        .map(|tenant| {
            json!({
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "EventBusName": bus,
                "Detail": json!({ "tenant": tenant, "n": WARM_UP_NUMBER }).to_string(),
            })
        })
        .collect();
    let (status, body) = events(
        &emulator,
        "PutEvents",
        &json!({ "Entries": entries.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the warm-up publication\": PutEvents answered {status}, expected 200: {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case \"the warm-up publication\": expected no failed entry, got {body}"
    );
    let accepted = body["Entries"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        accepted.len(),
        entries.len(),
        "case \"the warm-up publication\": expected one answered entry per published entry, \
         got {body}"
    );
    let minted: BTreeSet<String> = accepted
        .iter()
        .filter_map(|entry| entry["EventId"].as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    assert_eq!(
        minted.len(),
        entries.len(),
        "case \"the warm-up publication\": expected a distinct non-empty EventId per accepted \
         entry, got {body}"
    );

    // What each subscriber's queue was handed, read off the queue itself.
    let mut received: Vec<(&str, BTreeSet<String>)> = Vec::new();
    for (rule, url, selects) in &subscribers {
        let expected: BTreeSet<String> = selects.iter().map(|value| (*value).to_string()).collect();
        let handed = look(&emulator, rule, url).await;
        let got: BTreeSet<String> = handed.iter().cloned().collect();
        assert_eq!(
            got, expected,
            "case {rule:?}: expected the look to be handed exactly the warm-up entries this \
             pattern selects ({expected:?}), got {got:?}"
        );
        // The barrier itself: every one of the four has now proved it is live, which
        // no single entry of the publication could have done for all of them.
        assert!(
            !got.is_empty(),
            "case {rule:?}: expected this rule's queue to confirm the warm-up publication \
             with at least one message, got {handed:?}"
        );
        // And the deliveries were made by the request that accepted the entries, so a
        // second look has nothing left: a drain after a barrier converges.
        let again = look(&emulator, rule, url).await;
        assert!(
            again.is_empty(),
            "case {rule:?}: expected nothing left on this rule's queue after its warm-up \
             entries were drained, got {again:?}"
        );
        received.push((rule, got));
    }

    // The complementary pair, read off what the queues RECEIVED: between them the
    // `prefix` and `anything-but` queues were handed exactly what the
    // match-everything queue was handed, and they share nothing — which is why a
    // barrier over this publication needs both values.
    let drained = |name: &str| -> BTreeSet<String> {
        received
            .iter()
            .find(|(rule, _)| *rule == name)
            .map(|(_, got)| got.clone())
            .unwrap_or_else(|| panic!("case {name:?}: the suite drained a queue for this rule"))
    };
    let (prefix, anything_but, everything) = (
        drained("prefix"),
        drained("anything-but"),
        drained("detail-type"),
    );
    assert!(
        prefix.is_disjoint(&anything_but),
        "case \"the complementary pair\": expected the two queues to share no event, they \
         share {:?}",
        prefix.intersection(&anything_but).collect::<Vec<_>>()
    );
    let together: BTreeSet<String> = prefix.union(&anything_but).cloned().collect();
    assert_eq!(
        together, everything,
        "case \"the complementary pair\": expected the two queues together to have been handed \
         exactly what the match-everything queue was handed ({everything:?}), got {together:?}"
    );
}
