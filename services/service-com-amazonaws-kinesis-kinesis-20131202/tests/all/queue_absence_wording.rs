// SPDX-License-Identifier: CC0-1.0

//! How a QUEUE operation words the refusal of a request it cannot serve, end to end over the
//! wire: a `QueueARN` this account and Region hold no queue under, a `QueueARN` that is no
//! well-formed queue ARN at all, and a batch entry whose receipt handle the queue never issued.
//!
//! RULE: what a queue refusal SAYS follows the operation the request reached and the fault it
//! carries, and every sentence is built from the request and this account alone:
//!
//! * the queue RECORD surface — the five batch operations and the two receives
//!   (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords,ReceiveQueueRecords,ReceiveDeadLetterQueueRecords")`
//!   -> a required `QueueARN` and `ResourceNotFoundException` on every one) answers a lookup that
//!   finds no queue with HTTP 400, `ResourceNotFoundException` and ONE FIXED sentence carrying no
//!   part of the request and no part of this emulator's state: neither the resource identifier
//!   the ARN named nor the account serving it;
//! * the queue CONTROL plane (`DescribeQueue`, `UpdateQueue`, `DeleteQueue`) answers the same miss
//!   in the sentence this service words a missing resource of its own with, which names the
//!   resource the ARN addressed and the account that holds none under it;
//! * a `QueueARN` the member's own expression admits and this request cannot address a queue by
//!   — one the queue ARN grammar does not admit, or one of another Region, which is the
//!   requirement held to once the value reads as a queue ARN at all — is refused by a HANDLER on
//!   its FORM, as `InvalidArgumentException`, naming the part of the grammar it breaks and
//!   quoting no part of the value;
//! * a batch entry whose receipt handle is not one the queue holds a record under is reported
//!   inside a 200 under `Failed`, with the `ErrorCode` of the four its own member documents that
//!   is about the value the entry carried (`InvalidArgumentException`) and the sentence the
//!   operation's own family words that fault in: the visibility updates and the restore state the
//!   sentence the FORM of the value earns — a value written entirely in the alphabet a receive
//!   hands a handle out in is quoted back, and any other value earns the fixed invalid-input
//!   sentence, on either record path — while the dead-letter acknowledgement states ONE fixed
//!   sentence for that whole class, quoting nothing. The handle the entry carried is reported
//!   beside the message in its own member either way.
//!
//! The rows differ along what the rules generalise over: which operation the request reached
//! (every queue operation taking a `QueueARN`), HOW the queue fails to exist — never created,
//! created and removed, named by a `QueueName` rather than by the identifier a create minted, and
//! addressed in another Region, under another account or in another partition — the shape of the
//! identifier, from a short name to one at the longest a name of this service may be, which part
//! of the ARN grammar a malformed identifier breaks, and which batch operation reports an entry.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses, codes
//! and messages asserted here are the ones a client sees.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::RegionalName;

use crate::stream_tags::{error_code, error_message, poll_until_active, Emulator, REGION};

/// The modelled error a queue operation refuses an absent queue with
/// (`smithy_query(query="operation",operation="ReceiveQueueRecords")` lists
/// `ResourceNotFoundException` with `httpError` 400).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The modelled parameter error the record surface refuses a value it cannot use with, and the
/// `ErrorCode` a batch entry carries for a handle it cannot act on.
pub(crate) const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// AWS's sentence for a `QueueARN` naming a queue that does not exist on the record surface —
/// spelled out here, rather than borrowed from the crate, so the case pins the WORDING a client
/// matches on. Entirely fixed text: it quotes no identifier and no account.
const ABSENT_QUEUE_MESSAGE: &str = "The specified queue does not exist.";

/// The sentence a queue record operation carries for a receipt handle the queue holds no record
/// under whose value is written as no token a receive hands a handle out as — one it never issued,
/// one a caller mangled, one another queue issued. Entirely fixed text. Spelled out here rather
/// than borrowed from the crate, so the case pins the WORDING a client matches on.
pub(crate) const INPUT_HANDLE_INVALID_MESSAGE: &str = "The input receipt handle is invalid.";

/// The sentence a queue record operation carries for a value written AS one of those
/// tokens that the queue holds no record under: fixed text around the value the entry carried,
/// quoted back exactly as the request spelled it.
pub(crate) fn quoted_handle_message(handle: &str) -> String {
    format!("The input receipt handle \"{handle}\" is not a valid receipt handle.")
}

