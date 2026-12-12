// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause STATES in place of the value at the position it names, over
//! the wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: a clause names the input POSITION that failed and states the value the request carried
//! there as the LAYER that refused words it — `Value of the input at '<member path>' failed to
//! satisfy constraint: <requirement>` from the layer serving the certificate and tag operations,
//! and `Value '<the value as submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>` from the layer serving the ACME operations — whichever member that is, an
//! identifier among them; and
//! for a member whose value has no text rendering at all, a BLOB, it states the position
//! with nothing standing in for the value (`Value at '<member path>' failed to satisfy
//! constraint: <requirement>`), whether or not that blob member is `@sensitive`.
//!
//! The tables below span what the rule generalises over rather than the one request a
//! trace recorded:
//!
//! * the constraint kinds a scalar member declares (`@length` minimum and maximum,
//!   `@pattern`), the one- and many-clause envelopes, and the empty string, which is
//!   reported with no value either;
//! * identifier members of three ARN shapes, on four operations, so the subject is the
//!   rule's and not one operation's;
//! * every BLOB member this service declares
//!   (`smithy_query(query="operation", operation="ImportCertificate")` reports
//!   `Certificate` -> `CertificateBodyBlob` `len 1..32768`, `PrivateKey` ->
//!   `PrivateKeyBlob` `len 1..8192` `@sensitive`, `CertificateChain` ->
//!   `CertificateChainBlob` `len 1..2097152`), each past its maximum and one under its
//!   minimum, so the `@sensitive` blob and the two that are not read alike;
//! * each blob's maximum itself, which is admitted by the length gate rather than refused
//!   by it.
//!
//! The envelope wording, the member paths and the absent-member subject have their own
//! suite in [`crate::validation_message_rendering`]; the collection positions, whose value
//! the validating walk holds only its own rendering of, are
//! [`crate::refusal_message_templates`]'s and [`crate::tag_surface_refusal_subject`]'s.

use serde_json::{json, Value};

use crate::certificate_import::{blob, generate, Blueprint};
use crate::certificate_lifecycle::{call, error_code, error_message, router, ACCOUNT, REGION};

/// `AcmeExternalAccountBindingArn`'s modelled maximum length
/// (`smithy_query(query="operation", operation="DeleteAcmeExternalAccountBinding")`:
/// `len 1..200`).
const BINDING_ARN_MAX: usize = 200;

/// `AcmeExternalAccountBindingArn`'s `@pattern`, unanchored, as a clause reports it.
const BINDING_ARN_PATTERN: &str = "arn:aws[a-z-]*:acm:[a-z0-9-]+:[0-9]{12}:acme-endpoint/\
                                   [a-zA-Z0-9-]+/acme-external-account-binding/[a-zA-Z0-9-]+";

/// `Arn`'s `@pattern`, unanchored, as a clause reports it
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#Arn")`).
const ARN_PATTERN: &str = r"arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*";

/// `AcmeEndpointArn`'s `@pattern`, unanchored, as a clause reports it.
const ENDPOINT_ARN_PATTERN: &str =
    "arn:aws[a-z-]*:acm:[a-z0-9-]+:[0-9]{12}:acme-endpoint/[a-zA-Z0-9-]+";

/// The modelled `@length` maximum of each blob member of `ImportCertificate`.
const CERTIFICATE_MAX: usize = 32768;
const PRIVATE_KEY_MAX: usize = 8192;
const CERTIFICATE_CHAIN_MAX: usize = 2097152;

/// The `@length` minimum every one of those blob members declares.
const BLOB_MIN: usize = 1;

/// The requirement a `@length` maximum violation states.
fn max_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement a `@length` minimum violation states.
fn min_length(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a `@pattern` violation states.
fn pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The AWS envelope over `clauses`.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// A pattern-valid `AcmeExternalAccountBindingArn` of exactly `length` characters, built
/// by padding the binding id — so the only constraint it breaks is the `@length` maximum.
fn binding_arn_of_length(length: usize) -> String {
    let prefix =
        format!("arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/endpoint-1/acme-external-account-binding/");
    let padding = length.saturating_sub(prefix.len());
    format!("{prefix}{}", "b".repeat(padding))
}

/// How the word ACM's ACME operations carry in their names reads: an operation of that surface
/// is refused by the layer whose clause QUOTES the value, and no certificate or tag operation
/// carries it.
const ACME: &str = "Acme";

/// The subject a clause of `operation` about `path` opens with, over the value `submitted` the
/// request carried there: read off the operation so the rows below assert the RULE rather than a
/// per-row expectation.
fn subject(operation: &str, path: &str, submitted: &str) -> String {
    if operation.contains(ACME) {
        format!("Value '{submitted}' at '{path}'")
    } else {
        format!("Value of the input at '{path}'")
    }
}

/// One scalar row: what it exercises, the operation, the body, the member path, the value the
/// request carries there and the requirements the clauses state in order.
struct Quoted<'a> {
    what: &'a str,
    operation: &'a str,
    body: Value,
    path: &'a str,
    submitted: String,
    requirements: Vec<String>,
}

