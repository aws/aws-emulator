// SPDX-License-Identifier: CC0-1.0

//! A CROSS-IMPLEMENTATION check of the primitive `DeriveSharedSecret` runs.
//!
//! The RULE asserted here: **the shared secret this service answers is the standard
//! Elliptic Curve Cryptography Cofactor Diffie-Hellman agreement of the two key pairs, so
//! a SECOND, independent implementation of that primitive reaches the same bytes from the
//! opposite two halves** — the peer's private key and the public key `GetPublicKey`
//! publishes for the KMS key ("Bob uses the Elliptic Curve Cryptography Cofactor
//! Diffie-Hellman Primitive to calculate the same raw secret using his private key and
//! Alice's public key", `smithy_query(query="doc",shape="DeriveSharedSecret")`).
//!
//! The suite beside this one (`key_agreement.rs`) recomputes the agreement with the SAME
//! curve library the service runs it with, so it holds whatever that library computes.
//! Here the peer is `aws-lc-rs` — the library this service already generates and signs
//! with, and a separate implementation of the same primitive — so the agreed bytes are
//! pinned to the standard rather than to one library's arithmetic. That is what makes a
//! future change of the curve crates' resolved releases observable as a test failure
//! instead of as a silent change of every derived secret.
//!
//! Every test is a TABLE over the NIST-standard curves a key-agreement key can be on,
//! each row agreeing with several independently generated peer key pairs, which is what
//! the rule generalises over: the curve and the peer key pair decide the bytes and
//! nothing else about the surface changes with them. The SM2 curve is left to the suite
//! beside this one: `aws-lc-rs` implements no agreement over it, so no second
//! implementation of that curve is reachable from here.
//!
//! No row carries a key id, a public key or a secret written here: every one of those is
//! a value the service produced, or a key pair the library generated, for that run.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{b64, ok, router, text, unb64};

/// The operation under test.
const OPERATION: &str = "DeriveSharedSecret";

/// The `KeyUsage` a key-agreement key carries (`smithy_query(shape="KeyUsageType")`).
const KEY_AGREEMENT: &str = "KEY_AGREEMENT";

/// The only `KeyAgreementAlgorithmSpec` the model declares
/// (`smithy_query(shape="KeyAgreementAlgorithmSpec")`).
const ECDH: &str = "ECDH";

/// How many independently generated peer key pairs each curve agrees with. More than one
/// peer is what keeps the assertion about the PRIMITIVE rather than about a single pair of
/// keys; three keeps the suite short while still spanning several random scalars.
const PEERS_PER_CURVE: usize = 3;

/// One row: a `KeySpec` whose key pair can agree, the second implementation's name for
/// that same curve, and the length of the agreed secret.
struct CurveCase {
    /// The `KeySpec` value (`smithy_query(shape="KeySpec")`).
    key_spec: &'static str,
    /// The agreement over this row's curve as the second implementation names it.
    agreement: &'static ::aws_lc_rs::agreement::Algorithm,
    /// How many bytes the raw agreed secret is: one field element of the curve, so
    /// ceil(field bits / 8) — 32 for the 256-bit field of P-256, 48 for P-384, 66 for the
    /// 521-bit field of P-521.
    shared_secret_len: usize,
}

/// The NIST-standard curves a `KEY_AGREEMENT` key pair can be on: "you must use an
/// asymmetric NIST-standard elliptic curve (ECC) or SM2 (China Regions only) KMS key pair
/// with a KeyUsage value of KEY_AGREEMENT"
/// (`smithy_query(query="doc",shape="DeriveSharedSecret")`).
static CURVE_CASES: &[CurveCase] = &[
    CurveCase {
        key_spec: "ECC_NIST_P256",
        agreement: &::aws_lc_rs::agreement::ECDH_P256,
        shared_secret_len: 32,
    },
    CurveCase {
        key_spec: "ECC_NIST_P384",
        agreement: &::aws_lc_rs::agreement::ECDH_P384,
        shared_secret_len: 48,
    },
    CurveCase {
        key_spec: "ECC_NIST_P521",
        agreement: &::aws_lc_rs::agreement::ECDH_P521,
        shared_secret_len: 66,
    },
];

/// The SEC1 point inside a DER-encoded X.509 `SubjectPublicKeyInfo`: its
/// `subjectPublicKey` BIT STRING, read with the maintained SPKI crate this service
/// encodes public keys with, which is the form the second implementation takes a peer's
/// public key in.
fn sec1_point(case: &str, public_key_spki: &[u8]) -> Vec<u8> {
    use ::spki::der::Decode;

    let spki = ::spki::SubjectPublicKeyInfoRef::from_der(public_key_spki).unwrap_or_else(|error| {
        panic!("case {case}: the published public key is a SubjectPublicKeyInfo: {error}")
    });
    spki.subject_public_key.raw_bytes().to_vec()
}

/// A peer key pair on the curve `algorithm` names, as (its private half, its public half
/// as a DER-encoded X.509 `SubjectPublicKeyInfo`) — a pair the SECOND implementation
/// generated, which is the position a peer holding its own key pair is in.
fn peer_key_pair(
    case: &str,
    algorithm: &'static ::aws_lc_rs::agreement::Algorithm,
) -> (::aws_lc_rs::agreement::PrivateKey, Vec<u8>) {
    use ::aws_lc_rs::encoding::{AsDer, PublicKeyX509Der};

    let private = ::aws_lc_rs::agreement::PrivateKey::generate(algorithm)
        .unwrap_or_else(|error| panic!("case {case}: the library generates a key pair: {error}"));
    let public = private.compute_public_key().unwrap_or_else(|error| {
        panic!("case {case}: a generated key pair has a public half: {error}")
    });
    let der: PublicKeyX509Der<'static> = public.as_der().unwrap_or_else(|error| {
        panic!("case {case}: the public half encodes as a SubjectPublicKeyInfo: {error}")
    });
    (private, der.as_ref().to_vec())
}

