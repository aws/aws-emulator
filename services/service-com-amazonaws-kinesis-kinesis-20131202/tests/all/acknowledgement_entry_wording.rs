// SPDX-License-Identifier: CC0-1.0

//! What the two Kinesis queue ACKNOWLEDGEMENT batches report for a receipt handle the queue they
//! address holds no record under, end to end over the wire.
//!
//! RULE: `AcknowledgeQueueRecords` and `AcknowledgeDeadLetterQueueRecords` answer HTTP 200 and
//! report such a handle as an entry of `Failed` — never as a refusal of the request — carrying the
//! handle the entry supplied, the one `ErrorCode` of the four its member documents that is about the
//! value the entry held (`InvalidArgumentException`), and the sentence the FORM of that value earns
//! it: a value written as one of the opaque tokens a receive hands a handle out as is quoted back as
//! not a valid receipt handle, and any other value earns the fixed invalid-input sentence — the same
//! two templates on both acknowledgements, whoever issued the value
//! ([`crate::queue_absence_wording::entry_message_on`]).
//!
//! The rows span what the rule generalises over: a handle a SIBLING queue of the same data stream
//! genuinely issued, a value written in the token alphabet that no receive handed out, a value
//! carrying characters no encoded token does, a token of the very form a receive mints, one
//! character, and a value at the longest the member admits — each over both acknowledgement
//! operations, alone in a batch and beside an entry the queue can act on.
//!
//! The OTHER sentence an acknowledgement states is NOT this one and stays as it is: a handle whose
//! record the other operation of the pair addresses names the receive that serves that path, which
//! `kinesis_queue_record_delivery` pins.
//!
//! RULE, about what such a batch DID: every entry is decided on its own, so the entries the queue can
//! act on take effect whatever the refused ones beside them report — the records they acknowledged
//! are consumed and no later receive delivers them, while a record the batch did not name stays in
//! the queue and comes back once its delivery is over. A refused entry neither rolls the
//! acknowledgement back nor holds it up.
//!
//! Every case drives the real `awsJson1_1` request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the status, the code
//! and the message asserted here are the ones a client sees.

use std::cell::RefCell;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::RegionalName;

// The sentence an entry earns from its operation for a value the addressed queue holds no record
// under: the tree's one test oracle for this surface, imported under the name the cases below read
// it by. The live-path acknowledgement selects on the FORM of the value and on nothing else, and the
// dead-letter acknowledgement states one fixed sentence for the class; one copy, so this suite and
// the five others that read it cannot disagree about what a value earns.
use crate::queue_absence_wording::entry_message_on as unresolvable_handle_message;
use crate::stream_tags::{active_streams_in, poll_until, poll_until_active, Emulator, REGION};

/// The `ErrorCode` an acknowledgement entry carries for a fault about the value it held: "One of
/// ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or
/// InternalFailureException" (`AcknowledgeQueueRecordsErrorEntry$ErrorCode`), and the one of them
/// that is about that value — the queue the request named WAS found.
const ENTRY_INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The `@length` maximum of `ReceiptHandle` (`smithy_query(query="shape",shape="ReceiptHandle")` ->
/// len 1..1024), which is the longest value an entry may carry at all.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// The two acknowledgement operations, which address the queue's own records and its dead-letter
/// records respectively — both of them report an entry they cannot act on by the one rule above.
const ACKNOWLEDGEMENTS: [&str; 2] = [
    "AcknowledgeQueueRecords",
    "AcknowledgeDeadLetterQueueRecords",
];

/// How long a receive that expects records waits for one: generous, because the call returns as soon
/// as a record is visible ("If a record becomes visible sooner, the call returns sooner",
/// `ReceiveQueueRecords`), so this bounds nothing a passing case waits out.
const WAIT_FOR_RECORDS: i64 = 10;

/// The visibility timeout the receives below ask for, long enough that no record one serves becomes
/// visible again while the case runs.
const IN_FLIGHT_FOR: i64 = 120;

/// One data stream in the on-demand capacity mode queues are supported on ("Queues are supported
/// only on data streams in on-demand capacity mode", `CreateQueue`), waited for until the service
/// reports it `ACTIVE`; answers its `StreamARN`.
async fn on_demand_stream(emulator: &Emulator, case: &str, name: &str) -> String {
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({
                "StreamName": name,
                "StreamModeDetails": { "StreamMode": "ON_DEMAND" },
            }),
        )
        .await;
    poll_until_active(emulator, case, name).await;
    crate::stream_tags::stream_arn(REGION, name)
}

