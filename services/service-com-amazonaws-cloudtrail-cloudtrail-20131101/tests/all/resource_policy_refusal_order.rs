// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a resource-policy write answers with when a request breaks more than one
//! rule: what the `ResourceArn` is WRITTEN IN is judged before any other member of the
//! request is held to its modelled constraint.
//!
//! The rule under test, grounded in this service's Smithy model
//! (`smithy_query(query="operation", operation="PutResourcePolicy")`): `ResourceArn` targets
//! `ResourceArn` (`@length` 3..256, `@pattern ^[a-zA-Z0-9._/\-:]+$`) and `ResourcePolicy`
//! targets `ResourcePolicy` (`@length` 1..8192), and the operation declares
//! `ResourceARNNotValidException` (HTTP 400) "when the provided resource does not exist, or
//! the ARN format of the resource is not valid". A `ResourceArn` inside its own modelled
//! bounds that this service's ARN reader cannot read is therefore that modelled refusal —
//! whatever size the policy document is — in the ARN reader's own sentence: "The ARN <value>
//! is invalid." for a CloudTrail ARN carrying a resource id this service could never have
//! minted, and "The format of the resource ARN <value> is not valid." for a value that is no
//! CloudTrail resource ARN at all.
//!
//! A client branches on the error type, so stating the document's bound for a request whose
//! ARN names nothing sends it to the wrong fix: trimming the document and retrying fails
//! again, and the modelled ARN refusal is never reached at all.
//!
//! The rows span what the rule generalises over: the CLASS of unreadable ARN (its form, its
//! fields, the shape of the resource id, the Region it names) against the SIZE of the policy
//! document (below the modelled minimum, inside it, on the maximum, past it, far past it).
//! The control rows send the same documents to an ARN the service CAN read, where the
//! document's own bound is what the refusal is about — so the rule is an ordering rather than
//! a document the service stopped reading.
//!
//! Every case goes over the wire through the shared [`super::emulator::Emulator`], so what is
//! asserted is what a client sees: the HTTP status, the error code and the message.

use serde_json::json;

use super::emulator::{Emulator, HOME_REGION};
use super::resource_policy::{channel, document, expect_policy, get, put, OTHER_REGION};

/// The account every emulator ARN carries.
const ACCOUNT: &str = "000000000000";

/// The published `@length` bounds of the policy document (`smithy_query(query="shape",
/// shape="ResourcePolicy")`: a string of 1..8192 characters).
const POLICY_MIN_LEN: usize = 1;
/// See [`POLICY_MIN_LEN`].
const POLICY_MAX_LEN: usize = 8192;

/// A canonical CloudTrail resource ARN naming `resource_type`/`id` in `region`.
fn arn(region: &str, resource_type: &str, id: &str) -> String {
    format!("arn:aws:cloudtrail:{region}:{ACCOUNT}:{resource_type}/{id}")
}

/// A VALID policy document of exactly `len` characters, padded through its statement id —
/// the free-form `Sid` — so a row can sit on, or past, a published length bound without
/// stopping being a policy.
fn policy_of_length(len: usize) -> String {
    let unpadded = document("").len();
    assert!(
        len >= unpadded,
        "case a document of {len} character(s): a policy states {unpadded} characters before \
         any padding"
    );
    let padded = document(&"A".repeat(len - unpadded));
    assert_eq!(
        padded.len(),
        len,
        "case a document of {len} character(s): padding produced {} character(s)",
        padded.len()
    );
    padded
}

/// The documents every table here sends, by size: below the modelled minimum, inside the
/// bound, on the maximum, one past it and far past it.
///
/// A length bound is a rule about SIZE, so the size is all that differs between the rows.
fn documents() -> Vec<(&'static str, String)> {
    vec![
        (
            "an empty document: one character below the modelled minimum",
            String::new(),
        ),
        (
            "a document well inside the modelled bound",
            policy_of_length(1_024),
        ),
        (
            "a document of exactly the modelled maximum",
            policy_of_length(POLICY_MAX_LEN),
        ),
        (
            "a document one character past the modelled maximum",
            policy_of_length(POLICY_MAX_LEN + 1),
        ),
        (
            "a document far past the modelled maximum",
            policy_of_length(POLICY_MAX_LEN * 2),
        ),
    ]
}

/// Whether a document of `len` characters is one the model admits.
fn inside_the_modelled_bound(len: usize) -> bool {
    (POLICY_MIN_LEN..=POLICY_MAX_LEN).contains(&len)
}

