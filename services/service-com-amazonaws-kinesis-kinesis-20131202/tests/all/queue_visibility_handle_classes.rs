// SPDX-License-Identifier: CC0-1.0

//! Which fault a VISIBILITY UPDATE of the queue record surface reports for a receipt handle it
//! cannot act on, end to end over the wire.
//!
//! RULE: a visibility update reports two DIFFERENT per-entry faults about a receipt handle, both
//! inside a 200 and both under the one `ErrorCode` the entry's own member admits for a fault about
//! the value it carried (`InvalidArgumentException`):
//!
//! * a handle this queue never ISSUED — one the service never minted, one a caller mangled, one
//!   another queue minted — is an invalid handle, worded from the FORM of the value the entry
//!   carried and from nothing else: a value written entirely in the alphabet a receive hands a
//!   handle out in is quoted back, and every other value earns one fixed sentence carrying no part
//!   of the request. Which record path the operation addresses selects neither;
//! * a handle this queue DID issue whose record is no longer one a visibility change can reach —
//!   the record was acknowledged, or the delivery the handle was issued for is over and a later
//!   delivery carries its own handle ("A new receipt handle is issued each time the record is
//!   received", `QueueRecord$ReceiptHandle`) — names a record that does not exist or is not
//!   available for a visibility timeout update, in one fixed sentence.
//!
//! The same two faults are told apart on BOTH record paths — `UpdateQueueRecordsVisibility` on the
//! queue's own records and `UpdateDeadLetterQueueRecordsVisibility` on its dead-letter ones — and a
//! sibling entry of the same batch naming a record the queue can act on is still served.
//!
//! RULE: a `QueueARN` a handler of that surface cannot address a queue by is refused
//! `InvalidArgumentException` naming the PARAMETER and the part of the queue ARN grammar the value
//! broke, with the submitted value WITHHELD from every clause of the member — the clause states
//! which requirement the identifier broke, and the identifier itself is never reflected back.
//!
//! The rows differ along what each rule generalises over: which record path the operation
//! addresses, how a handle came to name no record (acknowledged, delivery superseded, never
//! issued), how a value that is no handle is written (a word, an encoded token, a token of the
//! very form a receive mints), how many entries the batch carries, and which clause of the queue
//! ARN grammar an identifier breaks, at the member's published length bound and one past it.
//!
//! Every case drives the real `awsJson1_1` request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses, codes
//! and messages asserted here are the ones a client sees.

use std::cell::RefCell;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::RegionalName;

use crate::stream_tags::{error_code, error_message, poll_until, poll_until_active, Emulator, REGION};

/// The `ErrorCode` a batch entry of this surface carries for a fault about the value it held:
/// "One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or
/// InternalFailureException" (`UpdateQueueRecordsVisibilityErrorEntry$ErrorCode`), and the one of
/// them that is about that value.
const ENTRY_INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The modelled parameter error a handler refuses a `QueueARN` it cannot use with.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The sentence a visibility update states for a handle this queue never ISSUED whose value is
/// written as no token a receive hands a handle out as — spelled out here, rather than borrowed
/// from the crate, so the case pins the WORDING a client matches on. Entirely fixed text, on
/// either record path.
const INPUT_HANDLE_IS_INVALID: &str = "The input receipt handle is invalid.";

/// The sentence the DEAD-LETTER ACKNOWLEDGEMENT states for a handle it holds no dead-letter record
/// under — spelled out here for the same reason. ONE fixed sentence for that whole class, whatever
/// the value the entry carried is written like, which is that operation's own rule
/// (`crate::dead_letter_acknowledgement_sentence`).
const DEAD_LETTER_HANDLE_NOT_VALID: &str = "The receipt handle is not valid.";

/// The sentence a visibility update states for a value written AS one of those tokens that this
/// queue never issued: fixed text around the value the entry carried, quoted back as the request
/// spelled it.
fn quoted_handle_message(handle: &str) -> String {
    format!("The input receipt handle \"{handle}\" is not a valid receipt handle.")
}

