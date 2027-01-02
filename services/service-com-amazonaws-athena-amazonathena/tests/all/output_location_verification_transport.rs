// SPDX-License-Identifier: CC0-1.0

//! What a results bucket's own policy decides about the verification Athena makes on it, where
//! that policy is written over the TRANSPORT the call arrived on.
//!
//! The rule under test: **a call this emulator makes to another service's resource on a
//! caller's behalf is a request made over an encrypted transport, exactly like every request
//! arriving at one of its endpoints, so the global condition key stating whether a request was
//! sent using SSL carries `true` for it — and a policy clause written over that key is decided
//! against that value rather than left undecided.** Applied here to the Amazon S3 read of where
//! the results bucket resides, which Athena makes with the caller's identity before it accepts
//! a submission: a destination whose policy DENIES access whenever the transport is not
//! encrypted denies nothing about that read, so the submission is accepted, the query runs and
//! its results land at the location it resolved; a destination whose policy denies access
//! whenever the transport IS encrypted refuses it, because that clause really does hold.
//!
//! Why it matters beyond the clause itself: "deny every request that did not arrive over TLS"
//! is the guardrail almost every results bucket carries — it is what a deployment framework's
//! `enforceSSL` switch writes, and what a compliance baseline requires of a bucket — so a
//! service that reads such a clause as undecidable refuses every query whose results bucket is
//! hardened that way, while AWS runs them all. A handler that submits a query then fails
//! outright, with no execution minted to look at.
//!
//! A clause over a key this emulator really knows nothing about stays fail-closed, which the
//! last row pins: the rule is about the one value such a call DOES answer, not about reading
//! every unknown key as satisfied.
//!
//! Athena and Amazon S3 are mounted on ONE shared engine and driven over the wire the
//! production front door uses, so what is asserted is what an SDK client observes. Every row
//! signs with the account's own published credential, which no identity-based document bounds:
//! what decides each row is the destination's own policy alone.
//!
//! The rows differ along what the rule generalises over: the OPERATOR the clause is written
//! with (the boolean comparison, its `IfExists` form, a string comparison, the existence test),
//! how the clause SPELLS its value (the JSON string and the JSON boolean), which ACTIONS the
//! statement covers (the bucket-location read itself and a wildcard over the whole service),
//! which VALUE it compares against (so both the clause that holds and the clause that does not
//! are covered), and a key the call answers nothing for at all.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    DEFAULT_WORK_GROUP, RESULT_OBJECT_ROWS_SUFFIX,
};
use service_com_amazonaws_s3_amazons3::state::bucket_arn;
use smithy_server_runtime::MultiServiceRouter;

use super::query_result_objects::{create_bucket, object, succeeded};

/// The statement every row submits: the smallest one whose result is a row set, so an accepted
/// row leaves a `.csv` behind at the location it resolved.
const SQL: &str = "SELECT 1 AS n";

/// The prefix under each bucket a row's results land at.
const PREFIX: &str = "results";

/// The global condition key every row's clause is written over: "`aws:SecureTransport` —
/// whether the request was sent using SSL" (AWS General Reference, *Global condition context
/// keys*).
const TRANSPORT_KEY: &str = "aws:SecureTransport";

/// A key of the same published list that a call Athena makes answers NOTHING for, for the row
/// that pins the fail-closed reading: "`aws:SourceIp` — the requester's IP address", which is a
/// property of the connection a request arrived on and there is no such connection here.
const ADDRESS_KEY: &str = "aws:SourceIp";

/// Amazon S3's own action for reading where a bucket resides, which is the call Athena makes to
/// verify a results location.
const LOCATION_READ_ACTION: &str = "s3:GetBucketLocation";

/// One row: the statement the destination bucket's policy carries, and whether Athena may have
/// that bucket verified for the caller under it.
struct Row {
    /// What the row is.
    case: &'static str,
    /// The bucket this row's results location names, which carries this row's policy alone.
    bucket: &'static str,
    /// The one statement that policy holds.
    statement: Value,
    /// Whether the policies in force let Athena verify that bucket.
    verified: bool,
}

/// Athena and Amazon S3 mounted on ONE shared engine, the way the router mounts every service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// A `Deny` of `action` on `bucket` and everything under it, conditioned on `condition`.
fn deny(action: &str, bucket: &str, condition: Value) -> Value {
    json!({
        "Effect": "Deny",
        "Principal": "*",
        "Action": action,
        "Resource": [bucket_arn(bucket), format!("{}/*", bucket_arn(bucket))],
        "Condition": condition,
    })
}

/// Store `statement` as the whole policy of `bucket`, over Amazon S3's own `PutBucketPolicy`
/// route — so the document a row is judged by is one a client really installed.
async fn install_policy(router: &MultiServiceRouter, bucket: &str, statement: &Value) {
    let document = json!({ "Version": "2012-10-17", "Statement": [statement] });
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{bucket}?policy"))
        .header("host", "s3.us-east-1.amazonaws.com")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={}/20260101/us-east-1/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified",
                crate::harness::ACCOUNT_ACCESS_KEY_ID
            ),
        )
        .body(bytes::Bytes::from(document.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "setup: the policy of s3://{bucket} must be stored, got {}",
        response.status()
    );
}

