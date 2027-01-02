// SPDX-License-Identifier: CC0-1.0

//! Which sentence a batch entry of the queue record surface carries for a receipt handle the
//! addressed queue holds no record under, read over the ALPHABET the choice is made on.
//!
//! RULE: every batch of the surface that words this fault PER VALUE reads the FORM of the value the
//! entry carried —
//! a non-empty value drawn entirely from the alphabet a receive hands a handle out in
//! (`QueueRecord$ReceiptHandle` is handed out as one opaque base64 token, so the ASCII
//! alphanumerics plus `+`, `/` and `=`) is quoted back inside the message, whichever of them
//! reported it, and a value carrying any character outside that alphabet earns the fixed
//! invalid-input sentence, with no variable part. The dead-letter acknowledgement words the whole
//! class in ONE fixed sentence instead, so every row reads its sentence off the family the operation
//! belongs to ([`crate::queue_absence_wording::unresolvable_handle_message`]). How many
//! entries the batch carried selects nothing, and neither does which record path it addresses.
//!
//! The rows span what the rule generalises over: each boundary character of that alphabet (`0`,
//! `9`, `A`, `Z`, `a`, `z`, `+`, `/`, `=`), values one character outside it on each side of those
//! boundaries (`-`, `.`, `_`, a space, a non-ASCII letter, a double quote), a token with one
//! foreign character inserted at each end and in the middle, the shortest value its member admits
//! and a value at the longest it admits.
//!
//! Every case drives the real `awsJson1_1` request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the sentences
//! asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::queue_absence_wording::{
    active_queue, entry_message_on, on_demand_stream, INVALID_ARGUMENT_EXCEPTION,
};
use crate::stream_tags::Emulator;

/// The `@length` maximum of `ReceiptHandle` (`smithy_query(query="shape",shape="ReceiptHandle")`
/// -> len 1..1024), which is where the longest row below sits.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// The batches of the surface, each with the rest of the
/// entry its own request-entry list declares: the visibility updates carry a
/// `VisibilityTimeoutSeconds` beside the handle (a value inside the `@range` 0..43200 it publishes,
/// so no row turns on that member), the restore and the acknowledgements the handle alone. Four of
/// them choose their sentence from the value's FORM; the dead-letter acknowledgement states one
/// fixed sentence for the class, which is the other half of the rule each row reads
/// ([`entry_message_on`]).
const CHOOSING_BATCHES: [&str; 5] = [
    "UpdateQueueRecordsVisibility",
    "UpdateDeadLetterQueueRecordsVisibility",
    "RestoreDeadLetterQueueRecords",
    "AcknowledgeQueueRecords",
    "AcknowledgeDeadLetterQueueRecords",
];

/// One entry of `operation`'s batch carrying `handle`.
fn entry(operation: &str, handle: &str) -> Value {
    if operation.contains("Visibility") {
        json!({ "ReceiptHandle": handle, "VisibilityTimeoutSeconds": 0 })
    } else {
        json!({ "ReceiptHandle": handle })
    }
}

