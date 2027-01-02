// SPDX-License-Identifier: CC0-1.0

//! The public key a certificate carries INTO this service, and the trust the store holds
//! it under.
//!
//! One concern: `ImportKey`'s two public key certificate mechanisms. "You can also import
//! a root public key certificate, used to sign other public key certificates, or a trusted
//! public key certificate under an already established root public key certificate" (the
//! operation's own documentation). A root is the trust anchor itself — nothing in this
//! store says what it must chain to, so it is stored as the anchor the later mechanisms
//! name — and a trusted certificate is admitted only when the root it names actually
//! signed it, which is the precondition that same documentation states: "The root public
//! key certificate must be in place and operational before you import a trusted public key
//! certificate", with `CertificateAuthorityPublicKeyIdentifier` the "KeyArn of the
//! RootCertificatePublicKey".
//!
//! Nothing is taken on trust: the certificate is decoded by `x509-cert`, the key that is
//! stored is the `SubjectPublicKeyInfo` the certificate itself carries, the algorithm the
//! caller declares has to be the algorithm of that key, and a trusted certificate's
//! signature is verified by `aws-lc-rs` under the stored public key of the authority the
//! request names — so a certificate signed by any other authority is refused rather than
//! stored as trusted.

use std::time::SystemTime;

use x509_cert::der::{Decode, DecodePem, Encode};
use x509_cert::spki::{ObjectIdentifier, SubjectPublicKeyInfoOwned};
use x509_cert::Certificate;

use crate::ops::types::{KeyAttributes, RootCertificatePublicKey, TrustedCertificatePublicKey};

use super::key_import::{ImportRejection, KeyImport};
use super::{
    key_usage_rejection, oid, tag_map,
    ComAmazonawsPaymentcryptographyPaymentcryptographycontrolplaneState as KeyStore, KeyMaterial,
    KeyRecord, StoredKey, KEY_CLASS_PUBLIC_KEY, KEY_ORIGIN_EXTERNAL, KEY_USAGE_DIGITAL_SIGNATURE,
};

/// The union member a root public key certificate import names, from
/// `smithy_query(query="shape",shape="ImportKeyMaterial")`.
const ROOT_CERTIFICATE_PUBLIC_KEY: &str = "RootCertificatePublicKey";

/// The union member a trusted public key certificate import names, from the same shape.
const TRUSTED_CERTIFICATE_PUBLIC_KEY: &str = "TrustedCertificatePublicKey";

/// `id-ecPublicKey` (RFC 5480 section 2.1.1): the algorithm of an elliptic curve public
/// key, whose parameters name the curve.
const EC_PUBLIC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");

/// `rsaEncryption` (RFC 8017 appendix C): the algorithm of an RSA public key.
const RSA_ENCRYPTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");

/// The named curves of the modelled `ECC_NIST_*` algorithms and the object identifiers a
/// certificate names them by: `prime256v1` (RFC 5480 section 2.1.1.1), `secp384r1` and
/// `secp521r1` (SEC 2 section 2.4).
const NAMED_CURVES: &[(&str, ObjectIdentifier)] = &[
    (
        "ECC_NIST_P256",
        ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7"),
    ),
    ("ECC_NIST_P384", ObjectIdentifier::new_unwrap("1.3.132.0.34")),
    ("ECC_NIST_P521", ObjectIdentifier::new_unwrap("1.3.132.0.35")),
];

impl KeyStore {
    /// Import the public key the ROOT certificate `request` carries, and answer the stored
    /// record.
    ///
    /// The trust anchor itself: it is stored as the public key the certificate publishes,
    /// under the attributes the request declares, and the later mechanisms that name a
    /// `CertificateAuthorityPublicKeyIdentifier` resolve to this record.
    pub fn import_root_certificate_public_key(
        &mut self,
        import: &KeyImport<'_>,
        request: &RootCertificatePublicKey,
        now: SystemTime,
    ) -> Result<StoredKey, ImportRejection> {
        let certificate = parse_certificate(&request.public_key_certificate)?;
        self.store_certificate_public_key(
            import,
            ROOT_CERTIFICATE_PUBLIC_KEY,
            &request.key_attributes,
            &certificate,
            now,
        )
    }