/// RULE: the Amazon S3 read Athena verifies a results location with is made over an encrypted
/// transport, so the key saying whether a request was sent using SSL carries `true` for it: a
/// destination policy that denies UNENCRYPTED access leaves the submission alone — it is
/// accepted, runs and writes its results — while one whose clause really does hold refuses it
/// with `InvalidRequestException` naming that bucket, and one written over a key the call
/// answers nothing for keeps the fail-closed reading.
#[tokio::test]
async fn the_results_bucket_verification_is_made_over_an_encrypted_transport() {
    let router = emulator();

    let rows: Vec<Row> = vec![
        Row {
            case: "a deny of the bucket-location read when the transport is not encrypted",
            bucket: "athena-transport-denied-plaintext-read",
            statement: deny(
                LOCATION_READ_ACTION,
                "athena-transport-denied-plaintext-read",
                json!({ "Bool": { TRANSPORT_KEY: "false" } }),
            ),
            verified: true,
        },
        Row {
            case: "a deny of every action of this service when the transport is not encrypted",
            bucket: "athena-transport-denied-plaintext-all",
            statement: deny(
                "s3:*",
                "athena-transport-denied-plaintext-all",
                json!({ "Bool": { TRANSPORT_KEY: "false" } }),
            ),
            verified: true,
        },
        Row {
            case: "the same guardrail with the value spelled as a JSON boolean",
            bucket: "athena-transport-denied-plaintext-json",
            statement: deny(
                "s3:*",
                "athena-transport-denied-plaintext-json",
                json!({ "Bool": { TRANSPORT_KEY: false } }),
            ),
            verified: true,
        },
        Row {
            case: "the same guardrail under the operator's IfExists form",
            bucket: "athena-transport-denied-plaintext-ifexists",
            statement: deny(
                "s3:*",
                "athena-transport-denied-plaintext-ifexists",
                json!({ "BoolIfExists": { TRANSPORT_KEY: "false" } }),
            ),
            verified: true,
        },
        Row {
            case: "the same guardrail written as a string comparison against the encrypted value",
            bucket: "athena-transport-denied-plaintext-string",
            statement: deny(
                "s3:*",
                "athena-transport-denied-plaintext-string",
                json!({ "StringNotEquals": { TRANSPORT_KEY: "true" } }),
            ),
            verified: true,
        },
        Row {
            case: "a deny conditioned on the key carrying no value at all",
            bucket: "athena-transport-denied-absent-key",
            statement: deny(
                "s3:*",
                "athena-transport-denied-absent-key",
                json!({ "Null": { TRANSPORT_KEY: "true" } }),
            ),
            verified: true,
        },
        Row {
            case: "a deny of every action of this service when the transport IS encrypted",
            bucket: "athena-transport-denied-encrypted",
            statement: deny(
                "s3:*",
                "athena-transport-denied-encrypted",
                json!({ "Bool": { TRANSPORT_KEY: "true" } }),
            ),
            verified: false,
        },
        Row {
            case: "a deny conditioned on a key this call answers nothing for",
            bucket: "athena-transport-denied-by-address",
            statement: deny(
                "s3:*",
                "athena-transport-denied-by-address",
                json!({ "NotIpAddress": { ADDRESS_KEY: "10.0.0.0/8" } }),
            ),
            verified: false,
        },
    ];

    for row in &rows {
        create_bucket(&router, row.bucket).await;
        install_policy(&router, row.bucket, &row.statement).await;
    }

    // Every row is submitted before any accepted one is read back, so the span a completion is
    // owed after elapses once for the whole table rather than once per row.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let case = row.case;
        let before = crate::harness::history(&router, DEFAULT_WORK_GROUP).await;
        let (status, answer) = crate::harness::call_as(
            &router,
            crate::harness::ACCOUNT_ACCESS_KEY_ID,
            "StartQueryExecution",
            &json!({
                "QueryString": SQL,
                "ResultConfiguration": {
                    "OutputLocation": format!("s3://{}/{PREFIX}/", row.bucket)
                },
            }),
        )
        .await;

        if !row.verified {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the submission refused, got {status} with {answer}"
            );
            let expected = format!("Unable to verify/create output bucket {}", row.bucket);
            assert_eq!(
                answer["Message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {answer}"
            );
            assert!(
                answer["__type"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("InvalidRequestException"),
                "case {case:?}: expected InvalidRequestException, got {answer}"
            );
            let after = crate::harness::history(&router, DEFAULT_WORK_GROUP).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused submission mints no execution, had {before:?} and got \
                 {after:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the submission accepted, got {status} with {answer}"
        );
        let id = answer["QueryExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
            .to_string();
        started.push((row, id));
    }

    // What an accepted submission leaves behind: the execution reports the location it
    // resolved and the results object is really there — so a guardrail that denies plaintext
    // access leaves the WRITE alone too, not just the verification before it.
    for (row, id) in &started {
        let case = row.case;
        let reported = succeeded(&router, case, id).await;
        let location = format!("s3://{}/{PREFIX}/{id}{RESULT_OBJECT_ROWS_SUFFIX}", row.bucket);
        assert_eq!(
            reported["ResultConfiguration"]["OutputLocation"].as_str(),
            Some(location.as_str()),
            "case {case:?}: expected the results at {location:?}, got {reported}"
        );
        let key = format!("{PREFIX}/{id}{RESULT_OBJECT_ROWS_SUFFIX}");
        let (served, body) = object(&router, row.bucket, &key).await;
        assert_eq!(
            served, 200,
            "case {case:?}: the results object s3://{}/{key} must be served, got {served} with \
             {body}",
            row.bucket
        );
    }
}
