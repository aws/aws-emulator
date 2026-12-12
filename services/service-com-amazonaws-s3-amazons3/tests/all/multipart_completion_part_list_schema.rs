// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ONE rule a `CompleteMultipartUpload` DOCUMENT that names no part
//! is judged by: the payload S3 publishes a schema for carries at least one `Part`
//! (`CompletedMultipartUpload$Parts`, `xmlName: "Part"`, `xmlFlattened`, from
//! `smithy_query(query="shape",shape="com.amazonaws.s3#CompletedMultipartUpload")`), so a
//! document that arrived carrying none does not validate against that schema — 400
//! `MalformedXML` with that code's own fixed sentence — and the refusal changes nothing:
//! the key stays empty, the upload stays in progress with every part it held, and the same
//! completion succeeds once it names that part.
//!
//! A request that carried NO document at all is the OTHER half of the class and earns the
//! other refusal, which [`super::multipart_completion_absent_part_list`] pins: the caller
//! there has to attach a manifest rather than correct the one it attached.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (status, error code, `<Message>`, payload elements) rather than any
//! handler's internals.
//!
//! The rows differ along the FORM of the document that names no part — which is what the rule
//! generalises over — from an empty container to one carrying an element that is not a
//! `Part`; the last row names a part and is the contrast case that completes.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::multipart_upload_completion::{complete, completion_payload, initiate, upload_part};

use super::object_and_tagging_roundtrip::{bucket, get_object, text};

/// The code S3 answers a payload that does not validate against the schema it publishes
/// (Amazon S3 *Error responses*, list of error codes), and that code's own fixed sentence from
/// the same published list — it interpolates nothing from the request or from state.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The code and sentence a read of a key holding nothing answers, which is how each row
/// checks the refused completion assembled no object.
const NO_SUCH_KEY: &str = "NoSuchKey";
/// See [`NO_SUCH_KEY`].
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// The bytes the one part of every row carries, so the completion that names it can be read
/// back as exactly these.
const PART_BYTES: &[u8] = b"the bytes the single part of this upload carries";

/// `GET /<bucket>/<key>?uploadId=<id>&x-id=ListParts` — `ListParts`, which is how each row
/// asks whether the upload the refusal named is still in progress with its part.
///
/// `pub(crate)`, like the two readers below it: the suite that pins the OTHER half of this
/// class ([`super::multipart_completion_absent_part_list`]) asks the same questions of a
/// refused completion through these rather than keeping a second copy of them.
pub(crate) async fn list_parts(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
) -> Answer {
    send(
        router,
        "GET",
        &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
        &[],
        "",
    )
    .await
}

/// `HEAD /<bucket>/<key>` — `HeadObject`.
pub(crate) async fn head_object(router: &MultiServiceRouter, name: &str, key: &str) -> Answer {
    send(router, "HEAD", &format!("/{name}/{key}"), &[], "").await
}

/// Every `<Part>` a read of the upload reports, as `(PartNumber, ETag, Size)` triples in the
/// order the document carries them.
pub(crate) fn reported_parts(answer: &Answer) -> Vec<(String, String, String)> {
    text(answer)
        .split("<Part>")
        .skip(1)
        .filter_map(|chunk| chunk.split("</Part>").next().map(str::to_string))
        .map(|chunk| {
            let element = |name: &str| {
                chunk
                    .split_once(&format!("<{name}>"))
                    .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
                    .map(|(value, _)| super::bucket_tagging::unescaped(value))
                    .unwrap_or_default()
            };
            (element("PartNumber"), element("ETag"), element("Size"))
        })
        .collect()
}

/// A document naming no part is refused for the payload's schema, in whatever form it names
/// none, and the refusal leaves the upload and the key exactly as they were.
#[tokio::test]
async fn a_body_naming_no_part_does_not_validate_against_the_published_schema() {
    let router = router();
    let name = "mpu-part-list-schema";
    bucket(&router, name).await;

    // (case, the document the completion carries)
    let rows: [(&str, &str); 5] = [
        ("an empty container", "<CompleteMultipartUpload></CompleteMultipartUpload>"),
        ("a self-closed container", "<CompleteMultipartUpload/>"),
        (
            "a container carrying only whitespace",
            "<CompleteMultipartUpload>\n   \t\n</CompleteMultipartUpload>",
        ),
        (
            // The form an SDK sends for a completion whose part list is empty: the container
            // under S3's own XML namespace, with no child.
            "a namespaced container with no child",
            "<CompleteMultipartUpload xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             </CompleteMultipartUpload>",
        ),
        (
            // The list member is FLATTENED under `Part`, so a `<Parts>` container names no
            // part of the list either.
            "a container whose only child is not a Part",
            "<CompleteMultipartUpload><Parts></Parts></CompleteMultipartUpload>",
        ),
    ];

    for (index, (case, payload)) in rows.iter().enumerate() {
        let key = format!("part-list-schema/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key).await;
        let etag = upload_part(&router, name, &key, &upload_id, 1, PART_BYTES).await;

        let refused = complete(&router, name, &key, &upload_id, payload, &[]).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            MALFORMED_XML,
            "case {case:?}: expected the wire code {MALFORMED_XML:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected that code's own published sentence, got {:?}",
            refused.error_message()
        );

        // Nothing was assembled: the key holds no object, for either read of it.
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused completion must leave the key empty, got {} with body \
             {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.error_code(),
            NO_SUCH_KEY,
            "case {case:?}: expected {NO_SUCH_KEY:?} from the empty key, got {:?}",
            read.error_code()
        );
        assert_eq!(
            read.error_message(),
            NO_SUCH_KEY_MESSAGE,
            "case {case:?}: expected that code's own published sentence, got {:?}",
            read.error_message()
        );
        let headed = head_object(&router, name, &key).await;
        assert_eq!(
            headed.status,
            404,
            "case {case:?}: a refused completion must leave the key empty for HeadObject too, \
             got {}",
            headed.status
        );

        // And the upload survives with the part it held, reported with its own number, tag
        // and size.
        let listed = list_parts(&router, name, &key, &upload_id).await;
        assert_eq!(
            listed.status,
            200,
            "case {case:?}: the refused upload must still be in progress, got {} with body \
             {:?}",
            listed.status,
            text(&listed)
        );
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
            completed.status,
            200,
            "case {case:?}: naming the part must complete the same upload, got {} with body \
             {:?}",
            completed.status,
            text(&completed)
        );
        let assembled = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            assembled.status,
            200,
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
