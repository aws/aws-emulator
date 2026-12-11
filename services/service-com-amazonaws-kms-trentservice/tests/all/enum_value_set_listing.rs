// SPDX-License-Identifier: CC0-1.0

//! WHICH values a constraint refusal of this service lists for a member of an enumerated
//! type, and in WHICH order.
//!
//! The rule under test: a value outside the set an enumerated member admits is refused with
//! `400 ValidationException` and one clause naming the rejected value, the member path and
//! the requirement `Member must satisfy enum value set: [<values>]`, whose bracketed list is
//! FIXED text of the requirement — the set the front door publishes for that member's type,
//! in the order that layer enumerates its own copy of it, with nothing taken from the
//! request. The order belongs to the TYPE (the table order of the admissible values, which
//! `crate::service::enum_value_sets` derives), so one type is listed alike under every
//! member targeting it, in any operation; and for the three types whose published set is not
//! the one this model declares on the member, the listing is that published set.
//!
//! The table differs along what the rule generalises over: the enumerated type (seven of
//! them), the operation and member the clause is stated at (fourteen members over twelve
//! operations, including two members of ONE operation and two operations sharing ONE type),
//! the rejected value, and whether the published set is the model's membership, a wider one
//! or one that lags the model. The two closing cases take types the recordings do not cover
//! at all — a signing algorithm and a key spec — and hold the listing to the invariants the
//! rule states for every type: exactly the modelled membership, and the same order wherever
//! the type is carried.

use serde_json::{json, Value};

use super::harness::{b64, call, create_key, error_code, error_message, one_violation, text, REGION};

/// The listing a refusal of an encryption algorithm states: the table order of the four
/// values `EncryptionAlgorithmSpec` declares (`smithy_query(query="shape",
/// shape="EncryptionAlgorithmSpec")`), which is not the order they are declared in.
const ENCRYPTION_ALGORITHM_LISTING: &[&str] = &[
    "RSAES_OAEP_SHA_1",
    "RSAES_OAEP_SHA_256",
    "SM2PKE",
    "SYMMETRIC_DEFAULT",
];

/// The listing a refusal of a MAC algorithm states: the table order of `MacAlgorithmSpec`.
const MAC_ALGORITHM_LISTING: &[&str] = &[
    "HMAC_SHA_384",
    "HMAC_SHA_256",
    "HMAC_SHA_224",
    "HMAC_SHA_512",
];

/// The listing a refusal of an import's expiration model states: the table order of
/// `ExpirationModelType`, which is its declaration reversed.
const EXPIRATION_MODEL_LISTING: &[&str] = &["KEY_MATERIAL_DOES_NOT_EXPIRE", "KEY_MATERIAL_EXPIRES"];

/// The listing a refusal of an external key store's connectivity states: the table order of
/// `XksProxyConnectivityType`, which is its declaration reversed.
const XKS_PROXY_CONNECTIVITY_LISTING: &[&str] = &["VPC_ENDPOINT_SERVICE", "PUBLIC_ENDPOINT"];

/// The listing a refusal of a data key PAIR's spec states: the table order of the asymmetric
/// key specs the front door validates that member against, which holds the three `ML_DSA_*`
/// specs `DataKeyPairSpec` itself does not declare.
const KEY_PAIR_SPEC_LISTING: &[&str] = &[
    "RSA_2048",
    "ECC_NIST_P384",
    "ML_KEM_512",
    "ECC_NIST_EDWARDS25519",
    "ML_DSA_87",
    "ML_DSA_65",
    "ECC_NIST_P256",
    "ML_KEM_1024",
    "ML_KEM_768",
    "ML_DSA_44",
    "ECC_NIST_P521",
    "RSA_3072",
    "SM2",
    "ECC_SECG_P256K1",
    "RSA_4096",
];