/// One queue on `stream_arn`, created over the wire and made `ACTIVE` in the STORE rather than
/// waited for: the instant its create armed the transition for is brought forward, which is what the
/// clock does for it on its own, so a case never waits that span out. Answers its `QueueARN`.
async fn active_queue(emulator: &Emulator, case: &str, name: &str, stream_arn: &str) -> String {
    let created = emulator
        .ok(
            case,
            "CreateQueue",
            &json!({
                "QueueName": name,
                "StreamConfigurationList": [{
                    "StreamARN": stream_arn,
                    "StartingPosition": { "Type": "TRIM_HORIZON" },
                }],
                "QueueAttributes": {
                    "VisibilityTimeoutSeconds": IN_FLIGHT_FOR,
                    "DeadLetterConfiguration": {
                        "TargetType": "BUILT_IN",
                        "MaxReceiveCount": 5,
                    },
                },
            }),
        )
        .await;
    let arn = created["QueueDescription"]["QueueARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create reports the queue's ARN, got {created}"))
        .to_string();
    {
        let store = emulator.store();
        let mut held = store.lock();
        let queue = held
            .queues
            .get_mut(&RegionalName::new(REGION, name))
            .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
        queue.active_at = SystemTime::now();
    }
    arn
}

/// Write one record to `stream_arn` under `partition_key`.
async fn put(emulator: &Emulator, case: &str, stream_arn: &str, partition_key: &str) {
    emulator
        .ok(
            case,
            "PutRecord",
            &json!({
                "StreamARN": stream_arn,
                "PartitionKey": partition_key,
                "Data": aws_smithy_types::base64::encode(partition_key),
            }),
        )
        .await;
}

/// Receive from `queue_arn` until it has served `how_many` records, answering them as the receive
/// reported them.
///
/// A receive "returns the records that are visible at the moment it is served", so the case looks
/// AGAIN until the records are in hand rather than waiting a span out; each delivery holds what it
/// served for [`IN_FLIGHT_FOR`], so the handles collected over several looks are all current.
async fn delivered_records(
    emulator: &Emulator,
    case: &str,
    queue_arn: &str,
    how_many: usize,
) -> Vec<Value> {
    let held: RefCell<Vec<Value>> = RefCell::new(Vec::new());
    poll_until(case, "the records delivered out of the queue", || async {
        let served = emulator
            .ok(
                case,
                "ReceiveQueueRecords",
                &json!({
                    "QueueARN": queue_arn,
                    "Limit": how_many,
                    "WaitTimeSeconds": WAIT_FOR_RECORDS,
                    "VisibilityTimeoutSeconds": IN_FLIGHT_FOR,
                }),
            )
            .await;
        if let Some(records) = served["QueueRecords"].as_array() {
            held.borrow_mut().extend(records.iter().cloned());
        }
        held.borrow().len() >= how_many
    })
    .await;
    held.into_inner()
}