    /// Import the public key the TRUSTED certificate `request` carries, under the root
    /// public key it names, and answer the stored record.
    ///
    /// The root has to be in this store and has to have signed the certificate: a
    /// certificate issued by any other authority is not trusted under this root, so it is
    /// refused rather than stored.
    pub fn import_trusted_certificate_public_key(
        &mut self,
        import: &KeyImport<'_>,
        request: &TrustedCertificatePublicKey,
        now: SystemTime,
    ) -> Result<StoredKey, ImportRejection> {
        let certificate = parse_certificate(&request.public_key_certificate)?;
        let identifier = &request.certificate_authority_public_key_identifier;
        let authority = self.live_addressed_key(identifier, now)?;
        let attributes = &authority.key_attributes;
        if attributes.key_class != KEY_CLASS_PUBLIC_KEY
            || attributes.key_usage != KEY_USAGE_DIGITAL_SIGNATURE
        {
            return Err(ImportRejection::Invalid(format!(
                "CertificateAuthorityPublicKeyIdentifier names the key {}, which is a {} for {}, \
                 and a certificate authority public key is a {KEY_CLASS_PUBLIC_KEY} for \
                 {KEY_USAGE_DIGITAL_SIGNATURE}",
                authority.key_arn, attributes.key_class, attributes.key_usage
            )));
        }
        let issuer = public_key_info(authority.material.bytes()).ok_or_else(|| {
            ImportRejection::Internal(format!(
                "the public key of the certificate authority {} could not be read",
                authority.key_arn
            ))
        })?;
        match signature_check(&certificate, &issuer) {
            SignatureCheck::Verified => {}
            // A signature this service cannot verify is NOT a certificate the authority did
            // not sign: the two are different answers, so the refusal says which one it is
            // rather than accusing a well-formed chain.
            SignatureCheck::SchemeNotVerified => {
                return Err(ImportRejection::Invalid(
                    "PublicKeyCertificate is signed under a signature algorithm this service \
                     does not verify."
                        .to_string(),
                ))
            }
            SignatureCheck::NotSigned => {
                return Err(ImportRejection::Invalid(format!(
                    "PublicKeyCertificate is not signed by the public key {} that \
                     CertificateAuthorityPublicKeyIdentifier names",
                    authority.key_arn
                )))
            }
        }
        self.store_certificate_public_key(
            import,
            TRUSTED_CERTIFICATE_PUBLIC_KEY,
            &request.key_attributes,
            &certificate,
            now,
        )
    }

    /// Store the public key `certificate` carries under `attributes` and answer the stored
    /// record.
    ///
    /// Shared by both mechanisms, which differ only in the trust the certificate is
    /// admitted under: the record itself is the same kind of key either way — the public
    /// half a certificate published, which this service did not generate and cannot
    /// export, so its origin is external and it leaves again only as the certificate it
    /// came in as.
    fn store_certificate_public_key(
        &mut self,
        import: &KeyImport<'_>,
        key_material: &str,
        attributes: &KeyAttributes,
        certificate: &Certificate,
        now: SystemTime,
    ) -> Result<StoredKey, ImportRejection> {
        let tags = tag_map(import.tags)?;
        // A certificate carries ONE HALF of a pair, which is the class `KeyClass`'s own
        // value list names `PUBLIC_KEY` for, and the usage the caller declares still has
        // to be one an algorithm of that key's family can key.
        if attributes.key_class != KEY_CLASS_PUBLIC_KEY {
            return Err(ImportRejection::Invalid(format!(
                "KeyClass {} is not valid for the KeyMaterial {key_material}.",
                attributes.key_class
            )));
        }
        if let Some(why) = key_usage_rejection(attributes) {
            return Err(ImportRejection::Invalid(why));
        }
        // The key that is stored is the one the certificate publishes, so the algorithm
        // the caller declares has to be that key's own algorithm — a declaration the
        // certificate does not support is refused rather than stored over it.
        let public_key = &certificate.tbs_certificate.subject_public_key_info;
        let certified = certificate_key_algorithm(public_key).ok_or_else(|| {
            ImportRejection::Invalid(
                "PublicKeyCertificate carries no RSA or NIST curve public key of a KeyAlgorithm \
                 this service holds a key under, and a public key certificate this service \
                 imports carries one"
                    .to_string(),
            )
        })?;
        if certified != attributes.key_algorithm {
            return Err(ImportRejection::Invalid(format!(
                "PublicKeyCertificate carries a {certified} public key, and \
                 KeyAttributes.KeyAlgorithm names a {} key",
                attributes.key_algorithm
            )));
        }
        let material = public_key.to_der().map_err(|_| {
            ImportRejection::Invalid(
                "PublicKeyCertificate carries a public key this service cannot re-encode"
                    .to_string(),
            )
        })?;

        self.store_key(
            import.region,
            KeyRecord {
                key_attributes: attributes.clone(),
                // The public half IS this key's material: it is what the certificate
                // published, what the check value is computed from, and what a later
                // signature verification under this authority reads.
                material: KeyMaterial(material),
                // Half a pair, not a pair: this service holds no private half for it, so
                // nothing about one is invented here.
                key_pair: None,
                key_origin: KEY_ORIGIN_EXTERNAL,
                key_check_value_algorithm: import.key_check_value_algorithm.map(str::to_string),
                // Neither mechanism carries an `Exportable` member, and there is no
                // private half for a key block to carry out of the service, so an imported
                // public key is not exportable.
                exportable: false,
                enabled: import.enabled,
                // `DeriveKeyUsage` is a member of `CreateKey` and of no import mechanism.
                derive_key_usage: None,
                tags,
                replication_regions: import.replication_regions.to_vec(),
            },
            now,
        )
        .map_err(Into::into)
    }
}

