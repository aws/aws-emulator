// SPDX-License-Identifier: CC0-1.0

//! A subject that names its entity by OBJECT IDENTIFIER, and the documents the CA writes with
//! it.
//!
//! The rule under test: a `Subject` "must contain an X.500 distinguished name (DN). A DN is a
//! sequence of relative distinguished names (RDNs)" (`ASN1Subject`), and `CustomAttributes` is
//! "a sequence of one or more X.500 relative distinguished names (RDNs), each of which consists
//! of an object identifier (OID) and a value" (`ASN1Subject$CustomAttributes`) — so a subject
//! whose only populated member is `CustomAttributes` is a complete name and is accepted. The
//! object identifier naming an attribute type is read as its arcs, each an arbitrary
//! non-negative integer, and encoded as the base-128 subidentifiers X.690 section 8.19 defines,
//! so the magnitude of an arc never makes a subject unencodable. What IS refused is a subject
//! naming its entity both ways at once.
//!
//! Every name asserted here is read straight out of the DER the service wrote, by the walk at
//! the end of this file rather than by a decoder that holds an identifier in a machine word:
//! a privately registered identifier under the UUID arc carries a 128-bit arc, which such a
//! decoder cannot hold, so reading the name back through one would decide the case by the
//! reader instead of by the service.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::MIXED_SUBJECT_MESSAGE;
use x509_cert::der::asn1::Any;
use x509_cert::der::{Decode, Reader, SliceReader};