/// Whether `value` is written AS one of the opaque tokens a receive hands a receipt handle out as
/// — a non-empty value drawn entirely from the alphabet that codec uses, the ASCII alphanumerics
/// and the three symbols base64 adds to them. Spelled out here rather than borrowed from the
/// crate, so a case states the alphabet it expects the selection to be made on.
pub(crate) fn written_as_a_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '='))
}

/// The sentence any operation of the record surface reports for an entry carrying `handle`, a value
/// the addressed queue holds no record under: a value written as one of those tokens is quoted
/// back, and any other value earns the fixed invalid-input sentence — the same choice on every
/// batch of the surface and on either record path.
pub(crate) fn unresolvable_handle_message(handle: &str) -> String {
    if written_as_a_token(handle) {
        quoted_handle_message(handle)
    } else {
        INPUT_HANDLE_INVALID_MESSAGE.to_string()
    }
}

/// The batch that addresses the queue's DEAD-LETTER records, named here because several suites
/// drive both record paths from one table.
pub(crate) const DEAD_LETTER_ACKNOWLEDGEMENT: &str = "AcknowledgeDeadLetterQueueRecords";

/// The sentence the DEAD-LETTER acknowledgement reports such an entry in: ONE fixed sentence for
/// the whole class, quoting no value back whatever the handle the entry carried is written like.
/// Spelled out here rather than borrowed from the crate, so the case pins the WORDING a client
/// matches on.
pub(crate) const DEAD_LETTER_HANDLE_NOT_VALID_MESSAGE: &str = "The receipt handle is not valid.";

/// The sentence `operation` reports an entry carrying `handle` in, a value the addressed queue
/// holds no record under: the dead-letter acknowledgement states the one fixed sentence of the
/// class ([`DEAD_LETTER_HANDLE_NOT_VALID_MESSAGE`]), and every other batch of the surface selects
/// on the FORM of the value ([`unresolvable_handle_message`]).
pub(crate) fn entry_message_on(operation: &str, handle: &str) -> String {
    if operation == DEAD_LETTER_ACKNOWLEDGEMENT {
        return DEAD_LETTER_HANDLE_NOT_VALID_MESSAGE.to_string();
    }
    unresolvable_handle_message(handle)
}

/// The `@length` maximum of `QueueName` (`smithy_query(query="shape",shape="QueueName")` -> len
/// 1..128, pattern `^[a-zA-Z0-9_.-]+$`), which is the longest resource identifier a queue ARN of
/// this service carries.
const MAX_QUEUE_NAME_LENGTH: usize = 128;

/// An account id that is not this emulator's, in the `\d{12}` form every ARN member's modelled
/// pattern requires in that position.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// A Region that is not the one the requests below are signed for.
const ANOTHER_REGION: &str = "us-west-2";

/// A queue ARN of `region` and `account` in `partition` naming the resource `resource`, which is
/// the form `QueueARN`'s own expression admits (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`).
fn queue_arn_of(partition: &str, region: &str, account: &str, resource: &str) -> String {
    format!("arn:{partition}:kinesis:{region}:{account}:queue/{resource}")
}

/// A queue ARN of this emulator's account in this Region, naming `resource`.
fn queue_arn(resource: &str) -> String {
    queue_arn_of("aws", REGION, engine::EMULATOR_ACCOUNT_ID, resource)
}

/// The queue RECORD operations: the five that carry a batch of `Entries` and the two receives,
/// each with the rest of a request its own input shape requires
/// (`smithy_query(query="operation",…)`: `Entries` of 1..10, each entry a `ReceiptHandle` and,
/// for the visibility updates, a `VisibilityTimeoutSeconds`).
///
/// The receives name the shortest wait their `WaitTimeSeconds` admits (`@range 1..20`), so a case
/// that expects no record never waits a long poll out.
///
/// `pub(crate)` because the surface is the SAME set wherever a suite reads a rule of it: a sibling
/// suite asks here rather than enumerating the seven operations again
/// (`crate::queue_arn_region_precedence`).
pub(crate) fn record_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ReceiveQueueRecords", json!({ "WaitTimeSeconds": 1 })),
        (
            "ReceiveDeadLetterQueueRecords",
            json!({ "WaitTimeSeconds": 1 }),
        ),
        (
            "AcknowledgeQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
        (
            "UpdateQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 0 }]
            }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 0 }]
            }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
    ]
}

