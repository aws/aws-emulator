// SPDX-License-Identifier: CC0-1.0

//! What the layer that READS an `rpcv2Cbor` request answers a member whose CBOR item the
//! modelled type of that member is never read from.
//!
//! The rule under test: CBOR TYPES its items, so a text string standing where a blob is modelled
//! is not a value written badly — it is an item that member is never read from, so the request
//! never becomes the operation's input and no bound declared on it is reached. The PROTOCOL
//! refuses such a request: HTTP 400 under the serialization class of the framework in front of
//! the service, with a body carrying that class and no other member — no modelled payload, and
//! none of the decoder's own diagnostic about which item at which offset could not be read. A
//! member whose item the modelled type IS read from reaches the operation, which answers it from
//! this service's own state.
//!
//! Every request here is built with a CBOR library of the suite's own, so the items the service
//! is fed are written by something other than the codec it answers with.

use ciborium::value::Value as Item;
use serde_json::Value;
use service_com_amazonaws_acmpca_acmprivateca::state::CA_NOT_FOUND_MESSAGE;

use crate::private_ca_lifecycle::{Emulator, AUTHORIZATION, REGION, SERVICE_SHAPE};

/// The class the reading layer refuses a request under: the framework's own, which this model
/// declares no shape for.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The member a CBOR error envelope names its class in.
///
/// `pub(crate)` with the three helpers below so the suite that pins the ORDER these layers answer
/// in ([`super::zz_probe`]) drives this same wire rather than growing a second copy of it.
pub(crate) const TYPE_MEMBER: &str = "__type";

/// The media type this route's documents travel under, and the header naming the protocol.
const CBOR_MEDIA_TYPE: &str = "application/cbor";
const SMITHY_PROTOCOL_HEADER: &str = "smithy-protocol";
const RPC_V2_CBOR: &str = "rpc-v2-cbor";

/// A certificate-authority ARN of the right form naming no authority this service holds.
fn absent_ca_arn() -> String {
    format!(
        "arn:aws:acm-pca:{REGION}:000000000000:certificate-authority/\
         7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60"
    )
}

/// The PEM body the rows below send as the certification request, as the bytes it is.
const CSR_PEM: &[u8] = b"-----BEGIN CERTIFICATE REQUEST-----\nMIIB\n\
                         -----END CERTIFICATE REQUEST-----\n";

/// One CBOR map of the entries given, as the request body.
pub(crate) fn document(entries: Vec<(&str, Item)>) -> Vec<u8> {
    let map = Item::Map(
        entries
            .into_iter()
            .map(|(member, value)| (Item::Text(member.to_string()), value))
            .collect(),
    );
    let mut encoded = Vec::new();
    ciborium::ser::into_writer(&map, &mut encoded).expect("the request body encodes as CBOR");
    encoded
}

/// The whole HTTP answer this service gives `operation` for the CBOR document `body`, on the
/// route that protocol addresses a call with.
pub(crate) async fn answered(
    emulator: &Emulator,
    operation: &str,
    body: Vec<u8>,
) -> http::Response<bytes::Bytes> {
    let host = format!("acm-pca.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://{host}/service/{SERVICE_SHAPE}/operation/{operation}"
        ))
        .header("host", &host)
        .header("authorization", AUTHORIZATION)
        .header("content-type", CBOR_MEDIA_TYPE)
        .header("accept", CBOR_MEDIA_TYPE)
        .header(SMITHY_PROTOCOL_HEADER, RPC_V2_CBOR)
        .body(bytes::Bytes::from(body))
        .expect("the request builds");
    emulator.router().dispatch(request).await
}

/// The members of a CBOR error body, as `(member, value)` text pairs.
pub(crate) fn error_members(body: &[u8], case: &str) -> Vec<(String, String)> {
    let item: Item = ciborium::de::from_reader(body)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a CBOR document: {error}"));
    let Item::Map(entries) = item else {
        panic!("case {case:?}: expected a CBOR map, got {item:?}");
    };
    entries
        .iter()
        .map(|(member, value)| {
            let Item::Text(member) = member else {
                panic!("case {case:?}: a member name is text, got {member:?}");
            };
            let value = match value {
                Item::Text(text) => text.clone(),
                other => format!("{other:?}"),
            };
            (member.clone(), value)
        })
        .collect()
}

/// A header of an answer, as the text it carries.
fn header(response: &http::Response<bytes::Bytes>, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .map(|value| value.to_str().expect("a header of ASCII").to_string())
}

