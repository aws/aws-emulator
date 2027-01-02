// SPDX-License-Identifier: CC0-1.0

//! Whether the SIZE of a queue-record batch, or an entry's place in it, changes what that entry
//! reports for a receipt handle the addressed queue holds no record under — driven end to end over
//! the wire.
//!
//! RULE: a batch operation of the queue record surface decides every entry on that entry's OWN
//! value, so a batch carrying `n` unresolvable receipt handles answers HTTP 200 — "the result for
//! each entry is reported individually in the response"
//! (`smithy_query(query="operation",operation="AcknowledgeDeadLetterQueueRecords")`) — with
//! exactly `n` `Failed` elements in the order the request listed the entries, each echoing the
//! handle ITS entry carried, under the one `ErrorCode` of the four its member documents that is
//! about the value an entry held (`InvalidArgumentException`) and the sentence its own operation
//! family and value form earn
//! ([`crate::queue_absence_wording::entry_message_on`]), beside an
//! empty `Successful`. Nothing about the batch AROUND an entry reaches its report: not how many
//! entries it carries, anywhere in the range the request-entry list admits
//! (`smithy_query(query="shape",shape="AcknowledgeDeadLetterQueueRecordsRequestEntryList")` ->
//! `@length` 1..10, the same on each request-entry list of the surface), and not which position
//! the entry sits in.
//!
//! RULE, the precedence INSIDE one entry of a visibility update: the receipt handle is resolved
//! first and the timeout the entry asks for only after it, so an entry whose handle names no
//! record of the queue reports the handle whatever its `VisibilityTimeoutSeconds` is — at each
//! bound of the range that member publishes
//! (`smithy_query(query="shape",shape="UpdateDeadLetterQueueRecordsVisibilityRequestEntry")` ->
//! `@range` 0..43200), one step past each, and well past — and it reports it on every entry of a
//! batch filled to the top of the entry count, not only on the first.
//!
//! The written suites beside this one pin the sentence per value FORM over batches of one
//! ([`crate::queue_absence_wording`], [`crate::acknowledgement_entry_wording`]) and over drawn
//! batches of the three non-acknowledgement operations
//! ([`crate::queue_entry_fault_invariance`]); this one pins the ENTRY COUNT over all five batch
//! operations of the surface, the two acknowledgements included, and reads the sentence off the
//! same crate-wide oracle the others do, so none of them can disagree about what a value earns.
//!
//! Every case drives the real `awsJson1_1` request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the status, the code
//! and the message asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::queue_absence_wording::{
    active_queue, entry_message_on, on_demand_stream, INVALID_ARGUMENT_EXCEPTION,
};
use crate::stream_tags::Emulator;

/// The five batch operations of the queue record surface, each with whether its request entry
/// carries a `VisibilityTimeoutSeconds` beside the handle: the two visibility updates take that
/// member (`@required` on their entry shapes), the two acknowledgements and the restore take the
/// receipt handle alone.
const BATCH_OPERATIONS: [(&str, bool); 5] = [
    ("AcknowledgeQueueRecords", false),
    ("AcknowledgeDeadLetterQueueRecords", false),
    ("UpdateQueueRecordsVisibility", true),
    ("UpdateDeadLetterQueueRecordsVisibility", true),
    ("RestoreDeadLetterQueueRecords", false),
];

/// The two visibility updates among them, which are the operations whose entry carries a timeout
/// beside the handle and therefore the ones the precedence rule is about.
const VISIBILITY_UPDATES: [&str; 2] = [
    "UpdateQueueRecordsVisibility",
    "UpdateDeadLetterQueueRecordsVisibility",
];

/// How many entries one batch of this surface may carry
/// (`smithy_query(query="shape",shape="AcknowledgeDeadLetterQueueRecordsRequestEntryList")` ->
/// `@length` 1..10, the same on each request-entry list of the surface).
const ENTRY_COUNT_BOUNDS: (usize, usize) = (1, 10);

/// The range `VisibilityTimeoutSeconds` publishes
/// (`smithy_query(query="shape",shape="UpdateDeadLetterQueueRecordsVisibilityRequestEntry")` ->
/// `@range` min 0 max 43200, the same on its live sibling).
const VISIBILITY_TIMEOUT_BOUNDS: (i64, i64) = (0, 43_200);

/// A timeout inside the range above, for the batches whose subject is the entry COUNT rather than
/// the timeout, so no case of that table turns on this member.
const INSIDE_THE_RANGE: i64 = 30;

/// A receipt handle the queue below holds no record under and never issued one for, distinct per
/// position so the echo pins WHICH entry each reported element belongs to.
///
/// The positions alternate between the two forms a caller can send: a word no encoding of this
/// service produces, and a complete token of the alphabet a handle is handed out in
/// (`QueueRecord$ReceiptHandle`) that no receive ever minted — so a batch covers both forms
/// whatever its length.
fn unissued_handle(position: usize) -> String {
    if position.is_multiple_of(2) {
        format!("handle-this-queue-never-issued-{position}")
    } else {
        aws_smithy_types::base64::encode(format!("never-issued-{position}"))
    }
}

/// One entry of `operation`'s batch carrying `handle`, with the rest of the members that entry
/// shape requires.
fn entry(operation: &str, handle: &str, visibility_timeout_seconds: i64) -> Value {
    let takes_timeout = BATCH_OPERATIONS
        .iter()
        .any(|(name, timeout)| *name == operation && *timeout);
    if takes_timeout {
        json!({
            "ReceiptHandle": handle,
            "VisibilityTimeoutSeconds": visibility_timeout_seconds,
        })
    } else {
        json!({ "ReceiptHandle": handle })
    }
}

