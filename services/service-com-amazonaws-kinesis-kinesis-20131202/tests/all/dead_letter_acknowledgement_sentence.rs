// SPDX-License-Identifier: CC0-1.0

//! The sentence the DEAD-LETTER acknowledgement reports a receipt handle it cannot act on in,
//! end to end over the wire (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.AcknowledgeDeadLetterQueueRecords` through `MultiServiceRouter::dispatch`).
//!
//! RULE: `AcknowledgeDeadLetterQueueRecords` answers HTTP 200 and reports every entry whose
//! receipt handle names no dead-letter record of the addressed queue as an element of `Failed` —
//! never as a refusal of the request — carrying the handle that entry supplied, the one
//! `ErrorCode` of the four its member documents that is about the value the entry held
//! (`InvalidArgumentException`), and the ONE FIXED sentence this operation words that whole class
//! in: `The receipt handle is not valid.`, which has no variable part at all. How the value is
//! WRITTEN selects nothing here — a value drawn entirely from the alphabet a receive hands a handle
//! out in earns the same sentence as one carrying characters no encoded token does — and neither
//! does how many entries the batch carried nor where in it the entry sat: WHICH handle was refused
//! is read off the `ReceiptHandle` the entry reports beside the sentence
//! ([`crate::queue_absence_wording::entry_message_on`]). The batches that word this fault per VALUE
//! are the other four of the surface, and they keep their two templates.
//!
//! The rows span what the rule generalises over: how the value is WRITTEN (a word, a value
//! carrying a character no encoded token does, a complete encoded token, a token of the very form
//! a receive mints, one character of either form, and a value at the longest the member admits —
//! `smithy_query(query="shape",shape="ReceiptHandle")` -> `@length` 1..1024), the NUMBER of
//! entries the batch carries (each bound of the `@length` 1..10 its request-entry list publishes
//! and a count between them), and the POSITION of the entry in the batch.
//!
//! The other batches of the surface are [`crate::queue_unresolvable_handle_wording`]'s and
//! [`crate::queue_absence_wording`]'s; this suite pins the dead-letter acknowledgement's entries.

use serde_json::{json, Value};

use crate::queue_absence_wording::{
    active_queue, on_demand_stream, DEAD_LETTER_ACKNOWLEDGEMENT,
    DEAD_LETTER_HANDLE_NOT_VALID_MESSAGE, INVALID_ARGUMENT_EXCEPTION,
};
use crate::stream_tags::Emulator;

/// The `@length` maximum of `ReceiptHandle`
/// (`smithy_query(query="shape",shape="ReceiptHandle")` -> len 1..1024), which is where the
/// longest row below sits.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// The values a row carries, spanning every way a caller can write one: a word, a value carrying
/// characters no encoded token does, a complete encoded token, a token of the form a receive
/// mints, one character of either form, and a value at the longest the member admits.
fn written_forms() -> Vec<(&'static str, String)> {
    let minted = aws_smithy_types::base64::encode("d".repeat(64));
    vec![
        (
            "a word no receive handed out",
            "handle-this-queue-never-issued".to_string(),
        ),
        ("a value carrying a space", "not a handle".to_string()),
        (
            "a complete encoded token",
            "ZGVhZC1sZXR0ZXItaGFuZGxl".to_string(),
        ),
        ("a token of the form a receive mints", minted),
        ("one character of the token alphabet", "a".to_string()),
        ("one character outside it", "~".to_string()),
        (
            "a value at the longest the member admits",
            "h".repeat(MAX_RECEIPT_HANDLE_LENGTH),
        ),
    ]
}

/// The reported `Failed` list, each element as the three facts it reports.
fn failed_entries(case: &str, response: &Value) -> Vec<(String, String, String)> {
    response["Failed"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a batch answers a Failed list, got {response}"))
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

/// RULE: the one fixed sentence of the class, over every way a caller can write the value.
#[tokio::test]
async fn the_dead_letter_acknowledgement_states_the_sentence_the_written_form_earns() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "dead-letter-sentence").await;
    // A queue holding no record at all, so every value below is one it never issued rather than
    // one whose record has left flight.
    let queue = active_queue(&emulator, "setup", "dead-letter-sentence", &stream).await;

    for (row, handle) in written_forms() {
        let case = format!("{row} on {DEAD_LETTER_ACKNOWLEDGEMENT}");
        let answered = emulator
            .ok(
                &case,
                DEAD_LETTER_ACKNOWLEDGEMENT,
                &json!({
                    "QueueARN": &queue,
                    "Entries": [{ "ReceiptHandle": &handle }],
                }),
            )
            .await;
        assert_eq!(
            answered["Successful"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected nothing acknowledged, got {answered}"
        );
        assert_eq!(
            failed_entries(&case, &answered),
            vec![(
                handle.clone(),
                INVALID_ARGUMENT_EXCEPTION.to_string(),
                DEAD_LETTER_HANDLE_NOT_VALID_MESSAGE.to_string(),
            )],
            "case {case:?}: expected the entry reported in the one fixed sentence of the class, \
             got {answered}"
        );
    }
}

/// RULE read over a BATCH: the sentence belongs to the ENTRY, so a batch of any length reports one
/// element per entry, in the order the request listed them, each echoing its own handle beside the
/// one fixed sentence of the class — the count and the position select nothing.
#[tokio::test]
async fn every_entry_of_a_batch_of_any_length_reports_that_one_sentence() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "dead-letter-sentence-batch").await;
    let queue = active_queue(
        &emulator,
        "setup",
        "dead-letter-sentence-batch",
        &stream,
    )
    .await;

    // Ten values alternating between the two written forms, so a batch drawn from the front of
    // this list carries both and every slot differs from its neighbours.
    let carried: Vec<String> = (0..10)
        .map(|position| match position % 2 {
            0 => format!("dGVzdGhhbmRsZQ{position}"),
            _ => format!("unissued-handle-{position:02}"),
        })
        .collect();

    // Each bound of the `@length` 1..10 the request-entry list publishes, and a count between.
    for count in [1_usize, 4, 10] {
        let case = format!("{count} entries on {DEAD_LETTER_ACKNOWLEDGEMENT}");
        let entries: Vec<Value> = carried[..count]
            .iter()
            .map(|handle| json!({ "ReceiptHandle": handle }))
            .collect();
        let answered = emulator
            .ok(
                &case,
                DEAD_LETTER_ACKNOWLEDGEMENT,
                &json!({ "QueueARN": &queue, "Entries": entries }),
            )
            .await;
        let expected: Vec<(String, String, String)> = carried[..count]
            .iter()
            .map(|handle| {
                (
                    handle.clone(),
                    INVALID_ARGUMENT_EXCEPTION.to_string(),
                    DEAD_LETTER_HANDLE_NOT_VALID_MESSAGE.to_string(),
                )
            })
            .collect();
        assert_eq!(
            failed_entries(&case, &answered),
            expected,
            "case {case:?}: expected every entry to echo its own handle beside the one fixed \
             sentence of the class, got {answered}"
        );
        assert_eq!(
            answered["Successful"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected no entry of the batch served, got {answered}"
        );
    }
}
