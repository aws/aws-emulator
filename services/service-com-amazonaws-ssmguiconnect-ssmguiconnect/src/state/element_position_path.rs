// SPDX-License-Identifier: CC0-1.0

//! The one rule for the path a violation of a member INSIDE a list element is recorded at,
//! asserted on the records [`super::preference_violations`] builds and through the
//! operation that consults them.
//!
//! The rule under test: a member of a list element is named by the list member, the
//! element's 1-based position, the collection step and the element's member — the spelling
//! the framework's own constraint walk uses, stated once in
//! [`::service_common::validation::element_member_path`] and asked for by
//! [`super::preference_violations`], so this service and the walk cannot spell one position
//! differently.
//!
//! Both halves the rule reaches are driven here: the record, whose path is compared with
//! the spelling written out by hand (so the assertion does not compare the implementation
//! with itself) and with the shared builder's own output, and
//! `UpdateConnectionRecordingPreferences`, the operation whose refusal path builds those
//! records — whose response is unchanged by the spelling, because
//! [`super::constraint_message`] reports the model member path, which carries no position.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::{ConnectionRecordingPreferences, RecordingDestinations, S3Bucket};

use super::preference_violations;

/// This service's SigV4 signing name, which is what routes a request to it, and the
/// Region every request below is signed for.
const SIGNING_NAME: &str = "ssm-guiconnect";
const REGION: &str = "us-east-1";

/// The operation whose refusal path builds the records under test, by its modelled name.
const UPDATE: &str = "UpdateConnectionRecordingPreferences";

/// An access key id no identity store holds a record for, which resolves to the account's
/// own ambient identity — so nothing about the CALLER can refuse these calls.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// A `BucketOwner` inside its modelled `^[0-9]{12}$`, so the owner member refuses nothing.
const OWNER: &str = "123456789012";

/// A `KMSKeyArn` inside its modelled `@length(1, 2048)`, so the key member refuses
/// nothing.
const KEY_ARN: &str =
    "arn:aws:kms:us-east-1:123456789012:key/1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

/// A bucket name inside the modelled `S3Bucket$BucketName` pattern, so it raises nothing.
const VALID_NAME: &str = "rdp-recordings";

/// A bucket name outside that pattern (an upper-case character no label admits), so every
/// element carrying it raises exactly one record.
const INVALID_NAME: &str = "RDP-Recordings";

/// The sentence a `@pattern` refusal of the bucket name is worded as, written out here
/// rather than read from the crate so the assertion does not compare the implementation
/// with itself.
const REFUSAL: &str = "The value provided for \
     ConnectionRecordingPreferences.RecordingDestinations.S3Buckets.BucketName isn't valid.";

/// The preferences `buckets` are submitted as, in the order given.
fn preferences(buckets: &[&str]) -> ConnectionRecordingPreferences {
    ConnectionRecordingPreferences {
        recording_destinations: RecordingDestinations {
            s3_buckets: buckets
                .iter()
                .map(|name| S3Bucket {
                    bucket_owner: OWNER.to_string(),
                    bucket_name: (*name).to_string(),
                })
                .collect(),
        },
        kms_key_arn: KEY_ARN.to_string(),
    }
}

