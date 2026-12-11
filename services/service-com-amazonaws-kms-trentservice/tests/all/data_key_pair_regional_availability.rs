// SPDX-License-Identifier: CC0-1.0

//! Which Regions a data key pair of a given `KeyPairSpec` can be generated in, driven over
//! the wire through the shared [`super::harness`].
//!
//! The rule under test: a `DataKeyPairSpec` KMS offers in ONE PARTITION alone is refused in
//! every Region outside it with `UnsupportedOperationException` (HTTP 400) naming the member
//! and the spec, and nothing is generated; every other spec is served in every Region. The
//! one partitioned spec is `SM2`: "Use the KeyPairSpec parameter to choose an RSA or
//! Elliptic Curve (ECC) data key pair. In China Regions, you can also choose an SM2 data key
//! pair" (`smithy_query(query="doc",shape="GenerateDataKeyPair")`, and the same sentence on
//! `GenerateDataKeyPairWithoutPlaintext`).
//!
//! The table differs along what the rule generalises over: the operation (both operations
//! declaring the member), the Region (two Regions of the partition that offers the spec, two
//! outside it, and one whose name merely contains the partition's prefix) and the spec (the
//! partitioned one, an RSA pair, an elliptic-curve pair and a post-quantum KEM pair).

use serde_json::{json, Value};

use super::harness::{call, error_code, error_message, sealing_key_in, text, CHINA_REGION, REGION};

/// The two operations that generate a data key pair, both declaring `KeyPairSpec`.
const OPERATIONS: [&str; 2] = [
    "GenerateDataKeyPair",
    "GenerateDataKeyPairWithoutPlaintext",
];

/// One row: the Region a request is signed for, the spec it asks for, and whether that
/// Region offers it.
struct Row {
    case: &'static str,
    region: &'static str,
    spec: &'static str,
    offered: bool,
}

/// Every Region the rule is asserted in, crossed with the specs it is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the partitioned spec in a Region of its partition",
            region: CHINA_REGION,
            spec: "SM2",
            offered: true,
        },
        Row {
            case: "the partitioned spec in the other Region of its partition",
            region: "cn-northwest-1",
            spec: "SM2",
            offered: true,
        },
        Row {
            case: "the partitioned spec outside its partition",
            region: REGION,
            spec: "SM2",
            offered: false,
        },
        Row {
            case: "the partitioned spec in another Region outside its partition",
            region: "eu-west-1",
            spec: "SM2",
            offered: false,
        },
        Row {
            // A Region whose NAME merely contains the partition's prefix is not in it.
            case: "the partitioned spec in a Region named after a country",
            region: "us-cn-1",
            spec: "SM2",
            offered: false,
        },
        Row {
            case: "an RSA pair outside that partition",
            region: REGION,
            spec: "RSA_2048",
            offered: true,
        },
        Row {
            case: "an RSA pair inside it",
            region: CHINA_REGION,
            spec: "RSA_2048",
            offered: true,
        },
        Row {
            case: "an elliptic-curve pair outside it",
            region: REGION,
            spec: "ECC_NIST_P256",
            offered: true,
        },
        Row {
            case: "a post-quantum KEM pair outside it",
            region: REGION,
            spec: "ML_KEM_512",
            offered: true,
        },
    ]
}

/// The message a refusal of a spec the Region does not offer states: the member and the
/// value the request carried, which is the sentence
/// `crate::state::regional_availability` words.
fn not_offered(spec: &str) -> String {
    format!("DataKeyPairSpec {spec} is not supported in this Region")
}

/// A spec offered in one partition alone is served inside it and refused outside it, by
/// both operations that generate a data key pair.
#[tokio::test]
async fn a_spec_offered_in_one_partition_is_refused_outside_it() {
    let router = super::harness::router();

    for operation in OPERATIONS {
        for row in rows() {
            let case = format!("{operation} / {}", row.case);
            // The sealing key belongs to the Region the request is signed for, so each row
            // asks for a pair under a key of its own Region.
            let key_id = sealing_key_in(&router, row.region, &case).await;
            let request = json!({"KeyId": key_id, "KeyPairSpec": row.spec});
            let (status, payload) = call(&router, row.region, operation, &request).await;

            if !row.offered {
                assert_eq!(
                    (status, error_code(&payload).as_str()),
                    (400, "UnsupportedOperationException"),
                    "case {case:?}: expected HTTP 400 UnsupportedOperationException, got \
                     {status} with {payload}"
                );
                assert_eq!(
                    error_message(&payload),
                    not_offered(row.spec),
                    "case {case:?}: expected {:?}, got {payload}",
                    not_offered(row.spec)
                );
                continue;
            }

            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {payload}"
            );
            assert_eq!(
                payload["KeyPairSpec"],
                json!(row.spec),
                "case {case:?}: the answer must report the spec that was generated, got \
                 {payload}"
            );
            assert!(
                payload["PublicKey"].is_string()
                    && payload["PrivateKeyCiphertextBlob"].is_string(),
                "case {case:?}: expected both halves of a pair, got {payload}"
            );
        }
    }
}

/// A refused request leaves the key able to seal the pair the Region does offer: nothing
/// was consumed by the refusal, and the same key answers the next request.
#[tokio::test]
async fn a_refused_spec_leaves_the_key_able_to_seal_another_pair() {
    let router = super::harness::router();
    let key_id = sealing_key_in(&router, REGION, "a refused spec").await;

    let refused_request = json!({"KeyId": key_id, "KeyPairSpec": "SM2"});
    let (status, payload) = call(&router, REGION, "GenerateDataKeyPair", &refused_request).await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, "UnsupportedOperationException"),
        "case the refusal: expected HTTP 400 UnsupportedOperationException, got {status} with \
         {payload}"
    );

    let served: Value = {
        let request = json!({"KeyId": key_id, "KeyPairSpec": "ECC_NIST_P256"});
        let (status, payload) = call(&router, REGION, "GenerateDataKeyPair", &request).await;
        assert_eq!(
            status, 200,
            "case after the refusal: expected HTTP 200, got {status} with {payload}"
        );
        payload
    };
    assert_eq!(
        served["KeyPairSpec"],
        json!("ECC_NIST_P256"),
        "case after the refusal: the key must still seal the pair the Region offers, got \
         {served}"
    );
    assert!(
        !text("after the refusal", &served, "PublicKey").is_empty(),
        "case after the refusal: expected a public key, got {served}"
    );
}