/// The listing a refusal of a DATA key's spec states: the key-spec catalogue the front door
/// validates that member against, published as it was written, rather than the two symmetric
/// lengths `DataKeySpec` declares.
const DATA_KEY_SPEC_LISTING: &[&str] = &[
    "RSA_2048",
    "RSA_3072",
    "RSA_4096",
    "ECC_NIST_P256",
    "ECC_NIST_P384",
    "ECC_NIST_P521",
    "ECC_SECG_P256K1",
    "ECC_NIST_EDWARDS25519",
    "SYMMETRIC_DEFAULT",
    "HMAC_224",
    "HMAC_256",
    "HMAC_384",
    "HMAC_512",
    "SM2",
    "ML_DSA_44",
    "ML_DSA_65",
    "ML_DSA_87",
];

/// The listing a refusal of an import's wrapping algorithm states: `AlgorithmSpec` as it is
/// declared, without the one value the published set lags the shape by.
const WRAPPING_ALGORITHM_LISTING: &[&str] = &[
    "RSAES_PKCS1_V1_5",
    "RSAES_OAEP_SHA_1",
    "RSAES_OAEP_SHA_256",
    "RSA_AES_KEY_WRAP_SHA_1",
    "RSA_AES_KEY_WRAP_SHA_256",
];

/// One row: a request carrying one value outside an enumerated member's set, and the whole
/// message the refusal states.
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The operation called.
    operation: &'static str,
    /// The request body, with exactly one member outside its value set.
    request: Value,
    /// The member path the clause is stated at.
    member: &'static str,
    /// The value that member carried.
    value: &'static str,
    /// The values the clause lists, in the order it lists them.
    listing: &'static [&'static str],
}

/// The whole message a refusal of one value outside one enumerated member's set states.
fn outside_the_value_set(member: &str, value: &str, listing: &[&str]) -> String {
    one_violation(&format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         enum value set: [{}]",
        listing.join(", ")
    ))
}

