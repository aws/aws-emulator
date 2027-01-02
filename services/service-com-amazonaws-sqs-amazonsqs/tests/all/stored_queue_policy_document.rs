// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENT A QUEUE'S `Policy` READS BACK AS, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! Two rules, both about the document rather than about any one request:
//!
//! 1. **a stored policy is written out as the policy it STATES, not as the bytes that carried
//!    it**: compact, and in the policy language's own member order — `Version`, `Id`,
//!    `Statement` in the envelope, and `Sid`, `Effect`, the principal element, the action
//!    element, the resource element and `Condition` in each statement — while what the document
//!    states is left exactly as it states it, so a member it does not carry is not one the
//!    rendering invents.
//! 2. **the document a GRANT or a REVOKE assembles carries the service's own envelope**: the
//!    policy language version it synthesises a queue policy in, and its own default-policy id
//!    for the document it synthesises for a queue that carried no policy — and no id at all for
//!    a document it did not synthesise, whatever id the caller's own document stated.
//!
//! A client reads its queue policy back to audit it, to edit and re-put it, or to diff it
//! against the one the service emits, so the bytes of that document are the contract, not just
//! the grants it states.
//!
//! The tables span what the rules generalise over: the order and the spacing the document
//! arrives in, the members it states and leaves out, the form its statement element takes, and
//! — for the envelope — whether the document being extended is the one the service synthesised
//! or one a caller uploaded, and whether the call that assembles it grants or revokes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    all_attributes, create_ok, emulator, expected_arn, ok, OTHER_ACCOUNT,
};

// The wire values Amazon SQS fixes for the document it assembles are spelled HERE, as the
// service emits them, rather than read back off the implementation's own constants.

/// The policy language version the service synthesises a queue policy in.
const GENERATED_POLICY_VERSION: &str = "2008-10-17";

/// What the `Id` of the synthesised default queue policy is: the queue's ARN followed by this.
const GENERATED_POLICY_ID_SUFFIX: &str = "/SQSDefaultPolicy";

/// What the `Id` of an assembled document states where the service did not synthesise the
/// document it is extending: nothing.
const UNSTATED_POLICY_ID: &str = "";

/// The prefix the generated statement qualifies its action names with.
const GENERATED_ACTION_PREFIX: &str = "SQS:";

/// The policy language version a caller writing a document today declares.
const UPLOADED_POLICY_VERSION: &str = "2012-10-17";

/// A second 12-digit account number, so a grant and an uploaded statement name principals
/// apart.
const SECOND_ACCOUNT: &str = "210987654321";

/// The principal a policy names for an account number.
fn root_of(account_number: &str) -> String {
    format!("arn:aws:iam::{account_number}:root")
}

/// The `Policy` the queue at `url` reports, as the bytes it reports — `None` when it reports
/// none at all.
async fn policy_of(router: &MultiServiceRouter, url: &str) -> Option<String> {
    all_attributes(router, url).await.get("Policy").cloned()
}

/// Upload `document` as the queue's policy, which must be served.
async fn upload(router: &MultiServiceRouter, url: &str, document: &str) {
    let _ = ok(
        router,
        "SetQueueAttributes",
        json!({"QueueUrl": url, "Attributes": {"Policy": document}}),
    )
    .await;
}

/// Grant `label` to `account_number` on the queue at `url`, which must be served.
async fn grant(router: &MultiServiceRouter, url: &str, label: &str, account_number: &str) {
    let _ = ok(
        router,
        "AddPermission",
        json!({
            "QueueUrl": url,
            "Label": label,
            "AWSAccountIds": [account_number],
            "Actions": ["ReceiveMessage"],
        }),
    )
    .await;
}

/// One row of the rendering table: the document a caller uploads, and the document the queue
/// reports for it.
struct RenderRow {
    case: &'static str,
    /// The bytes the caller uploads, built for the queue at the ARN handed over.
    uploaded: fn(&str) -> String,
    /// The bytes the queue reports back.
    reported: fn(&str) -> String,
}

