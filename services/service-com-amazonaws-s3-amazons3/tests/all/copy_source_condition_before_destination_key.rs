// SPDX-License-Identifier: CC0-1.0

//! WHEN a copy's COPY-SOURCE precondition is judged, against when the key its destination object
//! would be encrypted under is resolved.
//!
//! Every assertion drives real HTTP requests through a router holding S3 beside KMS over one
//! shared engine (the harness [`super::kms_key_references`] owns), so the key the request names is
//! resolved against the KMS store that really holds it — or does not — and what is pinned is the
//! wire answer rather than any handler's internals.
//!
//! RULE under test: a condition on the copy SOURCE — `x-amz-copy-source-if-match`,
//! `-if-none-match`, `-if-modified-since`, `-if-unmodified-since` — is a statement about the
//! state the request addresses, and S3 decides a request from the request and from that state
//! before it touches any key material. So a copy whose source condition does not hold is answered
//! HTTP 412 `PreconditionFailed` with that code's fixed sentence and the failing header in
//! `<Condition>`, whatever key the destination names; only a copy whose source conditions HOLD
//! reaches the destination key, and is then answered KMS's own refusal of a reference the key
//! store holds nothing for.
//!
//! Why it matters: a client retrying a conditional copy branches on `PreconditionFailed` to
//! re-read the source and retry. Told instead that a KMS key is missing, it goes off to fix key
//! configuration that is not at fault, and the copy-source guard is never observed to work.
//!
//! The rows differ along what the rule generalises over: WHICH of the four copy-source conditions
//! the request states and in which sense (the tag the source carries and one it does not, a time
//! before and after the source was written), and whether it holds — each driven against a
//! destination naming a key KMS holds nothing for.

use service_com_amazonaws_s3_amazons3::state::{
    COPY_SOURCE_IF_MATCH_CONDITION, COPY_SOURCE_IF_NONE_MATCH_CONDITION,
    COPY_SOURCE_IF_UNMODIFIED_SINCE_CONDITION, PRECONDITION_FAILED_CODE,
    PRECONDITION_FAILED_MESSAGE,
};

use super::kms_key_references::{copy_object, kms_arn, router_with_kms};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The code KMS words for a reference it holds no key for, which S3 relays as its own answer
/// (HTTP 400): what a copy whose source conditions all hold is still answered with.
const KMS_NOT_FOUND_CODE: &str = "KMS.NotFoundException";

/// The SSE-KMS algorithm the destination's encryption header names.
const KMS_ALGORITHM: &str = "aws:kms";

/// The bytes the copy source holds.
const BODY: &[u8] = b"copy-source-condition-order-payload";

/// A tag of the published form that is no object's in this suite: the MD5 digest of the empty
/// payload, which the source's own bytes cannot have.
const ANOTHER_TAG: &str = "\"d41d8cd98f00b204e9800998ecf8427e\"";

/// An HTTP date BEFORE anything in this suite was written — the clock is read at the write, so
/// the source cannot have been modified at or before it.
const BEFORE: &str = "Sat, 01 Jan 2000 00:00:00 GMT";

/// An HTTP date AFTER everything in this suite is written, for the same reason.
const AFTER: &str = "Fri, 01 Jan 2100 00:00:00 GMT";

/// One row: the case, the copy-source condition the copy states, and the `<Condition>` the
/// refusal names — `None` for a row whose condition HOLDS, which is answered about the
/// destination key instead.
struct Row {
    case: &'static str,
    header: &'static str,
    value: String,
    condition: Option<&'static str>,
}

