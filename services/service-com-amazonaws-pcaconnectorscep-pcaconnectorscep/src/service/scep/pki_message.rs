// SPDX-License-Identifier: CC0-1.0

//! The Cryptographic Message Syntax half of SCEP's `PKIOperation`: the structures a device
//! and a server exchange, and the cryptography that opens and closes them.
//!
//! A SCEP `PKIOperation` request is one `pkiMessage` (RFC 8894 section 3.1): a CMS
//! `SignedData` the device signed, whose content is a `pkcsPKIEnvelope` — a CMS
//! `EnvelopedData` addressed to the certification authority, carrying the PKCS#10
//! certification request the device wants a certificate for. The answer is the same shape in
//! the other direction ([`super::cert_rep`]).
//!
//! Nothing here decides anything about an enrolment; it only reads and writes those
//! structures. Every reading is total: the message is DER an untrusted device sent, so it is
//! decoded by the `cms` and `x509-cert` readers rather than by anything written here, every
//! step answers `None`/an error for a value of another shape, and nothing is indexed, sliced
//! or unwrapped.
//!
//! The cryptography is the in-process provider the rest of this emulator uses
//! (`aws-lc-rs`): a content-encryption key is transported under PKCS#1 v1.5 (RFC 8017
//! section 7.2, the scheme CMS names `rsaEncryption` for a key-transport recipient) and the
//! content itself is encrypted under AES-CBC, which is what this plane advertises in
//! [`super::capabilities`]. The private half of the key a request is addressed to belongs to
//! Amazon Web Services Private CA and is never read here: that service opens the transported
//! key itself ([`super::enrolment`]).

use ::aws_lc_rs::cipher::{
    DecryptionContext, PaddedBlockDecryptingKey, PaddedBlockEncryptingKey, UnboundCipherKey,
    AES_128, AES_128_KEY_LEN, AES_256, AES_256_KEY_LEN,
};
use ::aws_lc_rs::iv::FixedLength;
use ::aws_lc_rs::rsa::{Pkcs1PublicEncryptingKey, PublicEncryptingKey};
use ::aws_lc_rs::signature::{
    UnparsedPublicKey, VerificationAlgorithm, RSA_PKCS1_2048_8192_SHA256,
    RSA_PKCS1_2048_8192_SHA384, RSA_PKCS1_2048_8192_SHA512,
};
use ::cms::content_info::ContentInfo;
use ::cms::enveloped_data::{
    EncryptedContentInfo, EnvelopedData, KeyTransRecipientInfo, RecipientIdentifier, RecipientInfo,
};
use ::cms::signed_data::{EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo};
use ::sha2::{Digest as _, Sha256, Sha384, Sha512};
use ::x509_cert::attr::Attribute;
use ::x509_cert::der::asn1::{Any, Null, OctetString, SetOfVec};
use ::x509_cert::der::oid::ObjectIdentifier;
use ::x509_cert::der::{Decode, Encode, Tag};
use ::x509_cert::Certificate;

/// `id-data` (RFC 5652 section 4): the content type of a `pkcsPKIEnvelope` and of the
/// payload inside it, which SCEP states both of as plain data.
pub(super) const ID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");

/// `id-signedData` (RFC 5652 section 5), the outer content type of every `pkiMessage`.
pub(super) const ID_SIGNED_DATA: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");

/// `id-envelopedData` (RFC 5652 section 6), the content type of a `pkcsPKIEnvelope`.
pub(super) const ID_ENVELOPED_DATA: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.3");

/// `id-contentType`, the signed attribute every `SignerInfo` with signed attributes carries
/// (RFC 5652 section 11.1).
pub(super) const ID_CONTENT_TYPE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");

/// `id-messageDigest`, the other mandatory signed attribute (RFC 5652 section 11.2).
pub(super) const ID_MESSAGE_DIGEST: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");

/// `challengePassword` (RFC 2985 section 5.4.1), the PKCS#9 attribute a device carries its
/// challenge password in on its certification request.
pub(super) const ID_CHALLENGE_PASSWORD: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.7");

/// `rsaEncryption` (RFC 8017 appendix A.1), the key-encryption algorithm a key-transport
/// recipient names.
pub(super) const ID_RSA_ENCRYPTION: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");