/// The certificate the base64 PEM document `value` carries.
///
/// Every certificate this service is handed is "in PEM format (base64 encoded)" (the
/// `CertificateType` members' own documentation), so the member is decoded from base64 and
/// then from PEM by `x509-cert`'s own decoder. A member that is neither is refused naming
/// nothing about this service's own state.
pub(super) fn parse_certificate(value: &str) -> Result<Certificate, ImportRejection> {
    let pem = ::aws_smithy_types::base64::decode(value)
        .map_err(|_| ImportRejection::Invalid(CERTIFICATE_INVALID.to_string()))?;
    let pem = String::from_utf8(pem)
        .map_err(|_| ImportRejection::Invalid(CERTIFICATE_INVALID.to_string()))?;
    Certificate::from_pem(pem.as_bytes())
        .map_err(|_| ImportRejection::Invalid(CERTIFICATE_INVALID.to_string()))
}

/// How this service refuses a member that should have carried a PEM X.509 certificate and
/// did not.
const CERTIFICATE_INVALID: &str =
    "PublicKeyCertificate is not an X.509 certificate in PEM format (base64 encoded).";

/// The `SubjectPublicKeyInfo` the DER `spki` encodes.
pub(super) fn public_key_info(spki: &[u8]) -> Option<SubjectPublicKeyInfoOwned> {
    SubjectPublicKeyInfoOwned::from_der(spki).ok()
}

/// What checking a certificate against the key an authority publishes answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignatureCheck {
    /// The authority's key made the signature over this certificate's own body.
    Verified,
    /// The scheme the certificate names is one this service verifies, and the signature is
    /// not this authority's.
    NotSigned,
    /// The certificate names a signature scheme this service does not verify, so nothing
    /// about the authority follows either way.
    SchemeNotVerified,
}

/// Whether `certificate` was signed by the key `issuer` publishes.
///
/// The signature is verified by `aws-lc-rs` over the DER of the certificate's own
/// `TBSCertificate` — the very bytes the signature covers (RFC 5280 section 4.1.1.3) —
/// under the issuer's public key and the scheme the certificate names, so a certificate
/// some other key signed, or one whose body was altered after signing, does not verify.
pub(super) fn signature_check(
    certificate: &Certificate,
    issuer: &SubjectPublicKeyInfoOwned,
) -> SignatureCheck {
    let (Ok(signed), Some(signature), Ok(key)) = (
        certificate.tbs_certificate.to_der(),
        certificate.signature.as_bytes(),
        issuer.to_der(),
    ) else {
        return SignatureCheck::NotSigned;
    };
    let Some(algorithm) = verification_algorithm(certificate.signature_algorithm.oid, issuer)
    else {
        return SignatureCheck::SchemeNotVerified;
    };
    let verified = ::aws_lc_rs::signature::ParsedPublicKey::new(algorithm, &key)
        .is_ok_and(|parsed| parsed.verify_sig(&signed, signature).is_ok());
    if verified {
        SignatureCheck::Verified
    } else {
        SignatureCheck::NotSigned
    }
}

