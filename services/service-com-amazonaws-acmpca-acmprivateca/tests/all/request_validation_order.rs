// SPDX-License-Identifier: CC0-1.0

//! Which fault a request carrying several of them is refused for, and the faults this
//! service refuses that it used to serve.
//!
//! The rules under test:
//!
//! * a request's TAG SET is judged before anything else this service checks about the
//!   request — before the arguments it holds together and before the resource its ARN
//!   names — so a request carrying a tag key no resource may carry is refused as that tag
//!   whatever else it also gets wrong;
//! * an X.500 subject names one entity either by the attributes the shape declares or by
//!   object identifiers of the caller's own, never by both;
//! * a CNAME a revocation configuration publishes is a bare host, so a value carrying a
//!   URI scheme is refused and nothing of the configuration is stored;
//! * a certificate states each extension at most once, so an `ApiPassthrough` naming one
//!   extension twice is refused rather than issued from;
//! * every object identifier a caller names is answered — accepted when this service's X.509
//!   encoder carries it, refused with a modelled client error when it does not, never with a
//!   server fault.
//!
//! Every call goes over the wire through the harness in [`super::private_ca_lifecycle`].

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    CA_NOT_FOUND_MESSAGE, RESERVED_TAG_MESSAGE,
};

use crate::private_ca_lifecycle::{
    active_ca, blob, csr_pem, root_ca_request, string, wait_for_the_clock, Emulator, ACCOUNT,
    REGION,
};
use crate::resource_policy::error_message;

/// A tag key no resource of this service may carry: the `aws:` prefix is reserved for the
/// tags Amazon Web Services itself applies.
const RESERVED_TAG_KEY: &str = "aws:private-ca";

/// The tag list every row that carries a reserved key submits.
fn reserved_tags() -> Value {
    json!([{"Key": RESERVED_TAG_KEY, "Value": "no"}])
}

/// A well-formed ARN of this service that names no authority it holds.
fn absent_ca_arn() -> String {
    format!(
        "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
         9c1b7a04-5e23-4a81-bb67-2f1d80e6a4c9"
    )
}