/// The sentence a handle this queue DID issue whose record has left flight earns. Entirely fixed
/// text as well: the entry reports the handle it carried in its own member.
const RECORD_NOT_AVAILABLE: &str =
    "The record does not exist or is not available for visibility timeout update.";

/// The receive that serves the queue's OWN record path, as the API names it.
const RECEIVE_QUEUE_RECORDS: &str = "ReceiveQueueRecords";

/// The visibility update that addresses the records of that path.
const UPDATE_QUEUE_RECORDS_VISIBILITY: &str = "UpdateQueueRecordsVisibility";

/// The visibility update that addresses the dead-letter ones.
const UPDATE_DEAD_LETTER_QUEUE_RECORDS_VISIBILITY: &str =
    "UpdateDeadLetterQueueRecordsVisibility";

/// The receive that serves its DEAD-LETTER record path.
const RECEIVE_DEAD_LETTER_QUEUE_RECORDS: &str = "ReceiveDeadLetterQueueRecords";

/// The `@length` maximum of `QueueARN` (`smithy_query(query="shape",shape="QueueARN")` -> len
/// 1..2048, pattern `^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`).
const MAX_QUEUE_ARN_LENGTH: usize = 2048;

/// How long a receive that expects records waits for one: generous, because the call returns as
/// soon as a record is visible ("If a record becomes visible sooner, the call returns sooner",
/// `ReceiveQueueRecords`), so this bounds nothing a passing case waits out.
const WAIT_FOR_RECORDS: i64 = 10;

/// The visibility timeout every receive below asks for, long enough that no record it serves
/// becomes visible again while the case runs.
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

/// One queue on `stream_arn` with `max_receive_count` deliveries before a record becomes a
/// dead-letter record, created over the wire and made `ACTIVE` in the STORE rather than waited
/// for: the instant its create armed the transition for is brought forward, which is what the
/// clock does for it on its own, so a case never waits that span out. Answers its `QueueARN`.
async fn active_queue(
    emulator: &Emulator,
    case: &str,
    name: &str,
    stream_arn: &str,
    max_receive_count: i64,
) -> String {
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
                        "MaxReceiveCount": max_receive_count,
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

/// Receive from `operation` on `queue_arn` until the queue has served a handle for each partition
/// key of `keys`, answering them keyed by that partition key.
///
/// A receive "returns the records that are visible at the moment it is served", so a case looks
/// AGAIN until every record it needs is in hand rather than waiting a span out.
async fn receive_handles(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    queue_arn: &str,
    keys: &[&str],
) -> Vec<(String, String)> {
    let held: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
    // The receive the records are awaited through names the wait, so a case that never sees them
    // says WHICH of the two record paths stalled.
    let awaited = format!("every record {operation} serves delivered");
    poll_until(case, &awaited, || async {
        let served = emulator
            .ok(
                case,
                operation,
                &json!({
                    "QueueARN": queue_arn,
                    "Limit": 10,
                    "WaitTimeSeconds": WAIT_FOR_RECORDS,
                    "VisibilityTimeoutSeconds": IN_FLIGHT_FOR,
                }),
            )
            .await;
        remember(case, &held, &served);
        let held = held.borrow();
        keys.iter()
            .all(|key| held.iter().any(|(seen, _)| seen == key))
    })
    .await;
    held.into_inner()
}

/// Remember the handle each record of `served` was delivered under, keyed by the partition key the
/// producer wrote it under, replacing an earlier handle of the same record: "A new receipt handle
/// is issued each time the record is received" (`QueueRecord$ReceiptHandle`).
fn remember(case: &str, held: &RefCell<Vec<(String, String)>>, served: &Value) {
    let records = served["QueueRecords"].as_array().cloned().unwrap_or_default();
    let mut held = held.borrow_mut();
    for record in records {
        let key = record["PartitionKey"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let handle = record["ReceiptHandle"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}: a served record carries a handle, got {record}")
            })
            .to_string();
        held.retain(|(seen, _)| seen != &key);
        held.push((key, handle));
    }
}

