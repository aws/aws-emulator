// SPDX-License-Identifier: CC0-1.0

//! What a batch entry of the queue record surface reports for a receipt handle the addressed queue
//! never ISSUED, over DRAWN batches rather than written ones.
//!
//! RULE: the report for one entry is a function of that entry's OWN value, and of nothing else. The
//! entry is reported inside a 200 — "the result for
//! each entry is reported individually in the response" (`UpdateQueueRecordsVisibility`) — with its
//! `ReceiptHandle` echoed, under the one `ErrorCode` of the four its member documents that is about
//! the value it carried ("One of ResourceNotFoundException, InvalidArgumentException,
//! ThrottlingException, or InternalFailureException",
//! `smithy_query(query="shape",shape="UpdateQueueRecordsVisibilityErrorEntry")`), and in the
//! sentence the FORM of its own value earns on every batch of the surface — a value written entirely
//! in
//! the alphabet a receive hands a handle out in quoted back, every other value in one fixed
//! sentence — whichever record path the operation addresses. Nothing of the batch AROUND the
//! entry may enter it: not how many entries the batch carries, not which position the entry sits
//! in, not how often its value repeats, and not what a sibling entry carried.
//!
//! The written suites pin the sentence per class
//! ([`crate::queue_absence_wording`], [`crate::queue_visibility_handle_classes`]); this one draws the
//! batches, so the invariant is checked over compositions nobody wrote down: any mixture of the
//! written forms, in any order, with any value repeated, at any length the `Entries` member admits
//! (`@length` 1..10). The oracle is the one the written suites use
//! ([`crate::queue_absence_wording::entry_message_on`]), so the two cannot disagree about
//! what a value earns from the operation that reported it.
//!
//! The generator draws from a fixed seed, printed in every case, so a failure is reproduced by
//! re-running the suite; the case count is bounded and nothing is written to disk.

use serde_json::{json, Value};

use crate::queue_absence_wording::{
    active_queue, entry_message_on, on_demand_stream, INVALID_ARGUMENT_EXCEPTION,
};
use crate::stream_tags::Emulator;

/// The most entries one batch of this surface may carry
/// (`smithy_query(query="shape",shape="UpdateQueueRecordsVisibilityRequestEntryList")` -> `@length`
/// 1..10, the same on each request-entry list of the surface).
const MAX_ENTRIES_PER_BATCH: usize = 10;

/// The longest a receipt handle a request carries may be
/// (`smithy_query(query="shape",shape="ReceiptHandle")` -> `@length` 1..1024), which is the length
/// one of the drawn values below sits at.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// The seed the batches below are drawn from, printed in every case this suite names so a failure is
/// reproduced by re-running it. 32 bytes, as the generator's RNG takes.
const DRAWN_SEED: &str = "kinesis-queue-entry-fault-invari";

/// How many batches are drawn: bounded, so the suite covers a spread of compositions without turning
/// into a long run.
const DRAWN_BATCHES: usize = 12;

/// Every batch operation that names a record by its receipt handle,
/// each with the record path it addresses: the ones whose names say DEAD LETTER address the queue's
/// dead-letter records, the others its own.
const BATCH_OPERATIONS: [&str; 5] = [
    "UpdateQueueRecordsVisibility",
    "UpdateDeadLetterQueueRecordsVisibility",
    "RestoreDeadLetterQueueRecords",
    "AcknowledgeQueueRecords",
    "AcknowledgeDeadLetterQueueRecords",
];

/// One entry of `operation`'s batch carrying `handle`, with the rest of the members that entry shape
/// requires: the two visibility updates take a `VisibilityTimeoutSeconds` beside the handle (a value
/// inside the `@range` 0..43200 it publishes, so no case turns on that member), the restore takes
/// the handle alone.
fn entry(operation: &str, handle: &str) -> Value {
    if operation.contains("Visibility") {
        json!({ "ReceiptHandle": handle, "VisibilityTimeoutSeconds": 0 })
    } else {
        json!({ "ReceiptHandle": handle })
    }
}