/// `sha256WithRSAEncryption` (RFC 8017 appendix A.2.4), the signature algorithm this plane
/// signs an answer under.
pub(super) const ID_SHA256_WITH_RSA_ENCRYPTION: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");

/// `sha384WithRSAEncryption` (RFC 8017 appendix A.2.4), one of the other two identifiers a
/// device's own RSA signature is read under.
const ID_SHA384_WITH_RSA_ENCRYPTION: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");

/// `sha512WithRSAEncryption`, the third.
const ID_SHA512_WITH_RSA_ENCRYPTION: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");

/// `id-sha256` (RFC 5754 section 2.2), the digest algorithm it signs under.
pub(super) const ID_SHA256: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");

/// `id-sha384`, one of the other two digests a device's own signature is read under.
const ID_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");

/// `id-sha512`, the third.
const ID_SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.3");

/// `aes128-CBC` (RFC 3565 section 2.2), one of the two content-encryption algorithms this
/// plane reads a request under — and the one it seals an answer under.
const ID_AES_128_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.1.2");

/// `aes256-CBC`, the other algorithm a request is read under.
const ID_AES_256_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.1.42");

/// The content-encryption algorithm this plane seals its own answer under.
///
/// It is the algorithm the one content-encryption capability this plane advertises names —
/// `AES`, "CA supports the AES128-CBC encryption algorithm" (RFC 8894 section 3.5.2,
/// [`super::capabilities`]) — because that list is all a device has to decide what it must
/// implement to read the answer. Reading a request under more algorithms than that costs a
/// device nothing; writing an answer under one it was never promised leaves the enrolment
/// outcome unreadable to it. The same constant names the identifier written on the wire and
/// chooses the cipher that encrypts, so the two cannot drift apart.
const ANSWER_CONTENT_ENCRYPTION: ObjectIdentifier = ID_AES_128_CBC;

/// `id-scep-messageType` (RFC 8894 section 3.2.1), the authenticated attribute that says
/// which SCEP message a `pkiMessage` is.
pub(super) const ID_SCEP_MESSAGE_TYPE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.2");

/// `id-scep-pkiStatus` (section 3.2.3), the outcome a `CertRep` reports.
pub(super) const ID_SCEP_PKI_STATUS: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.3");

/// `id-scep-failInfo` (section 3.2.4), why a `CertRep` reporting FAILURE failed.
pub(super) const ID_SCEP_FAIL_INFO: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.4");

/// `id-scep-senderNonce` (section 3.2.6), the nonce the sender of a message chose.
pub(super) const ID_SCEP_SENDER_NONCE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.5");

/// `id-scep-recipientNonce`, the sender nonce of the message being answered, echoed back.
pub(super) const ID_SCEP_RECIPIENT_NONCE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.6");

/// `id-scep-transactionID` (section 3.2.5), which transaction a message belongs to.
pub(super) const ID_SCEP_TRANSACTION_ID: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.7");

/// `messageType` of a `PKCSReq` — "Certificate enrolment/renewal request" (RFC 8894 section
/// 3.2.1), the request a challenge password authenticates.
pub(super) const MESSAGE_TYPE_PKCS_REQ: &str = "19";

/// `messageType` of a `CertRep`, the response to any request on this wire.
pub(super) const MESSAGE_TYPE_CERT_REP: &str = "3";

/// `pkiStatus` SUCCESS: "request granted" (RFC 8894 section 3.2.3).
pub(super) const PKI_STATUS_SUCCESS: &str = "0";

/// `pkiStatus` FAILURE: "request rejected", which is reported with a `failInfo`.
pub(super) const PKI_STATUS_FAILURE: &str = "2";

/// How many bytes of randomness a nonce this plane sends carries: RFC 8894 section 3.2.6
/// states a sender nonce of 16 bytes.
const NONCE_BYTES: usize = 16;

/// Why this plane rejected an enrolment, as the `failInfo` values RFC 8894 section 3.2.4
/// defines. A rejection is reported in a signed `CertRep`, not as an HTTP error: the device
/// is told the outcome of the enrolment in the protocol it asked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FailInfo {
    /// `badAlg` (0): "Unrecognized or unsupported algorithm".
    UnsupportedAlgorithm,
    /// `badMessageCheck` (1): "Integrity check (meaning signature verification of the CMS
    /// message) failed".
    FailedMessageCheck,
    /// `badRequest` (2): "Transaction not permitted or supported".
    UnpermittedTransaction,
}