/// The rows the clause-subject half of the rule is asserted over.
fn quoted_rows() -> Vec<Quoted<'static>> {
    let over_limit = binding_arn_of_length(BINDING_ARN_MAX + 1);
    let malformed = format!("arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/endpoint-1/binding/b-1");
    let endpoint_arn = format!("arn:aws:acm:{REGION}:{ACCOUNT}:endpoint/x");

    vec![
        // The recorded position: an identifier one character past its maximum, and
        // pattern-valid, so the length bound is the only requirement.
        Quoted {
            what: "a binding ARN one character past its maximum length",
            operation: "DeleteAcmeExternalAccountBinding",
            body: json!({ "AcmeExternalAccountBindingArn": over_limit.clone() }),
            path: "acmeExternalAccountBindingArn",
            submitted: over_limit,
            requirements: vec![max_length(BINDING_ARN_MAX)],
        },
        // The other recorded position: an identifier outside the shape's pattern.
        Quoted {
            what: "a malformed binding ARN",
            operation: "DeleteAcmeExternalAccountBinding",
            body: json!({ "AcmeExternalAccountBindingArn": malformed.clone() }),
            path: "acmeExternalAccountBindingArn",
            submitted: malformed.clone(),
            requirements: vec![pattern(BINDING_ARN_PATTERN)],
        },
        // The EMPTY identifier, which breaks both of the shape's constraints: every clause
        // of a many-clause envelope names the position and states the same value, which here
        // renders as the empty quotes.
        Quoted {
            what: "an empty binding ARN, under its minimum length and outside its pattern",
            operation: "DeleteAcmeExternalAccountBinding",
            body: json!({ "AcmeExternalAccountBindingArn": "" }),
            path: "acmeExternalAccountBindingArn",
            submitted: String::new(),
            requirements: vec![min_length(1), pattern(BINDING_ARN_PATTERN)],
        },
        // The same member on another operation of the same surface.
        Quoted {
            what: "the same malformed binding ARN on the read operation",
            operation: "DescribeAcmeExternalAccountBinding",
            body: json!({ "AcmeExternalAccountBindingArn": malformed.clone() }),
            path: "acmeExternalAccountBindingArn",
            submitted: malformed,
            requirements: vec![pattern(BINDING_ARN_PATTERN)],
        },
        // A second ARN shape, on a certificate operation — the OTHER layer, which states the
        // position alone.
        Quoted {
            what: "a malformed certificateArn",
            operation: "DeleteCertificate",
            body: json!({ "CertificateArn": "arn:aws:acm:not-an-arn" }),
            path: "certificateArn",
            submitted: "arn:aws:acm:not-an-arn".to_string(),
            requirements: vec![pattern(ARN_PATTERN)],
        },
        // A third ARN shape, on an ACME operation.
        Quoted {
            what: "a malformed acmeEndpointArn on the delete",
            operation: "DeleteAcmeEndpoint",
            body: json!({ "AcmeEndpointArn": endpoint_arn.clone() }),
            path: "acmeEndpointArn",
            submitted: endpoint_arn,
            requirements: vec![pattern(ENDPOINT_ARN_PATTERN)],
        },
    ]
}

/// One blob row: what it exercises, the member path, the body to send and the requirement
/// the clause states.
struct Blob<'a> {
    what: &'a str,
    path: &'a str,
    body: Value,
    requirement: String,
}

/// A base64 blob of `bytes` bytes.
fn blob_of(bytes: usize) -> Value {
    json!(aws_smithy_types::base64::encode("x".repeat(bytes).as_bytes()))
}

/// The rows the valueless half of the rule is asserted over: every blob member of
/// `ImportCertificate`, past its maximum and under its minimum.
fn blob_rows() -> Vec<Blob<'static>> {
    let certificate = blob_of(16);
    let key = blob_of(16);
    vec![
        Blob {
            what: "the non-sensitive certificate blob past its maximum",
            path: "certificate",
            body: json!({
                "Certificate": blob_of(CERTIFICATE_MAX + 1),
                "PrivateKey": key.clone(),
            }),
            requirement: max_length(CERTIFICATE_MAX),
        },
        Blob {
            what: "the non-sensitive chain blob past its maximum",
            path: "certificateChain",
            body: json!({
                "Certificate": certificate.clone(),
                "PrivateKey": key.clone(),
                "CertificateChain": blob_of(CERTIFICATE_CHAIN_MAX + 1),
            }),
            requirement: max_length(CERTIFICATE_CHAIN_MAX),
        },
        Blob {
            what: "the @sensitive private-key blob past its maximum",
            path: "privateKey",
            body: json!({
                "Certificate": certificate.clone(),
                "PrivateKey": blob_of(PRIVATE_KEY_MAX + 1),
            }),
            requirement: max_length(PRIVATE_KEY_MAX),
        },
        // An EMPTY blob, under the member's minimum: the walk's rendering of it states a
        // count no longer than the rendering itself, so what says there is no text to
        // quote is the member being a blob at all.
        Blob {
            what: "an empty certificate blob, under its minimum",
            path: "certificate",
            body: json!({ "Certificate": "", "PrivateKey": key.clone() }),
            requirement: min_length(BLOB_MIN),
        },
        Blob {
            what: "an empty private-key blob, under its minimum",
            path: "privateKey",
            body: json!({ "Certificate": certificate.clone(), "PrivateKey": "" }),
            requirement: min_length(BLOB_MIN),
        },
        Blob {
            what: "an empty chain blob, under its minimum",
            path: "certificateChain",
            body: json!({
                "Certificate": certificate,
                "PrivateKey": key,
                "CertificateChain": "",
            }),
            requirement: min_length(BLOB_MIN),
        },
    ]
}

