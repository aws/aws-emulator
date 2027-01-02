// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier a `QueueARN` refusal names, end to end over the wire.
//!
//! RULE: the parameter refusal a queue record operation states for a `QueueARN` it cannot address a
//! queue by takes one of two recorded forms, and which one is a fact of the VALUE the clause faulted:
//! the clause faulting the queue NAME the ARN carries — the part of the value the caller supplied as
//! the name of a resource — reproduces the submitted ARN between "Value" and "for parameter"
//! (`Value <the ARN the request sent> for parameter QueueARN is invalid. Reason: <clause>`), while
//! every clause faulting a segment of the ARN's STRUCTURE states the same sentence with no value at
//! all, because such a value could not be read as an identifier and no segment of it is the thing to
//! name. A name PAST the length a name of this service may be is stated the second way too: a value
//! that long carries no name this service could hold, so there is none in it to quote back
//! (RECORDED, at the member's own 2048-character maximum). The error class is the one parameter
//! error these operations declare,
//! `InvalidArgumentException`
//! (`smithy_query(query="operation",operation="UpdateDeadLetterQueueRecordsVisibility")`:
//! `QueueARN` required, `@length` 1..2048, `@pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`;
//! errors `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`,
//! `ResourceNotFoundException`, `ThrottlingException`), at HTTP 400.
//!
//! The echoed value is the REQUEST's and nothing else: the rows below differ along every part of the
//! identifier the rule generalises over — the partition, the Region it names (the one the request
//! reached and another), the account, the character that puts the name outside the charset a name of
//! this service is written with, the extra path segment an ARN of a held queue can grow, and the
//! name's length at the bound, one past it and far past it — and each is asserted against the exact
//! bytes that row sent. Both of this service's refusal layers are driven, since the member's
//! published expression excludes a name carrying whitespace and admits one carrying any other
//! character no name may, and every row runs against every operation of the record surface.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The parameter error every operation of this surface declares, and the only one of its client
/// errors that is about a VALUE the request carried.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The clause a `QueueARN` whose resource segment carries a name outside the charset and the length
/// a name of this service is written with is refused by.
const QUEUE_NAME_CLAUSE: &str = "queue name contains invalid characters.";

/// The most characters the name inside a resource segment carries: the `@length` maximum every name
/// member of this model declares (`smithy_query(query="shape",shape="QueueName")` -> `@length`
/// 1..128), so a longer one names no queue this service can hold.
const MAX_QUEUE_NAME_LENGTH: usize = 128;

/// The most characters the `QueueARN` member itself carries
/// (`smithy_query(query="operation",operation="ReceiveDeadLetterQueueRecords")`: `@length` 1..2048),
/// which is the longest value that reaches a clause of this grammar at all.
const MAX_QUEUE_ARN_LENGTH: usize = 2048;

/// A Region this service serves that is not the one these requests are signed for.
const ANOTHER_REGION: &str = "eu-west-3";

/// Every operation of the queue record surface, with the rest of a request its own input shape
/// requires: the five batch operations carry one entry of their own entry shape, the two receives
/// carry nothing but the queue.
fn record_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ReceiveQueueRecords", json!({})),
        ("ReceiveDeadLetterQueueRecords", json!({})),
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
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }]
            }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }]
            }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
    ]
}

