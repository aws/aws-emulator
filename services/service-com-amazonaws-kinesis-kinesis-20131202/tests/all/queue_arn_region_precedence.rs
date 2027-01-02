// SPDX-License-Identifier: CC0-1.0

//! WHICH requirement a `QueueARN` of another Region is refused for, end to end over the wire.
//!
//! RULE: a handler of the queue record surface reads the requirements on a `QueueARN` in three
//! steps — the STRUCTURE of the identifier first (the segments ahead of the resource, and that the
//! resource is a `queue/<identifier>` at all), then the REGION the value names, then the charset and
//! the length of the identifier that resource segment carries. So an ARN that reads as a queue ARN
//! structurally — `arn`, a partition of the AWS partitions, this service, a Region, a 12-digit
//! account and a `queue/<identifier>` resource — and names another Region than the endpoint serves
//! addresses no queue this request could reach whatever identifier it carries, and is refused
//! `region must be '<the Region the request reached>'.` ahead of every requirement on that
//! identifier. A value whose STRUCTURE is wrong is answered for the structure, ahead of both.
//!
//! The Region in the clause is the one the endpoint serves, taken from the request's own signing
//! scope and never from the value: a queue "is scoped to the Amazon Web Services account and Region
//! used by the request" (`CreateQueueInput$QueueName`). The error class is the one parameter error
//! these operations declare, `InvalidArgumentException`
//! (`smithy_query(query="operation",operation="ReceiveQueueRecords")`: `QueueARN` required,
//! `@length` 1..2048, `@pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`; errors
//! `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`, the KMS family,
//! `ResourceNotFoundException` and `ThrottlingException`), at HTTP 400.
//!
//! The rows span what the rule generalises over — the identifier a create mints, one at the length a
//! name of this service may be, one past it, one far past it, one carrying a character no name is
//! written with, one carrying a further path segment and one carrying a separator of another ARN
//! segment — every one of them of another Region, and each over every operation of the record
//! surface. Each identifier is one the member's published expression ADMITS, so every row reaches
//! the handler, the one layer that knows the Region the request reached.
//!
//! The counter-rows keep the rule from swallowing the requirements either side of it: the SAME
//! identifiers in the Region the request reached are answered for the identifier, and an ARN of
//! another Region whose structure is wrong ahead of the resource is answered for the structure.
//!
//! Every case drives the real `awsJson1_1` request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>`), so the status, the code and the message asserted here are the
//! ones a client sees. None of them needs a queue to exist.

use serde_json::json;

use crate::queue_absence_wording::record_operations;
use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The parameter error every operation of the record surface declares, and the only one of its
/// client errors that is about a VALUE the request carried.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// A Region this service serves that is not the one these requests are signed for.
const ANOTHER_REGION: &str = "eu-west-3";

/// The most characters the identifier inside a queue's resource segment carries: the `@length`
/// maximum every name member of this model declares
/// (`smithy_query(query="shape",shape="QueueName")` -> `@length` 1..128).
const MAX_QUEUE_NAME_LENGTH: usize = 128;

/// The clause an identifier outside the charset and the length a name of this service is written
/// with earns, which the rule above is about the ORDER of.
const QUEUE_NAME_CLAUSE: &str = "queue name contains invalid characters.";

/// AWS's sentence for a parameter carrying a value the operation cannot use, in the form a clause
/// faulting a segment of the ARN's STRUCTURE — the Region among them — takes: the parameter as the
/// API spells it and the requirement that failed, with no part of the submitted value echoed.
fn parameter_refusal(reason: &str) -> String {
    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
}

/// The same sentence in the form the clause faulting the queue NAME takes: the submitted ARN
/// reproduced between "Value" and "for parameter".
fn parameter_value_refusal(arn: &str, reason: &str) -> String {
    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
}

