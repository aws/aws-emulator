// SPDX-License-Identifier: CC0-1.0

//! The layer that READS an `rpcv2Cbor` request into an operation's input shape, and the one
//! refusal it makes: a member whose CBOR item the modelled type of the member it is bound to is
//! never read from.
//!
//! # The rule
//!
//! Reading a request into an input shape and WEIGHING the values it read are two layers, and a
//! client is answered differently by each. CBOR TYPES its items, so a text string standing where
//! a blob is modelled is not a value written badly — it is an item that member is never read
//! from, so the request never becomes the operation's input at all and no bound declared on that
//! member is ever reached. Such a request is refused by the PROTOCOL, under the serialization
//! class of the framework in front of the service
//! ([`service_common::serialization_refusal::SERIALIZATION_EXCEPTION`], the one name this tree
//! states that class by) and with HTTP 400, where a value that WAS read and then broke a rule the
//! model declares is the request-validation class this service words itself
//! ([`crate::service::missing_member_refusal`]). A client branching on the class decides from it
//! whether to fix its serializer or fix a value, and an SDK classifies the serialization class as
//! a non-retryable marshalling fault rather than as a modelled service failure, so the two must
//! not be answered alike. That class is the name of no shape this service's model declares —
//! `IssueCertificate`'s modelled failures are `ConflictException`, `InvalidArgsException`,
//! `InvalidArnException`, `InvalidStateException`, `LimitExceededException`,
//! `MalformedCSRException`, `RequestFailedException`, `RequestInProgressException` and
//! `ResourceNotFoundException`
//! (`smithy_query(query="operation",operation="IssueCertificate")`) — which is how a client reading
//! it knows the request never reached the operation.
//!
//! # Where it sits in the order the layers answer
//!
//! FIRST, and that is the rule rather than an accident of where the hook is: a request whose body
//! does not become the operation's input never reaches the walk that weighs its values, the
//! authorization this service's handlers ask for, or the handler itself. So a request that breaks
//! this rule AND would have been refused by a later layer is answered here, and leaves no record
//! of a call the service never dispatched — the same order the framework's own sequence applies to
//! the body it cannot read, and the order `tests/all/zz_probe.rs` pins.
//!
//! The body of that refusal carries the class and NOTHING else: the class belongs to no shape of
//! this service's model, so there is no modelled member for it to carry, and a decoder's own
//! diagnostic — which item of the body, at which offset, could not be read as which type — is an
//! internal of this emulator that names a byte offset into the caller's own request. Neither is
//! something AWS answers here.
//!
//! # What decides it
//!
//! Nothing of this service: which items a modelled member is read from, and the walk of a body's
//! top-level members against an operation's input schema, are the tree's shared answer to that
//! question (`service_common::cbor_wire_values`), so no second service can answer it differently.
//! What belongs HERE is only where that answer is asked — every operation of this service, at the
//! one seam each of them is served through ([`super::management_events`], which holds the
//! operation's own input schema) — and the class and the envelope its refusal travels in.
//!
//! # What is left to the codec, deliberately
//!
//! * a body that is no CBOR map at all, and one the shared walk cannot read: the codec refuses it
//!   as before;
//! * a member the input shape does not declare, which the codec ignores;
//! * a value nested inside a list, a map or a structure, which is out of that walk's reach;
//! * the VALUE a readable item holds — a number past its member's range, a string outside a
//!   `@pattern` — which is the weighing layer's, as it always was.

use ::aws_smithy_cbor::Encoder;
use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_types::body::SdkBody;
use ::service_common::cbor_wire_values::carries_an_unreadable_item;
use ::service_common::serialization_refusal::SERIALIZATION_EXCEPTION;

/// The member a CBOR error envelope names its class in, and the whole of what this refusal's
/// body carries.
const TYPE_MEMBER: &str = "__type";

/// The status a request the reading layer could not read is refused with.
const UNREADABLE_REQUEST_STATUS: u16 = 400;

/// The header that names the Smithy RPC v2 CBOR protocol and the value it carries ("the
/// `smithy-protocol` header … MUST be set to `rpc-v2-cbor`", that protocol's specification), and
/// the media type its documents travel under.
const SMITHY_PROTOCOL_HEADER: &str = "smithy-protocol";
const RPC_V2_CBOR: &str = "rpc-v2-cbor";
const CBOR_MEDIA_TYPE: &str = "application/cbor";

/// Whether `req` is a call on the Smithy RPC v2 CBOR route, read off the one marker that protocol
/// names itself by.
fn is_a_cbor_call(req: &RtRequest) -> bool {
    req.headers()
        .get(SMITHY_PROTOCOL_HEADER)
        .is_some_and(|value| value.trim().eq_ignore_ascii_case(RPC_V2_CBOR))
}

/// The answer a request carrying an item no modelled member reads earns, or `None` when every
/// item the body holds at a member `input_schema` declares is one that member is read from — and
/// for every request on this service's other wire, whose body is no CBOR document.
#[must_use]
pub fn unreadable_request(req: &RtRequest, input_schema: &Schema) -> Option<RtResponse> {
    if !is_a_cbor_call(req) {
        return None;
    }
    let body = req.body().bytes()?;
    carries_an_unreadable_item(body, input_schema).then(refusal)
}