#[tokio::test]
async fn a_copy_source_condition_is_judged_before_the_destination_key_is_resolved() {
    let router = router_with_kms();
    let source = "copy-source-condition-order-source";
    let destination = "copy-source-condition-order-destination";
    bucket(&router, source).await;
    bucket(&router, destination).await;
    let written = put_object(&router, source, "original.bin", BODY, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the copy source must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let held_tag = written
        .header("etag")
        .expect("a stored object reports its entity tag");

    // A key id of the published form that no `CreateKey` of this endpoint minted, named on the
    // request itself — so every row's destination asks for a key the key store holds nothing for.
    let unminted = kms_arn("key/3a7d4f10-6c21-4f8e-9b53-0d2e7c6a91f4");

    let rows: Vec<Row> = vec![
        Row {
            case: "an if-match naming a representation the source does not carry",
            header: "x-amz-copy-source-if-match",
            value: ANOTHER_TAG.to_string(),
            condition: Some(COPY_SOURCE_IF_MATCH_CONDITION),
        },
        Row {
            case: "an if-none-match naming the representation the source does carry",
            header: "x-amz-copy-source-if-none-match",
            value: held_tag.clone(),
            condition: Some(COPY_SOURCE_IF_NONE_MATCH_CONDITION),
        },
        Row {
            case: "an if-none-match naming a representation the source does not carry",
            header: "x-amz-copy-source-if-none-match",
            value: ANOTHER_TAG.to_string(),
            condition: None,
        },
        Row {
            case: "an if-unmodified-since before the source was written",
            header: "x-amz-copy-source-if-unmodified-since",
            value: BEFORE.to_string(),
            condition: Some(COPY_SOURCE_IF_UNMODIFIED_SINCE_CONDITION),
        },
        Row {
            case: "an if-unmodified-since after the source was written",
            header: "x-amz-copy-source-if-unmodified-since",
            value: AFTER.to_string(),
            condition: None,
        },
        Row {
            case: "an if-modified-since after the source was written",
            header: "x-amz-copy-source-if-modified-since",
            value: AFTER.to_string(),
            // A date later than the server's own clock states no condition at all and is
            // ignored, so such a copy reaches the destination key.
            condition: None,
        },
        Row {
            case: "an if-modified-since before the source was written",
            header: "x-amz-copy-source-if-modified-since",
            value: BEFORE.to_string(),
            condition: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let answered = copy_object(
            &router,
            destination,
            &format!("copies/row-{index}.bin"),
            &format!("{source}/original.bin"),
            &[
                ("x-amz-server-side-encryption", KMS_ALGORITHM),
                (
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    unminted.as_str(),
                ),
                (row.header, row.value.as_str()),
            ],
        )
        .await;
        let body = text(&answered);
        match row.condition {
            Some(condition) => {
                assert_eq!(
                    (answered.status, answered.error_code()),
                    (412, PRECONDITION_FAILED_CODE.to_string()),
                    "case {case:?}: expected HTTP 412 {PRECONDITION_FAILED_CODE} about the \
                     source condition, got {} {:?} with body {body:?}",
                    answered.status,
                    answered.error_code()
                );
                assert_eq!(
                    answered.error_message(),
                    PRECONDITION_FAILED_MESSAGE,
                    "case {case:?}: expected the code's fixed sentence, got {:?}",
                    answered.error_message()
                );
                assert_eq!(
                    answered.element("Condition").as_deref(),
                    Some(condition),
                    "case {case:?}: expected <Condition> {condition:?}, got {:?} in body \
                     {body:?}",
                    answered.element("Condition")
                );
            }
            // The CONTROL: the key work is ordered after the conditions, not removed, so a copy
            // whose source conditions hold is still answered about the key the request named.
            None => assert_eq!(
                (answered.status, answered.error_code()),
                (400, KMS_NOT_FOUND_CODE.to_string()),
                "case {case:?}: expected HTTP 400 {KMS_NOT_FOUND_CODE} about the destination \
                 key, got {} {:?} with body {body:?}",
                answered.status,
                answered.error_code()
            ),
        }
    }

    // And the condition that HOLDS reaches a destination asking for no key at all, which is what
    // shows the refusals above are the conditions doing their work rather than the copy being
    // refused whatever it states.
    let served = copy_object(
        &router,
        destination,
        "copies/served.bin",
        &format!("{source}/original.bin"),
        &[("x-amz-copy-source-if-match", held_tag.as_str())],
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "a copy whose source condition holds and whose destination asks for no key must be \
         served, got {} with body {:?}",
        served.status,
        text(&served)
    );
}