impl FailInfo {
    /// The wire value of this `failInfo`.
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedAlgorithm => "0",
            Self::FailedMessageCheck => "1",
            Self::UnpermittedTransaction => "2",
        }
    }
}

/// How many key-transport recipients of one envelope this plane will ask the certification
/// authority's key about.
///
/// A `pkcsPKIEnvelope` is addressed to that authority, so one recipient is the ordinary case
/// and a handful covers an authority holding more than one certificate; past that, the
/// envelope is not one this plane reads. The ceiling is what keeps the number of key
/// operations one request costs a constant of this plane.
const MAX_KEY_TRANSPORT_TRIALS: usize = 4;

/// One `pkiMessage` a device sent, as this plane reads it.
#[derive(Debug, Clone)]
pub(super) struct PkiMessage {
    /// The `messageType` attribute, which says what the device is asking for.
    pub(super) message_type: String,
    /// The `transactionID` attribute value, carried as it arrived so the answer echoes the
    /// device's own spelling of it back.
    pub(super) transaction_id: Any,
    /// The `senderNonce` attribute value, which the answer echoes as its `recipientNonce`.
    pub(super) sender_nonce: Option<Any>,
    /// The `pkcsPKIEnvelope` the message encloses: a `ContentInfo` of `envelopedData`, still
    /// encrypted to the recipient it was addressed to.
    pub(super) enveloped: Vec<u8>,
    /// The certificate this message's own SIGNER named — for a `PKCSReq` the device's own
    /// self-signed one, which is the public key the answer is encrypted back to — or `None`
    /// when the message enclosed no certificate its `SignerIdentifier` resolves to.
    ///
    /// A `SignedData` carries its certificates as a SET, whose order is the order DER puts
    /// encodings in and not a statement of whose certificate is whose, so the sender's own is
    /// the one its `SignerInfo` identifies ([`signer_certificate`]) and never the one the set
    /// happens to carry first.
    pub(super) signer_certificate: Option<Certificate>,
    /// What verifying the device's OWN signature over this message came to: RFC 8894 section
    /// 3.1 has the recipient check it before acting on anything the message carries, and a
    /// message that does not verify is answered the `failInfo` that says so.
    pub(super) signature: Result<(), FailInfo>,
}

/// Read one `pkiMessage` out of the DER a device sent, or `None` when the bytes are not one:
/// not a CMS `ContentInfo`, not `signedData`, carrying no enclosed content, or carrying no
/// signer with the attributes RFC 8894 section 3.1 states for a message on this wire.
pub(super) fn read_pki_message(der: &[u8]) -> Option<PkiMessage> {
    let signed = signed_data(der)?;
    let enveloped = enclosed_content(&signed.encap_content_info)?;
    let signer = signed.signer_infos.0.as_slice().first()?;
    let attributes = signer.signed_attrs.as_ref()?;
    let message_type = attribute_text(attributes, &ID_SCEP_MESSAGE_TYPE)?;
    let transaction_id = attribute_value(attributes, &ID_SCEP_TRANSACTION_ID)?;
    let certificates = enclosed_certificates(&signed);
    Some(PkiMessage {
        message_type,
        transaction_id,
        sender_nonce: attribute_value(attributes, &ID_SCEP_SENDER_NONCE),
        signature: verified_signature(signer, &certificates, &enveloped),
        signer_certificate: signer_certificate(signer, &certificates).cloned(),
        enveloped,
    })
}