/// A stored policy reads back as the policy it states: compact and in the policy language's
/// member order, whatever order and spacing it was uploaded in — and carrying exactly the
/// members the caller wrote.
#[tokio::test]
async fn a_stored_policy_reads_back_in_the_policy_languages_member_order() {
    let rows: &[RenderRow] = &[
        RenderRow {
            case: "an envelope and a statement whose members arrive in another order",
            uploaded: |arn| {
                json!({
                    "Statement": [{
                        "Resource": arn,
                        "Action": "sqs:SendMessage",
                        "Principal": {"AWS": root_of(OTHER_ACCOUNT)},
                        "Effect": "Allow",
                        "Sid": "uploaded",
                    }],
                    "Id": format!("{arn}/uploaded"),
                    "Version": UPLOADED_POLICY_VERSION,
                })
                .to_string()
            },
            reported: |arn| {
                format!(
                    r#"{{"Version":"{UPLOADED_POLICY_VERSION}","Id":"{arn}/uploaded","Statement":[{{"Sid":"uploaded","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"sqs:SendMessage","Resource":"{arn}"}}]}}"#,
                    root_of(OTHER_ACCOUNT)
                )
            },
        },
        RenderRow {
            case: "the same document uploaded with the spacing a pretty printer writes",
            uploaded: |arn| {
                serde_json::to_string_pretty(&json!({
                    "Version": UPLOADED_POLICY_VERSION,
                    "Id": format!("{arn}/uploaded"),
                    "Statement": [{
                        "Sid": "uploaded",
                        "Effect": "Allow",
                        "Principal": {"AWS": root_of(OTHER_ACCOUNT)},
                        "Action": "sqs:SendMessage",
                        "Resource": arn,
                    }],
                }))
                .expect("the document serializes")
            },
            reported: |arn| {
                format!(
                    r#"{{"Version":"{UPLOADED_POLICY_VERSION}","Id":"{arn}/uploaded","Statement":[{{"Sid":"uploaded","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"sqs:SendMessage","Resource":"{arn}"}}]}}"#,
                    root_of(OTHER_ACCOUNT)
                )
            },
        },
        RenderRow {
            case: "a document stating neither a version nor an id, which stay unstated",
            uploaded: |arn| {
                json!({"Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": root_of(OTHER_ACCOUNT)},
                    "Action": "sqs:SendMessage",
                    "Resource": arn,
                }]})
                .to_string()
            },
            reported: |arn| {
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"sqs:SendMessage","Resource":"{arn}"}}]}}"#,
                    root_of(OTHER_ACCOUNT)
                )
            },
        },
        RenderRow {
            case: "a statement written as the object rather than as a list, with a condition",
            uploaded: |arn| {
                json!({
                    "Statement": {
                        "Condition": {"Bool": {"aws:SecureTransport": "true"}},
                        "Resource": arn,
                        "Action": "sqs:SendMessage",
                        "Principal": {"AWS": root_of(OTHER_ACCOUNT)},
                        "Effect": "Allow",
                    },
                    "Version": UPLOADED_POLICY_VERSION,
                })
                .to_string()
            },
            reported: |arn| {
                format!(
                    r#"{{"Version":"{UPLOADED_POLICY_VERSION}","Statement":{{"Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"sqs:SendMessage","Resource":"{arn}","Condition":{{"Bool":{{"aws:SecureTransport":"true"}}}}}}}}"#,
                    root_of(OTHER_ACCOUNT)
                )
            },
        },
        RenderRow {
            case: "a statement naming what it does not grant, by the negated elements",
            uploaded: |arn| {
                json!({
                    "Statement": [{
                        "NotResource": arn,
                        "NotAction": "sqs:DeleteMessage",
                        "NotPrincipal": {"AWS": root_of(OTHER_ACCOUNT)},
                        "Effect": "Deny",
                        "Sid": "negated",
                    }],
                    "Version": UPLOADED_POLICY_VERSION,
                })
                .to_string()
            },
            reported: |arn| {
                format!(
                    r#"{{"Version":"{UPLOADED_POLICY_VERSION}","Statement":[{{"Sid":"negated","Effect":"Deny","NotPrincipal":{{"AWS":"{}"}},"NotAction":"sqs:DeleteMessage","NotResource":"{arn}"}}]}}"#,
                    root_of(OTHER_ACCOUNT)
                )
            },
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("stored-policy-{index}");
        let url = create_ok(&router, &name, &json!({})).await;
        let arn = expected_arn(&name);

        upload(&router, &url, &(row.uploaded)(&arn)).await;
        let actual = policy_of(&router, &url)
            .await
            .unwrap_or_else(|| panic!("case {}: the queue reports no Policy", row.case));
        let expected = (row.reported)(&arn);
        assert_eq!(
            actual, expected,
            "case {}: expected {expected}, got {actual}",
            row.case
        );
    }
}

/// The document a grant assembles carries the service's own envelope: its own version, and its
/// default-policy id only for the document it synthesised itself.
#[tokio::test]
async fn the_document_a_grant_assembles_carries_the_services_own_envelope() {
    // A queue carrying no policy: the whole document is the service's, id included, and a
    // second grant onto it keeps that id because the document is still the one it synthesised.
    let router = emulator();
    let name = "assembled-synthesised";
    let url = create_ok(&router, name, &json!({})).await;
    let arn = expected_arn(name);

    grant(&router, &url, "first", OTHER_ACCOUNT).await;
    let expected = format!(
        r#"{{"Version":"{GENERATED_POLICY_VERSION}","Id":"{arn}{GENERATED_POLICY_ID_SUFFIX}","Statement":[{{"Sid":"first","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"{GENERATED_ACTION_PREFIX}ReceiveMessage","Resource":"{arn}"}}]}}"#,
        root_of(OTHER_ACCOUNT)
    );
    let actual = policy_of(&router, &url)
        .await
        .expect("case the first grant: the queue reports no Policy");
    assert_eq!(
        actual, expected,
        "case the first grant: expected {expected}, got {actual}"
    );

    grant(&router, &url, "second", SECOND_ACCOUNT).await;
    let actual = policy_of(&router, &url)
        .await
        .expect("case a second grant: the queue reports no Policy");
    let expected = format!(
        r#"{{"Version":"{GENERATED_POLICY_VERSION}","Id":"{arn}{GENERATED_POLICY_ID_SUFFIX}","Statement":[{{"Sid":"first","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"{GENERATED_ACTION_PREFIX}ReceiveMessage","Resource":"{arn}"}},{{"Sid":"second","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"{GENERATED_ACTION_PREFIX}ReceiveMessage","Resource":"{arn}"}}]}}"#,
        root_of(OTHER_ACCOUNT),
        root_of(SECOND_ACCOUNT)
    );
    assert_eq!(
        actual, expected,
        "case a second grant: expected {expected}, got {actual}"
    );
}

