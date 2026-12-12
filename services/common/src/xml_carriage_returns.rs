// SPDX-License-Identifier: CC0-1.0

//! A CARRIAGE RETURN inside an XML response's element text, carried as the character
//! reference that survives the parse.
//!
//! # The gap this closes
//!
//! XML 1.0 §2.11 ("End-of-Line Handling") requires a parser to hand the application a
//! single `#xA` wherever the document carried `#xD#xA` or a lone `#xD`, so a literal
//! carriage return written into element text NEVER reaches the client: every conforming
//! reader — an SDK, a browser, `xml.etree`, `roxmltree` — reports the text with the
//! carriage return folded away. A value a caller submitted with CRLF line endings (a PEM
//! certificate body, a key, a document) therefore reads back with LF alone, so what the
//! caller stored and what it reads differ in bytes it never asked to have changed.
//!
//! The spec's own remedy is the character reference: `&#xD;` is not line-end handling, it
//! is a character, so it survives the fold. The framework's XML writer hands element text
//! to `quick-xml`, which escapes the five predefined entities and leaves a carriage return
//! literal (`vendor/smithy-schema-server/src/xml.rs`'s `write_text_element`), while the
//! same file's `xml_escape` — the escaper the error envelopes use — already writes the
//! reference. The structural fix belongs in that writer, which a service crate cannot edit
//! (`vendor/` is read-only), so this module closes it on the SERVICE side, over the
//! serialized response: every literal carriage return in the document becomes the
//! reference that decodes back to it ([`with_carriage_return_references`]), and nothing
//! else about the response changes.
//!
//! # How a service serves its operations through it
//!
//! As it serves them through any other wrapper of this crate — from the routing table
//! where its operations are constructed:
//!
//! ```ignore
//! table.serve_behind(
//!     crate::ops::upload_signing_certificate::UploadSigningCertificate::new(engine),
//!     CallKind::Mutating,
//!     |operation, _| XmlCarriageReturns::new(operation),
//! );
//! ```
//!
//! A service that renders its own protocol envelope, or one that reaches the whole
//! response at another seam, applies the rule to that response directly with
//! [`with_carriage_return_references`].

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The character reference a carriage return is written as, which XML 1.0 §2.11's
/// end-of-line handling does not touch.
const CARRIAGE_RETURN_REFERENCE: &str = "&#xD;";

/// `body` with every literal carriage return written as [`CARRIAGE_RETURN_REFERENCE`], or
/// `None` when it carries none and so needs nothing.
///
/// Markup this emulator's XML writers emit carries no carriage return of its own — no
/// pretty-printing, no comment, no CDATA section — so every one in the document came from a
/// value, which is exactly what has to survive the parse. The reference is legal in element
/// text and in an attribute value alike, so the rewrite is of the document rather than of
/// one element, and it leaves every other byte where it was.
///
/// Idempotent: the result carries no literal carriage return, so reading it again answers
/// `None` and two layers of one service cannot disagree about the rule.
#[must_use]
pub fn text_with_carriage_return_references(body: &str) -> Option<String> {
    if !body.contains('\r') {
        return None;
    }
    Some(body.replace('\r', CARRIAGE_RETURN_REFERENCE))
}

/// `resp` with every carriage return its body carries written as the reference that decodes
/// back to it ([`text_with_carriage_return_references`]).
///
/// Status, headers and every other byte of the body are left exactly as the renderer wrote
/// them; a response whose body carries no carriage return, is not in memory, or is not UTF-8
/// is returned untouched.
#[must_use]
pub fn with_carriage_return_references(mut resp: RtResponse) -> RtResponse {
    let rewritten = {
        // An XML response is built in memory by its renderer, so the bytes are readable
        // here; a streamed body is not one and is left alone.
        let Some(bytes) = resp.body().bytes() else {
            return resp;
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return resp;
        };
        text_with_carriage_return_references(text)
    };
    if let Some(rewritten) = rewritten {
        // Only a renderer that advertised a length needs it corrected; the framework's
        // Query renderer sets `content-type` alone and leaves framing to the transport. A
        // value the HTTP layer will not carry is removed rather than left describing the
        // body before the rewrite.
        if resp.headers().get("content-length").is_some() {
            let length = rewritten.len().to_string();
            if resp
                .headers_mut()
                .try_insert("content-length", length)
                .is_err()
            {
                resp.headers_mut().remove("content-length");
            }
        }
        *resp.body_mut() = SdkBody::from(rewritten);
    }
    resp
}

/// One operation served with every carriage return of its response carried as the character
/// reference that survives the parse.
///
/// It HOLDS the operation it completes, so it composes with whatever other layer a service
/// already serves that operation through, and it changes no status, code, header or member —
/// only how a carriage return inside a member's text is spelled on the wire.
pub struct XmlCarriageReturns<O> {
    operation: O,
}

impl<O> XmlCarriageReturns<O> {
    /// Serve `operation` with the carriage returns of its responses preserved.
    #[must_use]
    pub fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O: ErasedOperation> ErasedOperation for XmlCarriageReturns<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The wrapped operation's own answer, rendered so the text of every member
            // reaches the client as the handler wrote it. Nothing is awaited after the
            // sequence this drives.
            with_carriage_return_references(self.operation.run(svc, req, ctx).await)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: wrapping an operation must not change
        // which schemes sign it.
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a carriage return in a document becomes the reference that decodes back to it,
    /// and a document carrying none is left alone.
    ///
    /// The rows differ along what the rule generalises over: where the carriage return sits
    /// (in a leaf's text, in the middle of a value, at the end of one, in several elements,
    /// in an attribute value), which line ending it is part of (CRLF, a lone CR) and whether
    /// the document carries one at all.
    #[test]
    fn every_carriage_return_is_carried_as_a_reference() {
        let rows: [(&str, &str, Option<&str>); 6] = [
            (
                "a document carrying no carriage return",
                "<R><Result><B>a\nb</B></Result></R>",
                None,
            ),
            (
                "one CRLF inside a value",
                "<R><B>a\r\nb</B></R>",
                Some("<R><B>a&#xD;\nb</B></R>"),
            ),
            (
                "a lone carriage return",
                "<R><B>a\rb</B></R>",
                Some("<R><B>a&#xD;b</B></R>"),
            ),
            (
                "a value ending in CRLF",
                "<R><B>a\r\n</B></R>",
                Some("<R><B>a&#xD;\n</B></R>"),
            ),
            (
                "several elements carrying one each",
                "<R><B>a\r\nb</B><C>c\r\nd</C></R>",
                Some("<R><B>a&#xD;\nb</B><C>c&#xD;\nd</C></R>"),
            ),
            (
                "an attribute value carrying one",
                "<R a=\"x\ry\"><B>b</B></R>",
                Some("<R a=\"x&#xD;y\"><B>b</B></R>"),
            ),
        ];

        for (case, body, expected) in rows {
            let rewritten = text_with_carriage_return_references(body);
            assert_eq!(
                rewritten.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {rewritten:?}"
            );
            // Whatever the document, reading the result again changes nothing.
            let once = rewritten.unwrap_or_else(|| body.to_string());
            assert_eq!(
                text_with_carriage_return_references(&once),
                None,
                "case {case:?}: the rule must be idempotent, got a second rewrite of {once:?}"
            );
        }
    }
}