/// The path a violation of `BucketName` on the element at `position` (0-based) must be
/// recorded at, written out segment by segment rather than built by either the crate or
/// the shared helper.
///
/// The framework lowercases a member name's FIRST character only, which is why `S3Buckets`
/// appears as `s3Buckets`; `member` is its collection step.
fn expected_path(position: usize) -> String {
    format!(
        "connectionRecordingPreferences.recordingDestinations.s3Buckets.{}.member.bucketName",
        position + 1
    )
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
async fn update(router: &MultiServiceRouter, bucket: &str) -> (u16, String, String) {
    let body = json!({
        "ConnectionRecordingPreferences": {
            "RecordingDestinations": {
                "S3Buckets": [{ "BucketOwner": OWNER, "BucketName": bucket }]
            },
            "KMSKeyArn": KEY_ARN,
        },
        "ClientToken": "element-position-path-case",
    });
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
            serde_json::to_vec(&body).expect("serialize the request body"),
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

/// RULE: every record names the element's 1-based position followed by the collection
/// step, the spelling the shared builder owns.
///
/// The rows differ along what the rule generalises over: how many elements were submitted,
/// WHICH of them are outside the pattern, and therefore which positions are named — the
/// first element, a later one, several at once, and one after valid elements.
#[test]
fn a_record_names_the_elements_one_based_position_before_the_collection_step() {
    // (case, the submitted bucket names, the 0-based positions a record is expected at).
    let rows: [(&str, &[&str], &[usize]); 6] = [
        ("the only element, outside the pattern", &[INVALID_NAME], &[0]),
        ("the only element, inside the pattern", &[VALID_NAME], &[]),
        (
            "the second of two elements",
            &[VALID_NAME, INVALID_NAME],
            &[1],
        ),
        (
            "both elements of two",
            &[INVALID_NAME, INVALID_NAME],
            &[0, 1],
        ),
        (
            "the last of ten, after nine valid ones",
            &[
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                VALID_NAME,
                INVALID_NAME,
            ],
            &[9],
        ),
        (
            "every other element of five",
            &[
                INVALID_NAME,
                VALID_NAME,
                INVALID_NAME,
                VALID_NAME,
                INVALID_NAME,
            ],
            &[0, 2, 4],
        ),
    ];

    for (case, buckets, positions) in rows {
        let violations = preference_violations(&preferences(buckets));
        let actual: Vec<&str> = violations.iter().map(|one| one.path.as_str()).collect();
        let expected: Vec<String> = positions.iter().copied().map(expected_path).collect();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the records at {expected:?}, got {actual:?}"
        );
        // The same spelling the shared builder produces, so the migrated call site and
        // the framework's constraint walk cannot drift apart.
        for (violation, position) in violations.iter().zip(positions.iter().copied()) {
            let tail = ::service_common::validation::element_member_path(
                "S3Buckets",
                position,
                "BucketName",
            );
            assert!(
                violation.path.ends_with(&tail),
                "case {case:?}: expected the path to end with the shared tail {tail:?}, \
                 got {:?}",
                violation.path
            );
        }
    }
}

/// RULE, through the operation that consults those records: the Update refuses a bucket
/// name outside the pattern with the one `ValidationException` sentence, which names the
/// MODEL member path and therefore carries no position at all.
#[tokio::test]
async fn the_update_refuses_the_element_without_reporting_its_position() {
    // The rows differ along the shape of the offending value; the model bounds `S3Buckets`
    // at one value, so the position the record carries is the first one in every case.
    let too_long_name = "a".repeat(64);
    let rows: [(&str, &str); 4] = [
        ("an upper-case character", INVALID_NAME),
        ("a name shaped like an IPv4 address", "10.0.0.1"),
        ("a name above the pattern's length lookahead", too_long_name.as_str()),
        ("a name whose last label is empty", "rdp-recordings."),
    ];

    for (case, bucket) in rows {
        let violations = preference_violations(&preferences(&[bucket]));
        let first = violations
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one violation record"));
        assert_eq!(
            first.path,
            expected_path(0),
            "case {case:?}: expected the record at {:?}, got {:?}",
            expected_path(0),
            first.path
        );

        let router = emulator();
        let (status, code, message) = update(&router, bucket).await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {status}");
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?}"
        );
        assert_eq!(
            message, REFUSAL,
            "case {case:?}: expected {REFUSAL:?}, got {message:?}"
        );
        for withheld in [".1.member.", "s3Buckets", bucket] {
            assert!(
                !message.contains(withheld),
                "case {case:?}: the sentence must withhold {withheld:?}, got {message:?}"
            );
        }
    }
}