/// A reserved tag key outranks every other fault of the SAME request: each row carries a
/// second fault this service also refuses, and every one of them answers the tag refusal.
///
/// The rows differ along what the rule generalises over: which operation carries the tags
/// (the create that mints a CA with them, the write that adds them to one), and which other
/// fault sits beside the tag — an argument pairing the service refuses, a revocation
/// configuration it refuses, a subject it refuses, and an authority that is not there.
#[tokio::test]
async fn a_reserved_tag_key_outranks_every_other_fault_of_the_request() {
    let emulator = Emulator::new();

    // Each row's OTHER fault, as the body it is carried in. Every body also carries the
    // reserved tag key.
    let mut rows: Vec<(&str, &str, Value)> = Vec::new();

    // A signing algorithm of the other key family: refused `InvalidArgsException` on its own.
    let mut mismatch = root_ca_request("reserved-tag-outranks-the-algorithm");
    mismatch["CertificateAuthorityConfiguration"]["KeyAlgorithm"] = json!("RSA_4096");
    mismatch["CertificateAuthorityConfiguration"]["SigningAlgorithm"] = json!("SHA256WITHECDSA");
    rows.push((
        "a signing algorithm of the other key family",
        "CreateCertificateAuthority",
        mismatch,
    ));

    // An OCSP CNAME carrying a scheme: refused `ValidationException` on its own.
    let mut cname = root_ca_request("reserved-tag-outranks-the-cname");
    cname["RevocationConfiguration"] = json!({
        "OcspConfiguration": {"Enabled": true, "OcspCustomCname": "https://ocsp.example.test"},
    });
    rows.push((
        "an OCSP CNAME carrying a scheme",
        "CreateCertificateAuthority",
        cname,
    ));

    // A subject stating both kinds of attribute: refused `InvalidArgsException` on its own.
    let mut mixed = root_ca_request("reserved-tag-outranks-the-subject");
    mixed["CertificateAuthorityConfiguration"]["Subject"] = json!({
        "CommonName": "reserved-tag-outranks-the-subject",
        "CustomAttributes": [{"ObjectIdentifier": "2.5.4.44", "Value": "III"}],
    });
    rows.push((
        "a subject of both kinds of attribute",
        "CreateCertificateAuthority",
        mixed,
    ));

    // An authority this service does not hold: refused `ResourceNotFoundException` on its
    // own, which the rows below pin.
    rows.push((
        "an authority this service does not hold",
        "TagCertificateAuthority",
        json!({"CertificateAuthorityArn": absent_ca_arn()}),
    ));
    rows.push((
        "an authority this service does not hold, untagged",
        "UntagCertificateAuthority",
        json!({"CertificateAuthorityArn": absent_ca_arn()}),
    ));

    for (case, operation, body) in rows {
        let mut body = body;
        body["Tags"] = reserved_tags();
        let answered = emulator
            .refused(case, operation, &body, "InvalidTagException")
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            message, RESERVED_TAG_MESSAGE,
            "case {case:?}: expected the reserved-tag sentence, got {message:?}"
        );
    }

    // The other half of the rule: each of those faults is still refused as its own when no
    // tag outranks it, so none of the checks was dropped.
    for (absent, operation) in [
        (
            "an absent authority with a tag key it may carry",
            "TagCertificateAuthority",
        ),
        (
            "an absent authority untagged with a key it may carry",
            "UntagCertificateAuthority",
        ),
    ] {
        let answered = emulator
            .refused(
                absent,
                operation,
                &json!({
                    "CertificateAuthorityArn": absent_ca_arn(),
                    "Tags": [{"Key": "owner", "Value": "pki"}],
                }),
                "ResourceNotFoundException",
            )
            .await;
        let message = error_message(&answered, absent);
        assert_eq!(
            message, CA_NOT_FOUND_MESSAGE,
            "case {absent:?}: expected the CA not-found sentence, got {message:?}"
        );
    }
}

/// What Amazon Web Services Private CA answers a subject that states both kinds of
/// attribute, spelled out here rather than read off the service's own constant so a
/// re-authored sentence fails this suite.
const MIXED_SUBJECT_SENTENCE: &str =
    "Subject can either have standard attributes or custom attributes but not both.";