/// The refusal itself: HTTP 400 in this route's own envelope, naming the class and carrying no
/// other member.
///
/// The headers are the ones every answer on this route carries — the media type of its documents
/// and the protocol it is in — and the request is named in the header this service reports that
/// id in, as every other answer of this front door is
/// (`service_common::query_error_envelope`).
fn refusal() -> RtResponse {
    let mut encoder = Encoder::new(Vec::new());
    encoder.map(1).str(TYPE_MEMBER).str(SERIALIZATION_EXCEPTION);
    let mut resp = RtResponse::new(
        StatusCode::try_from(UNREADABLE_REQUEST_STATUS).expect("the status is a valid constant"),
        SdkBody::from(encoder.into_writer()),
    );
    resp.headers_mut().insert("content-type", CBOR_MEDIA_TYPE);
    resp.headers_mut()
        .insert(SMITHY_PROTOCOL_HEADER, RPC_V2_CBOR);
    ::service_common::query_error_envelope::with_request_id_header(resp)
}

#[cfg(test)]
mod tests {
    //! The two halves of the rule: WHICH requests this layer refuses, and what the refusal is.

    use super::*;
    use ::aws_smithy_cbor::Decoder;
    use ::aws_smithy_schema::{ShapeId, ShapeType};

    /// One member of some input shape, typed as the model types it.
    const fn member(name: &'static str, shape_type: ShapeType) -> Schema {
        Schema::new_member(
            ShapeId::from_static("com.test#Input$member", "com.test", "Input"),
            shape_type,
            name,
            0,
        )
    }

    /// An input shape of a blob member beside a string member — the shape of the request whose
    /// certification request is a blob and whose signing algorithm is a string.
    static CSR: Schema = member("Csr", ShapeType::Blob);
    static SIGNING_ALGORITHM: Schema = member("SigningAlgorithm", ShapeType::String);
    static INPUT: Schema = Schema::new_struct(
        ShapeId::from_static("com.test#Input", "com.test", "Input"),
        ShapeType::Structure,
        &[&CSR, &SIGNING_ALGORITHM],
    );

    /// A request carrying `body`, on the CBOR route when `cbor` says so.
    fn asked(cbor: bool, body: &[u8]) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_vec()));
        if cbor {
            req.headers_mut().insert(SMITHY_PROTOCOL_HEADER, RPC_V2_CBOR);
        }
        req
    }

    /// `{"Csr": <item>}`, with the member's value written as the major type the case names.
    fn body(text: bool) -> Vec<u8> {
        let mut encoder = Encoder::new(Vec::new());
        encoder.map(1).str("Csr");
        if text {
            encoder.str("-----BEGIN CERTIFICATE REQUEST-----");
        } else {
            encoder.blob(&::aws_smithy_types::Blob::new(
                b"-----BEGIN CERTIFICATE REQUEST-----".to_vec(),
            ));
        }
        encoder.into_writer()
    }

    /// RULE: a member is refused when, and only when, the CBOR item at it is of a major type the
    /// modelled member is never read from — and a request on the other wire is never this layer's.
    #[test]
    fn only_an_item_the_modelled_member_does_not_read_is_refused() {
        // (case, whether the request is on the CBOR route, the body, whether it is refused)
        let rows: &[(&str, bool, Vec<u8>, bool)] = &[
            ("a blob sent as a text string", true, body(true), true),
            ("a blob sent as a byte string", true, body(false), false),
            ("the same text body off the CBOR route", false, body(true), false),
            ("an empty map", true, vec![0xa0], false),
            ("a body that is no map", true, vec![0x80], false),
            ("no body at all", true, Vec::new(), false),
        ];
        for (case, cbor, body, refused) in rows {
            let answer = unreadable_request(&asked(*cbor, body), &INPUT);
            assert_eq!(
                answer.is_some(),
                *refused,
                "case {case:?}: expected the reading layer to refuse it: {refused}, got \
                 {answer:?}"
            );
        }
    }

    /// RULE: the refusal is HTTP 400 in this route's envelope, naming the serialization class and
    /// carrying no other member.
    #[test]
    fn the_refusal_names_the_class_and_nothing_else() {
        let answer = unreadable_request(&asked(true, &body(true)), &INPUT)
            .expect("a blob sent as a text string is refused");
        assert_eq!(
            answer.status().as_u16(),
            UNREADABLE_REQUEST_STATUS,
            "expected the status the reading layer refuses a request with"
        );
        assert_eq!(
            answer.headers().get("content-type"),
            Some(CBOR_MEDIA_TYPE),
            "expected the media type of this route's documents"
        );
        assert_eq!(
            answer.headers().get(SMITHY_PROTOCOL_HEADER),
            Some(RPC_V2_CBOR),
            "expected the refusal to name the protocol it is in"
        );
        assert!(
            answer.headers().get("x-amzn-requestid").is_some(),
            "expected the refusal to name the request it answers"
        );
        let body = answer.body().bytes().expect("the refusal carries a body");
        let mut decoder = Decoder::new(body);
        assert_eq!(
            decoder.map().expect("the body is a CBOR map"),
            Some(1),
            "expected a map of one entry, which is the class alone"
        );
        assert_eq!(
            decoder.str().expect("the entry is keyed by text"),
            TYPE_MEMBER,
            "expected the member a CBOR error names its class in"
        );
        assert_eq!(
            decoder.str().expect("the class is text"),
            SERIALIZATION_EXCEPTION,
            "expected the class the reading layer refuses under"
        );
    }
}