/// The same envelope around a document the service did NOT synthesise: the statements the
/// caller uploaded are kept, and the version and the id are the service's — which states no id
/// at all, whatever the uploaded document stated. A revoke assembles the same envelope.
#[tokio::test]
async fn the_document_assembled_over_an_uploaded_policy_states_no_id() {
    let router = emulator();
    let name = "assembled-uploaded";
    let url = create_ok(&router, name, &json!({})).await;
    let arn = expected_arn(name);

    let uploaded = json!({
        "Version": UPLOADED_POLICY_VERSION,
        "Id": format!("{arn}/uploaded"),
        "Statement": [{
            "Sid": "uploaded",
            "Effect": "Allow",
            "Principal": {"AWS": root_of(OTHER_ACCOUNT)},
            "Action": "sqs:SendMessage",
            "Resource": arn,
        }],
    })
    .to_string();
    upload(&router, &url, &uploaded).await;

    grant(&router, &url, "granted", SECOND_ACCOUNT).await;
    let actual = policy_of(&router, &url)
        .await
        .expect("case a grant onto an uploaded policy: the queue reports no Policy");
    let expected = format!(
        r#"{{"Version":"{GENERATED_POLICY_VERSION}","Id":"{UNSTATED_POLICY_ID}","Statement":[{{"Sid":"uploaded","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"sqs:SendMessage","Resource":"{arn}"}},{{"Sid":"granted","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"{GENERATED_ACTION_PREFIX}ReceiveMessage","Resource":"{arn}"}}]}}"#,
        root_of(OTHER_ACCOUNT),
        root_of(SECOND_ACCOUNT)
    );
    assert_eq!(
        actual, expected,
        "case a grant onto an uploaded policy: expected {expected}, got {actual}"
    );

    // A revoke assembles the document the same way: the statement the label identifies goes,
    // every other statement stays, and the envelope is the one the service writes.
    let _ = ok(
        &router,
        "RemovePermission",
        json!({"QueueUrl": &url, "Label": "granted"}),
    )
    .await;
    let actual = policy_of(&router, &url)
        .await
        .expect("case revoking the granted label: the queue reports no Policy");
    let expected = format!(
        r#"{{"Version":"{GENERATED_POLICY_VERSION}","Id":"{UNSTATED_POLICY_ID}","Statement":[{{"Sid":"uploaded","Effect":"Allow","Principal":{{"AWS":"{}"}},"Action":"sqs:SendMessage","Resource":"{arn}"}}]}}"#,
        root_of(OTHER_ACCOUNT)
    );
    assert_eq!(
        actual, expected,
        "case revoking the granted label: expected {expected}, got {actual}"
    );
}

/// The rendering is a FIXED POINT: uploading the very document the queue reported leaves the
/// queue reporting the same bytes, so a client that reads a policy, edits a statement out of it
/// and re-puts it gets the document it sent.
#[tokio::test]
async fn re_uploading_the_reported_document_reports_the_same_bytes() {
    let router = emulator();
    let name = "stored-policy-round-trip";
    let url = create_ok(&router, name, &json!({})).await;
    let arn = expected_arn(name);

    grant(&router, &url, "granted", OTHER_ACCOUNT).await;
    let reported = policy_of(&router, &url)
        .await
        .expect("case the granted policy: the queue reports no Policy");

    upload(&router, &url, &reported).await;
    let round_tripped = policy_of(&router, &url)
        .await
        .expect("case re-uploading the reported document: the queue reports no Policy");
    assert_eq!(
        round_tripped, reported,
        "case re-uploading the reported document: expected {reported}, got {round_tripped}"
    );

    // And the statements survive the round trip as the policy states them, not just as bytes.
    let parsed: Value = serde_json::from_str(&round_tripped).unwrap_or_else(|error| {
        panic!("case re-uploading the reported document: not a document ({error})")
    });
    assert_eq!(
        parsed["Statement"][0]["Resource"],
        json!(arn),
        "case re-uploading the reported document: expected the queue's own ARN, got \
         {round_tripped}"
    );
}