/// A queue ARN of `partition`, `region` and this emulator's account, addressing `name`.
fn queue_arn_of(partition: &str, region: &str, name: &str) -> String {
    format!(
        "arn:{partition}:kinesis:{region}:{}:queue/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The name clause reproduces the identifier the REQUEST carried, whatever that identifier is, on
/// every operation of the surface.
#[tokio::test]
async fn the_queue_name_clause_reproduces_the_submitted_identifier() {
    let emulator = Emulator::new();

    // Each row: what puts the name outside the charset or the length a name of this service is
    // written with, and the identifier the request sends.
    let rows: Vec<(&str, String)> = vec![
        (
            "a name carrying a space, which the member's own expression excludes",
            queue_arn_of("aws", REGION, "a queue"),
        ),
        (
            "a name carrying a character the expression admits",
            queue_arn_of("aws", REGION, "a+queue"),
        ),
        (
            "a name continued with a further path segment",
            queue_arn_of("aws", REGION, "0123456789abcdef/extra"),
        ),
        (
            "a name carrying a colon of its own",
            queue_arn_of("aws", REGION, "a-queue:1"),
        ),
        (
            // AT the length a name may be, which is still a name to quote back: the length is
            // where the two forms part, so the bound itself is driven here.
            "a name at the length a name may be, carrying a character no name may",
            queue_arn_of(
                "aws",
                REGION,
                &format!("{}+", "q".repeat(MAX_QUEUE_NAME_LENGTH - 1)),
            ),
        ),
        (
            "an identifier of another partition",
            queue_arn_of("aws-cn", REGION, "a queue"),
        ),
        (
            // The name is read only for an identifier of the Region the request reached, so this
            // row carries a name defect AND this Region: an identifier of ANOTHER Region is
            // answered for that Region instead, which the structural case below drives.
            "an identifier of another partition carrying a bad name",
            queue_arn_of("aws-cn", REGION, "a+queue"),
        ),
    ];

    for (row, arn) in rows {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let mut body = template.clone();
            body["QueueARN"] = json!(arn);
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected =
                format!("Value {arn} for parameter QueueARN is invalid. Reason: {QUEUE_NAME_CLAUSE}");
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The contrast, which is what keeps the value interpolated per CLAUSE rather than everywhere: a
/// clause faulting a segment of the ARN's structure states the sentence with no value at all, over
/// the segments of the grammar and every operation of the surface.
#[tokio::test]
async fn a_structural_clause_withholds_the_submitted_identifier() {
    let emulator = Emulator::new();

    // Each row: the segment of the grammar the identifier breaks, the identifier, and the clause it
    // earns.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a value carrying too few components to read as an ARN",
            "not-an-arn".to_string(),
            "expected at least 6 colon-separated components.".to_string(),
        ),
        (
            "a partition that is no AWS partition",
            queue_arn_of("gcp", REGION, "a-queue"),
            "invalid ARN.".to_string(),
        ),
        (
            "another service",
            format!(
                "arn:aws:firehose:{REGION}:{}:queue/a-queue",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "service must be 'kinesis'.".to_string(),
        ),
        (
            "no Region at all",
            queue_arn_of("aws", "", "a-queue"),
            "missing region.".to_string(),
        ),
        (
            "an account segment that is not 12 digits",
            format!("arn:aws:kinesis:{REGION}:12345:queue/a-queue"),
            "account ID must be 12 digits.".to_string(),
        ),
        (
            "a resource that is not a queue's",
            format!(
                "arn:aws:kinesis:{REGION}:{}:stream/a-stream",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.".to_string(),
        ),
        (
            "a resource naming no queue at all",
            queue_arn_of("aws", REGION, ""),
            "missing queue name.".to_string(),
        ),
        (
            // A well-formed identifier of another Region: the one clause about the REQUEST, which
            // names the Region the request reached rather than anything the value carried. It is
            // reached once the value reads as a queue ARN structurally, and ahead of the
            // requirements on the identifier that resource segment carries: an identifier of
            // another Region whose NAME is no name of this service is answered for that REGION too
            // (`queue_absence_wording`, RECORDED), so every row of this table withholds the value.
            "a well-formed identifier of another Region",
            queue_arn_of("aws", ANOTHER_REGION, "0123456789abcdef"),
            format!("region must be '{REGION}'."),
        ),
    ];

    for (row, arn, clause) in rows {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let mut body = template.clone();
            body["QueueARN"] = json!(arn);
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = format!("Value for parameter QueueARN is invalid. Reason: {clause}");
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(arn.as_str()),
                "case {case}: expected the submitted value withheld, got {message:?}"
            );
        }
    }
}

/// RULE, along the dimension the two forms part on: the queue-name clause reproduces the submitted
/// identifier while the name it carries is within the length a name of this service may be, and
/// states the sentence with no value at all once the name is past it — a value that long carries no
/// name this service could hold, so there is none in it to quote back.
///
/// The rows run the name's length at the published bound (quoted), one character past it and far
/// past it, up to an identifier at the `QueueARN` member's own 2048-character maximum (withheld),
/// each over every operation of the record surface. Each row's name is otherwise a name this
/// service admits — nothing but the characters a name is written with — so what the row changes is
/// the length alone, and a sentence that quoted the value would carry the whole of a 2 KiB
/// identifier.
#[tokio::test]
async fn a_name_past_the_length_a_name_may_be_withholds_the_submitted_identifier() {
    let emulator = Emulator::new();

    // The identifier at the member's own maximum: the queue ARN prefix continued with a name
    // padded out to exactly 2048 characters, which is what a caller sending an oversized name can
    // still get past the member's own `@length`.
    let padded = {
        let prefix = queue_arn_of("aws", REGION, "");
        let padding = MAX_QUEUE_ARN_LENGTH - prefix.len();
        queue_arn_of("aws", REGION, &"p".repeat(padding))
    };
    assert_eq!(
        padded.len(),
        MAX_QUEUE_ARN_LENGTH,
        "the padded identifier must sit at the member's own maximum, it is {} characters",
        padded.len()
    );

    // (case, the identifier, whether the sentence reproduces it).
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a name at the length a name may be, outside the charset",
            queue_arn_of(
                "aws",
                REGION,
                &format!("{}+", "q".repeat(MAX_QUEUE_NAME_LENGTH - 1)),
            ),
            true,
        ),
        (
            "a name one character past the length a name may be",
            queue_arn_of("aws", REGION, &"q".repeat(MAX_QUEUE_NAME_LENGTH + 1)),
            false,
        ),
        (
            "a name far past the length a name may be",
            queue_arn_of("aws", REGION, &"q".repeat(MAX_QUEUE_NAME_LENGTH * 4)),
            false,
        ),
        (
            "an identifier padded out to the member's own maximum",
            padded,
            false,
        ),
    ];

    for (row, arn, quotes_value) in rows {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let mut body = template.clone();
            body["QueueARN"] = json!(arn);
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = if quotes_value {
                format!("Value {arn} for parameter QueueARN is invalid. Reason: {QUEUE_NAME_CLAUSE}")
            } else {
                format!("Value for parameter QueueARN is invalid. Reason: {QUEUE_NAME_CLAUSE}")
            };
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            // A sentence that withholds the value quotes no slice of the name either, so a
            // caller cannot size the answer by what it sent.
            assert_eq!(
                message.contains(arn.as_str()),
                quotes_value,
                "case {case}: expected the submitted value {}, got a {}-character message",
                if quotes_value { "reproduced" } else { "withheld" },
                message.len()
            );
        }
    }
}