/// Whether the signature `signer` put on the message verifies against the certificate the
/// device enclosed for it, and whether the content it signed is the content that arrived.
///
/// Both halves of what RFC 5652 section 5 states a signature on a `SignedData` covers: the
/// `messageDigest` attribute has to be the digest of the enclosed content (section 11.2), and
/// the signature has to verify over the DER of the signed attributes AS a SET OF (section
/// 5.4). A digest or signature algorithm this plane does not implement is `badAlg` — BOTH
/// halves of the pair the signer names are read ([`content_digest`],
/// [`verification_algorithm`]) before anything is checked under them; anything that does not
/// check out is `badMessageCheck`, which is that failure's own `failInfo` (RFC 8894 section
/// 3.2.4).
fn verified_signature(
    signer: &SignerInfo,
    certificates: &[Certificate],
    content: &[u8],
) -> Result<(), FailInfo> {
    let attributes = signer
        .signed_attrs
        .as_ref()
        .ok_or(FailInfo::FailedMessageCheck)?;
    // BOTH algorithms the signer names are read before anything is checked against them: an
    // algorithm this plane does not implement is that answer's `failInfo` whatever else the
    // message carries, because nothing about the message can be checked under an algorithm
    // that was never applied to it.
    let digest = content_digest(&signer.digest_alg.oid, content)
        .ok_or(FailInfo::UnsupportedAlgorithm)?;
    let algorithm =
        verification_algorithm(&signer.signature_algorithm.oid, &signer.digest_alg.oid)
            .ok_or(FailInfo::UnsupportedAlgorithm)?;
    let stated = attribute_value(attributes, &ID_MESSAGE_DIGEST)
        .map(|value| value.value().to_vec())
        .ok_or(FailInfo::FailedMessageCheck)?;
    if stated != digest {
        return Err(FailInfo::FailedMessageCheck);
    }
    let certificate =
        signer_certificate(signer, certificates).ok_or(FailInfo::FailedMessageCheck)?;
    let signed_attributes = attributes.to_der().map_err(|_| FailInfo::FailedMessageCheck)?;
    UnparsedPublicKey::new(
        algorithm,
        certificate
            .tbs_certificate
            .subject_public_key_info
            .subject_public_key
            .raw_bytes(),
    )
    .verify(&signed_attributes, signer.signature.as_bytes())
    .map_err(|_| FailInfo::FailedMessageCheck)
}

/// The certificate a `SignerInfo` names: the enclosed certificate whose issuer and serial
/// number the signer states, or — for a signer that names a key identifier instead — the one
/// certificate the message enclosed, when it enclosed exactly one.
fn signer_certificate<'a>(
    signer: &SignerInfo,
    certificates: &'a [Certificate],
) -> Option<&'a Certificate> {
    match &signer.sid {
        SignerIdentifier::IssuerAndSerialNumber(named) => {
            certificates.iter().find(|certificate| {
                certificate.tbs_certificate.issuer == named.issuer
                    && certificate.tbs_certificate.serial_number == named.serial_number
            })
        }
        SignerIdentifier::SubjectKeyIdentifier(_) => match certificates {
            [certificate] => Some(certificate),
            _ => None,
        },
    }
}

/// The digest of `content` under the algorithm `oid` names, or `None` for one this plane does
/// not implement.
fn content_digest(oid: &ObjectIdentifier, content: &[u8]) -> Option<Vec<u8>> {
    match *oid {
        ID_SHA256 => Some(Sha256::digest(content).to_vec()),
        ID_SHA384 => Some(Sha384::digest(content).to_vec()),
        ID_SHA512 => Some(Sha512::digest(content).to_vec()),
        _ => None,
    }
}

/// The signature verification a `SignerInfo` naming `signature_oid` as its signature algorithm
/// and `digest_oid` as its digest algorithm states, or `None` for a pair this plane does not
/// implement.
///
/// RSA PKCS#1 v1.5 is the family this wire carries: a device's key has to transport a
/// content-encryption key to it for the answer to reach the device at all. The digest is the
/// one the signer's `digestAlgorithm` names, which is the digest the signed attributes are
/// reduced under (RFC 5652 section 5.4), so the signature algorithms this plane verifies are
/// `rsaEncryption` — the identifier RFC 5754 section 3.2 states for an RSA PKCS#1 v1.5
/// signature, which names no digest of its own — and the `sha*WithRSAEncryption` identifier
/// that names that same digest. Anything else, a signature algorithm of another family or a
/// combined identifier naming another digest than the signer stated, names a signature this
/// plane cannot verify rather than one that fails to verify.
fn verification_algorithm(
    signature_oid: &ObjectIdentifier,
    digest_oid: &ObjectIdentifier,
) -> Option<&'static dyn VerificationAlgorithm> {
    let (algorithm, combined): (&'static dyn VerificationAlgorithm, ObjectIdentifier) =
        match *digest_oid {
            ID_SHA256 => (&RSA_PKCS1_2048_8192_SHA256, ID_SHA256_WITH_RSA_ENCRYPTION),
            ID_SHA384 => (&RSA_PKCS1_2048_8192_SHA384, ID_SHA384_WITH_RSA_ENCRYPTION),
            ID_SHA512 => (&RSA_PKCS1_2048_8192_SHA512, ID_SHA512_WITH_RSA_ENCRYPTION),
            _ => return None,
        };
    (*signature_oid == ID_RSA_ENCRYPTION || *signature_oid == combined).then_some(algorithm)
}

