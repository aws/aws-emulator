// SPDX-License-Identifier: CC0-1.0

//! The one rule for wording a `@pattern` refusal of this service, asserted through BOTH
//! layers that raise such a violation.
//!
//! The rule under test ([`super::constraint_message`]): a member whose value is outside
//! the `@pattern` its model declares is refused with the modelled `ValidationException`
//! (HTTP 400) worded as ONE sentence whose only variable part is the dotted MODEL member
//! path of the member that failed. The sentence states neither the value the caller sent
//! nor the regular expression the server holds — including
//! [`super::BUCKET_NAME_PATTERN`], which the `Violation` record carries and the sentence
//! drops.
//!
//! Both layers are driven, because each is reached through a different half of the crate
//! and the renderer is shared between them: the boundary constraint walk refuses
//! `S3Bucket$BucketOwner`, whose pattern compiles, and the handler refuses
//! `S3Bucket$BucketName`, whose look-around pattern does not compile there
//! ([`super::bucket_name_matches_model_pattern`]) and which is the one use of
//! [`super::BUCKET_NAME_PATTERN`].

use std::sync::Arc;

use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{constraint_message, BUCKET_NAME_PATTERN};

/// This service's SigV4 signing name, which is what routes a request to it, and the
/// Region every request below is signed for.
const SIGNING_NAME: &str = "ssm-guiconnect";
const REGION: &str = "us-east-1";

/// The operation both `@pattern` members belong to, by its modelled name.
const UPDATE: &str = "UpdateConnectionRecordingPreferences";

/// An access key id no identity store holds a record for, which resolves to the account's
/// own ambient identity — so nothing about the CALLER can refuse these calls.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// A `KMSKeyArn` inside its modelled `@length(1, 2048)`, so the key member refuses
/// nothing.
const KEY_ARN: &str =
    "arn:aws:kms:us-east-1:123456789012:key/1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

/// The dotted model member paths of the two `@pattern` members of this service's input
/// (`smithy_query(query="closure", operation="UpdateConnectionRecordingPreferences")`
/// gives exactly these two: `S3Bucket$BucketName` and `S3Bucket$BucketOwner`).
const BUCKET_NAME_PATH: &str =
    "ConnectionRecordingPreferences.RecordingDestinations.S3Buckets.BucketName";
const BUCKET_OWNER_PATH: &str =
    "ConnectionRecordingPreferences.RecordingDestinations.S3Buckets.BucketOwner";

/// The sentence a `@pattern` refusal is worded as, written out here rather than read from
/// the crate so the assertion does not compare the implementation with itself.
fn invalid_value(member: &str) -> String {
    format!("The value provided for {member} isn't valid.")
}

/// An Update body carrying `owner` and `bucket`.
fn body(owner: &str, bucket: &str) -> Value {
    json!({
        "ConnectionRecordingPreferences": {
            "RecordingDestinations": {
                "S3Buckets": [{ "BucketOwner": owner, "BucketName": bucket }]
            },
            "KMSKeyArn": KEY_ARN,
        },
        "ClientToken": "pattern-wording-case",
    })
}

/// This service alone over its own engine: a `@pattern` violation is refused ahead of
/// every gate that reads another service's state, so nothing else has to be mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing here is signed: the `Authorization` header carries only the credential
    // scope, which is where the Region and the caller are read from.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// One Update over the restJson1 wire, reduced to `(status, error code, message)`.
async fn update(router: &MultiServiceRouter, body: &Value) -> (u16, String, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://{SIGNING_NAME}.{REGION}.amazonaws.com/{UPDATE}"
        ))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/\
                 {SIGNING_NAME}/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(&response.into_body()).to_string();
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = parsed
        .get("message")
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, code, message)
}

