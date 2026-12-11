// SPDX-License-Identifier: CC0-1.0

//! WHICH text a Kinesis data stream target's `PartitionKeyPath` is read against,
//! observed end to end over the wire through the real `MultiServiceRouter` with
//! Kinesis mounted beside EventBridge on one engine — the records a shard serves,
//! read through `GetShardIterator` and `GetRecords`.
//!
//! The RULE asserted here: `KinesisParameters$PartitionKeyPath` is "the JSON path
//! to be extracted from the event and used as the partition key", so the key is
//! read off the EVENT as published, while `Input`, `InputPath` and
//! `InputTransformer` each decide what the record CARRIES — "valid JSON text passed
//! to the target. In this case, nothing from the event itself is passed to the
//! target" (`Target$Input`), "the value of the JSONPath that is used for extracting
//! part of the matched event when passing it to the target" (`Target$InputPath`),
//! "settings to enable you to provide custom input to a target based on certain
//! event data" (`Target$InputTransformer`). The two are independent: a target that
//! reshapes what it is handed still keys each record on its own event's value,
//! which is what a client that "can control the shard to which the event goes"
//! configured.
//!
//! The table spans the class rather than the one recorded case: its rows differ
//! along the input form the target carries — none (the whole envelope), a constant
//! `Input` that keeps nothing of the event, an `InputPath` selecting part of it, and
//! an `InputTransformer` rendering a template of its own — each carrying the SAME
//! `PartitionKeyPath`, which names a member no reshaped payload carries. Every row
//! is exercised against TWO events whose selected value differs, so a key read off
//! the delivered text, resolved once per target, or taken from one event for all of
//! them cannot pass.
//!
//! The harness (the router with EventBridge, Kinesis, SQS, IAM and CloudWatch on
//! one engine, and the rule/queue/role/stream fixtures) is the one `target_dispatch`
//! owns. `kinesis_target_delivery` owns what each path form selects;
//! `kinesis_partition_key_path_form` owns which paths this operation stores at all.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::target_dispatch::{
    drain, emulator, given_queue, given_role, given_rule, given_stream, publish_details,
    read_shards_until, shard_map, DETAIL_TYPE, SOURCE,
};

/// The stream every target names, the rule they sit on, and how many shards the
/// records are spread over — more than one, because the partition key is what
/// chooses among them.
const STREAM_NAME: &str = "keyed-by-the-event";
const RULE_NAME: &str = "reshaping-targets";
const SHARD_COUNT: i64 = 2;

/// The action a Kinesis data stream target's invocation performs, and so the one
/// the target's role has to be allowed to make.
const TARGET_ACTION: &str = "kinesis:PutRecord";

/// The member of the detail the targets key their records on, named by the path
/// every row carries.
const KEY_PATH: &str = "$.detail.shard_key";

/// The two events, differing in BOTH the member the key is read from and the member
/// the reshaping payloads carry.
const EVENTS: [(&str, &str); 2] = [("key-alpha", "tenant-alpha"), ("key-omega", "tenant-omega")];

/// The `Detail` one event carries.
fn detail(shard_key: &str, tenant: &str) -> Value {
    json!({ "shard_key": shard_key, "tenant": tenant })
}

/// One row: the target's `Id`, the input form it carries beside the shared
/// `PartitionKeyPath`, and the text its record is expected to carry for an event of
/// the given id, shard key and tenant.
struct Row {
    case: &'static str,
    id: &'static str,
    /// The `Target` members that decide what the target is handed — none for the
    /// row that takes the whole envelope.
    input_form: fn() -> Value,
    data: fn(&str, &str, &str) -> Value,
    /// How much of the record's data [`Row::data`] states.
    payload: Payload,
}

/// How much of a record's data a row states.
enum Payload {
    /// EXACTLY the document the row names: a target whose own input form decides the
    /// whole payload keeps nothing else of the event.
    Whole,
    /// The members of the EVENT ENVELOPE a publication decides, which the data has
    /// to carry — the envelope also carries the members EventBridge fills itself
    /// (its `version`, `account`, `region`, `resources` and the event's own instant),
    /// which are other tables' subject.
    Members,
}

/// The constant one row is handed, which keeps nothing of the event at all.
const CONSTANT_INPUT: &str = r#"{"fixed":"payload"}"#;

