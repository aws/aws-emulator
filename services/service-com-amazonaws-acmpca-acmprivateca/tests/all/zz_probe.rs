// SPDX-License-Identifier: CC0-1.0

//! A probe of the ORDER this front door's layers answer one request in, driven over the wire.
//!
//! The rule under test: a request is READ into the operation's input, then its values are
//! WEIGHED against the rules the model declares, then the operation answers it from state — and
//! each layer only sees a request the one before it passed. So a request that breaks the rules of
//! two layers at once is answered by the FIRST of them, whatever the later one would have said:
//! a body carrying an item no modelled member reads is the reading layer's
//! (`service::cbor_protocol_refusal`), whatever else is wrong with it; a value that was read and
//! then broke a declared rule is the request-validation stage's; and a request both layers passed
//! reaches the handler, which answers it from what this service holds.
//!
//! Which layer answered is what a client branches on, so the precedence is stated here rather
//! than left to where a hook happens to sit.

use ciborium::value::Value as Item;
use serde_json::Value;

use crate::cbor_blob_member_types::{answered, document, error_members, TYPE_MEMBER};
use crate::private_ca_lifecycle::Emulator;

/// A certificate-authority ARN of the right form naming no authority this service holds — what
/// the handler, and only the handler, refuses.
const ABSENT_CA_ARN: &str = "arn:aws:acm-pca:eu-west-1:000000000000:certificate-authority/\
                             7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60";

/// The certification request the rows send, as the bytes it is.
const CSR_PEM: &[u8] = b"-----BEGIN CERTIFICATE REQUEST-----\nMIIB\n\
                         -----END CERTIFICATE REQUEST-----\n";

/// A request that breaks the rules of two layers at once is answered by the first of them.
///
/// The rows differ along which layers a request breaks: the handler's alone, the weighing
/// layer's and the handler's, the reading layer's and the handler's, and all three — with the
/// class each is answered under read off the wire.
#[tokio::test]
async fn the_first_layer_a_request_breaks_is_the_one_that_answers_it() {
    let emulator = Emulator::new();

    // The certification request as the item its blob member is read from, and as one it is not.
    let readable = || Item::Bytes(CSR_PEM.to_vec());
    let unreadable = || Item::Text(String::from_utf8_lossy(CSR_PEM).into_owned());
    // The signing algorithm as a value the enumerated member admits, and as one it does not.
    let declared = || Item::Text("SHA256WITHRSA".to_string());
    let outside = || Item::Text("SHA256WITHNOTHING".to_string());

    // The validity window every row carries, which the shape requires of them all.
    let validity = || {
        Item::Map(vec![
            (Item::Text("Value".to_string()), Item::Integer(30.into())),
            (Item::Text("Type".to_string()), Item::Text("DAYS".to_string())),
        ])
    };

    // (case, the body, the class the answer names)
    let rows: Vec<(&str, Vec<u8>, &str)> = vec![
        (
            "a request only the handler refuses",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(ABSENT_CA_ARN.to_string())),
                ("SigningAlgorithm", declared()),
                ("Validity", validity()),
                ("Csr", readable()),
            ]),
            "ResourceNotFoundException",
        ),
        (
            "a value outside a declared rule, beside a CA that is not there",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(ABSENT_CA_ARN.to_string())),
                ("SigningAlgorithm", outside()),
                ("Validity", validity()),
                ("Csr", readable()),
            ]),
            "ValidationException",
        ),
        (
            "an item no modelled member reads, beside a CA that is not there",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(ABSENT_CA_ARN.to_string())),
                ("SigningAlgorithm", declared()),
                ("Validity", validity()),
                ("Csr", unreadable()),
            ]),
            "SerializationException",
        ),
        (
            "a request every layer would refuse",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(ABSENT_CA_ARN.to_string())),
                ("SigningAlgorithm", outside()),
                ("Validity", validity()),
                ("Csr", unreadable()),
            ]),
            "SerializationException",
        ),
    ];

    for (case, body, expected) in &rows {
        let response = answered(&emulator, "IssueCertificate", body.clone()).await;
        assert_eq!(
            response.status().as_u16(),
            400,
            "case {case:?}: expected the request to be refused, got {}",
            response.status()
        );
        let members = error_members(response.body(), case);
        let named = members
            .iter()
            .find(|(member, _)| member == TYPE_MEMBER)
            .map(|(_, value)| value.rsplit('#').next().unwrap_or_default().to_string())
            .unwrap_or_default();
        assert_eq!(
            &named, expected,
            "case {case:?}: expected the first layer the request breaks to answer {expected}, \
             got {members:?}"
        );
    }

    // And nothing any of those rows asked for was performed: every one named a CA this service
    // does not hold, and no row created one.
    let listed = emulator
        .ok("the store", "ListCertificateAuthorities", &serde_json::json!({}))
        .await;
    assert_eq!(
        listed.get("CertificateAuthorities").and_then(Value::as_array),
        Some(&Vec::new()),
        "expected no CA to have been created, got {listed:?}"
    );
}