/// RULE: whichever layer raises the `@pattern` violation, the refusal is the one sentence
/// naming the failed member by its model path, and it withholds the server's requirement.
#[tokio::test]
async fn a_pattern_refusal_names_the_member_and_withholds_the_requirement() {
    let too_long_name = "a".repeat(64);
    let valid_owner = "123456789012";
    let valid_name = "rdp-recordings";

    // (case, owner, bucket, the member path the sentence must name). The rows differ
    // along what the rule generalises over: which member failed, which layer refuses it,
    // and the SHAPE of the offending value.
    let rows: [(&str, &str, &str, &str); 8] = [
        (
            "a bucket name shaped like an IPv4 address",
            valid_owner,
            "10.0.0.1",
            BUCKET_NAME_PATH,
        ),
        (
            "a bucket name carrying an upper-case character",
            valid_owner,
            "RDP-Recordings",
            BUCKET_NAME_PATH,
        ),
        (
            "a bucket name carrying a character no label admits",
            valid_owner,
            "rdp_recordings",
            BUCKET_NAME_PATH,
        ),
        (
            "a bucket name one character above the pattern's length lookahead",
            valid_owner,
            too_long_name.as_str(),
            BUCKET_NAME_PATH,
        ),
        (
            "a bucket name whose last label is empty",
            valid_owner,
            "rdp-recordings.",
            BUCKET_NAME_PATH,
        ),
        (
            "an owner one digit short",
            "12345678901",
            valid_name,
            BUCKET_OWNER_PATH,
        ),
        (
            "an owner of twelve characters, one of them not a digit",
            "12345678901a",
            valid_name,
            BUCKET_OWNER_PATH,
        ),
        (
            "an owner of twelve digits with surrounding space",
            " 12345678901 ",
            valid_name,
            BUCKET_OWNER_PATH,
        ),
    ];

    for (case, owner, bucket, member) in rows {
        let router = emulator();
        let (status, code, message) = update(&router, &body(owner, bucket)).await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {status}");
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?}"
        );
        let expected = invalid_value(member);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // What the sentence withholds: the framework's aggregated prefix, the value the
        // caller sent, and the server's own requirement — the modelled pattern of either
        // member, and any part of the one this crate holds as a constant.
        for withheld in [
            "validation error",
            "regular expression",
            "^[0-9]{12}$",
            BUCKET_NAME_PATTERN,
            "(?=^.{3,63}$)",
            "(?!^(\\d+\\.)+\\d+$)",
            owner,
            bucket,
        ] {
            assert!(
                !message.contains(withheld),
                "case {case:?}: the sentence must withhold {withheld:?}, got {message:?}"
            );
        }
    }
}

/// RULE, at the renderer itself: a `Violation` record carries the requirement that was
/// broken, and the sentence built from it drops that payload — which is why the one use
/// of [`BUCKET_NAME_PATTERN`] can hand the pattern over without any refusal reporting it.
#[test]
fn the_sentence_drops_the_pattern_the_violation_record_carries() {
    let violation = Violation {
        path: path::join(&[
            path::member("ConnectionRecordingPreferences"),
            path::member("RecordingDestinations"),
            path::member("S3Buckets"),
            path::element(1),
            path::member("BucketName"),
        ]),
        kind: ViolationKind::Pattern(BUCKET_NAME_PATTERN.to_string()),
        value: Some("10.0.0.1".to_string()),
        sensitive: false,
    };
    // The record does carry it, which is the only claim made for the constant.
    assert!(
        matches!(&violation.kind, ViolationKind::Pattern(pattern) if pattern == BUCKET_NAME_PATTERN),
        "the violation record must carry the modelled pattern, got {:?}",
        violation.kind
    );
    let message = constraint_message(std::slice::from_ref(&violation))
        .expect("a `@pattern` violation is one this service words itself");
    let expected = invalid_value(BUCKET_NAME_PATH);
    assert_eq!(
        message, expected,
        "case \"a pattern violation of the bucket name\": expected {expected:?}, got {message:?}"
    );
    for withheld in [BUCKET_NAME_PATTERN, "10.0.0.1", ".1.member."] {
        assert!(
            !message.contains(withheld),
            "case \"a pattern violation of the bucket name\": the sentence must withhold \
             {withheld:?}, got {message:?}"
        );
    }
}