/// A subject names one entity by the attributes the shape declares OR by object identifiers
/// of the caller's own, never by both: the mix is refused as the argument fault it is, and
/// no authority is created for it.
///
/// The rows differ along which standard attribute sits beside the custom ones and how many
/// custom attributes there are; the two halves that state only one kind are accepted, which
/// is what makes the refusal about the MIX.
#[tokio::test]
async fn a_subject_cannot_state_standard_and_custom_attributes_together() {
    let emulator = Emulator::new();

    // The object identifiers below are attribute types of RFC 4519 that the `ASN1Subject`
    // shape declares no member for: `generationQualifier` (2.5.4.44) and `name` (2.5.4.41).
    let custom = json!([{"ObjectIdentifier": "2.5.4.44", "Value": "III"}]);
    let two_custom = json!([
        {"ObjectIdentifier": "2.5.4.44", "Value": "III"},
        {"ObjectIdentifier": "2.5.4.41", "Value": "Example"},
    ]);

    // (case, the subject submitted, whether the service accepts it)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "standard attributes alone",
            json!({"CommonName": "standard-only", "Organization": "Example Inc"}),
            true,
        ),
        (
            "custom attributes alone",
            json!({"CustomAttributes": custom.clone()}),
            true,
        ),
        (
            "several custom attributes alone",
            json!({"CustomAttributes": two_custom.clone()}),
            true,
        ),
        (
            "a common name beside a custom attribute",
            json!({"CommonName": "mixed-common-name", "CustomAttributes": custom.clone()}),
            false,
        ),
        (
            "a country beside a custom attribute",
            json!({"Country": "GB", "CustomAttributes": custom.clone()}),
            false,
        ),
        (
            "an organizational unit beside several custom attributes",
            json!({"OrganizationalUnit": "PKI", "CustomAttributes": two_custom}),
            false,
        ),
        (
            // `CommonName` is `@length 0..64`, so the empty string is a value the model
            // admits; an attribute carrying no value names nothing, so such a subject names
            // its entity the custom way alone.
            "an empty common name beside a custom attribute",
            json!({"CommonName": "", "CustomAttributes": custom}),
            true,
        ),
    ];

    for (case, subject, accepted) in rows {
        let mut body = root_ca_request("subject-kinds");
        body["CertificateAuthorityConfiguration"]["Subject"] = subject;
        if accepted {
            let created = emulator
                .ok(case, "CreateCertificateAuthority", &body)
                .await;
            let arn = string(&created, "CertificateAuthorityArn", case);
            assert!(
                arn.contains(":certificate-authority/"),
                "case {case:?}: expected an authority ARN, got {arn:?}"
            );
            continue;
        }
        let answered = emulator
            .refused(case, "CreateCertificateAuthority", &body, "InvalidArgsException")
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            message, MIXED_SUBJECT_SENTENCE,
            "case {case:?}: expected the mixed-subject sentence, got {message:?}"
        );
    }

    // Nothing was created for the refused rows: only the accepted subjects are held.
    let case = "the authorities this suite created";
    let listed = emulator
        .ok(case, "ListCertificateAuthorities", &json!({}))
        .await;
    let held = listed
        .get("CertificateAuthorities")
        .and_then(Value::as_array)
        .map(Vec::len);
    assert_eq!(
        held,
        Some(4),
        "case {case:?}: expected only the accepted subjects to be held, got {listed:?}"
    );
}

/// Every object identifier a caller may name is ANSWERED: a value the `CustomObjectIdentifier`
/// shape admits names an attribute type this service's X.509 encoder carries, and a value that
/// names no object identifier at all is refused with a modelled client error — never a server
/// fault, and never an unanswered request.
///
/// The rows span the `CustomObjectIdentifier` shape the subject's attribute types are held to
/// (`@length 0..64`, pattern `([0-2])\.([0-9]|([0-3][0-9]))((\.([0-9]+)){0,126})`, from
/// `smithy_query(query="shape",shape="CustomAttribute")`): the arcs the pattern admits, a
/// second arc at its published ceiling, an arc wider than a machine word, an identifier at the
/// length bound, and the depth the pattern allows. The same values are named as the object
/// identifier of a passthrough custom extension, so one rule covers every member of this
/// service that takes one.
#[tokio::test]
async fn an_object_identifier_a_caller_names_is_always_answered() {
    let emulator = Emulator::new();
    let (ca_arn, _certificate) = active_ca(&emulator, "object-identifiers").await;
    let csr = csr_pem("object-identifiers.example.test");

    // (case, the identifier, whether it names an attribute type a subject is encoded with)
    let rows: Vec<(&str, String, bool)> = vec![
        ("an attribute type of the X.500 arc", "2.5.4.3".to_string(), true),
        (
            "a private enterprise arc",
            "1.3.6.1.4.1.37244.1.1".to_string(),
            true,
        ),
        (
            "an arc beyond a single byte",
            "0.9.2342.19200300.100.1.25".to_string(),
            true,
        ),
        // The second arc's ceiling under a root arc below 2 is 39: the first two arcs share
        // one encoded subidentifier (X.690 section 8.19.4), which is what the shape's own
        // pattern spells as `[0-9]|[0-3][0-9]`.
        ("the second arc at its ceiling", "1.39.1".to_string(), true),
        ("a zero arc", "2.5.0".to_string(), true),
        // An arc's magnitude is not bounded: the arcs under the UUID arc are 128-bit values,
        // which the name carries as the base-128 subidentifiers X.690 section 8.19 defines.
        (
            "an arc wider than a machine word",
            "2.5.4.99999999999999999999".to_string(),
            true,
        ),
        (
            "a 128-bit arc under the UUID arc",
            "2.25.193442198623176124724948186584614102219".to_string(),
            true,
        ),
        (
            // 63 characters, inside the member's `@length 0..64`.
            "an identifier at the length bound",
            format!("2.5{}", ".99999".repeat(10)),
            true,
        ),
        ("a trailing full stop", "2.5.4.".to_string(), false),
    ];

    for (case, identifier, representable) in &rows {
        let mut body = root_ca_request("object-identifiers");
        body["CertificateAuthorityConfiguration"]["Subject"] = json!({
            "CustomAttributes": [{"ObjectIdentifier": identifier, "Value": "v"}],
        });
        let (status, answer) = emulator.call("CreateCertificateAuthority", &body).await;
        let expected = if *representable { 200 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected CreateCertificateAuthority to answer {expected}, got \
             {status} {answer:?}"
        );

        let passthrough = json!({
            "CertificateAuthorityArn": ca_arn,
            "Csr": blob(&csr),
            "SigningAlgorithm": "SHA256WITHRSA",
            "Validity": {"Type": "DAYS", "Value": 30},
            "TemplateArn": PASSTHROUGH_TEMPLATE,
            "ApiPassthrough": {"Extensions": {"CustomExtensions": [{
                "ObjectIdentifier": identifier,
                "Value": EXTENSION_VALUE,
            }]}},
        });
        let (status, answer) = emulator.call("IssueCertificate", &passthrough).await;
        assert!(
            status == 200 || status == 400,
            "case {case:?}: expected IssueCertificate to answer the request, got {status} \
             {answer:?}"
        );
    }
}