/// The reported `Failed` list, each element as the three facts it reports: the handle it echoes,
/// the code it carries and the sentence beside it.
fn failed_entries(case: &str, response: &Value) -> Vec<(String, String, String)> {
    response["Failed"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a batch answers a Failed list, got {response}"))
        .iter()
        .map(|element| {
            (
                element["ReceiptHandle"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                element["ErrorCode"].as_str().unwrap_or_default().to_string(),
                element["ErrorMessage"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The report every entry of a batch of `handles` must carry on `operation`: its own handle, the
/// one code and the sentence that operation's own family words this fault in — the FORM of the
/// value for the batches that choose per value, and the one fixed sentence of the class for the
/// dead-letter acknowledgement — in the order the request listed the entries.
fn expected_reports(operation: &str, handles: &[String]) -> Vec<(String, String, String)> {
    handles
        .iter()
        .map(|handle| {
            (
                handle.clone(),
                INVALID_ARGUMENT_EXCEPTION.to_string(),
                entry_message_on(operation, handle),
            )
        })
        .collect()
}

/// RULE: however many entries a batch of the record surface carries, every one of them whose
/// receipt handle the addressed queue holds no record under is reported in `Failed` inside the 200
/// under the one code and the sentence its own value form earns, echoing its own handle,
/// in the order the request listed them — and nothing is reported successful.
///
/// The rows differ along what the rule generalises over: the number of entries the batch carries,
/// at each bound of the range the request-entry list publishes and inside it, and which batch
/// operation of the surface reported them — both record paths and both operation families among
/// them.
#[tokio::test]
async fn a_batch_of_any_length_reports_one_element_per_unresolvable_entry() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "entry-count-bounds").await;
    // A queue holding no record at all, so every value below is a handle this queue never issued
    // rather than one whose delivery is over.
    let queue = active_queue(&emulator, "setup", "entry-count-bounds", &stream).await;

    let (fewest, most) = ENTRY_COUNT_BOUNDS;
    // The counts: each published bound of the list, one step inside each, and its middle.
    let counts = [fewest, fewest + 1, most / 2, most - 1, most];
    for count in counts {
        let handles: Vec<String> = (0..count).map(unissued_handle).collect();
        for (operation, _) in BATCH_OPERATIONS {
            let case = format!("{operation} with {count} unresolvable entries");
            let entries: Vec<Value> = handles
                .iter()
                .map(|handle| entry(operation, handle, INSIDE_THE_RANGE))
                .collect();
            let response = emulator
                .ok(
                    &case,
                    operation,
                    &json!({ "QueueARN": &queue, "Entries": entries }),
                )
                .await;
            let expected = expected_reports(operation, &handles);
            let reported = failed_entries(&case, &response);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            assert_eq!(
                response["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: expected no entry of the batch served, got {response}"
            );
        }
    }
}

/// The timeouts a full batch of a visibility update asks for below: each bound of the range the
/// member publishes, one step inside each, one step PAST each, and far past each — as many values
/// as the entry count's upper bound, so one request covers the whole spread at the top of the
/// batch size.
fn timeouts_across_the_range() -> Vec<i64> {
    let (least, most) = VISIBILITY_TIMEOUT_BOUNDS;
    vec![
        least,
        least + 1,
        most / 2,
        most - 1,
        most,
        least - 1,
        most + 1,
        least - most,
        most * 2,
        i64::from(i32::MAX),
    ]
}

/// RULE: a visibility update resolves an entry's receipt handle BEFORE the timeout that entry asks
/// for, so an entry whose handle names no record of the addressed queue reports the handle — never
/// the timeout — whatever value its `VisibilityTimeoutSeconds` carries, and it does so on every
/// entry of a batch filled to the top of the entry count rather than only on the first.
///
/// The entries differ along what the rule generalises over: where the timeout sits relative to the
/// range its member publishes — at each bound, one step inside each, one step past each, and far
/// past each — with the two visibility updates, one per record path, as the operations.
#[tokio::test]
async fn a_visibility_update_reports_the_handle_whatever_timeout_the_entry_asks_for() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "handle-before-timeout").await;
    let queue = active_queue(&emulator, "setup", "handle-before-timeout", &stream).await;

    let timeouts = timeouts_across_the_range();
    let (_, most) = ENTRY_COUNT_BOUNDS;
    assert_eq!(
        timeouts.len(),
        most,
        "case \"the timeout spread\": expected one timeout per entry of a full batch, got {}",
        timeouts.len()
    );
    let handles: Vec<String> = (0..timeouts.len()).map(unissued_handle).collect();

    for operation in VISIBILITY_UPDATES {
        let case = format!("{operation} with unresolvable handles across the timeout range");
        let entries: Vec<Value> = handles
            .iter()
            .zip(&timeouts)
            .map(|(handle, timeout)| entry(operation, handle, *timeout))
            .collect();
        let response = emulator
            .ok(
                &case,
                operation,
                &json!({ "QueueARN": &queue, "Entries": entries }),
            )
            .await;
        let expected = expected_reports(operation, &handles);
        let reported = failed_entries(&case, &response);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the handle reported for every timeout {timeouts:?}, got \
             {reported:?}"
        );
        assert_eq!(
            response["Successful"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected no entry of the batch served, got {response}"
        );
    }
}
