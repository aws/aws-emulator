// SPDX-License-Identifier: CC0-1.0

//! What the BODY of a response carries on the wire for a text member whose value holds a
//! carriage return, end to end over the awsQuery wire.
//!
//! RULE: the text of a response member reaches the client as the handler wrote it, so a
//! value carrying a carriage return is carried as the character reference `&#xD;` rather
//! than as a literal one. XML 1.0 §2.11 ("End-of-Line Handling") requires a parser to hand
//! the application a single `#xA` wherever the document carried `#xD#xA` or a lone `#xD`, so
//! a literal carriage return in element text reaches NO conforming reader: the value a
//! caller stored and the value it reads back would differ in bytes it never asked to have
//! changed. The reference is a character rather than a line ending, so it survives that
//! fold.
//!
//! The member this is read through is the one whose values carry the line endings a caller
//! did not choose: `SigningCertificate$CertificateBody` and
//! `ServerCertificateMetadata`'s body — "the contents of the signing certificate", a PEM
//! whose framing RFC 7468 §2 allows either `CRLF` or `LF` for. The rows therefore differ
//! along what the rule generalises over: the line ending the uploaded body uses (LF, CRLF, a
//! body whose last line ends in CRLF, a lone CR between the PEM's lines), which member of
//! which operation reports it, and whether the read is the write's own answer or a later
//! one.
//!
//! Every response is read TWICE: once as a conforming XML parser reads it (`roxmltree`,
//! something other than the code under test), which is what a client sees, and once as raw
//! bytes, which is what shows the carriage return is spelled as a reference rather than
//! surviving by accident.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and the certificate fixtures are
//! `tests/all/signing_certificates.rs`'s.

use crate::role_lifecycle::{borrowed, param};
use crate::signing_certificates::certificate_pem;
use crate::user_lifecycle::{call, router};

/// The character reference a carriage return has to be carried as.
const CARRIAGE_RETURN_REFERENCE: &str = "&#xD;";

/// One row: how the uploaded PEM's lines are separated.
struct LineEnding {
    /// What the row is called in a failure.
    case: &'static str,
    /// The separator every line break of the body is rewritten to.
    separator: &'static str,
    /// Text appended after the PEM's last line, so a row can end the body in a line break.
    trailer: &'static str,
}

/// The rows: the two endings RFC 7468 §2 admits for a PEM's lines (`CRLF` and `LF`), a body
/// whose last line is itself terminated, and a lone `CR`, which the member's own pattern
/// admits (`certificateBodyType`, `^[\u0009\u000A\u000D\u0020-\u00FF]+$`) and which the
/// end-of-line fold eats just as thoroughly.
const LINE_ENDINGS: &[LineEnding] = &[
    LineEnding {
        case: "LF line endings",
        separator: "\n",
        trailer: "",
    },
    LineEnding {
        case: "CRLF line endings",
        separator: "\r\n",
        trailer: "",
    },
    LineEnding {
        case: "CRLF line endings and a terminated last line",
        separator: "\r\n",
        trailer: "\r\n",
    },
    LineEnding {
        case: "a lone carriage return between the lines",
        separator: "\r",
        trailer: "",
    },
];

impl LineEnding {
    /// This row's body: `pem` with every line break rewritten to the row's separator.
    fn body(&self, pem: &str) -> String {
        let rewritten = pem
            .lines()
            .collect::<Vec<&str>>()
            .join(self.separator);
        format!("{rewritten}{}", self.trailer)
    }
}

/// The text of the single `<tag>` element, as a CONFORMING XML parser hands it to a client:
/// references resolved and end-of-line handling applied, by a parser other than the code
/// under test.
fn parsed_element(body: &str, tag: &str) -> String {
    let document = roxmltree::Document::parse(body).expect("a well-formed XML response");
    let node = document
        .descendants()
        .find(|node| node.has_tag_name(tag))
        .unwrap_or_else(|| panic!("no <{tag}> element in {body}"));
    node.text().unwrap_or_default().to_string()
}