/// What it answers a custom CNAME carrying a protocol prefix, one sentence per member,
/// spelled out here for the same reason.
const OCSP_CNAME_SENTENCE: &str = "The OCSP custom CNAME was invalid. Please do not include a \
                                   protocol (e.g. \"http://\") in the CNAME.";
/// The CRL configuration's own member, under the same rule.
const CRL_CNAME_SENTENCE: &str = "The CRL custom CNAME was invalid. Please do not include a \
                                  protocol (e.g. \"http://\") in the CNAME.";

/// A CNAME a revocation configuration publishes is a bare DNS name: a value carrying a URI
/// scheme is refused, by the create and by the update alike, and the CA's stored
/// configuration is left exactly as it was.
///
/// The rows differ along which member carries the CNAME, which scheme it carries, and
/// whether it carries one at all — a bare host under either member is a configuration both
/// calls store.
#[tokio::test]
async fn a_custom_cname_may_not_carry_a_protocol_prefix() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "cname-prefix").await;

    // (case, the revocation configuration submitted, the sentence it is refused with)
    let refused: Vec<(&str, Value, &str)> = vec![
        (
            "an OCSP CNAME behind https",
            json!({"OcspConfiguration": {
                "Enabled": true,
                "OcspCustomCname": "https://ocsp.example.test",
            }}),
            OCSP_CNAME_SENTENCE,
        ),
        (
            "an OCSP CNAME behind http",
            json!({"OcspConfiguration": {
                "Enabled": true,
                "OcspCustomCname": "http://ocsp.example.test",
            }}),
            OCSP_CNAME_SENTENCE,
        ),
        (
            "a CRL CNAME behind http",
            json!({"CrlConfiguration": {
                "Enabled": true,
                "S3BucketName": "example-crl-bucket",
                "ExpirationInDays": 7,
                "CustomCname": "http://crl.example.test",
            }}),
            CRL_CNAME_SENTENCE,
        ),
        (
            "a CRL CNAME behind a scheme of another protocol",
            json!({"CrlConfiguration": {
                "Enabled": true,
                "S3BucketName": "example-crl-bucket",
                "ExpirationInDays": 7,
                "CustomCname": "ftp://crl.example.test",
            }}),
            CRL_CNAME_SENTENCE,
        ),
    ];

    for (case, revocation, sentence) in &refused {
        let answered = emulator
            .refused(
                case,
                "UpdateCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn, "RevocationConfiguration": revocation}),
                "ValidationException",
            )
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            &message, sentence,
            "case {case:?}: expected the CNAME sentence, got {message:?}"
        );

        // The create refuses the same configuration, in the same words.
        let mut body = root_ca_request("cname-prefix-create");
        body["RevocationConfiguration"] = (*revocation).clone();
        let answered = emulator
            .refused(case, "CreateCertificateAuthority", &body, "ValidationException")
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            &message, sentence,
            "case {case:?}: expected the create to answer the CNAME sentence, got {message:?}"
        );
    }

    // Nothing of a refused configuration was stored: the CA still reports the mechanisms it
    // was created with, both disabled.
    let case = "the configuration after the refusals";
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    assert_eq!(
        described
            .get("CertificateAuthority")
            .and_then(|authority| authority.get("RevocationConfiguration")),
        Some(&json!({
            "CrlConfiguration": {"Enabled": false},
            "OcspConfiguration": {"Enabled": false},
        })),
        "case {case:?}: a refused configuration writes nothing, got {described:?}"
    );

    // A bare host under either member is a configuration the update stores.
    let case = "a bare OCSP host";
    emulator
        .ok(
            case,
            "UpdateCertificateAuthority",
            &json!({
                "CertificateAuthorityArn": arn,
                "RevocationConfiguration": {"OcspConfiguration": {
                    "Enabled": true,
                    "OcspCustomCname": "ocsp.example.test",
                }},
            }),
        )
        .await;
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    assert_eq!(
        described
            .get("CertificateAuthority")
            .and_then(|authority| authority.get("RevocationConfiguration"))
            .and_then(|revocation| revocation.get("OcspConfiguration")),
        Some(&json!({"Enabled": true, "OcspCustomCname": "ocsp.example.test"})),
        "case {case:?}: expected the bare host to be stored, got {described:?}"
    );
}