/// The rows, spanning the input forms a target decides its payload with.
const ROWS: [Row; 4] = [
    Row {
        case: "no input form at all",
        id: "whole",
        input_form: || json!({}),
        // The whole event envelope, of which these are the members the publication
        // decided.
        data: |event_id, shard_key, tenant| {
            json!({
                "id": event_id,
                "source": SOURCE,
                "detail-type": DETAIL_TYPE,
                "detail": detail(shard_key, tenant),
            })
        },
        payload: Payload::Members,
    },
    Row {
        case: "a constant Input that keeps nothing of the event",
        id: "constant",
        input_form: || json!({ "Input": CONSTANT_INPUT }),
        data: |_event_id, _shard_key, _tenant| json!({ "fixed": "payload" }),
        payload: Payload::Whole,
    },
    Row {
        case: "an InputPath selecting part of the event",
        id: "selected",
        input_form: || json!({ "InputPath": "$.detail" }),
        data: |_event_id, shard_key, tenant| detail(shard_key, tenant),
        payload: Payload::Whole,
    },
    Row {
        case: "an InputTransformer rendering a template of its own",
        id: "rendered",
        input_form: || {
            json!({
                "InputTransformer": {
                    "InputPathsMap": { "tenant": "$.detail.tenant" },
                    "InputTemplate": r#"{"tenant": <tenant>}"#,
                },
            })
        },
        data: |_event_id, _shard_key, tenant| json!({ "tenant": tenant }),
        payload: Payload::Whole,
    },
];

/// The partition key a record of the event keyed on `shard_key` is written under:
/// the JSON text of the value the path selects, which for a string is the quoted
/// string.
fn expected_key(shard_key: &str) -> String {
    Value::String(shard_key.to_string()).to_string()
}

/// Whether `data` is the payload `expected` states, to the extent `payload` says:
/// the whole document, or the members of it a publication decided.
fn carries(data: &Value, expected: &Value, payload: &Payload) -> bool {
    match payload {
        Payload::Whole => data == expected,
        Payload::Members => expected.as_object().is_some_and(|members| {
            members
                .iter()
                .all(|(member, value)| data.get(member) == Some(value))
        }),
    }
}

/// Every reshaping Kinesis target's record is keyed on the value its path selects
/// out of its OWN event, while the record's data is what the target's input form
/// says — over a table of input forms and a pair of events.
#[tokio::test]
async fn a_stream_targets_partition_key_is_read_off_the_event_it_reshapes() {
    let emulator = emulator();
    let case = "keys read off the published event";

    let stream_arn = given_stream(&emulator, case, STREAM_NAME, SHARD_COUNT).await;
    let (dead_letter_url, dead_letter_arn) = given_queue(&emulator, "stream-dead-letters").await;
    let role_arn = given_role(
        &emulator,
        "stream-writer",
        SERVICE_PRINCIPAL,
        Some(TARGET_ACTION),
    )
    .await;

    let targets: Vec<Value> = ROWS
        .iter()
        .map(|row| {
            let mut target = json!({
                "Id": row.id,
                "Arn": stream_arn,
                "RoleArn": role_arn,
                "KinesisParameters": { "PartitionKeyPath": KEY_PATH },
                "DeadLetterConfig": { "Arn": dead_letter_arn },
            });
            if let Some(members) = (row.input_form)().as_object() {
                for (member, value) in members {
                    target[member.as_str()] = value.clone();
                }
            }
            target
        })
        .collect();
    given_rule(&emulator, RULE_NAME, Value::Array(targets)).await;

    let details: Vec<String> = EVENTS
        .iter()
        .map(|(shard_key, tenant)| detail(shard_key, tenant).to_string())
        .collect();
    let event_ids = publish_details(&emulator, &details).await;
    assert_eq!(
        event_ids.len(),
        EVENTS.len(),
        "case {case}: expected one EventId per published entry, got {event_ids:?}"
    );

    let shards = shard_map(&emulator, case, STREAM_NAME, SHARD_COUNT).await;
    let want = ROWS.len() * EVENTS.len();
    let held = read_shards_until(&emulator, case, STREAM_NAME, &shards, want).await;
    // Every record, with its data read back as the document it is: the comparison
    // is between JSON VALUES, so a member order is not part of the assertion.
    let records: Vec<(String, Value)> = held
        .iter()
        .map(|record| {
            let parsed: Value = serde_json::from_str(&record.data).unwrap_or_else(|error| {
                panic!("case {case}: a record's data is not JSON ({error}): {record:?}")
            });
            (record.key.clone(), parsed)
        })
        .collect();

    for ((shard_key, tenant), event_id) in EVENTS.iter().zip(&event_ids) {
        let key = expected_key(shard_key);
        for row in &ROWS {
            let expected = (row.data)(event_id, shard_key, tenant);
            let written = records
                .iter()
                .filter(|(written_key, data)| {
                    *written_key == key && carries(data, &expected, &row.payload)
                })
                .count();
            assert_eq!(
                written, 1,
                "case {:?} ({shard_key}): expected exactly one record keyed {key:?} carrying \
                 {expected}, got {written} of them and {records:?} in all",
                row.case
            );
        }
    }
    assert_eq!(
        held.len(),
        want,
        "case {case}: expected one record per target per event and no others, got {held:?}"
    );

    let dead_letters = drain(&emulator, &dead_letter_url).await;
    assert!(
        dead_letters.is_empty(),
        "case {case}: a delivery that succeeded dead-letters nothing, got {dead_letters:?}"
    );
}