/// The verification this service runs for a certificate signed under `signature_algorithm`
/// by the key `issuer` publishes, or `None` when the two name no signature it verifies.
///
/// A signature names its scheme and its hash (`sha{256,384,512}WithRSAEncryption`, RFC
/// 8017 appendix C; `ecdsa-with-SHA{256,384,512}`, RFC 5758 section 3.2) and the issuer's
/// own key names the curve an elliptic curve signature was made on, which the signature
/// algorithm does not — so the pair of them is what picks the verification. Every curve the
/// modelled `KeyAlgorithm` names is paired with each SHA-2 hash RFC 5758 defines an ECDSA
/// signature algorithm for, so a chain is not refused for using a hash stronger than its
/// curve's own.
fn verification_algorithm(
    signature_algorithm: ObjectIdentifier,
    issuer: &SubjectPublicKeyInfoOwned,
) -> Option<&'static dyn ::aws_lc_rs::signature::VerificationAlgorithm> {
    use ::aws_lc_rs::signature;

    if signature_algorithm == oid::SHA256_WITH_RSA {
        return Some(&signature::RSA_PKCS1_2048_8192_SHA256);
    }
    if signature_algorithm == oid::SHA384_WITH_RSA {
        return Some(&signature::RSA_PKCS1_2048_8192_SHA384);
    }
    if signature_algorithm == oid::SHA512_WITH_RSA {
        return Some(&signature::RSA_PKCS1_2048_8192_SHA512);
    }
    let curve = named_curve(issuer)?;
    let algorithm: &'static dyn signature::VerificationAlgorithm =
        match (curve, signature_algorithm) {
            ("ECC_NIST_P256", algorithm) if algorithm == oid::ECDSA_WITH_SHA256 => {
                &signature::ECDSA_P256_SHA256_ASN1
            }
            ("ECC_NIST_P256", algorithm) if algorithm == oid::ECDSA_WITH_SHA384 => {
                &signature::ECDSA_P256_SHA384_ASN1
            }
            ("ECC_NIST_P256", algorithm) if algorithm == oid::ECDSA_WITH_SHA512 => {
                &signature::ECDSA_P256_SHA512_ASN1
            }
            ("ECC_NIST_P384", algorithm) if algorithm == oid::ECDSA_WITH_SHA256 => {
                &signature::ECDSA_P384_SHA256_ASN1
            }
            ("ECC_NIST_P384", algorithm) if algorithm == oid::ECDSA_WITH_SHA384 => {
                &signature::ECDSA_P384_SHA384_ASN1
            }
            ("ECC_NIST_P384", algorithm) if algorithm == oid::ECDSA_WITH_SHA512 => {
                &signature::ECDSA_P384_SHA512_ASN1
            }
            ("ECC_NIST_P521", algorithm) if algorithm == oid::ECDSA_WITH_SHA256 => {
                &signature::ECDSA_P521_SHA256_ASN1
            }
            ("ECC_NIST_P521", algorithm) if algorithm == oid::ECDSA_WITH_SHA384 => {
                &signature::ECDSA_P521_SHA384_ASN1
            }
            ("ECC_NIST_P521", algorithm) if algorithm == oid::ECDSA_WITH_SHA512 => {
                &signature::ECDSA_P521_SHA512_ASN1
            }
            _ => return None,
        };
    Some(algorithm)
}

/// The modelled `KeyAlgorithm` of the key a certificate's `SubjectPublicKeyInfo`
/// publishes, or `None` when that is neither an RSA key of a modelled modulus size nor a
/// key on one of the modelled NIST curves.
///
/// The algorithm is read out of the certificate itself — the `AlgorithmIdentifier`'s own
/// object identifier, and then the modulus the key carries or the curve its parameters name
/// — so the declaration a caller makes is judged against the key that is actually there and
/// not merely against its family.
fn certificate_key_algorithm(public_key: &SubjectPublicKeyInfoOwned) -> Option<&'static str> {
    if public_key.algorithm.oid == RSA_ENCRYPTION {
        return rsa_key_algorithm(public_key);
    }
    named_curve(public_key)
}

/// The modelled `KeyAlgorithm` of the RSA key `public_key` publishes, from the modulus size
/// `aws-lc-rs` reads out of it: the `RSA_<bits>` values
/// (`smithy_query(query="shape",shape="KeyAlgorithm")`), named one by one, so a modulus no
/// modelled algorithm names answers `None` and the import is refused rather than stored
/// under a size the certificate does not carry.
fn rsa_key_algorithm(public_key: &SubjectPublicKeyInfoOwned) -> Option<&'static str> {
    let der = public_key.to_der().ok()?;
    let key = ::aws_lc_rs::rsa::PublicEncryptingKey::from_der(&der).ok()?;
    let algorithm = match key.key_size_bytes().checked_mul(8)? {
        2048 => "RSA_2048",
        3072 => "RSA_3072",
        4096 => "RSA_4096",
        _ => return None,
    };
    Some(algorithm)
}

/// The modelled `KeyAlgorithm` of the NIST curve `public_key` names in its algorithm
/// parameters (RFC 5480 section 2.1.1), or `None` when it is not an elliptic curve key on
/// one of them.
pub(super) fn named_curve(public_key: &SubjectPublicKeyInfoOwned) -> Option<&'static str> {
    if public_key.algorithm.oid != EC_PUBLIC_KEY {
        return None;
    }
    let named = public_key
        .algorithm
        .parameters
        .as_ref()?
        .decode_as::<ObjectIdentifier>()
        .ok()?;
    NAMED_CURVES
        .iter()
        .find(|(_, curve)| *curve == named)
        .map(|(key_algorithm, _)| *key_algorithm)
}