/// The agreement the SECOND implementation computes between the peer's private half and
/// the SEC1 point of the KMS key's published public half.
fn agreed_by_the_second_implementation(
    case: &str,
    private: &::aws_lc_rs::agreement::PrivateKey,
    algorithm: &'static ::aws_lc_rs::agreement::Algorithm,
    peer_point: &[u8],
) -> Vec<u8> {
    let peer = ::aws_lc_rs::agreement::UnparsedPublicKey::new(algorithm, peer_point);
    ::aws_lc_rs::agreement::agree(private, peer, ::aws_lc_rs::error::Unspecified, |secret| {
        Ok(secret.to_vec())
    })
    .unwrap_or_else(|error| panic!("case {case}: the two halves agree: {error}"))
}

/// A `KEY_AGREEMENT` key of `key_spec`, as (key id, key ARN).
async fn agreement_key(router: &MultiServiceRouter, key_spec: &str) -> (String, String) {
    let metadata = super::harness::create_key(
        router,
        &json!({
            "Description": "second implementation",
            "KeySpec": key_spec,
            "KeyUsage": KEY_AGREEMENT,
        }),
    )
    .await;
    (
        text(key_spec, &metadata, "KeyId"),
        text(key_spec, &metadata, "Arn"),
    )
}

/// The SEC1 point of the public key `GetPublicKey` publishes for `identifier`.
async fn published_point(router: &MultiServiceRouter, case: &str, identifier: &str) -> Vec<u8> {
    let answer = ok(router, "GetPublicKey", &json!({"KeyId": identifier})).await;
    sec1_point(case, &unb64(case, &answer, "PublicKey"))
}

/// The shared secret the service derives for `identifier` from `public_key_spki`.
async fn derived_secret(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    public_key_spki: &[u8],
) -> (Vec<u8>, String) {
    let answer = ok(
        router,
        OPERATION,
        &json!({
            "KeyId": identifier,
            "KeyAgreementAlgorithm": ECDH,
            "PublicKey": b64(public_key_spki),
        }),
    )
    .await;
    (
        unb64(case, &answer, "SharedSecret"),
        text(case, &answer, "KeyId"),
    )
}

/// The rule itself: for every NIST curve a key-agreement key can be on, and for several
/// independently generated peer key pairs on it, the secret the service derives from the
/// key's private half and the peer's public key is exactly the secret the second
/// implementation computes from the peer's private half and the key's published public
/// key.
#[tokio::test]
async fn the_derived_secret_is_the_agreement_a_second_implementation_computes() {
    let router = router();

    for row in CURVE_CASES {
        let (key_id, key_arn) = agreement_key(&router, row.key_spec).await;
        let kms_point = published_point(&router, row.key_spec, &key_id).await;
        let mut seen: Vec<Vec<u8>> = Vec::with_capacity(PEERS_PER_CURVE);

        for peer in 0..PEERS_PER_CURVE {
            let case = format!("{} with peer key pair {peer}", row.key_spec);
            let (peer_private, peer_public_spki) = peer_key_pair(&case, row.agreement);
            let expected = agreed_by_the_second_implementation(
                &case,
                &peer_private,
                row.agreement,
                &kms_point,
            );

            let (secret, reported_key) =
                derived_secret(&router, &case, &key_id, &peer_public_spki).await;

            assert_eq!(
                secret.len(),
                row.shared_secret_len,
                "case {case}: expected a {}-byte shared secret, got {} bytes",
                row.shared_secret_len,
                secret.len()
            );
            assert_eq!(
                secret, expected,
                "case {case}: the shared secret must be the agreement the second \
                 implementation computes, expected {expected:?}, got {secret:?}"
            );
            assert_eq!(
                reported_key, key_arn,
                "case {case}: expected the key ARN {key_arn}, got {reported_key}"
            );

            // Each peer key pair is a DIFFERENT input, so the agreement it reaches is
            // different bytes: without this the comparison above could hold for a
            // constant answered for every peer.
            assert!(
                !seen.contains(&secret),
                "case {case}: another peer key pair must reach another secret, got \
                 {secret:?} again"
            );
            seen.push(secret);
        }
    }
}

/// Deriving with the SAME peer twice answers those same bytes, and they are the bytes the
/// second implementation computes: the agreement is a function of the two key pairs, so
/// neither call invents anything of its own.
#[tokio::test]
async fn deriving_twice_answers_the_second_implementations_bytes_again() {
    let router = router();

    for row in CURVE_CASES {
        let case = row.key_spec;
        let (key_id, _) = agreement_key(&router, row.key_spec).await;
        let kms_point = published_point(&router, case, &key_id).await;
        let (peer_private, peer_public_spki) = peer_key_pair(case, row.agreement);
        let expected =
            agreed_by_the_second_implementation(case, &peer_private, row.agreement, &kms_point);

        let (first, _) = derived_secret(&router, case, &key_id, &peer_public_spki).await;
        let (again, _) = derived_secret(&router, case, &key_id, &peer_public_spki).await;

        assert_eq!(
            first, expected,
            "case {case}: expected the second implementation's agreement {expected:?}, got \
             {first:?}"
        );
        assert_eq!(
            again, expected,
            "case {case}: deriving again must answer the same agreement {expected:?}, got \
             {again:?}"
        );
    }
}