/// The queue CONTROL plane operations that address a queue by its `QueueARN`: the read, the
/// update (whose `QueueAttributes` is `@required`) and the delete.
fn control_plane_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("DescribeQueue", json!({})),
        (
            "UpdateQueue",
            json!({ "QueueAttributes": { "VisibilityTimeoutSeconds": 45 } }),
        ),
        ("DeleteQueue", json!({})),
    ]
}

/// The five batch operations of the record surface, each with one entry of the shape its own
/// request-entry list declares.
fn batch_operations() -> Vec<(&'static str, Value)> {
    record_operations()
        .into_iter()
        .filter(|(_, template)| template.get("Entries").is_some())
        .collect()
}

/// One request for an operation against `arn`: the operation's own required members, with the ARN
/// the case addresses filled in.
fn request(template: &Value, arn: &str) -> Value {
    let mut body = template.clone();
    body["QueueARN"] = json!(arn);
    body
}

/// One data stream in the on-demand capacity mode queues are supported on, waited for until the
/// service reports it `ACTIVE`; answers its `StreamARN`.
pub(crate) async fn on_demand_stream(emulator: &Emulator, case: &str, name: &str) -> String {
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
/// waited for: the instant its create armed the transition for is brought forward, which is what
/// the clock does for it on its own, so a case never waits a span out.
pub(crate) async fn active_queue(
    emulator: &Emulator,
    case: &str,
    name: &str,
    stream_arn: &str,
) -> String {
    let created = emulator
        .ok(
            case,
            "CreateQueue",
            &json!({
                "QueueName": name,
                "StreamConfigurationList": [{ "StreamARN": stream_arn }],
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

/// Make the removal a delete armed for the queue `name` fall due AT ONCE — what the clock does for
/// it once the removal span has passed — so a case can address a queue that no longer exists
/// without waiting that span out.
fn settle_removal(emulator: &Emulator, case: &str, name: &str) {
    let store = emulator.store();
    let mut held = store.lock();
    let queue = held
        .queues
        .get_mut(&RegionalName::new(REGION, name))
        .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
    queue.deleted_at = Some(SystemTime::now());
}

/// The resource identifier `arn` addresses: the segment after the last `/`.
fn resource_in(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, resource)| resource)
}

/// Every well-formed `QueueARN` this account and Region hold no queue under, each with the case it
/// stands for: `held` is the ARN of a queue the account DOES hold, `removed` one whose removal has
/// fallen due.
fn absent_queue_arns(held: &str, removed: &str) -> Vec<(&'static str, String)> {
    let held_resource = resource_in(held).to_string();
    vec![
        ("a queue that was never created", queue_arn("never-created")),
        (
            "a queue whose removal has fallen due",
            removed.to_string(),
        ),
        (
            "the held queue's name rather than the identifier its create minted",
            queue_arn("held"),
        ),
        (
            "the held queue's identifier under another account",
            queue_arn_of("aws", REGION, ANOTHER_ACCOUNT, &held_resource),
        ),
        (
            "the held queue's identifier in another partition",
            queue_arn_of(
                "aws-us-gov",
                REGION,
                engine::EMULATOR_ACCOUNT_ID,
                &held_resource,
            ),
        ),
        (
            "a resource identifier at the longest a name of this service may be",
            queue_arn(&"q".repeat(MAX_QUEUE_NAME_LENGTH)),
        ),
    ]
}

/// The two queues every case below is set up against: one this account and Region hold, and one
/// whose removal has fallen due. Answers both ARNs.
async fn held_and_removed_queues(emulator: &Emulator, stream: &str) -> (String, String) {
    let held = active_queue(emulator, "setup", "held", stream).await;
    let removed = active_queue(emulator, "setup", "removed", stream).await;
    emulator
        .ok("setup", "DeleteQueue", &json!({ "QueueARN": &removed }))
        .await;
    settle_removal(emulator, "setup", "removed");
    (held, removed)
}

/// Every operation of the queue RECORD surface refuses a `QueueARN` naming no queue of this
/// account and Region with the one fixed sentence, whatever operation it reached and however the
/// queue fails to exist.
#[tokio::test]
async fn the_record_surface_refuses_an_absent_queue_with_one_fixed_sentence() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-absence").await;
    let (held, removed) = held_and_removed_queues(&emulator, &stream).await;

    for (row, arn) in absent_queue_arns(&held, &removed) {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let (status, response) = emulator.call(operation, &request(&template, &arn)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the not-found refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, RESOURCE_NOT_FOUND_EXCEPTION,
                "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} in {response}"
            );
            let message = error_message(&response);
            assert_eq!(
                message, ABSENT_QUEUE_MESSAGE,
                "case {case}: expected {ABSENT_QUEUE_MESSAGE:?}, got {message:?}"
            );
            // The same requirement read the other way: the sentence quotes nothing of the request
            // and nothing of this account.
            assert!(
                !message.contains(engine::EMULATOR_ACCOUNT_ID),
                "case {case}: expected the account id to be withheld, got {message:?}"
            );
            let resource = resource_in(&arn);
            assert!(
                !message.contains(resource),
                "case {case}: expected the identifier {resource:?} to be withheld, got {message:?}"
            );
        }
    }
}

/// The queue CONTROL plane states the same miss in this service's own missing-resource sentence,
/// which names the resource the ARN addressed and the account holding none under it — so the
/// wording follows the OPERATION the request reached, not the word "queue".
#[tokio::test]
async fn the_control_plane_refuses_an_absent_queue_naming_the_resource_it_addressed() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-absence-control").await;
    let (held, removed) = held_and_removed_queues(&emulator, &stream).await;

    for (row, arn) in absent_queue_arns(&held, &removed) {
        for (operation, template) in control_plane_operations() {
            let case = format!("{operation}/{row}");
            let (status, response) = emulator.call(operation, &request(&template, &arn)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the not-found refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, RESOURCE_NOT_FOUND_EXCEPTION,
                "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = format!(
                "Queue {} under account {} not found.",
                resource_in(&arn),
                engine::EMULATOR_ACCOUNT_ID
            );
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The contrast: a queue this account and Region DO hold earns no not-found refusal from any of
/// the same operations, so the sentences above report the LOOKUP and not the operation.
///
/// The destructive one is last, and its own answer is the proof that the ARN resolved.
#[tokio::test]
async fn a_held_queue_earns_no_not_found_refusal_from_any_queue_operation() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-presence").await;
    let held = active_queue(&emulator, "setup", "held", &stream).await;

    let mut operations = record_operations();
    operations.extend(control_plane_operations());
    // The delete removes the queue every other row addresses, so it runs once the rest have.
    operations.sort_by_key(|(operation, _)| *operation == "DeleteQueue");
    for (operation, template) in operations {
        let (status, response) = emulator.call(operation, &request(&template, &held)).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected a held queue to be served, got {status} with body \
             {response}"
        );
        let message = error_message(&response);
        assert_ne!(
            message, ABSENT_QUEUE_MESSAGE,
            "case {operation}: expected no not-found refusal for a held queue, got {response}"
        );
    }
}

/// A `QueueARN` the member's own expression admits and this request cannot address a queue by
/// never reaches a lookup: a handler of the record surface refuses it on its FORM, naming the
/// part of the grammar it breaks — reproducing the submitted identifier for the clause that faults
/// the queue NAME it carries, and quoting no part of it for every clause that faults a segment of
/// the ARN's structure, where the value could not be read as an identifier at all, or where the
/// name it carries is past the length a name of this service may be and so is no name to quote.
///
/// The rows include an identifier whose NAME is malformed AND that is of another Region, which is
/// answered for the REGION: the Region a queue is scoped to is a requirement on the REQUEST, held to
/// once the value reads as a queue ARN structurally and ahead of the requirements on the identifier
/// that resource segment carries, which the ARN writes after the Region (RECORDED). A value whose
/// ARN STRUCTURE is wrong is answered for the structure, ahead of both.
#[tokio::test]
async fn a_malformed_queue_arn_is_refused_on_its_form() {
    let emulator = Emulator::new();

    // Each row: the case, an ARN inside `QueueARN`'s own `@length` and `@pattern` that names no
    // queue this request could reach, and the part of the grammar it breaks.
    let cases: Vec<(&str, String, String)> = vec![
        (
            "an extra path segment after the queue's identifier",
            format!("{}/extra", queue_arn("0123456789abcdef")),
            "queue name contains invalid characters.".to_string(),
        ),
        (
            "a resource identifier longer than a name of this service may be",
            queue_arn(&"q".repeat(MAX_QUEUE_NAME_LENGTH + 1)),
            "queue name contains invalid characters.".to_string(),
        ),
        (
            "an identifier longer than a name may be, in another Region",
            queue_arn_of(
                "aws",
                ANOTHER_REGION,
                engine::EMULATOR_ACCOUNT_ID,
                &"q".repeat(MAX_QUEUE_NAME_LENGTH + 1),
            ),
            format!("region must be '{REGION}'."),
        ),
        (
            "no Region at all",
            queue_arn_of("aws", "", engine::EMULATOR_ACCOUNT_ID, "a-queue"),
            "missing region.".to_string(),
        ),
        (
            "another Region than the one the request was signed for",
            queue_arn_of(
                "aws",
                ANOTHER_REGION,
                engine::EMULATOR_ACCOUNT_ID,
                "0123456789abcdef",
            ),
            format!("region must be '{REGION}'."),
        ),
        (
            "a resource that is not a queue's",
            format!(
                "arn:aws:kinesis:{REGION}:{account}:stream/s:{account}:queue/x",
                account = engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.".to_string(),
        ),
    ];
    for (row, arn, reason) in cases {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let (status, response) = emulator.call(operation, &request(&template, &arn)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the form refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            // The queue-name clause reproduces the submitted identifier, and withholds it where
            // the name it carries is past the length a name of this service may be.
            let quotes_value = reason == "queue name contains invalid characters."
                && !row.contains("longer than a name");
            let expected = if quotes_value {
                format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
            } else {
                format!("Value for parameter QueueARN is invalid. Reason: {reason}")
            };
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            // The same requirement read the other way: a clause faulting the ARN's structure
            // reflects no part of the submitted identifier back, and the clause faulting the queue
            // name reproduces the whole of it.
            assert_eq!(
                message.contains(&arn),
                quotes_value,
                "case {case}: expected the submitted value {}, got {message:?}",
                if quotes_value { "reproduced" } else { "withheld" }
            );
        }
    }
}

/// The value the slot at `position` of a batch below carries: one the queue holds no record under,
/// drawn in turn from the two WRITTEN forms this surface tells apart — values carrying a character
/// no encoded token does (a hyphen, a dot, a space, an underscore) and values written entirely in
/// the alphabet such a token draws on — each made distinct by the position it sits in.
///
/// One batch therefore carries several spellings of each form beside each other, so no slot's report
/// can turn on the form a SIBLING slot carried or on where in the batch it sat: every slot is
/// reported in the sentence its OWN value earns from the operation it reached
/// ([`unresolvable_handle_message`]).
fn unissued_slot_handle(position: usize) -> String {
    match position % 6 {
        0 => format!("unissued-handle-{position:02}"),
        1 => format!("unissued.handle.{position:02}"),
        2 => format!("unissued handle {position:02}"),
        3 => format!("unissued_handle_{position:02}"),
        4 => format!("dW5pc3N1ZWRoYW5kbGU{position:02}"),
        _ => format!(
            "{}{position:02}",
            aws_smithy_types::base64::encode("f".repeat(32))
        ),
    }
}

/// The sentence is the VALUE's, and not one batch size's nor one slot's: a batch
/// carrying one entry, a pair, and the ten its member admits report the same `ErrorCode` and the
/// sentence each slot's own value earns, on every batch operation of the record surface.
///
/// The rows span what the rule generalises over: the operation, the number of entries the batch
/// carries (each bound its `@length` 1..10 publishes and a count between them), which slot of the
/// batch is read back, and how the value in that slot is written
/// ([`unissued_slot_handle`]).
#[tokio::test]
async fn every_slot_of_a_batch_states_its_own_sentence_whatever_the_batch_carries() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-entry-counts").await;
    let held = active_queue(&emulator, "setup", "counted", &stream).await;

    // The bounds `Entries` publishes (`smithy_query(query="shape",
    // shape="UpdateQueueRecordsVisibilityRequestEntries")` -> `@length` 1..10), so the rows sit at
    // each end of the range the member admits, and at a count between them, rather than at a count
    // this corpus happened to send.
    for count in [1_usize, 2, 10] {
        for (operation, template) in batch_operations() {
            let case = format!("{operation}/{count} unissued entries");
            let mut body = request(&template, &held);
            let entry = body["Entries"][0].clone();
            let entries: Vec<Value> = (1..=count)
                .map(|position| {
                    let mut built = entry.clone();
                    built["ReceiptHandle"] = json!(unissued_slot_handle(position));
                    built
                })
                .collect();
            body["Entries"] = json!(entries);

            let response = emulator.ok(&case, operation, &body).await;
            assert_eq!(
                response["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case}: expected nothing to succeed, got {response}"
            );
            assert_eq!(
                response["Failed"].as_array().map(Vec::len),
                Some(count),
                "case {case}: expected one failed entry per entry sent, got {response}"
            );
            for position in 1..=count {
                let slot = &response["Failed"][position - 1];
                let carried = unissued_slot_handle(position);
                assert_eq!(
                    slot["ReceiptHandle"].as_str(),
                    Some(carried.as_str()),
                    "case {case}: expected slot {position} to name the handle it carried, got \
                     {response}"
                );
                assert_eq!(
                    slot["ErrorCode"].as_str(),
                    Some(INVALID_ARGUMENT_EXCEPTION),
                    "case {case}: expected {INVALID_ARGUMENT_EXCEPTION} in slot {position}, got \
                     {response}"
                );
                let expected = entry_message_on(operation, &carried);
                assert_eq!(
                    slot["ErrorMessage"].as_str(),
                    Some(expected.as_str()),
                    "case {case}: expected {expected:?} in slot {position}, got {response}"
                );
            }
        }
    }
}

/// A batch entry whose receipt handle is not one the queue holds a record under is reported
/// inside the 200, under the `ErrorCode` of the four its own member documents that is about the
/// value the entry carried, and in the sentence its operation's own family words that fault in —
/// over every batch operation of the surface, every way a handle names no record, and every way a
/// handle can be written.
///
/// For the visibility updates and the restore, what selects that sentence is the FORM of the value
/// and nothing else: a value written as one of the opaque tokens a receive hands a handle out as is
/// quoted back, on either record path, and any other value earns the fixed invalid-input sentence.
/// The dead-letter acknowledgement states its own fixed sentence for the whole class. Which of
/// several handles was rejected is read off the `ReceiptHandle` the entry reports beside it either
/// way.
#[tokio::test]
async fn a_receipt_handle_the_queue_never_issued_fails_its_entry_rather_than_the_request() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-handles").await;
    let held = active_queue(&emulator, "setup", "held", &stream).await;
    // A second queue, so a handle of ANOTHER queue is one of the rows: a handle belongs to the
    // queue that issued it.
    let sibling = active_queue(&emulator, "setup", "sibling", &stream).await;

    // Each row: the case and a handle the held queue holds no record under. The rows span how the
    // value is WRITTEN — a word, a word carrying a character no encoded token does, a hex digest, a
    // complete encoded token, an unterminated group of the same alphabet, and a token of the very
    // form a receive mints. The sibling queue's identifier is a handle of neither queue, so it is
    // one of the rows too.
    let sibling_resource = resource_in(&sibling).to_string();
    let minted_form = aws_smithy_types::base64::encode("f".repeat(64));
    let handles: Vec<(&str, String)> = vec![
        ("a handle the service never issued", "not-a-handle".to_string()),
        (
            "a handle carrying a character no encoded token does",
            "unissued_receipt_handle".to_string(),
        ),
        (
            "a hex digest of the length a handle folds one into",
            "0".repeat(64),
        ),
        (
            "another queue's identifier used as a handle",
            sibling_resource.clone(),
        ),
        (
            // Written the way this service hands a handle out: a complete encoded token, whose
            // payload here is the text `not-a-receipt-handle`.
            "an encoded token no receive handed out",
            "bm90LWEtcmVjZWlwdC1oYW5kbGU=".to_string(),
        ),
        (
            // The same alphabet and a payload that is text too, but the encoding is not
            // terminated.
            "an unterminated group of the same alphabet",
            "bm90LWlzc3VlZC1oZXJl".to_string(),
        ),
        (
            // A handle of the FORM this service mints: the encoding of a hex identifier, which a
            // receive hands out ([`crate::state::receipt_handle`]) — this one of a delivery no
            // queue made.
            "a handle of the form a receive hands out",
            minted_form.clone(),
        ),
        (
            // A token's alphabet broken by a space, which no encoded token carries.
            "a token interrupted by a space",
            "AQEB not a token".to_string(),
        ),
    ];
    for (row, handle) in handles {
        for (operation, template) in batch_operations() {
            let case = format!("{operation}/{row}");
            let expected = entry_message_on(operation, &handle);
            let mut body = request(&template, &held);
            body["Entries"][0]["ReceiptHandle"] = json!(handle);
            let response = emulator.ok(&case, operation, &body).await;
            assert_eq!(
                response["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case}: expected nothing to succeed, got {response}"
            );
            let failed = &response["Failed"][0];
            assert_eq!(
                failed["ReceiptHandle"].as_str(),
                Some(handle.as_str()),
                "case {case}: expected the entry to name the handle it carried, got {response}"
            );
            assert_eq!(
                failed["ErrorCode"].as_str(),
                Some(INVALID_ARGUMENT_EXCEPTION),
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {response}"
            );
            assert_eq!(
                failed["ErrorMessage"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected {expected:?}, got {response}"
            );
        }
    }
}

/// The `@length` maximum of `ReceiptHandle` (`smithy_query(query="shape",shape="ReceiptHandle")`
/// -> len 1..1024), which is the longest value one of the entries below carries.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// RULE read as an INVARIANT over the whole surface: the sentence an unresolvable receipt handle
/// earns is selected by the FAMILY the operation belongs to and, within the family that words it per
/// value, by the FORM of the value the entry held and by nothing else
/// — so the whole matrix of batch operations by value forms
/// answers exactly the SET of sentences those inputs predict, and nothing else varies it: not the
/// length of the value and not how many entries the batch carried.
///
/// The rows span what the rule generalises over in one pass — the five batch operations of the
/// record surface, both record paths among them, and values written every way a caller can write
/// one: a word, a value carrying characters no encoded token does, a complete encoded token, a
/// token of the very form a receive mints, a single character of either form, a value at the
/// longest the member admits, and a value that is ITSELF a sentence, so a case covers text that
/// could be mistaken for a template. The assertion is on the SET of sentences the matrix produced.
#[tokio::test]
async fn each_family_words_every_value_form_as_its_own_rule_says() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "one-sentence").await;
    let queue = active_queue(&emulator, "setup", "one-sentence", &stream).await;

    let minted_form = aws_smithy_types::base64::encode("e".repeat(64));
    let longest = "A".repeat(MAX_RECEIPT_HANDLE_LENGTH);
    // The values an entry carries, spanning both written forms and the bounds of its own member.
    let values: Vec<String> = vec![
        "handle-this-queue-never-issued".to_string(),
        "unissued handle".to_string(),
        "bm90LWEtcmVjZWlwdC1oYW5kbGU=".to_string(),
        minted_form,
        "a".to_string(),
        "~".to_string(),
        longest,
        INPUT_HANDLE_INVALID_MESSAGE.to_string(),
    ];

    let mut stated: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut predicted: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for value in &values {
        for (operation, template) in batch_operations() {
            let case = format!("{operation}/a value of {} characters", value.len());
            predicted.insert(entry_message_on(operation, value));
            let mut body = request(&template, &queue);
            body["Entries"][0]["ReceiptHandle"] = json!(value);
            let response = emulator.ok(&case, operation, &body).await;
            let failed = &response["Failed"][0];
            assert_eq!(
                failed["ErrorCode"].as_str(),
                Some(INVALID_ARGUMENT_EXCEPTION),
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {response}"
            );
            let message = failed["ErrorMessage"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: expected a sentence on the entry, got {response}")
                })
                .to_string();
            let expected = entry_message_on(operation, value);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            stated.insert(message);
        }
    }

    assert_eq!(
        stated, predicted,
        "case \"every batch operation by every value form\": expected exactly the sentences the \
         value form predicts, got {stated:?}"
    );
}