/// The reported `Failed` list, each entry as the three facts it reports.
fn failed_entries(case: &str, response: &Value) -> Vec<(String, String, String)> {
    response["Failed"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a batch answers a Failed list, got {response}"))
        .iter()
        .map(|slot| {
            (
                slot["ReceiptHandle"].as_str().unwrap_or_default().to_string(),
                slot["ErrorCode"].as_str().unwrap_or_default().to_string(),
                slot["ErrorMessage"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The values the rows below carry, each paired with the row that names it. None of them is a
/// handle the queue ever issued, so every one is a resolution MISS whose report is the sentence
/// under test.
fn rows() -> Vec<(String, String)> {
    // The alphabet's own boundary characters, each as a one-character value: the ends of the three
    // ASCII-alphanumeric runs and the three symbols base64 adds to them.
    let mut rows: Vec<(String, String)> = ['0', '9', 'A', 'Z', 'a', 'z', '+', '/', '=']
        .into_iter()
        .map(|character| {
            (
                format!("the alphabet's own character {character:?}"),
                character.to_string(),
            )
        })
        .collect();
    // One character outside the alphabet, each next to one of those boundaries in ASCII or beyond
    // it altogether, so a value that is one character away from a token is on the other side of the
    // rule.
    for character in ['-', '.', '_', ' ', '*', '"', '\u{00e9}'] {
        rows.push((
            format!("the foreign character {character:?}"),
            character.to_string(),
        ));
    }
    // A token of the very form a receive mints, and the same token with one foreign character at
    // each end and in the middle.
    let minted = aws_smithy_types::base64::encode("d".repeat(64));
    rows.push(("a token of the form a receive mints".to_string(), minted.clone()));
    rows.push((
        "that token with a foreign character first".to_string(),
        format!("-{minted}"),
    ));
    rows.push((
        "that token with a foreign character last".to_string(),
        format!("{minted}-"),
    ));
    rows.push((
        "that token with a foreign character inside it".to_string(),
        format!("{}-{}", &minted[..8], &minted[8..]),
    ));
    // The bounds the member itself publishes: the shortest value it admits, in and outside the
    // alphabet, and the longest, likewise.
    rows.push(("the shortest token the member admits".to_string(), "Q".to_string()));
    rows.push((
        "a value at the longest the member admits, all alphabet".to_string(),
        "Q".repeat(MAX_RECEIPT_HANDLE_LENGTH),
    ));
    rows.push((
        "a value at the longest the member admits, one foreign character".to_string(),
        format!("-{}", "Q".repeat(MAX_RECEIPT_HANDLE_LENGTH - 1)),
    ));
    rows
}

/// RULE: every batch of the surface quotes a token-form value back and states the fixed
/// invalid-input sentence for every other value — over the alphabet's own boundaries and one
/// character past them.
#[tokio::test]
async fn the_form_of_the_value_selects_the_sentence() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "handle-form-wording").await;
    // A queue holding no record at all, so every value below is one this queue never issued rather
    // than one whose record has left flight.
    let queue = active_queue(&emulator, "setup", "handle-form-wording", &stream).await;

    for (row, handle) in rows() {
        for operation in CHOOSING_BATCHES {
            // The sentence the rule predicts for this value on this operation, computed from its
            // form and that operation's family rather than read off the emulator.
            let expected = entry_message_on(operation, &handle);
            let case = format!("{row} on {operation}");
            let answered = emulator
                .ok(
                    &case,
                    operation,
                    &json!({
                        "QueueARN": &queue,
                        "Entries": [entry(operation, &handle)],
                    }),
                )
                .await;
            assert_eq!(
                answered["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: expected nothing served, got {answered}"
            );
            assert_eq!(
                failed_entries(&case, &answered),
                vec![(
                    handle.clone(),
                    INVALID_ARGUMENT_EXCEPTION.to_string(),
                    expected.clone(),
                )],
                "case {case:?}: expected the entry reported as {expected:?}, got {answered}"
            );
        }
    }
}

/// RULE read over a BATCH: the choice is made per entry, so one batch mixing the two forms carries
/// both sentences, each beside the handle it belongs to, and the count of entries changes neither.
///
/// The rows differ along what the rule generalises over: how many entries the batch carries (each
/// bound of the `@length` 1..10 its member publishes) and which form sits in which slot.
#[tokio::test]
async fn one_batch_mixing_the_two_forms_carries_both_sentences() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "handle-form-batches").await;
    let queue = active_queue(&emulator, "setup", "handle-form-batches", &stream).await;

    // Ten values alternating between the two forms, so a batch of any length drawn from the front
    // of this list carries both and the slots differ from each other.
    let carried: Vec<String> = (0..10)
        .map(|position| {
            if position % 2 == 0 {
                format!("dG9rZW5oYW5kbGU{position}")
            } else {
                format!("unissued-handle-{position:02}")
            }
        })
        .collect();

    for count in [1_usize, 2, 10] {
        for operation in CHOOSING_BATCHES {
            let case = format!("{count} entries on {operation}");
            let entries: Vec<Value> = carried[..count]
                .iter()
                .map(|handle| entry(operation, handle))
                .collect();
            let answered = emulator
                .ok(
                    &case,
                    operation,
                    &json!({ "QueueARN": &queue, "Entries": entries }),
                )
                .await;
            let expected: Vec<(String, String, String)> = carried[..count]
                .iter()
                .map(|handle| {
                    (
                        handle.clone(),
                        INVALID_ARGUMENT_EXCEPTION.to_string(),
                        entry_message_on(operation, handle),
                    )
                })
                .collect();
            assert_eq!(
                failed_entries(&case, &answered),
                expected,
                "case {case:?}: expected each entry reported from its own value, got {answered}"
            );
        }
    }
}