/// The values a drawn batch is composed of: every one of them a value the queue below holds no
/// record under and never issued a handle for, spanning the written forms a caller can send and the
/// bounds its own member publishes — each published length bound, values carrying each
/// character no encoded token does (a hyphen, a dot, a space, an underscore), a complete encoded
/// token, an unterminated group of the same alphabet, a token of the very form a receive mints, and
/// a value that is ITSELF a sentence, so a drawn case covers a value whose own text could
/// be mistaken for the template.
fn drawn_value_pool() -> Vec<String> {
    vec![
        "h".to_string(),
        "A".repeat(MAX_RECEIPT_HANDLE_LENGTH),
        "receipt-handle-this-queue-never-issued".to_string(),
        "handle.00".to_string(),
        "no such handle".to_string(),
        "queue_receipt_handle".to_string(),
        "cmVjZWlwdC1oYW5kbGUtbm9uZQ==".to_string(),
        "cmVjZWlwdC1oYW5kbGU".to_string(),
        aws_smithy_types::base64::encode("c".repeat(64)),
        "The input receipt handle is invalid.".to_string(),
    ]
}

/// The drawn cases: for each one, the entries of a single request as indices into
/// [`drawn_value_pool`].
///
/// The list length is drawn over the whole range the member publishes (1..=10), the entries are
/// drawn WITH repetition and in any order, so a drawn case covers any mixture of the written forms,
/// any repetition of one value, and any position for each. Nothing is written to disk: failure
/// persistence is off and a case is a plain vector.
fn drawn_batches(pool_size: usize) -> Vec<Vec<usize>> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "seed {DRAWN_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is the caller's below, which draws one value tree per case; what this
            // configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );

    let indices: Vec<usize> = (0..pool_size).collect();
    let strategy = proptest::collection::vec(
        proptest::sample::select(indices),
        1..=MAX_ENTRIES_PER_BATCH,
    );
    (0..DRAWN_BATCHES)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be generated: {error}")
                })
                .current()
        })
        .collect()
}

/// Whatever a drawn batch is composed of, every entry of it is reported in `Failed` inside a 200
/// echoing its own handle, under `InvalidArgumentException`, and in the sentence the FORM of its own
/// value earns — the same report the same value earns
/// in a batch of one, in a batch of ten, in any position, and beside a sibling entry of the other
/// written form.
#[tokio::test]
async fn a_drawn_batch_reports_every_entry_from_its_own_handle() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "entry-fault-drawn").await;
    // A queue holding no record at all, so every value drawn below is a handle this queue never
    // issued rather than one whose record has left flight.
    let queue = active_queue(&emulator, "setup", "entry-fault-drawn", &stream).await;

    let pool = drawn_value_pool();
    for (case_index, drawn) in drawn_batches(pool.len()).into_iter().enumerate() {
        let carried: Vec<&str> = drawn.iter().map(|index| pool[*index].as_str()).collect();
        for operation in BATCH_OPERATIONS {
            let case = format!(
                "seed {DRAWN_SEED:?} case {case_index} on {operation} ({} entries, forms {drawn:?})",
                carried.len()
            );
            let entries: Vec<Value> = carried
                .iter()
                .map(|handle| entry(operation, handle))
                .collect();
            let response = emulator
                .ok(
                    &case,
                    operation,
                    &json!({ "QueueARN": &queue, "Entries": entries }),
                )
                .await;

            // The invariant, computed from the drawn case rather than read off the emulator: each
            // entry is reported for the value IT carried, in the order the request listed them.
            let expected: Vec<(String, String, String)> = carried
                .iter()
                .map(|handle| {
                    (
                        (*handle).to_string(),
                        INVALID_ARGUMENT_EXCEPTION.to_string(),
                        entry_message_on(operation, handle),
                    )
                })
                .collect();
            let reported: Vec<(String, String, String)> = response["Failed"]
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
                .collect();
            assert_eq!(
                reported, expected,
                "case {case}: expected every entry reported from its own handle, got {reported:?}"
            );
            assert_eq!(
                response["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case}: expected no entry of the batch to succeed, got {response}"
            );
        }
    }
}