/// RULE (clause-subject half): a clause about a scalar member names the position that
/// failed and states the value that arrived there as the layer serving that operation words
/// it, for every row of the table.
#[tokio::test]
async fn a_scalar_clause_states_the_position_and_its_layers_value_form() {
    let router = router();

    for row in quoted_rows() {
        let Quoted {
            what,
            operation,
            body,
            path,
            submitted,
            requirements,
        } = row;
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?} ({operation}): expected 400 ValidationException, got {status} \
             {response}"
        );
        let clauses: Vec<String> = requirements
            .iter()
            .map(|requirement| {
                format!(
                    "{} failed to satisfy constraint: {requirement}",
                    subject(operation, path, &submitted)
                )
            })
            .collect();
        let stated = error_message(&response);
        assert_eq!(
            stated,
            envelope(&clauses),
            "case {what:?} ({operation}): expected the clause envelope its layer states, got \
             {stated:?}"
        );
    }

    // And the maximum ITSELF is admitted by the length gate: an identifier of exactly the
    // modelled maximum, pattern-valid, is not refused for its length — so the clauses above
    // are the bound's doing rather than the member's.
    let at_limit = binding_arn_of_length(BINDING_ARN_MAX);
    let (status, response) = call(
        &router,
        "DeleteAcmeExternalAccountBinding",
        &json!({ "AcmeExternalAccountBindingArn": at_limit }),
    )
    .await;
    let stated = if status == 200 {
        String::new()
    } else {
        error_message(&response)
    };
    assert!(
        !stated.contains(&max_length(BINDING_ARN_MAX)),
        "case an identifier at exactly its maximum: the length gate must admit the bound \
         itself, got {status} {response}"
    );
}

/// RULE (valueless half): a clause about a BLOB member names the position with nothing
/// standing in for the value — the same form for the `@sensitive` blob and the two that
/// are not, and never the walk's own byte count.
#[tokio::test]
async fn a_blob_clause_states_no_value_at_all() {
    let router = router();

    for row in blob_rows() {
        let Blob {
            what,
            path,
            body,
            requirement,
        } = row;
        let (status, response) = call(&router, "ImportCertificate", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: expected 400 ValidationException, got {status} {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated,
            format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 {requirement}"
            ),
            "case {what:?}: expected the valueless blob clause, got {stated:?}"
        );
        assert!(
            !stated.contains(" bytes"),
            "case {what:?}: a clause must not state the walk's own byte count, got {stated:?}"
        );
    }
}

/// RULE (the other half): each blob member's maximum is itself ADMITTED by the length
/// gate, so the clauses above are the modelled bound's doing rather than a member this
/// emulator will not take — a body at the bound is judged on its MATERIAL instead, and a
/// well-formed import of the same operation is still served.
#[tokio::test]
async fn a_blob_at_its_maximum_is_past_the_length_gate() {
    let router = router();
    let generated = generate(&Blueprint::default());

    // (what it exercises, the body, the member whose length clause must NOT be stated)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a certificate body exactly at its maximum",
            json!({
                "Certificate": blob_of(CERTIFICATE_MAX),
                "PrivateKey": blob(&generated.private_key),
            }),
            "certificate",
        ),
        (
            "a private key exactly at its maximum",
            json!({
                "Certificate": blob(&generated.certificate),
                "PrivateKey": blob_of(PRIVATE_KEY_MAX),
            }),
            "privateKey",
        ),
    ];

    for (what, body, member) in rows {
        let (status, response) = call(&router, "ImportCertificate", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: a body at the bound is still unreadable MATERIAL, got {status} \
             {response}"
        );
        let stated = error_message(&response);
        assert!(
            !stated.contains(&format!("at '{member}'")),
            "case {what:?}: the modelled length gate must admit the bound itself, got \
             {stated:?}"
        );
    }

    // And the operation serves a well-formed import, so none of the above is a member the
    // emulator turns away.
    let (status, response) = call(
        &router,
        "ImportCertificate",
        &json!({
            "Certificate": blob(&generated.certificate),
            "PrivateKey": blob(&generated.private_key),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a well-formed import: expected 200, got {status} {response}"
    );
}