use crate::private_ca_lifecycle::{
    blob, csr_pem, poll_until, root_ca_request, string, Emulator, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// The template that produces a ROOT CA's own certificate.
const ROOT_CA_TEMPLATE: &str = "arn:aws:acm-pca:::template/RootCACertificate/V1";

/// The template that produces the leaf a CA signs once it is active.
const END_ENTITY_TEMPLATE: &str = "arn:aws:acm-pca:::template/EndEntityCertificate/V1";

/// The status a CA waiting for its own certificate reports, and the one it reports once it
/// holds it (`CertificateAuthority$Status`).
const PENDING_CERTIFICATE: &str = "PENDING_CERTIFICATE";
const ACTIVE: &str = "ACTIVE";

/// The attribute types the rows below name, from RFC 4519: `commonName` (section 2.3) and
/// `organizationName` (section 2.19) of the X.500 arc.
const COMMON_NAME: &str = "2.5.4.3";
const ORGANIZATION: &str = "2.5.4.10";

/// A privately registered identifier under the UUID arc (ITU-T X.667 section 7.4: "2.25"
/// followed by the single integer value of a UUID), whose arc is therefore 128 bits wide.
const UUID_ARC_IDENTIFIER: &str = "2.25.193442198623176124724948186584614102219";

/// Another private arc, one step past a 32-bit value, under the private enterprise arc
/// (`1.3.6.1.4.1`, RFC 2578).
const WIDE_ENTERPRISE_IDENTIFIER: &str = "1.3.6.1.4.1.4294967296";

/// A `CustomAttributes` subject over `attributes`, as the request states one.
fn custom_subject(attributes: &[(&str, &str)]) -> Value {
    Value::Array(
        attributes
            .iter()
            .map(|(identifier, value)| json!({"ObjectIdentifier": identifier, "Value": value}))
            .collect(),
    )
}

/// A root CA whose subject is `attributes`, waited past the transition its creation owes, with
/// the certification request it publishes.
async fn pending_ca(
    emulator: &Emulator,
    case: &str,
    attributes: &[(&str, &str)],
    usage_mode: Option<&str>,
) -> (String, String) {
    let mut body = root_ca_request("unused");
    body["CertificateAuthorityConfiguration"]["Subject"] =
        json!({"CustomAttributes": custom_subject(attributes)});
    if let Some(usage_mode) = usage_mode {
        body["UsageMode"] = json!(usage_mode);
    }
    let created = emulator
        .ok(case, "CreateCertificateAuthority", &body)
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    let prefix = format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/");
    assert!(
        arn.starts_with(&prefix),
        "case {case:?}: expected a certificate-authority ARN under {prefix:?}, got {arn:?}"
    );
    // Creation settles on the clock, so the suite looks again until the CA is waiting for its
    // certificate rather than waiting a span of its own.
    poll_until(
        emulator,
        case,
        "DescribeCertificateAuthority",
        &json!({"CertificateAuthorityArn": arn}),
        |status, answer| {
            status == 200
                && answer
                    .pointer("/CertificateAuthority/Status")
                    .and_then(Value::as_str)
                    == Some(PENDING_CERTIFICATE)
        },
    )
    .await;
    let reported = emulator
        .ok(
            case,
            "GetCertificateAuthorityCsr",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    (arn.clone(), string(&reported, "Csr", case))
}

/// The PEM `GetCertificate` serves for `certificate_arn`, looked for until it is served.
async fn served_certificate(
    emulator: &Emulator,
    case: &str,
    ca_arn: &str,
    certificate_arn: &str,
) -> String {
    let served = poll_until(
        emulator,
        case,
        "GetCertificate",
        &json!({"CertificateAuthorityArn": ca_arn, "CertificateArn": certificate_arn}),
        |status, _| status == 200,
    )
    .await;
    string(&served, "Certificate", case)
}

/// One row of the table below: the case, the attributes the subject states and the usage mode the
/// CA is created in. Named so the row type stays simple enough to read.
type SubjectCase = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Option<&'static str>,
);

/// A subject stated only as custom attributes is a complete distinguished name: the CA is
/// created, the describe echoes the attributes, and every document the CA writes — its own
/// certification request, its self-signed root certificate and the leaf it signs — carries that
/// same sequence of `(object identifier, value)` pairs, in the order the request supplied them.
///
/// The rows differ along what the rule generalises over: how many relative distinguished names
/// the subject states (one, the list's `@length` minimum, and several), the magnitude of the
/// arcs naming their types (a standard attribute type, an arc past a 32-bit value and the
/// 128-bit arc of a privately registered identifier), where the wide arc sits in the sequence,
/// and the usage mode the CA is created in.
#[tokio::test]
async fn a_subject_of_custom_object_identifiers_is_carried_into_every_document() {
    let emulator = Emulator::new();

    // (case, the attributes the subject states, the usage mode)
    let rows: Vec<SubjectCase> = vec![
        (
            "one attribute of a standard type",
            vec![(COMMON_NAME, "single.example.test")],
            None,
        ),
        (
            "standard types named by identifier",
            vec![(COMMON_NAME, "named.example.test"), (ORGANIZATION, "An Org")],
            None,
        ),
        (
            "a privately registered identifier last",
            vec![
                (COMMON_NAME, "private-last.example.test"),
                (ORGANIZATION, "An Org"),
                (UUID_ARC_IDENTIFIER, "a private label"),
            ],
            Some("SHORT_LIVED_CERTIFICATE"),
        ),
        (
            "a privately registered identifier first",
            vec![
                (UUID_ARC_IDENTIFIER, "a private label"),
                (WIDE_ENTERPRISE_IDENTIFIER, "a wide arc"),
                (COMMON_NAME, "private-first.example.test"),
            ],
            None,
        ),
    ];

    for (case, attributes, usage_mode) in &rows {
        let (arn, csr) = pending_ca(&emulator, case, attributes, *usage_mode).await;
        let expected: Vec<(String, String)> = attributes
            .iter()
            .map(|(identifier, value)| ((*identifier).to_string(), (*value).to_string()))
            .collect();

        // The describe echoes the subject the create carried, member for member.
        let described = emulator
            .ok(
                case,
                "DescribeCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;
        let echoed = described
            .pointer("/CertificateAuthority/CertificateAuthorityConfiguration/Subject")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            echoed,
            json!({"CustomAttributes": custom_subject(attributes)}),
            "case {case:?}: expected the subject the create carried, got {echoed:?}"
        );

        // The CA's own certification request carries that name as its subject.
        let requested = name_of(&pem_body(&csr, case), SUBJECT_OF_A_REQUEST, case);
        assert_eq!(
            requested, expected,
            "case {case:?}: expected the CSR to carry the subject's own attributes, got \
             {requested:?}"
        );

        // The root certificate issued from that request is self-issued under the same name.
        let issued = emulator
            .ok(
                case,
                "IssueCertificate",
                &json!({
                    "CertificateAuthorityArn": arn,
                    "Csr": blob(&csr),
                    "SigningAlgorithm": "SHA256WITHRSA",
                    "Validity": {"Type": "DAYS", "Value": 3650},
                    "TemplateArn": ROOT_CA_TEMPLATE,
                }),
            )
            .await;
        let root_arn = string(&issued, "CertificateArn", case);
        let root_pem = served_certificate(&emulator, case, &arn, &root_arn).await;
        let root_der = pem_body(&root_pem, case);
        let root_subject = name_of(&root_der, SUBJECT_OF_A_CERTIFICATE, case);
        let root_issuer = name_of(&root_der, ISSUER_OF_A_CERTIFICATE, case);
        assert_eq!(
            root_subject, expected,
            "case {case:?}: expected the root certificate's subject to be the CA's own name, \
             got {root_subject:?}"
        );
        assert_eq!(
            root_issuer, root_subject,
            "case {case:?}: expected a self-issued root certificate, got the issuer \
             {root_issuer:?}"
        );

        // Importing it activates the CA, and the leaf it then signs names it as the issuer.
        emulator
            .ok(
                case,
                "ImportCertificateAuthorityCertificate",
                &json!({"CertificateAuthorityArn": arn, "Certificate": blob(&root_pem)}),
            )
            .await;
        poll_until(
            &emulator,
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
            |status, answer| {
                status == 200
                    && answer
                        .pointer("/CertificateAuthority/Status")
                        .and_then(Value::as_str)
                        == Some(ACTIVE)
            },
        )
        .await;
        let leaf_request = csr_pem("leaf.example.test");
        let leaf = emulator
            .ok(
                case,
                "IssueCertificate",
                &json!({
                    "CertificateAuthorityArn": arn,
                    "Csr": blob(&leaf_request),
                    "SigningAlgorithm": "SHA256WITHRSA",
                    "Validity": {"Type": "DAYS", "Value": 7},
                    "TemplateArn": END_ENTITY_TEMPLATE,
                }),
            )
            .await;
        let leaf_arn = string(&leaf, "CertificateArn", case);
        let leaf_pem = served_certificate(&emulator, case, &arn, &leaf_arn).await;
        let leaf_issuer = name_of(&pem_body(&leaf_pem, case), ISSUER_OF_A_CERTIFICATE, case);
        assert_eq!(
            leaf_issuer, expected,
            "case {case:?}: expected the leaf to name the CA's own name as its issuer, got \
             {leaf_issuer:?}"
        );
    }
}

/// A subject names its entity ONE way: a subject stating both a member the shape declares and a
/// custom attribute is refused, and no CA is created for it.
///
/// The rows differ along which standard member is stated beside the custom attribute and how
/// wide the custom attribute's arcs are — the refusal is about naming the entity twice, not
/// about the identifier.
#[tokio::test]
async fn a_subject_may_not_name_its_entity_both_ways() {
    let emulator = Emulator::new();

    // (case, the subject)
    let rows: Vec<(&str, Value)> = vec![
        (
            "a common name beside a custom attribute",
            json!({
                "CommonName": "both.example.test",
                "CustomAttributes": custom_subject(&[(ORGANIZATION, "An Org")]),
            }),
        ),
        (
            "an organization beside a privately registered identifier",
            json!({
                "Organization": "An Org",
                "CustomAttributes": custom_subject(&[(UUID_ARC_IDENTIFIER, "a private label")]),
            }),
        ),
    ];

    for (case, subject) in &rows {
        let mut body = root_ca_request("unused");
        body["CertificateAuthorityConfiguration"]["Subject"] = subject.clone();
        let refused = emulator
            .refused(case, "CreateCertificateAuthority", &body, "InvalidArgsException")
            .await;
        let message = error_message(&refused, case);
        assert_eq!(
            message, MIXED_SUBJECT_MESSAGE,
            "case {case:?}: expected the service's mixed-subject sentence, got {message:?}"
        );
    }

    let listed = emulator
        .ok("the store", "ListCertificateAuthorities", &json!({}))
        .await;
    assert_eq!(
        listed.get("CertificateAuthorities").and_then(Value::as_array),
        Some(&Vec::new()),
        "expected no CA to have been created, got {listed:?}"
    );
}

// --- reading a name out of the DER the service wrote -------------------------------------
//
// The items are walked with the maintained DER reader this tree reads ASN.1 with (`der`'s own
// `Any` and `SliceReader`), so nothing here parses tags or lengths by hand; what the suite does
// itself is the one thing that reader cannot do — spell an object identifier whose arc is wider
// than a machine word, which is arithmetic over the subidentifier octets rather than parsing.

/// Where the subject sits in a `CertificationRequest` (RFC 2986 section 4): the second field of
/// the `certificationRequestInfo` that opens it.
const SUBJECT_OF_A_REQUEST: &[usize] = &[0, 1];

/// Where the issuer and the subject sit in a `Certificate` (RFC 5280 section 4.1): the fourth
/// and the sixth field of the `tbsCertificate` that opens it, after the `[0] EXPLICIT` version
/// the certificates this service writes carry.
const ISSUER_OF_A_CERTIFICATE: &[usize] = &[0, 3];
const SUBJECT_OF_A_CERTIFICATE: &[usize] = &[0, 5];

/// The DER a PEM block carries, as the bytes between its framing lines.
fn pem_body(text: &str, case: &str) -> Vec<u8> {
    let base64: String = text
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    aws_smithy_types::base64::decode(base64.trim())
        .unwrap_or_else(|error| panic!("case {case:?}: expected a PEM body: {error}"))
}

/// The attributes of the name at `path` inside `der`: each relative distinguished name's
/// attribute type as the dotted decimal of the object identifier naming it, with its value, in
/// the order the name states them.
///
/// `path` is the index of each nested field to descend into, from the top-level structure.
fn name_of(der: &[u8], path: &[usize], case: &str) -> Vec<(String, String)> {
    let mut item = Any::from_der(der)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a DER document: {error}"));
    for step in path {
        let fields = der_items(item.value(), case);
        item = fields
            .get(*step)
            .unwrap_or_else(|| panic!("case {case:?}: no field {step} in {fields:?}"))
            .clone();
    }
    der_items(item.value(), case)
        .iter()
        .flat_map(|rdn| der_items(rdn.value(), case))
        .map(|pair| {
            let fields = der_items(pair.value(), case);
            let [attribute, value] = fields.as_slice() else {
                panic!("case {case:?}: expected an attribute type and a value, got {fields:?}");
            };
            (
                dotted_identifier(attribute.value()),
                String::from_utf8_lossy(value.value()).into_owned(),
            )
        })
        .collect()
}

/// Every DER item `content` holds one after another, read with the maintained reader.
fn der_items(content: &[u8], case: &str) -> Vec<Any> {
    let mut reader = SliceReader::new(content)
        .unwrap_or_else(|error| panic!("case {case:?}: expected readable DER: {error}"));
    let mut items: Vec<Any> = Vec::new();
    while !reader.is_finished() {
        items.push(
            reader
                .decode::<Any>()
                .unwrap_or_else(|error| panic!("case {case:?}: expected a DER item: {error}")),
        );
    }
    items
}

/// The object identifier the subidentifier octets `content` carry, as its dotted decimal: the
/// first subidentifier holds the first two arcs (`40 * first + second`, X.690 section 8.19.4)
/// and every byte but the last of a subidentifier carries its continuation bit.
fn dotted_identifier(content: &[u8]) -> String {
    let mut arcs: Vec<String> = Vec::new();
    let mut value = num_bigint::BigUint::from(0_u32);
    let mut first = true;
    for byte in content {
        value = value * num_bigint::BigUint::from(128_u32)
            + num_bigint::BigUint::from(byte & 0x7f);
        if byte & 0x80 != 0 {
            continue;
        }
        if first {
            let root = (&value / num_bigint::BigUint::from(40_u32))
                .min(num_bigint::BigUint::from(2_u32));
            arcs.push(root.to_str_radix(10));
            arcs.push((&value - root * num_bigint::BigUint::from(40_u32)).to_str_radix(10));
            first = false;
        } else {
            arcs.push(value.to_str_radix(10));
        }
        value = num_bigint::BigUint::from(0_u32);
    }
    arcs.join(".")
}