/// A member whose CBOR item the modelled type of that member is never read from is refused by
/// the reading layer: 400, the serialization class, and a body carrying that class alone.
///
/// The rows differ along what the rule generalises over: which modelled type the member has (a
/// blob, a string, an enumerated string, a structure), which major type the item sent is (a text
/// string, a byte string, a number, an array), and which operation carries it.
#[tokio::test]
async fn an_item_a_modelled_member_does_not_read_is_refused_by_the_reading_layer() {
    let emulator = Emulator::new();

    // (case, the operation, the body)
    let rows: Vec<(&str, &str, Vec<u8>)> = vec![
        (
            "a blob member sent as a text string",
            "IssueCertificate",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(absent_ca_arn())),
                ("SigningAlgorithm", Item::Text("SHA256WITHRSA".to_string())),
                (
                    "Validity",
                    Item::Map(vec![
                        (Item::Text("Value".to_string()), Item::Integer(30.into())),
                        (Item::Text("Type".to_string()), Item::Text("DAYS".to_string())),
                    ]),
                ),
                (
                    "Csr",
                    Item::Text(String::from_utf8_lossy(CSR_PEM).into_owned()),
                ),
            ]),
        ),
        (
            "an enumerated string member sent as a number",
            "IssueCertificate",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(absent_ca_arn())),
                ("SigningAlgorithm", Item::Integer(256.into())),
                ("Csr", Item::Bytes(CSR_PEM.to_vec())),
            ]),
        ),
        (
            "a structure member sent as an array",
            "IssueCertificate",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(absent_ca_arn())),
                ("SigningAlgorithm", Item::Text("SHA256WITHRSA".to_string())),
                ("Validity", Item::Array(vec![Item::Integer(30.into())])),
                ("Csr", Item::Bytes(CSR_PEM.to_vec())),
            ]),
        ),
        (
            "a string member sent as a byte string",
            "DescribeCertificateAuthority",
            document(vec![(
                "CertificateAuthorityArn",
                Item::Bytes(absent_ca_arn().into_bytes()),
            )]),
        ),
        (
            "a string member sent as a flag",
            "GetCertificateAuthorityCsr",
            document(vec![("CertificateAuthorityArn", Item::Bool(true))]),
        ),
    ];

    for (case, operation, body) in &rows {
        let response = answered(&emulator, operation, body.clone()).await;
        assert_eq!(
            response.status().as_u16(),
            400,
            "case {case:?}: expected the reading layer's status, got {}",
            response.status()
        );
        let members = error_members(response.body(), case);
        assert_eq!(
            members,
            vec![(
                TYPE_MEMBER.to_string(),
                SERIALIZATION_EXCEPTION.to_string()
            )],
            "case {case:?}: expected the class alone, got {members:?}"
        );
        assert_eq!(
            header(&response, "content-type").as_deref(),
            Some(CBOR_MEDIA_TYPE),
            "case {case:?}: expected the media type of this route's documents"
        );
        assert_eq!(
            header(&response, SMITHY_PROTOCOL_HEADER).as_deref(),
            Some(RPC_V2_CBOR),
            "case {case:?}: expected the refusal to name the protocol it is in"
        );
    }
}

/// A member whose item the modelled type IS read from reaches the operation, which answers it
/// from this service's own state — the boundary the refusal above is drawn at.
///
/// The rows differ along the same dimension, with every item of a major type its member is read
/// from: the identical certification request bytes sent as a byte string, and a read addressed
/// by a text ARN.
#[tokio::test]
async fn an_item_the_modelled_member_reads_reaches_the_operation() {
    let emulator = Emulator::new();

    // (case, the operation, the body, the class the operation answers)
    let rows: Vec<(&str, &str, Vec<u8>, &str)> = vec![
        (
            "a blob member sent as a byte string",
            "IssueCertificate",
            document(vec![
                ("CertificateAuthorityArn", Item::Text(absent_ca_arn())),
                ("SigningAlgorithm", Item::Text("SHA256WITHRSA".to_string())),
                (
                    "Validity",
                    Item::Map(vec![
                        (Item::Text("Value".to_string()), Item::Integer(30.into())),
                        (Item::Text("Type".to_string()), Item::Text("DAYS".to_string())),
                    ]),
                ),
                ("Csr", Item::Bytes(CSR_PEM.to_vec())),
            ]),
            "ResourceNotFoundException",
        ),
        (
            "a string member sent as text",
            "DescribeCertificateAuthority",
            document(vec![(
                "CertificateAuthorityArn",
                Item::Text(absent_ca_arn()),
            )]),
            "ResourceNotFoundException",
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let response = answered(&emulator, operation, body.clone()).await;
        assert_eq!(
            response.status().as_u16(),
            400,
            "case {case:?}: expected the operation's own refusal, got {}",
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
            "case {case:?}: expected the operation to answer {expected}, got {members:?}"
        );
        let message = members
            .iter()
            .find(|(member, _)| member == "message" || member == "Message")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        assert_eq!(
            message, CA_NOT_FOUND_MESSAGE,
            "case {case:?}: expected this service's sentence for a CA it does not hold, got \
             {members:?}"
        );
    }
}

/// Nothing the reading layer refused reached the store: a refused request performs nothing.
#[tokio::test]
async fn a_request_the_reading_layer_refuses_performs_nothing() {
    let emulator = Emulator::new();
    let case = "a create whose subject is sent as text";

    // `CertificateAuthorityConfiguration` is a structure; an array is no item it is read from.
    let body = document(vec![
        (
            "CertificateAuthorityConfiguration",
            Item::Array(vec![Item::Text("RSA_2048".to_string())]),
        ),
        ("CertificateAuthorityType", Item::Text("ROOT".to_string())),
    ]);
    let response = answered(&emulator, "CreateCertificateAuthority", body).await;
    assert_eq!(
        response.status().as_u16(),
        400,
        "case {case:?}: expected the reading layer's status, got {}",
        response.status()
    );

    let listed = emulator
        .ok(case, "ListCertificateAuthorities", &serde_json::json!({}))
        .await;
    assert_eq!(
        listed.get("CertificateAuthorities").and_then(Value::as_array),
        Some(&Vec::new()),
        "case {case:?}: expected no CA to have been created, got {listed:?}"
    );

    // The one engine behind this emulator is reachable and empty, which is what "performed
    // nothing" means for a request that never reached an operation.
    let state = emulator.state();
    assert!(
        state.lock().certificate_authorities.is_empty(),
        "case {case:?}: expected the store to hold no certificate authority"
    );
}