/// The receipt handle a served record's current delivery was issued under.
fn handle_of(case: &str, record: &Value) -> String {
    record["ReceiptHandle"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a served record carries its ReceiptHandle, got {record}"))
        .to_string()
}

/// Receive from `queue_arn` until it has served a record, answering the handle that delivery was
/// issued under.
async fn one_live_handle(emulator: &Emulator, case: &str, queue_arn: &str) -> String {
    let served = delivered_records(emulator, case, queue_arn, 1).await;
    handle_of(case, &served[0])
}

/// The receipt handles a reported `Successful` list carries, in the order it reports them.
fn successful_handles(case: &str, response: &Value) -> Vec<String> {
    response["Successful"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a batch answers a Successful list, got {response}"))
        .iter()
        .map(|entry| {
            entry["ReceiptHandle"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The reported `Failed` list, each entry as the three facts it reports: the handle it echoes, the
/// code it carries and the sentence beside it.
fn failed_entries(case: &str, response: &Value) -> Vec<(String, String, String)> {
    response["Failed"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a batch answers a Failed list, got {response}"))
        .iter()
        .map(|entry| {
            (
                entry["ReceiptHandle"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                entry["ErrorCode"].as_str().unwrap_or_default().to_string(),
                entry["ErrorMessage"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: both acknowledgement batches report EVERY receipt handle the addressed queue holds no
/// record under in the sentence their own operation states for that fault, with the handle echoed in
/// the entry's own member.
#[tokio::test]
async fn an_acknowledgement_words_an_unresolvable_handle_as_the_record_surface_does() {
    let emulator = Emulator::new();
    let case = "an unresolvable handle";
    let stream_arn = on_demand_stream(&emulator, case, "acknowledgement-wording").await;
    // Two queues on ONE stream: a handle is issued per delivery out of the queue that delivered, so
    // a handle the issuer genuinely minted names no record of its sibling.
    let issuer = active_queue(&emulator, case, "ack-issuer", &stream_arn).await;
    let sibling = active_queue(&emulator, case, "ack-sibling", &stream_arn).await;
    put(&emulator, case, &stream_arn, "delivered").await;
    let issued = one_live_handle(&emulator, case, &issuer).await;

    // (the row, the value the entry carries). The rows span how a value can be written and where it
    // came from: a handle another queue of the same stream really issued, a complete encoded token
    // the service never minted, an unterminated group of the same alphabet, words carrying
    // characters no encoded token does, a token of the very form a receive mints, one character of
    // either form, and a value at the longest the member admits.
    let minted_form = aws_smithy_types::base64::encode("f".repeat(64));
    let longest = "A".repeat(MAX_RECEIPT_HANDLE_LENGTH);
    let rows: Vec<(&str, String)> = vec![
        ("a handle the sibling queue issued", issued.clone()),
        (
            "an encoded token no receive handed out",
            "Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=".to_string(),
        ),
        (
            "an unterminated group of the same alphabet",
            "Zm9yZ2VkLW9uZQ".to_string(),
        ),
        (
            "a word no receive ever handed out",
            "handle-this-queue-never-issued".to_string(),
        ),
        ("a value carrying a space", "not a receipt handle".to_string()),
        (
            "a token of the form a receive hands out",
            minted_form.clone(),
        ),
        // A value at the member's minimum length, in each form.
        ("one character of the alphabet", "a".to_string()),
        ("one character outside it", "~".to_string()),
        (
            "a value at the longest the member admits",
            longest.clone(),
        ),
    ];
    for (row, handle) in rows {
        for operation in ACKNOWLEDGEMENTS {
            let case = format!("{case} / {row} / {operation}");
            // The one sentence that value earns from this operation.
            let expected = unresolvable_handle_message(operation, &handle);
            let answered = emulator
                .ok(
                    &case,
                    operation,
                    &json!({
                        "QueueARN": &sibling,
                        "Entries": [{ "ReceiptHandle": &handle }],
                    }),
                )
                .await;
            assert_eq!(
                successful_handles(&case, &answered),
                Vec::<String>::new(),
                "case {case:?}: expected nothing acknowledged, got {answered}"
            );
            assert_eq!(
                failed_entries(&case, &answered),
                vec![(
                    handle.clone(),
                    ENTRY_INVALID_ARGUMENT.to_string(),
                    expected.clone(),
                )],
                "case {case:?}: expected the entry reported as {expected:?}, got {answered}"
            );
        }
    }
}

/// RULE, the same one read over a MIXED batch: an entry the queue can act on is still served while
/// the unresolvable ones beside it are each reported in the sentence its own value earns, so the
/// report belongs to
/// the entry and not to the batch it travelled in.
#[tokio::test]
async fn an_unresolvable_entry_is_reported_beside_the_live_entries_a_batch_serves() {
    let emulator = Emulator::new();
    let case = "a mixed acknowledgement batch";
    let stream_arn = on_demand_stream(&emulator, case, "acknowledgement-mixed").await;
    let queue_arn = active_queue(&emulator, case, "ack-mixed", &stream_arn).await;
    put(&emulator, case, &stream_arn, "acknowledged").await;
    let live = one_live_handle(&emulator, case, &queue_arn).await;

    // One forged value of each FORM a value can take, beside each other in one batch of this LIVE
    // path: a token of the alphabet a handle is handed out in, quoted back, and a value that is no
    // such token, which earns the fixed invalid-input sentence.
    let forged = [
        (
            "Zm9yZ2VkLXR3bw==".to_string(),
            unresolvable_handle_message("AcknowledgeQueueRecords", "Zm9yZ2VkLXR3bw=="),
        ),
        (
            "forged-by-the-caller".to_string(),
            unresolvable_handle_message("AcknowledgeQueueRecords", "forged-by-the-caller"),
        ),
    ];
    let answered = emulator
        .ok(
            case,
            "AcknowledgeQueueRecords",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [
                    { "ReceiptHandle": &forged[0].0 },
                    { "ReceiptHandle": &live },
                    { "ReceiptHandle": &forged[1].0 },
                ],
            }),
        )
        .await;
    assert_eq!(
        successful_handles(case, &answered),
        vec![live.clone()],
        "case {case:?}: expected the live handle acknowledged, got {answered}"
    );
    assert_eq!(
        failed_entries(case, &answered),
        forged
            .iter()
            .map(|(handle, expected)| (
                handle.clone(),
                ENTRY_INVALID_ARGUMENT.to_string(),
                expected.clone(),
            ))
            .collect::<Vec<_>>(),
        "case {case:?}: expected each forged entry in the sentence its own value earns, got \
         {answered}"
    );
}

/// What one entry of a batch a case lays out carries.
#[derive(Clone, Copy)]
enum BatchEntry {
    /// The handle the delivery of the record the case acknowledges was issued under.
    Live,
    /// A value the addressed queue holds no record under, with how it is written — which the rule
    /// says selects nothing.
    Unresolvable(&'static str),
}

/// The partition key of the record a case acknowledges.
const ACKNOWLEDGED: &str = "acknowledged";

/// The partition key of the record a case leaves in the queue beside it.
const LEFT_ALONE: &str = "left-alone";

/// Make the visibility timeout of every record the queue `name` is still tracking fall due AT ONCE,
/// which is what the clock does for it on its own once the span its delivery granted has passed — so
/// a case can read what the queue delivers NEXT without waiting that span out or depending on the
/// host's speed.
fn end_every_flight(emulator: &Emulator, case: &str, name: &str) {
    let store = emulator.store();
    let mut held = store.lock();
    let queue = held
        .queues
        .get_mut(&RegionalName::new(REGION, name))
        .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
    let now = SystemTime::now();
    for record in &mut queue.tracked {
        record.visible_at = now;
    }
}

/// The record a receive served under `partition_key`.
fn record_under<'a>(case: &str, served: &'a [Value], partition_key: &str) -> &'a Value {
    served
        .iter()
        .find(|record| record["PartitionKey"].as_str() == Some(partition_key))
        .unwrap_or_else(|| panic!("case {case}: expected the record {partition_key}, got {served:?}"))
}

/// RULE: an acknowledgement batch decides every entry ON ITS OWN, so the entries the addressed queue
/// CAN act on take effect whatever the unresolvable ones beside them report — the record an entry
/// acknowledged is consumed ("After a record is acknowledged, the queue does not deliver it again",
/// `AcknowledgeQueueRecords`), so no later receive delivers it, while a record the batch did not name
/// is left in the queue and comes back once its delivery is over, under a fresh handle and a higher
/// `ReceiveCount`. A refused entry neither rolls the acknowledgement back nor holds it up.
///
/// The rows differ along what the rule generalises over: where the unresolvable entries sit in the
/// batch, how many of them there are, and how each is written — with a batch carrying none of them
/// as the row the others are read against.
#[tokio::test]
async fn the_entries_an_acknowledgement_batch_serves_take_effect_beside_the_refused_ones() {
    let emulator = Emulator::new();

    // (the row, the batch it acknowledges). Every row acknowledges exactly the one live handle and
    // leaves the twin record alone, so what differs between them is only the refused company.
    let rows: [(&str, &[BatchEntry]); 4] = [
        (
            "an unresolvable entry first",
            &[
                BatchEntry::Unresolvable("Zm9yZ2VkLWZpcnN0"),
                BatchEntry::Live,
            ],
        ),
        (
            "an unresolvable entry last",
            &[BatchEntry::Live, BatchEntry::Unresolvable("forged-last")],
        ),
        (
            "an unresolvable entry on either side",
            &[
                BatchEntry::Unresolvable("Zm9yZ2VkLWxlZnQ="),
                BatchEntry::Live,
                BatchEntry::Unresolvable("~"),
            ],
        ),
        ("no unresolvable entry at all", &[BatchEntry::Live]),
    ];
    let streams = active_streams_in(&emulator, REGION, "acknowledgement-effect", rows.len()).await;

    for (index, (row, layout)) in rows.into_iter().enumerate() {
        let case = &format!("a partly served acknowledgement batch / {row}");
        let name = format!("ack-effect-{index}");
        let stream_arn = &streams[index];
        let queue_arn = active_queue(&emulator, case, &name, stream_arn).await;
        put(&emulator, case, stream_arn, ACKNOWLEDGED).await;
        put(&emulator, case, stream_arn, LEFT_ALONE).await;

        let served = delivered_records(&emulator, case, &queue_arn, 2).await;
        let acknowledged = handle_of(case, record_under(case, &served, ACKNOWLEDGED));
        let left_alone = record_under(case, &served, LEFT_ALONE).clone();
        let left_alone_handle = handle_of(case, &left_alone);
        let left_alone_id = left_alone["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a served record carries its RecordId"))
            .to_string();
        let first_receive_count = left_alone["ReceiveCount"].as_i64().unwrap_or_default();

        let entries: Vec<Value> = layout
            .iter()
            .map(|entry| match entry {
                BatchEntry::Live => json!({ "ReceiptHandle": &acknowledged }),
                BatchEntry::Unresolvable(value) => json!({ "ReceiptHandle": value }),
            })
            .collect();
        let answered = emulator
            .ok(
                case,
                "AcknowledgeQueueRecords",
                &json!({ "QueueARN": &queue_arn, "Entries": entries }),
            )
            .await;
        assert_eq!(
            successful_handles(case, &answered),
            vec![acknowledged.clone()],
            "case {case:?}: expected the live entry acknowledged, got {answered}"
        );
        assert_eq!(
            failed_entries(case, &answered),
            layout
                .iter()
                .filter_map(|entry| match entry {
                    BatchEntry::Live => None,
                    // The sentence the value's own form earns.
                    BatchEntry::Unresolvable(value) => Some((
                        (*value).to_string(),
                        ENTRY_INVALID_ARGUMENT.to_string(),
                        unresolvable_handle_message("AcknowledgeQueueRecords", value),
                    )),
                })
                .collect::<Vec<_>>(),
            "case {case:?}: expected each unresolvable entry in the sentence its own value earns, \
             got {answered}"
        );

        // The flight of what the queue still tracks is over, which is the state a later consumer
        // meets once the span the delivery granted has passed.
        end_every_flight(&emulator, case, &name);
        let back: RefCell<Option<Value>> = RefCell::new(None);
        poll_until(case, "the record the batch left alone delivered again", || async {
            let served = emulator
                .ok(
                    case,
                    "ReceiveQueueRecords",
                    &json!({
                        "QueueARN": &queue_arn,
                        "WaitTimeSeconds": WAIT_FOR_RECORDS,
                        "VisibilityTimeoutSeconds": IN_FLIGHT_FOR,
                    }),
                )
                .await;
            let records = served["QueueRecords"].as_array().cloned().unwrap_or_default();
            assert!(
                records
                    .iter()
                    .all(|record| record["PartitionKey"].as_str() != Some(ACKNOWLEDGED)),
                "case {case:?}: expected the acknowledged record never delivered again, got {served}"
            );
            if let Some(record) = records
                .iter()
                .find(|record| record["PartitionKey"].as_str() == Some(LEFT_ALONE))
            {
                *back.borrow_mut() = Some(record.clone());
            }
            back.borrow().is_some()
        })
        .await;

        let again = back
            .into_inner()
            .unwrap_or_else(|| panic!("case {case}: expected the untouched record back"));
        assert_eq!(
            again["RecordId"].as_str(),
            Some(left_alone_id.as_str()),
            "case {case:?}: expected the same RecordId across deliveries, got {again}"
        );
        assert!(
            again["ReceiveCount"].as_i64().unwrap_or_default() > first_receive_count,
            "case {case:?}: expected a receive count past {first_receive_count}, got {again}"
        );
        assert_ne!(
            again["ReceiptHandle"].as_str(),
            Some(left_alone_handle.as_str()),
            "case {case:?}: expected a fresh receipt handle on redelivery, got {again}"
        );
    }
}