/// RULE: a resource-policy write judges what its `ResourceArn` is written in before any
/// other member of the request is held to its modelled constraint, so a `ResourceArn` inside
/// its own modelled bounds that the ARN reader cannot read is the modelled
/// `ResourceARNNotValidException` whatever size the policy document is.
///
/// The ARN rows span the classes an unreadable value falls in — a bare value, another
/// service's ARN, a CloudTrail ARN missing a field, one naming no resource type of this
/// service, and a channel ARN whose id this service could never have minted, in each of two
/// Regions — and each is sent with every document size [`documents`] spans.
#[tokio::test]
async fn an_unreadable_resource_arn_outranks_the_policy_documents_own_bound() {
    let emulator = Emulator::new();
    // A channel that DOES exist, so the rows below are about the ARN each one writes rather
    // than about an empty registry.
    let existing = channel(&emulator, "0d7b0b5a-2e2a-4f57-9f7f-1f5a6f8f0c11", HOME_REGION);

    // (case, the ResourceArn, the sentence the ARN reader answers it with). Every row is
    // inside the member's own `@length` 3..256 and its `@pattern`, so none of them is a
    // violation of the member's own constraints.
    let unreadable: Vec<(&str, String, String)> = vec![
        (
            "a bare value that is no ARN at all",
            "not-a-cloudtrail-arn".to_string(),
            format_not_valid("not-a-cloudtrail-arn"),
        ),
        (
            "another service's ARN",
            format!("arn:aws:s3:{HOME_REGION}:{ACCOUNT}:bucket/logs"),
            format_not_valid(&format!("arn:aws:s3:{HOME_REGION}:{ACCOUNT}:bucket/logs")),
        ),
        (
            "a CloudTrail ARN carrying no account",
            format!("arn:aws:cloudtrail:{HOME_REGION}::channel/0d7b0b5a-2e2a-4f57-9f7f-1f5a6f8f0c11"),
            format_not_valid(&format!(
                "arn:aws:cloudtrail:{HOME_REGION}::channel/0d7b0b5a-2e2a-4f57-9f7f-1f5a6f8f0c11"
            )),
        ),
        (
            // `query` is no resource type a resource-based policy can name: the model doc
            // for `ResourceArn` names the event data store, the dashboard and the channel.
            "a CloudTrail ARN naming no resource type of this service",
            arn(HOME_REGION, "query", "0d7b0b5a-2e2a-4f57-9f7f-1f5a6f8f0c11"),
            format_not_valid(&arn(
                HOME_REGION,
                "query",
                "0d7b0b5a-2e2a-4f57-9f7f-1f5a6f8f0c11",
            )),
        ),
        (
            // A channel's id is one CloudTrail MINTS (the modelled `UUID`), so an ARN
            // naming no channel whose id is outside that form is refused on the ARN itself.
            "a channel ARN whose resource id is no UUID at all",
            arn(HOME_REGION, "channel", "sim-probe-channel-1"),
            arn_not_valid(&arn(HOME_REGION, "channel", "sim-probe-channel-1")),
        ),
        (
            "a channel ARN whose resource id is a truncated UUID",
            arn(HOME_REGION, "channel", "0d7b0b5a-2e2a-4f57-9f7f"),
            arn_not_valid(&arn(HOME_REGION, "channel", "0d7b0b5a-2e2a-4f57-9f7f")),
        ),
        (
            // The minted form is the canonical lowercase rendering, so the same UUID in
            // upper case is an id this service never handed out.
            "a channel ARN whose resource id is an upper-case UUID",
            arn(HOME_REGION, "channel", "0D7B0B5A-2E2A-4F57-9F7F-1F5A6F8F0C11"),
            arn_not_valid(&arn(
                HOME_REGION,
                "channel",
                "0D7B0B5A-2E2A-4F57-9F7F-1F5A6F8F0C11",
            )),
        ),
        (
            "a channel ARN of another Region whose resource id is no UUID",
            arn(OTHER_REGION, "channel", "sim-probe-channel-2"),
            arn_not_valid(&arn(OTHER_REGION, "channel", "sim-probe-channel-2")),
        ),
    ];

    for (arn_case, resource_arn, expected) in &unreadable {
        for (document_case, policy) in &documents() {
            let case = format!("{arn_case} with {document_case}");
            let reply = put(&emulator, resource_arn, policy).await;
            reply.expect_error(&case, 400, "ResourceARNNotValidException");
            assert_eq!(
                reply.message(),
                *expected,
                "case {case}: expected {expected:?}, got {:?}",
                reply.message()
            );
            assert!(
                !reply.message().contains("resourcePolicy"),
                "case {case}: the refusal is about the ARN, got {:?}",
                reply.message()
            );
        }
    }

    // Nothing was written by any of those refusals, so the channel that does exist still
    // carries no policy at all.
    get(&emulator, &existing).await.expect_error(
        "the channel that does exist, after every refused write",
        404,
        "ResourcePolicyNotFoundException",
    );
}