/// Every enumerated member of this service whose refusal is recorded, each reached through
/// the operation that declares it.
fn rows(key_id: &str, blob: &str) -> Vec<Row> {
    vec![
        Row {
            case: "a decrypt's encryption algorithm",
            operation: "Decrypt",
            request: json!({"CiphertextBlob": blob, "EncryptionAlgorithm": "RSAES_OAEP_SHA_512"}),
            member: "encryptionAlgorithm",
            value: "RSAES_OAEP_SHA_512",
            listing: ENCRYPTION_ALGORITHM_LISTING,
        },
        Row {
            // Another value at the same member: the list is the requirement's own text, so
            // it does not move with what was submitted.
            case: "a decrypt's encryption algorithm, spelled in lower case",
            operation: "Decrypt",
            request: json!({"CiphertextBlob": blob, "EncryptionAlgorithm": "symmetric_default"}),
            member: "encryptionAlgorithm",
            value: "symmetric_default",
            listing: ENCRYPTION_ALGORITHM_LISTING,
        },
        Row {
            // The same TYPE under another operation's member.
            case: "an encrypt's encryption algorithm",
            operation: "Encrypt",
            request: json!({"KeyId": key_id, "Plaintext": b64(b"a plaintext"),
                            "EncryptionAlgorithm": "AES_GCM"}),
            member: "encryptionAlgorithm",
            value: "AES_GCM",
            listing: ENCRYPTION_ALGORITHM_LISTING,
        },
        Row {
            // Two members of ONE operation target that type; each is listed alike.
            case: "a re-encrypt's source encryption algorithm",
            operation: "ReEncrypt",
            request: json!({"CiphertextBlob": blob, "DestinationKeyId": key_id,
                            "SourceEncryptionAlgorithm": "RSAES_OAEP_SHA_512"}),
            member: "sourceEncryptionAlgorithm",
            value: "RSAES_OAEP_SHA_512",
            listing: ENCRYPTION_ALGORITHM_LISTING,
        },
        Row {
            case: "a re-encrypt's destination encryption algorithm",
            operation: "ReEncrypt",
            request: json!({"CiphertextBlob": blob, "DestinationKeyId": key_id,
                            "DestinationEncryptionAlgorithm": "SM2"}),
            member: "destinationEncryptionAlgorithm",
            value: "SM2",
            listing: ENCRYPTION_ALGORITHM_LISTING,
        },
        Row {
            case: "a data key's spec",
            operation: "GenerateDataKey",
            request: json!({"KeyId": key_id, "KeySpec": "AES_512"}),
            member: "keySpec",
            value: "AES_512",
            listing: DATA_KEY_SPEC_LISTING,
        },
        Row {
            case: "a data key's spec, generated without its plaintext",
            operation: "GenerateDataKeyWithoutPlaintext",
            request: json!({"KeyId": key_id, "KeySpec": "AES_192"}),
            member: "keySpec",
            value: "AES_192",
            listing: DATA_KEY_SPEC_LISTING,
        },
        Row {
            case: "a data key pair's spec",
            operation: "GenerateDataKeyPair",
            request: json!({"KeyId": key_id, "KeyPairSpec": "RSA_1024"}),
            member: "keyPairSpec",
            value: "RSA_1024",
            listing: KEY_PAIR_SPEC_LISTING,
        },
        Row {
            case: "a data key pair's spec, generated without its plaintext",
            operation: "GenerateDataKeyPairWithoutPlaintext",
            request: json!({"KeyId": key_id, "KeyPairSpec": "ECC_NIST_P128"}),
            member: "keyPairSpec",
            value: "ECC_NIST_P128",
            listing: KEY_PAIR_SPEC_LISTING,
        },
        Row {
            case: "a MAC algorithm",
            operation: "GenerateMac",
            request: json!({"Message": b64(b"a message"), "KeyId": key_id,
                            "MacAlgorithm": "HMAC_SHA_1"}),
            member: "macAlgorithm",
            value: "HMAC_SHA_1",
            listing: MAC_ALGORITHM_LISTING,
        },
        Row {
            case: "a MAC algorithm, on the verifying half",
            operation: "VerifyMac",
            request: json!({"Message": b64(b"a message"), "KeyId": key_id,
                            "MacAlgorithm": "HMAC_SHA_3_256", "Mac": b64(b"a mac")}),
            member: "macAlgorithm",
            value: "HMAC_SHA_3_256",
            listing: MAC_ALGORITHM_LISTING,
        },
        Row {
            case: "an import's expiration model",
            operation: "ImportKeyMaterial",
            request: json!({"KeyId": key_id, "ImportToken": b64(b"an import token"),
                            "EncryptedKeyMaterial": b64(b"wrapped material"),
                            "ExpirationModel": "KEY_MATERIAL_NEVER_EXPIRES"}),
            member: "expirationModel",
            value: "KEY_MATERIAL_NEVER_EXPIRES",
            listing: EXPIRATION_MODEL_LISTING,
        },
        Row {
            case: "an import's wrapping algorithm",
            operation: "GetParametersForImport",
            request: json!({"KeyId": key_id, "WrappingAlgorithm": "RSAES_OAEP_SHA_512",
                            "WrappingKeySpec": "RSA_4096"}),
            member: "wrappingAlgorithm",
            value: "RSAES_OAEP_SHA_512",
            listing: WRAPPING_ALGORITHM_LISTING,
        },
        Row {
            case: "an external key store's connectivity, on an update",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": "cks-1234567890abcdef0",
                            "XksProxyConnectivity": "DIRECT_CONNECTIVITY"}),
            member: "xksProxyConnectivity",
            value: "DIRECT_CONNECTIVITY",
            listing: XKS_PROXY_CONNECTIVITY_LISTING,
        },
        Row {
            case: "an external key store's connectivity, on a create",
            operation: "CreateCustomKeyStore",
            request: json!({"CustomKeyStoreName": "an external store",
                            "XksProxyConnectivity": "PRIVATE_ENDPOINT"}),
            member: "xksProxyConnectivity",
            value: "PRIVATE_ENDPOINT",
            listing: XKS_PROXY_CONNECTIVITY_LISTING,
        },
    ]
}

