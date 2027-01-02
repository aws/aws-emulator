// SPDX-License-Identifier: CC0-1.0

//! The X.509 documents this service writes and reads: the certificate (RFC 5280 section 4.1),
//! the PKCS#10 certification request (RFC 2986 section 4) and the certificate revocation list
//! (RFC 5280 section 5.1).
//!
//! They are the ASN.1 of those sections, field for field, built on the same DER types the rest
//! of this crate uses — with ONE decision of their own: a `Name` travels as the DER value it is
//! ([`EncodedName`]) rather than as a decoded sequence of typed attributes.
//!
//! # Why the name is carried as its own DER
//!
//! A distinguished name is a sequence of relative distinguished names, each naming an attribute
//! TYPE by an object identifier, and an object identifier's arcs are unbounded integers: the
//! arcs under the UUID arc are 128-bit values. The maintained decoder these documents' other
//! fields are typed by holds an arc in a machine word, so a name carrying a wider arc cannot be
//! made into its typed `Name` at all — neither written nor read back. Carrying the name as the
//! DER value it is keeps every document this service writes round-trippable whatever attribute
//! types it names, and leaves every other field typed exactly as before: the encoding of a
//! document whose name the typed decoder CAN read is byte for byte the one it was.
//!
//! What reads such a name is [`super::distinguished_names`]: it decodes the attributes, renders
//! the name as text, and hands back the typed `Name` for the one field of this model that is
//! itself typed by it (a general name's directory name).

use super::*;

use ::der::Sequence;
use ::x509_cert::attr::Attributes;
use ::x509_cert::crl::RevokedCert;
use ::x509_cert::ext::Extensions;
use ::x509_cert::request::Version as RequestVersion;

/// A `Name` (RFC 5280 section 4.1.2.4) as the DER value it is: one ASN.1 item, whose content is
/// the `RDNSequence` ([the module docs](self)).
pub type EncodedName = Any;

/// `TBSCertificate` (RFC 5280 section 4.1.2), with the name of the issuer and of the subject
/// carried as their own DER ([the module docs](self)).
#[derive(Clone, Debug, Eq, PartialEq, Sequence)]
pub struct TbsCertificate {
    /// `version [0] EXPLICIT Version DEFAULT v1`.
    #[asn1(context_specific = "0", default = "Default::default")]
    pub version: Version,
    /// `serialNumber CertificateSerialNumber`.
    pub serial_number: SerialNumber,
    /// `signature AlgorithmIdentifier`.
    pub signature: AlgorithmIdentifierOwned,
    /// `issuer Name`.
    pub issuer: EncodedName,
    /// `validity Validity`.
    pub validity: CertificateValidity,
    /// `subject Name`.
    pub subject: EncodedName,
    /// `subjectPublicKeyInfo SubjectPublicKeyInfo`.
    pub subject_public_key_info: SubjectPublicKeyInfoOwned,
    /// `issuerUniqueID [1] IMPLICIT UniqueIdentifier OPTIONAL`.
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub issuer_unique_id: Option<BitString>,
    /// `subjectUniqueID [2] IMPLICIT UniqueIdentifier OPTIONAL`.
    #[asn1(context_specific = "2", tag_mode = "IMPLICIT", optional = "true")]
    pub subject_unique_id: Option<BitString>,
    /// `extensions [3] EXPLICIT Extensions OPTIONAL`.
    #[asn1(context_specific = "3", tag_mode = "EXPLICIT", optional = "true")]
    pub extensions: Option<Extensions>,
}

/// `Certificate` (RFC 5280 section 4.1): the signed certificate body.
#[derive(Clone, Debug, Eq, PartialEq, Sequence)]
pub struct Certificate {
    /// `tbsCertificate TBSCertificate`.
    pub tbs_certificate: TbsCertificate,
    /// `signatureAlgorithm AlgorithmIdentifier`.
    pub signature_algorithm: AlgorithmIdentifierOwned,
    /// `signatureValue BIT STRING`.
    pub signature: BitString,
}

/// `CertificationRequestInfo` (RFC 2986 section 4.1), with the subject's name carried as its
/// own DER ([the module docs](self)).
#[derive(Clone, Debug, Eq, PartialEq, Sequence)]
pub struct CertReqInfo {
    /// `version INTEGER`.
    pub version: RequestVersion,
    /// `subject Name`.
    pub subject: EncodedName,
    /// `subjectPKInfo SubjectPublicKeyInfo`.
    pub public_key: SubjectPublicKeyInfoOwned,
    /// `attributes [0] IMPLICIT Attributes`.
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT")]
    pub attributes: Attributes,
}

/// `CertificationRequest` (RFC 2986 section 4.2): the signed certification request.
#[derive(Clone, Debug, Eq, PartialEq, Sequence)]
pub struct CertReq {
    /// `certificationRequestInfo CertificationRequestInfo`.
    pub info: CertReqInfo,
    /// `signatureAlgorithm AlgorithmIdentifier`.
    pub algorithm: AlgorithmIdentifierOwned,
    /// `signature BIT STRING`.
    pub signature: BitString,
}

/// `TBSCertList` (RFC 5280 section 5.1), with the issuer's name carried as its own DER
/// ([the module docs](self)).
#[derive(Clone, Debug, Eq, PartialEq, Sequence)]
pub struct TbsCertList {
    /// `version Version OPTIONAL`, which a v2 list states.
    pub version: Version,
    /// `signature AlgorithmIdentifier`.
    pub signature: AlgorithmIdentifierOwned,
    /// `issuer Name`.
    pub issuer: EncodedName,
    /// `thisUpdate Time`.
    pub this_update: Time,
    /// `nextUpdate Time OPTIONAL`.
    pub next_update: Option<Time>,
    /// `revokedCertificates SEQUENCE OF … OPTIONAL`.
    pub revoked_certificates: Option<Vec<RevokedCert>>,
    /// `crlExtensions [0] EXPLICIT Extensions OPTIONAL`.
    #[asn1(context_specific = "0", tag_mode = "EXPLICIT", optional = "true")]
    pub crl_extensions: Option<Extensions>,
}

/// `CertificateList` (RFC 5280 section 5.1): the signed revocation list.
#[derive(Clone, Debug, Eq, PartialEq, Sequence)]
pub struct CertificateList {
    /// `tbsCertList TBSCertList`.
    pub tbs_cert_list: TbsCertList,
    /// `signatureAlgorithm AlgorithmIdentifier`.
    pub signature_algorithm: AlgorithmIdentifierOwned,
    /// `signatureValue BIT STRING`.
    pub signature: BitString,
}