/// RULE (the control on the ordering): once the `ResourceArn` reads, the policy document is
/// held to its own modelled `@length`, so the SAME documents sent to a readable ARN are
/// judged by their size — refused as a validation error outside the bound, stored and
/// reported back inside it.
///
/// Without these rows the ordering above could be a service that stopped reading the
/// document altogether; with them it is an ordering.
#[tokio::test]
async fn a_readable_resource_arn_holds_the_document_to_its_own_bound() {
    let emulator = Emulator::new();
    let readable = channel(&emulator, "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f", HOME_REGION);

    for (case, policy) in &documents() {
        let reply = put(&emulator, &readable, policy).await;
        if inside_the_modelled_bound(policy.len()) {
            expect_policy(case, &reply, &readable, policy);
            expect_policy(
                &format!("{case} (read back)"),
                &get(&emulator, &readable).await,
                &readable,
                policy,
            );
            continue;
        }
        reply.expect_error(case, 400, "ValidationException");
        let bound = if policy.len() < POLICY_MIN_LEN {
            format!("greater than or equal to {POLICY_MIN_LEN}")
        } else {
            format!("less than or equal to {POLICY_MAX_LEN}")
        };
        let expected = format!(
            "1 validation error detected: Value at 'resourcePolicy' failed to satisfy \
             constraint: Member must have length {bound}"
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// RULE (the same ordering, over the member's OWN bound): a `ResourceArn` outside the
/// modelled 3..256 `@length` is stated in the validation envelope and NOT as an unreadable
/// ARN, whatever size the document is — the ARN reader speaks for the values the model
/// admits, and the member's own bounds stay where the model puts them.
#[tokio::test]
async fn the_arn_members_own_bound_stays_a_validation_error() {
    let emulator = Emulator::new();

    /// The published `@length` bounds of `ResourceArn` (`smithy_query(query="shape",
    /// shape="ResourceArn")`).
    const ARN_MIN_LEN: usize = 3;
    /// See [`ARN_MIN_LEN`].
    const ARN_MAX_LEN: usize = 256;

    // (case, the ResourceArn, the bound the clause states)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one character below the member's modelled minimum",
            "ab".to_string(),
            format!("greater than or equal to {ARN_MIN_LEN}"),
        ),
        (
            "one character past the member's modelled maximum",
            format!(
                "{}{}",
                arn(HOME_REGION, "channel", "sim-probe-channel-3"),
                "x".repeat(
                    ARN_MAX_LEN + 1 - arn(HOME_REGION, "channel", "sim-probe-channel-3").len()
                )
            ),
            format!("less than or equal to {ARN_MAX_LEN}"),
        ),
    ];

    for (arn_case, resource_arn, bound) in &rows {
        for (document_case, policy) in &documents() {
            let case = format!("{arn_case} with {document_case}");
            let reply = put(&emulator, resource_arn, policy).await;
            reply.expect_error(&case, 400, "ValidationException");
            let clause = format!(
                "Value at 'resourceArn' failed to satisfy constraint: Member must have length \
                 {bound}"
            );
            assert!(
                reply.message().contains(&clause),
                "case {case}: expected a clause stating {clause:?}, got {:?}",
                reply.message()
            );
        }
    }

    // The shortest value the model admits is NOT a validation error: it is the ARN reader's
    // own refusal instead, which is the boundary the rows above sit one character outside.
    let reply = put(
        &emulator,
        &"a".repeat(ARN_MIN_LEN),
        &policy_of_length(POLICY_MAX_LEN + 1),
    )
    .await;
    reply.expect_error(
        "the shortest value the model admits, beside a document past its maximum",
        400,
        "ResourceARNNotValidException",
    );
    let expected = format_not_valid(&"a".repeat(ARN_MIN_LEN));
    assert_eq!(
        reply.message(),
        expected,
        "case the shortest value the model admits: expected {expected:?}, got {:?}",
        reply.message()
    );
}

/// RULE (the same ARN reading, over the other operations of the surface): every
/// resource-policy operation reads its `ResourceArn` by the one rule, so an ARN the reader
/// cannot read is the same modelled refusal whichever of them was called.
#[tokio::test]
async fn every_resource_policy_operation_refuses_an_unreadable_arn_alike() {
    let emulator = Emulator::new();
    let unreadable = arn(HOME_REGION, "channel", "sim-probe-channel-4");
    let expected = arn_not_valid(&unreadable);

    for operation in ["GetResourcePolicy", "DeleteResourcePolicy"] {
        let reply = emulator
            .call(operation, &json!({"ResourceArn": unreadable}))
            .await;
        reply.expect_error(operation, 400, "ResourceARNNotValidException");
        assert_eq!(
            reply.message(),
            expected,
            "case {operation}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }

    // The write states it the same way, with a document past the modelled maximum beside it.
    let reply = put(
        &emulator,
        &unreadable,
        &policy_of_length(POLICY_MAX_LEN + 1),
    )
    .await;
    reply.expect_error("PutResourcePolicy", 400, "ResourceARNNotValidException");
    assert_eq!(
        reply.message(),
        expected,
        "case PutResourcePolicy: expected {expected:?}, got {:?}",
        reply.message()
    );
}

/// How the ARN reader states a CloudTrail ARN carrying a resource id this service could
/// never have minted: fixed text around the value the request sent.
fn arn_not_valid(value: &str) -> String {
    format!("The ARN {value} is invalid.")
}

/// How the ARN reader states a value that is no CloudTrail resource ARN at all.
fn format_not_valid(value: &str) -> String {
    format!("The format of the resource ARN {value} is not valid.")
}