/// The handle served for the record written under `key`.
fn handle_for(case: &str, held: &[(String, String)], key: &str) -> String {
    held.iter()
        .find(|(seen, _)| seen == key)
        .map(|(_, handle)| handle.clone())
        .unwrap_or_else(|| panic!("case {case}: expected a handle for the record {key:?}"))
}

/// The receipt handles a reported `Successful` list carries, in the order it reports them.
fn successful_handles(case: &str, response: &Value) -> Vec<String> {
    response["Successful"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a batch answers a Successful list, got {response}"))
        .iter()
        .map(|entry| entry["ReceiptHandle"].as_str().unwrap_or_default().to_string())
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
                entry["ReceiptHandle"].as_str().unwrap_or_default().to_string(),
                entry["ErrorCode"].as_str().unwrap_or_default().to_string(),
                entry["ErrorMessage"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every value a batch entry can carry that names no record the queue can act on, and the sentence
/// it earns: the handles this queue ISSUED whose records have left flight, and values it never
/// issued at all, written every way a value can be written.
///
/// `acknowledged` is a handle whose record an acknowledgement consumed and `superseded` one whose
/// delivery a later delivery of the same record replaced — two different ways a genuine handle
/// stops naming a record.
fn unusable_handles(acknowledged: &[String], superseded: &str) -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = acknowledged
        .iter()
        .enumerate()
        .map(|(position, handle)| {
            (
                format!("a handle whose record was acknowledged ({position})"),
                handle.clone(),
                RECORD_NOT_AVAILABLE.to_string(),
            )
        })
        .collect();
    rows.push((
        "a handle whose delivery a later delivery replaced".to_string(),
        superseded.to_string(),
        RECORD_NOT_AVAILABLE.to_string(),
    ));
    // Values this queue never issued a handle under, spanning how a value can be WRITTEN: a word,
    // a complete encoded token (the codec a handle is handed out through is base64), an
    // unterminated group of the same alphabet, and a token of the very form a receive mints — the
    // values drawn entirely from that alphabet quoted back and the word not, which is the rule.
    let minted_form = aws_smithy_types::base64::encode("f".repeat(64));
    for (case, value, expected) in [
        (
            "a word no receive ever handed out",
            "handle-this-queue-never-issued".to_string(),
            INPUT_HANDLE_IS_INVALID.to_string(),
        ),
        (
            "an encoded token no receive handed out",
            "Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=".to_string(),
            quoted_handle_message("Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI="),
        ),
        (
            "an unterminated group of the same alphabet",
            "Zm9yZ2VkLW9uZQ".to_string(),
            quoted_handle_message("Zm9yZ2VkLW9uZQ"),
        ),
        (
            "a token of the form a receive hands out",
            minted_form.clone(),
            quoted_handle_message(&minted_form),
        ),
    ] {
        rows.push((case.to_string(), value.clone(), expected));
    }
    rows
}

/// Drive `rows` — each `(the row, the handle the entry carries, the sentence it earns)` — through
/// `operation` on `queue_arn`: every unusable handle ALONE, then all of them in ONE batch beside
/// `served`, the handle naming a record the queue can act on, which stays the only one served.
///
/// ONE driver for both record paths, so the two visibility operations are held to the same
/// expectations: the sentence belongs to the ENTRY and not to the batch it travelled in, nor to how
/// many entries that batch carried.
async fn each_row_then_the_batch(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    queue_arn: &str,
    rows: &[(String, String, String)],
    served: &str,
) {
    for (row, handle, expected) in rows {
        let case = format!("{case} / {row}");
        let answered = emulator
            .ok(
                &case,
                operation,
                &json!({
                    "QueueARN": queue_arn,
                    "Entries": [{ "ReceiptHandle": handle, "VisibilityTimeoutSeconds": 0 }],
                }),
            )
            .await;
        assert_eq!(
            successful_handles(&case, &answered),
            Vec::<String>::new(),
            "case {case:?}: expected nothing served, got {answered}"
        );
        assert_eq!(
            failed_entries(&case, &answered),
            vec![(
                handle.clone(),
                ENTRY_INVALID_ARGUMENT.to_string(),
                expected.clone(),
            )],
            "case {case:?}: expected {expected:?}, got {answered}"
        );
    }

    let case = format!("{case} / every unusable handle beside one in flight");
    let mut entries: Vec<Value> = rows
        .iter()
        .map(|(_, handle, _)| json!({ "ReceiptHandle": handle, "VisibilityTimeoutSeconds": 0 }))
        .collect();
    entries.push(json!({ "ReceiptHandle": served, "VisibilityTimeoutSeconds": 0 }));
    let answered = emulator
        .ok(
            &case,
            operation,
            &json!({ "QueueARN": queue_arn, "Entries": entries }),
        )
        .await;
    assert_eq!(
        successful_handles(&case, &answered),
        vec![served.to_string()],
        "case {case:?}: expected only the handle naming a record the queue can act on to be \
         served, got {answered}"
    );
    assert_eq!(
        failed_entries(&case, &answered),
        rows.iter()
            .map(|(_, handle, expected)| (
                handle.clone(),
                ENTRY_INVALID_ARGUMENT.to_string(),
                expected.clone(),
            ))
            .collect::<Vec<_>>(),
        "case {case:?}: expected each entry reported with its own sentence, got {answered}"
    );
}

/// RULE (the queue's own record path): `UpdateQueueRecordsVisibility` tells a handle this queue
/// never issued from one it DID issue whose record has left flight, reporting each in its own fixed
/// sentence inside a 200 while a sibling entry naming a record still in flight is served.
#[tokio::test]
async fn a_visibility_update_tells_an_unissued_handle_from_a_record_that_left_flight() {
    let emulator = Emulator::new();
    let case = "the queue's own record path";
    let stream_arn = on_demand_stream(&emulator, case, "visibility-handle-classes").await;
    let queue_arn = active_queue(&emulator, case, "handle-classes", &stream_arn, 5).await;
    for key in ["first", "second", "kept", "redelivered"] {
        put(&emulator, case, &stream_arn, key).await;
    }
    let served = receive_handles(
        &emulator,
        case,
        RECEIVE_QUEUE_RECORDS,
        &queue_arn,
        &["first", "second", "kept", "redelivered"],
    )
    .await;
    let first = handle_for(case, &served, "first");
    let second = handle_for(case, &served, "second");
    let kept = handle_for(case, &served, "kept");
    let superseded = handle_for(case, &served, "redelivered");

    // Two records leave flight by being ACKNOWLEDGED: "After a record is acknowledged, the queue
    // does not deliver it again" (`AcknowledgeQueueRecords`).
    let acknowledged = emulator
        .ok(
            case,
            "AcknowledgeQueueRecords",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [{ "ReceiptHandle": &first }, { "ReceiptHandle": &second }],
            }),
        )
        .await;
    assert_eq!(
        successful_handles(case, &acknowledged),
        vec![first.clone(), second.clone()],
        "case {case:?}: expected both handles acknowledged, got {acknowledged}"
    );

    // One leaves flight the OTHER way: its delivery is ended and the record delivered again, so
    // the queue has issued a later handle for it and the earlier one names nothing.
    emulator
        .ok(
            case,
            "UpdateQueueRecordsVisibility",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [{ "ReceiptHandle": &superseded, "VisibilityTimeoutSeconds": 0 }],
            }),
        )
        .await;
    let redelivered = receive_handles(
        &emulator,
        case,
        RECEIVE_QUEUE_RECORDS,
        &queue_arn,
        &["redelivered"],
    )
    .await;
    let fresh = handle_for(case, &redelivered, "redelivered");
    assert_ne!(
        fresh, superseded,
        "case {case:?}: expected a fresh handle on redelivery, got {fresh:?}"
    );

    let rows = unusable_handles(&[first.clone(), second.clone()], &superseded);
    each_row_then_the_batch(
        &emulator,
        case,
        UPDATE_QUEUE_RECORDS_VISIBILITY,
        &queue_arn,
        &rows,
        &kept,
    )
    .await;
}