/// The raw text between `<tag>` and `</tag>`, exactly as the response carries it.
fn raw_element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("no <{tag}> element in {body}"))
        + open.len();
    let end = body[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("<{tag}> is never closed in {body}"));
    body[start..start + end].to_string()
}

/// Assert the `<tag>` element of `response` carries `uploaded` as a client reads it, and
/// carries every carriage return of it as a reference rather than as a literal one.
fn assert_text_survives_the_wire(case: &str, response: &str, tag: &str, uploaded: &str) {
    let read = parsed_element(response, tag);
    assert_eq!(
        read, uploaded,
        "case {case:?}: expected <{tag}> to read back byte for byte as it was submitted, got \
         {read:?}"
    );
    let raw = raw_element(response, tag);
    assert!(
        !raw.contains('\r'),
        "case {case:?}: a literal carriage return in <{tag}> is folded to a line feed by any \
         conforming parser, so it must be carried as {CARRIAGE_RETURN_REFERENCE:?}, got {raw:?}"
    );
    if uploaded.contains('\r') {
        assert!(
            raw.contains(CARRIAGE_RETURN_REFERENCE),
            "case {case:?}: expected <{tag}> to carry {CARRIAGE_RETURN_REFERENCE:?}, got {raw:?}"
        );
    }
}

/// RULE: `UploadSigningCertificate` answers with the body it was given and
/// `ListSigningCertificates` reports that same body, whichever line endings it used.
#[tokio::test]
async fn a_signing_certificate_body_reads_back_with_the_line_endings_it_was_uploaded_with() {
    for (ordinal, ending) in LINE_ENDINGS.iter().enumerate() {
        // One account per row, so the listing reports this row's certificate alone.
        let router = router();
        let user = "wire-reader";
        let (status, body) = call(&router, "CreateUser", &[("UserName", user)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateUser must succeed, got {status}: {body}",
            ending.case
        );

        let pem = certificate_pem(
            &rcgen::PKCS_ECDSA_P256_SHA256,
            (2020, 2030),
            &format!("signing-{ordinal}.example.com"),
        );
        let uploaded = ending.body(&pem);
        let params = vec![
            param("UserName", user),
            param("CertificateBody", &uploaded),
        ];
        let (status, response) =
            call(&router, "UploadSigningCertificate", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from UploadSigningCertificate, got {status}: {response}",
            ending.case
        );
        assert_text_survives_the_wire(ending.case, &response, "CertificateBody", &uploaded);

        let (status, listed) =
            call(&router, "ListSigningCertificates", &[("UserName", user)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from ListSigningCertificates, got {status}: {listed}",
            ending.case
        );
        assert_text_survives_the_wire(ending.case, &listed, "CertificateBody", &uploaded);
    }
}

/// RULE, continued: the rule belongs to the WIRE rather than to one operation, so the body a
/// server certificate was uploaded with reads back the same way through `GetServerCertificate`.
#[tokio::test]
async fn a_server_certificate_body_reads_back_with_the_line_endings_it_was_uploaded_with() {
    for (ordinal, ending) in LINE_ENDINGS.iter().enumerate() {
        let router = router();
        let leaf = crate::server_certificates::material(
            &rcgen::PKCS_ECDSA_P256_SHA256,
            (2020, 2030),
            &format!("server-{ordinal}.example.com"),
        );
        let uploaded = ending.body(&leaf.certificate);
        let name = format!("wire-certificate-{ordinal}");
        let params = vec![
            param("ServerCertificateName", &name),
            param("CertificateBody", &uploaded),
            param("PrivateKey", &leaf.private_key),
        ];
        let (status, response) =
            call(&router, "UploadServerCertificate", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from UploadServerCertificate, got {status}: {response}",
            ending.case
        );

        let (status, read) = call(
            &router,
            "GetServerCertificate",
            &[("ServerCertificateName", name.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from GetServerCertificate, got {status}: {read}",
            ending.case
        );
        assert_text_survives_the_wire(ending.case, &read, "CertificateBody", &uploaded);
    }
}
