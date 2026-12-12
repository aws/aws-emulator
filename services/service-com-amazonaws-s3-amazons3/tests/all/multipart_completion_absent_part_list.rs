// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the refusal a `CompleteMultipartUpload` earns when the parts list
//! never ARRIVED — the half of the class [`super::multipart_completion_part_list_schema`]
//! does not pin.
//!
//! The rule under test: the manifest a completion assembles from travels in an OPTIONAL
//! request document (`smithy_query(query="operation",operation="CompleteMultipartUpload")`
//! reports `MultipartUpload: {target: CompletedMultipartUpload, xmlName:
//! "CompleteMultipartUpload", httpPayload: true}`, which the model does NOT mark
//! `@required`, and the operation models no errors at all), so a request whose body carries
//! no document attached no parts list — "if you do not supply a valid Part with your
//! request, the service sends back an HTTP 400 response"
//! (`CompletedMultipartUpload$Parts`) — and S3 answers it by naming the input the call
//! needs: HTTP 400 `InvalidRequest` with that refusal's own fixed sentence. A document that
//! DID arrive and names no part is the other half: it did not validate against the schema S3
//! publishes for this payload, which is `MalformedXML` with that code's own fixed sentence.
//!
//! Why it matters: a client branches on the CODE, and the two codes ask it for different
//! things — attach the manifest, or correct the manifest it attached. Collapsing them into
//! one answer sends an SDK error mapper, a retry and a runbook down the wrong branch.
//!
//! The table spans what the rule generalises over — the ways a request carries no document:
//!
//! * no body and no `content-type` at all, the bare request an SDK that marshalled no
//!   manifest sends;
//! * the XML content type a client sends WITH a document, carrying none;
//! * an explicit `content-length: 0`;
//! * the `Content-MD5` of the empty string, which a client that digests its payload sends;
//! * a body carrying nothing but layout whitespace, which is no document under XML 1.0's
//!   `document` production.
//!
//! Each row addresses its own key under its own upload, and the request's ADDRESS FORM is
//! spanned too: [`the_refusal_is_the_same_addressed_virtual_hosted_style`] sends the same
//! completion with the bucket in the host.
//!
//! Every row also pins that the refusal is side-effect free — the key holds no object, the
//! upload is still listed and still reports its part, and the same completion succeeds once
//! it names that part, with `GetObject` answering exactly the uploaded bytes — and
//! [`a_part_list_that_arrived_naming_no_part_keeps_the_schema_refusal`] is the contrast half
//! that pins the edge: a body that DID arrive keeps `MalformedXML`.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (status, error code, `<Message>`, payload elements) rather than any
//! handler's internals.

use super::bucket_lifecycle::{router, send, send_bytes, send_bytes_to_host, Answer};
use super::multipart_completion_part_list_schema::{head_object, list_parts, reported_parts};
use super::multipart_upload_completion::{complete, completion_payload, initiate, upload_part};
use super::object_and_tagging_roundtrip::{bucket, get_object, text};

/// The code S3 answers a request whose content it cannot carry out as given (Amazon S3
/// *Error responses*, list of error codes), which is what a completion that attached no
/// parts list earns.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The `<Message>` that refusal carries — FIXED text for this class: it interpolates nothing
/// from the request or from state.
const MISSING_PART_LIST_MESSAGE: &str = "You must specify at least one part";

/// The code a parts list that DID arrive and does not validate against the published schema
/// earns instead — the refusal the rule has to be told apart from — and that code's own fixed
/// sentence, from the same published list.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The status both refusals are rendered with.
const REFUSAL_STATUS: u16 = 400;

/// The bytes the one part of every row carries, so the completion that names it can be read
/// back as exactly these.
const PART_BYTES: &[u8] = b"the bytes the single part of this upload carries";

/// The `Content-MD5` of the empty string, base64 of its MD5 digest — what a client that
/// digests the payload it is about to send puts on a request carrying none.
const EMPTY_BODY_CONTENT_MD5: &str = "1B2M2Y8AsgTpgAmY7PhCfg==";

/// One row: a request that carries no parts list, and how it was framed.
struct Row {
    case: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: &'static [u8],
}

/// The rows, one per way a completion carries no document.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no body and no content type",
            headers: vec![],
            body: b"",
        },
        Row {
            case: "the XML content type a client sends with a document",
            headers: vec![("content-type", "application/xml")],
            body: b"",
        },
        Row {
            case: "an explicit zero content length",
            headers: vec![("content-length", "0")],
            body: b"",
        },
        Row {
            case: "the Content-MD5 of the empty body",
            headers: vec![("content-md5", EMPTY_BODY_CONTENT_MD5)],
            body: b"",
        },
        Row {
            case: "a body carrying nothing but layout whitespace",
            headers: vec![("content-type", "application/xml")],
            body: b" \t\r\n  ",
        },
    ]
}

/// Assert `answer` is the refusal a completion that attached no parts list earns.
fn assert_refused_for_the_absent_part_list(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_REQUEST,
        "case {case:?}: expected the wire code {INVALID_REQUEST:?}, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        MISSING_PART_LIST_MESSAGE,
        "case {case:?}: expected the sentence {MISSING_PART_LIST_MESSAGE:?}, got {:?}",
        answer.error_message()
    );
}