/// RULE (the dead-letter record path): `UpdateDeadLetterQueueRecordsVisibility` tells the same two
/// faults apart in the same words, so the pair of visibility operations cannot word one of them
/// differently.
///
/// The rows span every way a handle THIS queue issued on that path stops naming a record a
/// visibility change can reach — the record acknowledged, its dead-letter delivery replaced by a
/// later one, the handle spent by a restore — against every way a value can name no record this
/// queue ever issued a handle under, a handle a SIBLING queue of the same stream issued included,
/// since "a new receipt handle is issued each time the record is received"
/// (`QueueRecord$ReceiptHandle`) out of the queue that delivered.
#[tokio::test]
async fn a_dead_letter_visibility_update_tells_the_same_two_faults_apart() {
    let emulator = Emulator::new();
    let case = "the dead-letter record path";
    let stream_arn = on_demand_stream(&emulator, case, "dead-letter-handle-classes").await;
    // A ceiling of one, so a single delivery takes a record to it: what then puts the record on the
    // dead-letter path is that delivery being over.
    let queue_arn = active_queue(&emulator, case, "dead-handle-classes", &stream_arn, 1).await;
    // A SIBLING queue on the same stream: it delivers the same records under handles of its own, so
    // none of its handles is one the queue under test ever issued.
    let sibling_arn = active_queue(&emulator, case, "sibling-handle-classes", &stream_arn, 1).await;
    let keys = ["discarded", "superseded", "restored", "held"];
    for key in keys {
        put(&emulator, case, &stream_arn, key).await;
    }
    let served = receive_handles(&emulator, case, RECEIVE_QUEUE_RECORDS, &queue_arn, &keys).await;
    // Every delivery is ended at once, which is what takes the records onto the dead-letter path.
    for (_, handle) in &served {
        emulator
            .ok(
                case,
                "UpdateQueueRecordsVisibility",
                &json!({
                    "QueueARN": &queue_arn,
                    "Entries": [{ "ReceiptHandle": handle, "VisibilityTimeoutSeconds": 0 }],
                }),
            )
            .await;
    }

    let dead = receive_handles(
        &emulator,
        case,
        RECEIVE_DEAD_LETTER_QUEUE_RECORDS,
        &queue_arn,
        &keys,
    )
    .await;
    let discarded = handle_for(case, &dead, "discarded");
    let superseded = handle_for(case, &dead, "superseded");
    let restored = handle_for(case, &dead, "restored");
    let held = handle_for(case, &dead, "held");

    // One record leaves flight by being acknowledged: "Acknowledging a dead-letter record discards
    // it" (`ReceiveDeadLetterQueueRecords`), so that handle is one this queue issued whose record
    // has left flight.
    let acknowledged = emulator
        .ok(
            case,
            "AcknowledgeDeadLetterQueueRecords",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [{ "ReceiptHandle": &discarded }],
            }),
        )
        .await;
    assert_eq!(
        successful_handles(case, &acknowledged),
        vec![discarded.clone()],
        "case {case:?}: expected the dead-letter record discarded, got {acknowledged}"
    );

    // One leaves it the OTHER way: its dead-letter delivery is ended and the record delivered again
    // on the same path, so the queue has issued a later handle for it and the earlier one names
    // nothing.
    emulator
        .ok(
            case,
            "UpdateDeadLetterQueueRecordsVisibility",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [{ "ReceiptHandle": &superseded, "VisibilityTimeoutSeconds": 0 }],
            }),
        )
        .await;
    let redelivered = receive_handles(
        &emulator,
        case,
        RECEIVE_DEAD_LETTER_QUEUE_RECORDS,
        &queue_arn,
        &["superseded"],
    )
    .await;
    let fresh = handle_for(case, &redelivered, "superseded");
    assert_ne!(
        fresh, superseded,
        "case {case:?}: expected a fresh handle on a later dead-letter delivery, got {fresh:?}"
    );

    // And one leaves the dead-letter path altogether: a restore "clears its dead-letter state and
    // resets its receive count" (`RestoreDeadLetterQueueRecords`), which spends the handle that
    // dead-letter delivery was issued under.
    let restored_record = emulator
        .ok(
            case,
            "RestoreDeadLetterQueueRecords",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [{ "ReceiptHandle": &restored }],
            }),
        )
        .await;
    assert_eq!(
        successful_handles(case, &restored_record),
        vec![restored.clone()],
        "case {case:?}: expected the dead-letter record restored, got {restored_record}"
    );

    // A handle of the sibling queue's own delivery of the same records: a genuine handle of this
    // service that THIS queue never issued.
    let by_the_sibling = receive_handles(
        &emulator,
        case,
        RECEIVE_QUEUE_RECORDS,
        &sibling_arn,
        &["held"],
    )
    .await;
    let sibling_handle = handle_for(case, &by_the_sibling, "held");
    assert_ne!(
        sibling_handle, held,
        "case {case:?}: expected the sibling queue to issue its own handle, got {sibling_handle:?}"
    );

    // (the row, the entry's handle, the sentence it earns)
    let rows: Vec<(String, String, String)> = vec![
        (
            "a dead-letter handle whose record was acknowledged".to_string(),
            discarded.clone(),
            RECORD_NOT_AVAILABLE.to_string(),
        ),
        (
            "a dead-letter handle whose delivery a later delivery replaced".to_string(),
            superseded.clone(),
            RECORD_NOT_AVAILABLE.to_string(),
        ),
        (
            "a dead-letter handle a restore spent".to_string(),
            restored.clone(),
            RECORD_NOT_AVAILABLE.to_string(),
        ),
        (
            "a handle a sibling queue of the same stream issued".to_string(),
            sibling_handle.clone(),
            quoted_handle_message(&sibling_handle),
        ),
        (
            "a word no receive ever handed out".to_string(),
            "handle-this-queue-never-issued".to_string(),
            INPUT_HANDLE_IS_INVALID.to_string(),
        ),
        (
            "an encoded token no receive handed out".to_string(),
            "Zm9yZ2VkLXR3bw==".to_string(),
            quoted_handle_message("Zm9yZ2VkLXR3bw=="),
        ),
    ];
    each_row_then_the_batch(
        &emulator,
        case,
        UPDATE_DEAD_LETTER_QUEUE_RECORDS_VISIBILITY,
        &queue_arn,
        &rows,
        &held,
    )
    .await;
}