/// Every enumerated member is refused with the set the front door publishes for its type,
/// in the order that layer lists it.
#[tokio::test]
async fn an_enum_member_is_refused_with_the_published_value_set() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "enum value set listings"})).await;
    let key_id = text("setup", &key, "KeyId");
    let sealed = super::harness::ok(
        &router,
        "Encrypt",
        &json!({"KeyId": key_id, "Plaintext": b64(b"a plaintext")}),
    )
    .await;
    let blob = text("setup", &sealed, "CiphertextBlob");

    for row in rows(&key_id, &blob) {
        let case = row.case;
        let (status, payload) = call(&router, REGION, row.operation, &row.request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} with {payload}"
        );
        let expected = outside_the_value_set(row.member, row.value, row.listing);
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }
}

/// The values a refusal lists for the member it was stated at, or `None` when its message
/// states no value set at all.
fn stated_listing(message: &str) -> Option<Vec<String>> {
    let (_, listed) = message.split_once("Member must satisfy enum value set: [")?;
    let (values, _) = listed.split_once(']')?;
    Some(values.split(", ").map(str::to_string).collect())
}

/// A type the recordings do not cover is held to the invariants the rule states for every
/// type: the listing holds exactly the values the model declares on the member, and one type
/// is listed alike wherever it is carried.
#[tokio::test]
async fn a_type_the_recordings_do_not_cover_keeps_the_modelled_membership() {
    use service_com_amazonaws_kms_trentservice::ops::types::shared_types;

    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "uncovered enum types"})).await;
    let key_id = text("setup", &key, "KeyId");

    // (case, the enumerated type, operation, request, the values the model declares on it)
    let cases: Vec<(&str, &str, &str, Value, &[&str])> = vec![
        (
            "a signing algorithm",
            "SigningAlgorithmSpec",
            "Sign",
            json!({"KeyId": key_id, "Message": b64(b"a message"),
                   "SigningAlgorithm": "RSASSA_PSS_SHA_1"}),
            shared_types::SIGNING_ALGORITHM_SPEC_VALUES,
        ),
        (
            "a signing algorithm, on the verifying half",
            "SigningAlgorithmSpec",
            "Verify",
            json!({"KeyId": key_id, "Message": b64(b"a message"), "Signature": b64(b"a signature"),
                   "SigningAlgorithm": "RSASSA_PSS_SHA_1"}),
            shared_types::SIGNING_ALGORITHM_SPEC_VALUES,
        ),
        (
            "a KMS key's spec",
            "KeySpec",
            "CreateKey",
            json!({"KeySpec": "RSA_1024"}),
            shared_types::KEY_SPEC_VALUES,
        ),
    ];

    let mut by_type: Vec<(&str, &str, Vec<String>)> = Vec::new();
    for (case, enumerated, operation, request, declared) in cases {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} with {payload}"
        );
        let message = error_message(&payload);
        let listed = stated_listing(&message)
            .unwrap_or_else(|| panic!("case {case:?}: expected a value set, got {message:?}"));

        let mut stated = listed.clone();
        stated.sort_unstable();
        let mut modelled: Vec<String> = declared.iter().map(|value| (*value).to_string()).collect();
        modelled.sort_unstable();
        assert_eq!(
            stated, modelled,
            "case {case:?}: expected exactly the modelled values {modelled:?}, got {listed:?}"
        );

        // Every member targeting one type lists it the same way.
        if let Some((first, _, listing)) =
            by_type.iter().find(|(_, held, _)| *held == enumerated)
        {
            assert_eq!(
                &listed, listing,
                "case {case:?}: expected the listing stated for {first:?}, {listing:?}, got \
                 {listed:?}"
            );
        }
        by_type.push((case, enumerated, listed));
    }
}