/// A queue ARN of `region` and this emulator's account, addressing `identifier`.
fn queue_arn_in(region: &str, identifier: &str) -> String {
    format!(
        "arn:aws:kinesis:{region}:{}:queue/{identifier}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The identifiers the rule is read over: each one the member's published expression admits, and
/// each carried by an ARN of another Region in the test below and of the request's own Region in the
/// counter-test. The `bool` is whether the identifier is one this service could hold a queue under,
/// which is what decides the clause the IN-REGION answer names.
fn identifiers() -> Vec<(&'static str, String, bool)> {
    vec![
        (
            "the identifier a create mints",
            "b739880c5e591e9212301a639c3c3629".to_string(),
            true,
        ),
        (
            "an identifier at the length a name may be",
            "q".repeat(MAX_QUEUE_NAME_LENGTH),
            true,
        ),
        (
            // The recorded case: an identifier inside the member's own `@length` that is longer
            // than a name of this service may be.
            "an identifier one past the length a name may be",
            "q".repeat(MAX_QUEUE_NAME_LENGTH + 1),
            false,
        ),
        (
            "an identifier far past the length a name may be",
            "q".repeat(MAX_QUEUE_NAME_LENGTH * 4),
            false,
        ),
        (
            "an identifier carrying a character no name of this service is written with",
            "a+queue".to_string(),
            false,
        ),
        (
            "an identifier continued with a further path segment",
            "a-queue/extra".to_string(),
            false,
        ),
        (
            "an identifier carrying a separator of another ARN segment",
            "a-queue:1".to_string(),
            false,
        ),
    ]
}

/// The rule above: an ARN of another Region is answered for the Region, whatever identifier its
/// resource segment carries.
#[tokio::test]
async fn a_queue_arn_of_another_region_is_answered_for_the_region_before_its_identifier() {
    let emulator = Emulator::new();
    let expected = parameter_refusal(&format!("region must be '{REGION}'."));

    for (row, identifier, _) in identifiers() {
        let arn = queue_arn_in(ANOTHER_REGION, &identifier);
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
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            // The Region clause names the Region the request reached and nothing of the value, so
            // no part of the submitted identifier comes back.
            assert!(
                !message.contains(arn.as_str()) && !message.contains(ANOTHER_REGION),
                "case {case}: expected the submitted value withheld, got {message:?}"
            );
        }
    }
}

/// The first counter-rule: the SAME identifiers in the Region the request reached are answered for
/// the identifier, so the Region clause is reached for the Region and not for every malformed value.
#[tokio::test]
async fn the_same_identifier_in_the_requests_own_region_is_answered_for_the_identifier() {
    let emulator = Emulator::new();

    for (row, identifier, holdable) in identifiers() {
        let arn = queue_arn_in(REGION, &identifier);
        // An identifier this service could hold a queue under is resolved rather than refused on
        // its form; one it could not is answered for the name it carries, with the value reproduced
        // while there is a name in it to quote and withheld once it is past the length a name of
        // this service may be.
        let expected = if holdable {
            None
        } else if identifier.len() > MAX_QUEUE_NAME_LENGTH {
            Some(parameter_refusal(QUEUE_NAME_CLAUSE))
        } else {
            Some(parameter_value_refusal(&arn, QUEUE_NAME_CLAUSE))
        };
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let mut body = template.clone();
            body["QueueARN"] = json!(arn);
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}: expected a refusal, got {status} with body {response}"
            );
            let message = error_message(&response);
            match &expected {
                Some(expected) => assert_eq!(
                    &message, expected,
                    "case {case}: expected {expected:?}, got {message:?}"
                ),
                // A well-formed identifier of this Region is looked up, and a queue this account
                // does not hold is the modelled lookup miss rather than a parameter refusal.
                None => assert_eq!(
                    message, "The specified queue does not exist.",
                    "case {case}: expected the lookup miss, got {message:?}"
                ),
            }
        }
    }
}

/// The second counter-rule: an ARN of another Region whose STRUCTURE is wrong ahead of its resource
/// is answered for that structure, so the Region is judged where the ARN writes it and not ahead of
/// everything.
#[tokio::test]
async fn a_malformed_queue_arn_of_another_region_is_answered_for_its_structure() {
    let emulator = Emulator::new();
    let account = engine::EMULATOR_ACCOUNT_ID;

    // Each row: the segment of the grammar the value breaks ahead of its resource, the value, and
    // the clause it earns — every one of them carrying a Region no request below was signed for.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a value carrying too few components to read as an ARN",
            format!("arn:aws:kinesis:{ANOTHER_REGION}:{account}"),
            "expected at least 6 colon-separated components.",
        ),
        (
            "a partition that is no AWS partition",
            format!("arn:gcp:kinesis:{ANOTHER_REGION}:{account}:queue/a-queue"),
            "invalid ARN.",
        ),
        (
            "another service",
            format!("arn:aws:firehose:{ANOTHER_REGION}:{account}:queue/a-queue"),
            "service must be 'kinesis'.",
        ),
        (
            "an account that is not 12 digits",
            format!("arn:aws:kinesis:{ANOTHER_REGION}:12345:queue/a-queue"),
            "account ID must be 12 digits.",
        ),
        (
            "a resource that is not a queue's",
            format!("arn:aws:kinesis:{ANOTHER_REGION}:{account}:stream/a-stream"),
            "resource must start with 'queue/'.",
        ),
        (
            "a queue resource carrying no identifier at all",
            format!("arn:aws:kinesis:{ANOTHER_REGION}:{account}:queue/"),
            "missing queue name.",
        ),
    ];

    for (row, arn, reason) in rows {
        let expected = parameter_refusal(reason);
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
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