/// What it answers a custom extension repeating one already given as a standard extension,
/// and a custom extension list naming one object identifier twice. Both are fixed text.
const DUPLICATE_STANDARD_EXTENSION_SENTENCE: &str =
    "Duplicate extension. An extension cannot be set in CustomExtensions if already set as a \
     standard extension.";
const DUPLICATE_CUSTOM_EXTENSION_SENTENCE: &str = "Duplicate custom extensions are not allowed.";

/// A base64 DER value a custom extension can carry: the DER `BOOLEAN FALSE`.
const EXTENSION_VALUE: &str = "AQEA";

/// A template variant that applies the `ApiPassthrough` a request carries.
const PASSTHROUGH_TEMPLATE: &str =
    "arn:aws:acm-pca:::template/EndEntityCertificate_APIPassthrough/V1";

/// An `ApiPassthrough` cannot state one extension twice: not as a custom extension beside
/// the standard member that sets the same object identifier, and not as two custom
/// extensions sharing an object identifier.
///
/// The object identifiers below are the ones the `Extensions` shape's standard members
/// publish (RFC 5280 section 4.2.1): `keyUsage` 2.5.29.15, `extendedKeyUsage` 2.5.29.37,
/// `subjectAltName` 2.5.29.17 and `certificatePolicies` 2.5.29.32. The rows differ along
/// which standard member the custom extension collides with, and along whether the
/// collision is between two custom extensions instead.
#[tokio::test]
async fn an_api_passthrough_cannot_state_one_extension_twice() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "duplicate-extensions").await;
    let csr = csr_pem("duplicate-extensions.example.test");

    fn custom(oid: &str) -> Value {
        json!({"ObjectIdentifier": oid, "Value": EXTENSION_VALUE, "Critical": false})
    }

    // (case, the Extensions member submitted, the sentence it is refused with)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a custom keyUsage beside the standard one",
            json!({
                "KeyUsage": {"DigitalSignature": true},
                "CustomExtensions": [custom("2.5.29.15")],
            }),
            DUPLICATE_STANDARD_EXTENSION_SENTENCE,
        ),
        (
            "a custom extendedKeyUsage beside the standard one",
            json!({
                "ExtendedKeyUsage": [{"ExtendedKeyUsageType": "SERVER_AUTH"}],
                "CustomExtensions": [custom("2.5.29.37")],
            }),
            DUPLICATE_STANDARD_EXTENSION_SENTENCE,
        ),
        (
            "a custom subjectAltName beside the standard one",
            json!({
                "SubjectAlternativeNames": [{"DnsName": "san.example.test"}],
                "CustomExtensions": [custom("2.5.29.17")],
            }),
            DUPLICATE_STANDARD_EXTENSION_SENTENCE,
        ),
        (
            "a custom certificatePolicies beside the standard one",
            json!({
                "CertificatePolicies": [{"CertPolicyId": "1.3.6.1.5.5.7.13.1"}],
                "CustomExtensions": [custom("2.5.29.32")],
            }),
            DUPLICATE_STANDARD_EXTENSION_SENTENCE,
        ),
        (
            "two custom extensions of one object identifier",
            json!({"CustomExtensions": [custom("1.3.6.1.4.1.37244.1.1"), custom("1.3.6.1.4.1.37244.1.1")]}),
            DUPLICATE_CUSTOM_EXTENSION_SENTENCE,
        ),
        (
            "a repeated custom object identifier among several",
            json!({"CustomExtensions": [
                custom("1.3.6.1.4.1.37244.1.1"),
                custom("1.3.6.1.4.1.37244.1.2"),
                custom("1.3.6.1.4.1.37244.1.1"),
            ]}),
            DUPLICATE_CUSTOM_EXTENSION_SENTENCE,
        ),
    ];

    for (case, extensions, sentence) in &rows {
        let body = json!({
            "CertificateAuthorityArn": arn,
            "Csr": blob(&csr),
            "SigningAlgorithm": "SHA256WITHRSA",
            "Validity": {"Type": "DAYS", "Value": 30},
            "TemplateArn": PASSTHROUGH_TEMPLATE,
            "ApiPassthrough": {"Extensions": extensions},
        });
        let answered = emulator
            .refused(case, "IssueCertificate", &body, "ValidationException")
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            &message, sentence,
            "case {case:?}: expected the duplicate-extension sentence, got {message:?}"
        );
    }

    // The other half of the rule: an extension set that states each object identifier once
    // is issued from, standard members and custom extensions together.
    let case = "one of each, each stated once";
    let body = json!({
        "CertificateAuthorityArn": arn,
        "Csr": blob(&csr),
        "SigningAlgorithm": "SHA256WITHRSA",
        "Validity": {"Type": "DAYS", "Value": 30},
        "TemplateArn": PASSTHROUGH_TEMPLATE,
        "ApiPassthrough": {"Extensions": {
            "KeyUsage": {"DigitalSignature": true},
            "CustomExtensions": [
                custom("1.3.6.1.4.1.37244.1.1"),
                custom("1.3.6.1.4.1.37244.1.2"),
            ],
        }},
    });
    let issued = emulator.ok(case, "IssueCertificate", &body).await;
    let certificate_arn = string(&issued, "CertificateArn", case);
    wait_for_the_clock();
    let served = emulator
        .ok(
            case,
            "GetCertificate",
            &json!({"CertificateAuthorityArn": arn, "CertificateArn": certificate_arn}),
        )
        .await;
    assert!(
        string(&served, "Certificate", case).contains("BEGIN CERTIFICATE"),
        "case {case:?}: expected the issued certificate to be served, got {served:?}"
    );
}