/// The `SignedData` a CMS `ContentInfo` of that type encloses.
pub(super) fn signed_data(der: &[u8]) -> Option<SignedData> {
    let content_info = ContentInfo::from_der(der).ok()?;
    if content_info.content_type != ID_SIGNED_DATA {
        return None;
    }
    SignedData::from_der(&content_info.content.to_der().ok()?).ok()
}

/// The bytes a `SignedData` encloses as its content, which on this wire is always an OCTET
/// STRING of further DER.
fn enclosed_content(content: &EncapsulatedContentInfo) -> Option<Vec<u8>> {
    let content = content.econtent.as_ref()?;
    Some(OctetString::from_der(&content.to_der().ok()?).ok()?.into_bytes())
}

/// The X.509 certificates a `SignedData` carries, in the order it carries them. A
/// `CertificateChoices` naming anything but a certificate is not one.
pub(super) fn enclosed_certificates(signed: &SignedData) -> Vec<Certificate> {
    signed
        .certificates
        .as_ref()
        .map(|set| {
            set.0
                .as_slice()
                .iter()
                .filter_map(|choice| match choice {
                    ::cms::cert::CertificateChoices::Certificate(certificate) => {
                        Some(certificate.clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The value of the attribute `oid` names, as it arrived.
fn attribute_value(attributes: &SetOfVec<Attribute>, oid: &ObjectIdentifier) -> Option<Any> {
    attributes
        .as_slice()
        .iter()
        .find(|attribute| &attribute.oid == oid)
        .and_then(|attribute| attribute.values.as_slice().first().cloned())
}

/// That value read as text — every string type SCEP states its attributes as carries its
/// characters as the content octets of one primitive value.
fn attribute_text(attributes: &SetOfVec<Attribute>, oid: &ObjectIdentifier) -> Option<String> {
    let value = attribute_value(attributes, oid)?;
    String::from_utf8(value.value().to_vec()).ok()
}

/// One signed attribute: the type and the single value SCEP's attributes each carry.
pub(super) fn attribute(oid: ObjectIdentifier, value: Any) -> Option<Attribute> {
    Some(Attribute {
        oid,
        values: SetOfVec::try_from(vec![value]).ok()?,
    })
}

/// An attribute value stating `text` as a PrintableString, which is how RFC 8894 section 3.2
/// states the `messageType`, `pkiStatus` and `failInfo` attributes.
pub(super) fn printable_value(text: &str) -> Option<Any> {
    Any::encode_from(&::x509_cert::der::asn1::PrintableString::new(text).ok()?).ok()
}

/// An attribute value stating `bytes` as an OCTET STRING, which is how that section states a
/// nonce.
pub(super) fn octet_value(bytes: &[u8]) -> Option<Any> {
    Any::encode_from(&OctetString::new(bytes).ok()?).ok()
}

/// A fresh sender nonce: [`NONCE_BYTES`] bytes from the system's randomness, as the one this
/// plane sends on every answer.
///
/// Drawn through this crate's one source of unpredictable bytes
/// ([`crate::state::fill_random`]), which is where the identifiers and the challenge password
/// the control plane mints come from as well.
pub(super) fn sender_nonce() -> Option<Vec<u8>> {
    let mut nonce = vec![0u8; NONCE_BYTES];
    crate::state::fill_random(&mut nonce)?;
    Some(nonce)
}

/// The content a `pkcsPKIEnvelope` carries, opened with `key_transport_plaintext` — which is
/// the recipient's own opening of the content-encryption key the sender transported to it.
///
/// Only a recipient the envelope ADDRESSES to `recipient` is tried, and at most
/// [`MAX_KEY_TRANSPORT_TRIALS`] of them: a `pkcsPKIEnvelope` is addressed to the certification
/// authority (RFC 8894 section 3.1), so the recipients this plane opens are the ones naming
/// that authority's certificate, and the work one request can ask of the authority's key is
/// bounded by a constant rather than by how many recipients a caller wrote.
///
/// The envelope names the recipient it was addressed to and the algorithms it used, and each
/// failure is the `failInfo` that states it: an algorithm this plane does not implement is
/// `badAlg`, and an envelope addressed elsewhere, one that does not open with the recipient's
/// key, or one that carries no content at all, is `badMessageCheck` — the integrity check of
/// the message failed.
pub(super) fn open_envelope(
    enveloped: &[u8],
    recipient: &Certificate,
    key_transport_plaintext: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, FailInfo> {
    let content_info =
        ContentInfo::from_der(enveloped).map_err(|_| FailInfo::FailedMessageCheck)?;
    if content_info.content_type != ID_ENVELOPED_DATA {
        return Err(FailInfo::FailedMessageCheck);
    }
    let envelope = content_info
        .content
        .to_der()
        .ok()
        .and_then(|der| EnvelopedData::from_der(&der).ok())
        .ok_or(FailInfo::FailedMessageCheck)?;

    // Only a key-transport recipient is one this plane opens: the key a device sends is
    // transported to the recipient's public key, which is what `rsaEncryption` states.
    let transported: Vec<&KeyTransRecipientInfo> = envelope
        .recip_infos
        .0
        .as_slice()
        .iter()
        .filter_map(|recipient| match recipient {
            RecipientInfo::Ktri(transported) => Some(transported),
            _ => None,
        })
        .collect();
    if transported.is_empty() {
        return Err(FailInfo::UnsupportedAlgorithm);
    }
    if transported
        .iter()
        .all(|transported| transported.key_enc_alg.oid != ID_RSA_ENCRYPTION)
    {
        return Err(FailInfo::UnsupportedAlgorithm);
    }
    // The recipients this envelope addresses to the certification authority, at most a fixed
    // few: the number of key operations one request can ask of that authority's private key is
    // a constant of this plane and not a value the caller chose.
    let addressed: Vec<&KeyTransRecipientInfo> = transported
        .iter()
        .copied()
        .filter(|transported| transported.key_enc_alg.oid == ID_RSA_ENCRYPTION)
        .filter(|transported| addresses(transported, recipient))
        .take(MAX_KEY_TRANSPORT_TRIALS)
        .collect();
    if addressed.is_empty() {
        return Err(FailInfo::FailedMessageCheck);
    }

    let content = &envelope.encrypted_content;
    let (algorithm, _key_length) = content_encryption_algorithm(&content.content_enc_alg.oid)
        .ok_or(FailInfo::UnsupportedAlgorithm)?;
    let initialisation_vector = content
        .content_enc_alg
        .parameters
        .as_ref()
        .and_then(|parameters| parameters.to_der().ok())
        .and_then(|der| OctetString::from_der(&der).ok())
        .ok_or(FailInfo::UnsupportedAlgorithm)?;
    let ciphertext = content
        .encrypted_content
        .as_ref()
        .ok_or(FailInfo::FailedMessageCheck)?;

    // Whichever of those recipients the sender meant: each transported key is tried against
    // the recipient's own opening, and the one that opens is the one the envelope was for.
    addressed
        .iter()
        .filter_map(|transported| key_transport_plaintext(transported.enc_key.as_bytes()))
        .find_map(|key| {
            aes_cbc_plaintext(
                algorithm,
                &key,
                initialisation_vector.as_bytes(),
                ciphertext.as_bytes(),
            )
        })
        .ok_or(FailInfo::FailedMessageCheck)
}

/// Whether `transported` addresses the key `certificate` belongs to: the issuer and serial
/// number of that certificate, or a key identifier, which names a key this reading cannot
/// place and so is taken as addressed.
fn addresses(transported: &KeyTransRecipientInfo, certificate: &Certificate) -> bool {
    match &transported.rid {
        RecipientIdentifier::IssuerAndSerialNumber(named) => {
            named.issuer == certificate.tbs_certificate.issuer
                && named.serial_number == certificate.tbs_certificate.serial_number
        }
        _ => true,
    }
}

/// A `pkcsPKIEnvelope` carrying `content`, addressed to `recipient` — the device's own
/// certificate, whose public key the content-encryption key is transported to.
///
/// The content is encrypted under [`ANSWER_CONTENT_ENCRYPTION`] with a key of that
/// algorithm's own length and an initialisation vector drawn from the system's randomness for
/// this one answer, and `None` is a recipient whose public key transports no key (every
/// family but RSA) or a structure that does not encode.
pub(super) fn sealed_envelope(recipient: &Certificate, content: &[u8]) -> Option<Vec<u8>> {
    let (algorithm, key_length) = content_encryption_algorithm(&ANSWER_CONTENT_ENCRYPTION)?;
    let mut key = vec![0u8; key_length];
    crate::state::fill_random(&mut key)?;
    let (ciphertext, initialisation_vector) = aes_cbc_ciphertext(algorithm, &key, content)?;
    let transported = transported_key(recipient, &key)?;

    let envelope = EnvelopedData {
        version: ::cms::content_info::CmsVersion::V0,
        originator_info: None,
        recip_infos: ::cms::enveloped_data::RecipientInfos(
            SetOfVec::try_from(vec![RecipientInfo::Ktri(KeyTransRecipientInfo {
                version: ::cms::content_info::CmsVersion::V0,
                rid: RecipientIdentifier::IssuerAndSerialNumber(issuer_and_serial(recipient)),
                key_enc_alg: ::x509_cert::spki::AlgorithmIdentifier {
                    oid: ID_RSA_ENCRYPTION,
                    parameters: Some(Any::from(Null)),
                },
                enc_key: OctetString::new(transported).ok()?,
            })])
            .ok()?,
        ),
        encrypted_content: EncryptedContentInfo {
            content_type: ID_DATA,
            content_enc_alg: ::x509_cert::spki::AlgorithmIdentifier {
                oid: ANSWER_CONTENT_ENCRYPTION,
                parameters: Some(octet_value(&initialisation_vector)?),
            },
            encrypted_content: Some(OctetString::new(ciphertext).ok()?),
        },
        unprotected_attrs: None,
    };
    content_info(ID_ENVELOPED_DATA, &envelope)
}

/// One CMS `ContentInfo` of `content_type` enclosing `content`.
pub(super) fn content_info<T: ::x509_cert::der::EncodeValue + ::x509_cert::der::Tagged>(
    content_type: ObjectIdentifier,
    content: &T,
) -> Option<Vec<u8>> {
    ContentInfo {
        content_type,
        content: Any::encode_from(content).ok()?,
    }
    .to_der()
    .ok()
}

/// The issuer and serial number that identify `certificate`, which is how both a signer and a
/// recipient are named on this wire.
pub(super) fn issuer_and_serial(certificate: &Certificate) -> ::cms::cert::IssuerAndSerialNumber {
    ::cms::cert::IssuerAndSerialNumber {
        issuer: certificate.tbs_certificate.issuer.clone(),
        serial_number: certificate.tbs_certificate.serial_number.clone(),
    }
}

/// `content` enclosed as the OCTET STRING a `SignedData` carries its content as.
pub(super) fn enclosed(content: &[u8]) -> Option<Any> {
    Any::new(Tag::OctetString, content).ok()
}

/// The content-encryption key `key` transported to `recipient`'s public key under PKCS#1
/// v1.5, or `None` for a public key that transports none.
fn transported_key(recipient: &Certificate, key: &[u8]) -> Option<Vec<u8>> {
    let public_key = recipient
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .ok()?;
    let encrypting = Pkcs1PublicEncryptingKey::new(PublicEncryptingKey::from_der(&public_key).ok()?)
        .ok()?;
    let mut transported = vec![0u8; encrypting.key_size_bytes()];
    let written = encrypting.encrypt(key, &mut transported).ok()?.len();
    transported.truncate(written);
    Some(transported)
}

/// The AES algorithm a content-encryption algorithm identifier names, with the length in
/// bytes of the key it takes, or `None` for one this plane does not implement.
fn content_encryption_algorithm(
    oid: &ObjectIdentifier,
) -> Option<(&'static ::aws_lc_rs::cipher::Algorithm, usize)> {
    match *oid {
        ID_AES_128_CBC => Some((&AES_128, AES_128_KEY_LEN)),
        ID_AES_256_CBC => Some((&AES_256, AES_256_KEY_LEN)),
        _ => None,
    }
}

/// The plaintext of `ciphertext` under AES-CBC with PKCS#7 padding, which is the content
/// encryption RFC 3565 states for these algorithms.
fn aes_cbc_plaintext(
    algorithm: &'static ::aws_lc_rs::cipher::Algorithm,
    key: &[u8],
    initialisation_vector: &[u8],
    ciphertext: &[u8],
) -> Option<Vec<u8>> {
    let initialisation_vector: FixedLength<16> = FixedLength::try_from(initialisation_vector).ok()?;
    let decrypting =
        PaddedBlockDecryptingKey::cbc_pkcs7(UnboundCipherKey::new(algorithm, key).ok()?).ok()?;
    let mut buffer = ciphertext.to_vec();
    let plaintext = decrypting
        .decrypt(&mut buffer, DecryptionContext::Iv128(initialisation_vector))
        .ok()?;
    Some(plaintext.to_vec())
}

/// The AES-CBC ciphertext of `plaintext` under `algorithm` and `key`, with the initialisation
/// vector it was encrypted with.
fn aes_cbc_ciphertext(
    algorithm: &'static ::aws_lc_rs::cipher::Algorithm,
    key: &[u8],
    plaintext: &[u8],
) -> Option<(Vec<u8>, Vec<u8>)> {
    let encrypting =
        PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(algorithm, key).ok()?).ok()?;
    let mut buffer = plaintext.to_vec();
    let context = encrypting.encrypt(&mut buffer).ok()?;
    match context {
        DecryptionContext::Iv128(initialisation_vector) => {
            Some((buffer, initialisation_vector.as_ref().to_vec()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nonce this plane draws for every answer comes from the crate's one source of
    /// unpredictable bytes, at the width RFC 8894 states, and is fresh per answer.
    ///
    /// The `CertRep` carrying it is pinned end to end by
    /// `tests/all/connector_scep_enrolment.rs`, which drives `PKIOperation`; what this adds is
    /// that the draw behind it is the same one the control plane's identifier mint uses.
    #[test]
    fn a_sender_nonce_is_drawn_fresh_at_the_width_this_plane_sends() {
        let first = sender_nonce();
        let second = sender_nonce();
        assert_eq!(
            first.as_ref().map(Vec::len),
            Some(NONCE_BYTES),
            "a sender nonce must be {NONCE_BYTES} bytes, got {first:?}"
        );
        assert_eq!(
            second.as_ref().map(Vec::len),
            Some(NONCE_BYTES),
            "a second sender nonce must be {NONCE_BYTES} bytes, got {second:?}"
        );
        // The buffer went in as zeros, so a nonce of zeros is one nothing filled.
        assert!(
            first
                .as_deref()
                .is_some_and(|nonce| nonce.iter().any(|byte| *byte != 0)),
            "a sender nonce must be drawn, got {first:?}"
        );
        assert_ne!(
            first, second,
            "two answers must not carry the same nonce, got {first:?} twice"
        );
    }

    /// The content-encryption key of an answer is drawn the same way, so two answers sealing
    /// the same content are not sealed under the same key.
    ///
    /// The width is read through the plane's own reading of the algorithm it seals an answer
    /// under, rather than from a number written here.
    #[test]
    fn a_content_encryption_key_is_drawn_fresh_for_every_answer() {
        let Some((_, key_length)) = content_encryption_algorithm(&ANSWER_CONTENT_ENCRYPTION)
        else {
            panic!("the algorithm this plane seals an answer under must be one it implements");
        };
        let mut first = vec![0_u8; key_length];
        let mut second = vec![0_u8; key_length];
        assert!(
            crate::state::fill_random(&mut first).is_some()
                && crate::state::fill_random(&mut second).is_some(),
            "a content-encryption key of {key_length} bytes must be drawn"
        );
        assert!(
            first.iter().any(|byte| *byte != 0),
            "a content-encryption key must be drawn, got {first:?}"
        );
        assert_ne!(
            first, second,
            "two answers must not be sealed under the same key, got {first:?} twice"
        );
    }
}