#[tokio::test]
async fn a_completion_that_attached_no_part_list_is_refused_for_the_input_it_did_not_send() {
    let router = router();
    let name = "mpu-absent-part-list";
    bucket(&router, name).await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let key = format!("absent-part-list/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key).await;
        let etag = upload_part(&router, name, &key, &upload_id, 1, PART_BYTES).await;

        let refused = send_bytes(
            &router,
            "POST",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &row.headers,
            row.body,
        )
        .await;
        assert_refused_for_the_absent_part_list(&refused, case);

        // Nothing was assembled: the key holds no object.
        let headed = head_object(&router, name, &key).await;
        assert_eq!(
            headed.status, 404,
            "case {case:?}: a refused completion must leave the key empty, got {}",
            headed.status
        );

        // The upload is still open, and still listed as one of the bucket's.
        let uploads = send(&router, "GET", &format!("/{name}?uploads"), &[], "").await;
        assert!(
            uploads.elements("UploadId").contains(&upload_id),
            "case {case:?}: the refused upload must still be listed, got {:?}",
            text(&uploads)
        );

        // And it still reports the one part it held, with that part's own number, tag and
        // size.
        let listed = list_parts(&router, name, &key, &upload_id).await;
        assert_eq!(
            reported_parts(&listed),
            vec![(
                String::from("1"),
                etag.clone(),
                PART_BYTES.len().to_string()
            )],
            "case {case:?}: expected the one uploaded part to survive the refusal, got {:?}",
            reported_parts(&listed)
        );

        // So the same completion, once it names that part, assembles exactly those bytes.
        let completed = complete(
            &router,
            name,
            &key,
            &upload_id,
            &completion_payload(&[(1, etag.clone())]),
            &[],
        )
        .await;
        assert_eq!(
            completed.status, 200,
            "case {case:?}: naming the part must complete the same upload, got {} with body {:?}",
            completed.status,
            text(&completed)
        );
        let assembled = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            assembled.status, 200,
            "case {case:?}: the assembled object must read back, got {} with body {:?}",
            assembled.status,
            text(&assembled)
        );
        assert_eq!(
            assembled.body.as_ref(),
            PART_BYTES,
            "case {case:?}: expected the uploaded bytes, got {:?}",
            text(&assembled)
        );
    }
}

#[tokio::test]
async fn the_refusal_is_the_same_addressed_virtual_hosted_style() {
    let router = router();
    let name = "mpu-absent-part-list-host";
    bucket(&router, name).await;
    let key = "absent-part-list/host-style.bin";
    let upload_id = initiate(&router, name, key).await;
    upload_part(&router, name, key, &upload_id, 1, PART_BYTES).await;

    // The bucket in the first label of the host, so the path carries the key alone.
    let refused = send_bytes_to_host(
        &router,
        "POST",
        &format!("{name}.s3.us-east-1.amazonaws.com"),
        &format!("/{key}?uploadId={upload_id}"),
        &[("content-type", "application/xml")],
        b"",
    )
    .await;
    assert_refused_for_the_absent_part_list(&refused, "the virtual-hosted-style address");
}

#[tokio::test]
async fn a_part_list_that_arrived_naming_no_part_keeps_the_schema_refusal() {
    let router = router();
    let name = "mpu-present-part-list";
    bucket(&router, name).await;

    // (case, the body the completion DID carry). Each is a document the published schema
    // cannot take, so each keeps the schema refusal: the rule above is about a parts list
    // that never arrived, not about one that is wrong.
    let rows: [(&str, &str); 3] = [
        (
            "an empty container",
            "<CompleteMultipartUpload></CompleteMultipartUpload>",
        ),
        (
            // The form an SDK sends for a completion whose part list is empty: the container
            // under S3's own XML namespace, with no child.
            "a namespaced container with no child",
            "<CompleteMultipartUpload xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             </CompleteMultipartUpload>",
        ),
        ("a body that is not a document at all", "not a document"),
    ];

    for (index, (case, payload)) in rows.iter().enumerate() {
        let key = format!("present-part-list/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key).await;
        let etag = upload_part(&router, name, &key, &upload_id, 1, PART_BYTES).await;

        let refused = complete(&router, name, &key, &upload_id, payload, &[]).await;
        assert_eq!(
            refused.status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            MALFORMED_XML,
            "case {case:?}: a body that did arrive must keep the schema refusal \
             {MALFORMED_XML:?}, got {:?} in {:?}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected that code's own published sentence, got {:?}",
            refused.error_message()
        );

        // This refusal is side-effect free too: the upload keeps its part, so the completion
        // that names it still succeeds.
        let completed = complete(
            &router,
            name,
            &key,
            &upload_id,
            &completion_payload(&[(1, etag)]),
            &[],
        )
        .await;
        assert_eq!(
            completed.status, 200,
            "case {case:?}: naming the part must complete the same upload, got {} with body {:?}",
            completed.status,
            text(&completed)
        );
    }
}