/// RULE: every clause of the `QueueARN` grammar a handler of the record surface refuses an
/// identifier by states the parameter and the requirement the value broke, and the VALUE decides
/// whether the sentence reproduces the submitted identifier: the clause faulting the queue NAME the
/// ARN carries reproduces it while that name is within the length a name of this service may be,
/// and every clause faulting a segment of the ARN's structure — a segment absent, or carrying what
/// no queue ARN of this service carries — withholds it, as does the name clause over a name past
/// that length, which is no name to quote back.
///
/// The rows sit at the member's published `@length` bound and one past it (where the request
/// boundary answers the length clause) and span the clauses a shorter identifier breaks.
#[tokio::test]
async fn every_queue_arn_clause_states_its_own_form_of_the_refusal() {
    let emulator = Emulator::new();
    let case = "the queue ARN grammar";
    let stream_arn = on_demand_stream(&emulator, case, "queue-arn-clauses").await;
    let queue_arn = active_queue(&emulator, case, "arn-clauses", &stream_arn, 5).await;

    // An identifier the queue's own ARN continued with a further path segment and padded to
    // exactly the member's `@length` maximum, and the same value one character past it.
    let padded = |length: usize| -> String {
        let prefix = format!("{queue_arn}/");
        format!("{prefix}{}", "p".repeat(length - prefix.len()))
    };
    let account = engine::EMULATOR_ACCOUNT_ID;
    // (the row, the identifier, the clause it breaks)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a queue name padded to the member's own length maximum",
            padded(MAX_QUEUE_ARN_LENGTH),
            "queue name contains invalid characters.",
        ),
        (
            "a queue name one character past that maximum",
            padded(MAX_QUEUE_ARN_LENGTH + 1),
            "must have length less than or equal to 2048.",
        ),
        (
            "a queue name carrying a separator",
            format!("{queue_arn}/extra"),
            "queue name contains invalid characters.",
        ),
        (
            "no queue name at all",
            format!("arn:aws:kinesis:{REGION}:{account}:queue/"),
            "missing queue name.",
        ),
        (
            "a resource that is not a queue's",
            format!("arn:aws:kinesis:{REGION}:{account}:stream/a-stream"),
            "resource must start with 'queue/'.",
        ),
        (
            "an account that is not an account id",
            format!("arn:aws:kinesis:{REGION}:00000000000x:queue/0123456789abcdef"),
            "account ID must be 12 digits.",
        ),
    ];
    for (row, identifier, clause) in rows {
        let case = format!("{case} / {row}");
        let (status, response) = emulator
            .call(
                "AcknowledgeDeadLetterQueueRecords",
                &json!({
                    "QueueARN": &identifier,
                    "Entries": [{ "ReceiptHandle": "handle-this-queue-never-issued" }],
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the form refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, INVALID_ARGUMENT_EXCEPTION,
            "case {case:?}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
        );
        // The clause faulting the queue NAME reproduces the submitted identifier, except over a
        // name past the length a name of this service may be — the padded rows — which carries no
        // name to quote back.
        let quotes_value = clause == "queue name contains invalid characters."
            && !row.starts_with("a queue name padded");
        let expected = if quotes_value {
            format!("Value {identifier} for parameter QueueARN is invalid. Reason: {clause}")
        } else {
            format!("Value for parameter QueueARN is invalid. Reason: {clause}")
        };
        let message = error_message(&response);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The same requirement read the other way: a structural clause reflects no part of the
        // submitted identifier, whatever its length, and the name clause reproduces the whole of
        // it.
        assert_eq!(
            message.contains(&identifier),
            quotes_value,
            "case {case:?}: expected the submitted identifier {}, got {message:?}",
            if quotes_value { "reproduced" } else { "withheld" }
        );
    }

    // The queue the rows addressed badly is untouched: its real ARN still reads ACTIVE, and the
    // record surface still reports a handle it never issued per entry rather than refusing.
    let described = emulator
        .ok(case, "DescribeQueue", &json!({ "QueueARN": &queue_arn }))
        .await;
    assert_eq!(
        described["QueueDescription"]["QueueStatus"].as_str(),
        Some("ACTIVE"),
        "case {case:?}: expected the queue untouched, got {described}"
    );
    let answered = emulator
        .ok(
            case,
            "AcknowledgeDeadLetterQueueRecords",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [{ "ReceiptHandle": "handle-this-queue-never-issued" }],
            }),
        )
        .await;
    assert_eq!(
        failed_entries(case, &answered),
        vec![(
            "handle-this-queue-never-issued".to_string(),
            ENTRY_INVALID_ARGUMENT.to_string(),
            // The dead-letter acknowledgement states ONE fixed sentence for that whole class,
            // whatever the value the entry carried is written like.
            DEAD_LETTER_HANDLE_NOT_VALID.to_string(),
        )],
        "case {case:?}: expected the unissued handle reported per entry, got {answered}"
    );
}
