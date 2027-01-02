// SPDX-License-Identifier: CC0-1.0

//! The NAME a request document spells its ROOT element with, end to end.
//!
//! The rule under test, asserted over a SET of root element names rather than over one recorded
//! request: for the two payloads S3 reads under any container name — the `Tagging` both tag-set
//! writes carry and the parts list a completion carries — the root element's NAME is not part of
//! the schema the request document is validated against, so the members its children spell are
//! bound and judged exactly as they are under the published name, and the call is then answered
//! on what those children say. What the document's CONTENTS say is judged unchanged: a child the
//! published schema does not declare where it arrived is still the schema refusal, whatever the
//! root is called, which is what keeps this rule about the NAME alone.
//!
//! The rows differ along what the rule generalises over: a root named as the API publishes it,
//! one named as ANOTHER container of this API, one differing from the published name only in
//! case, one no shape of the API carries at all, and a self-described wrapper — crossed, for the
//! tag set, with both writes that carry that container.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object, tagging and multipart suites in this crate own), so what is pinned
//! is the wire behaviour rather than any handler's internals.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_tagging::tag_set_of;
use super::multipart_upload_completion::{initiate, upload_part};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The code S3 answers a document that "was not well-formed or did not validate against our
/// published schema" with, and that code's own fixed sentence.
const MALFORMED_XML: &str = "MalformedXML";
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The code S3 answers a completion naming a part it cannot match with, and the fixed sentence
/// that code publishes — reproduced down to the TWO spaces between its sentences.
const INVALID_PART: &str = "InvalidPart";
const INVALID_PART_MESSAGE: &str =
    "One or more of the specified parts could not be found.  The part may not have been \
     uploaded, or the specified entity tag may not match the part's entity tag.";

/// The root element names a row spells its document with: the published container name, another
/// container of this API, the published name in another case, a name no shape of the API carries,
/// and a wrapper named for the request rather than for the payload.
///
/// Source for the published name: `smithy_query(query="operation",
/// operation="PutBucketTagging",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports `Tagging: {target: Tagging}` as the `@httpPayload`, whose shape is the container named
/// by the first row. The other four are names the published schema does not state.
const TAG_SET_ROOTS: [(&str, &str); 5] = [
    ("the container the API publishes", "Tagging"),
    ("another container of this API", "OwnershipControls"),
    ("the published name in another case", "tagging"),
    ("a name no shape of this API carries", "TagsToApply"),
    ("a wrapper named for the request", "PutBucketTaggingRequest"),
];

/// The same five classes of name for the parts list a completion carries, whose published
/// container is the `@httpPayload` member's own `xmlName`
/// (`smithy_query(query="operation",operation="CompleteMultipartUpload")` reports
/// `MultipartUpload: {target: CompletedMultipartUpload, xmlName: "CompleteMultipartUpload"}`).
const PARTS_LIST_ROOTS: [(&str, &str); 5] = [
    ("the container the API publishes", "CompleteMultipartUpload"),
    ("the shape's own name", "CompletedMultipartUpload"),
    ("the published name in another case", "completemultipartupload"),
    ("a name no shape of this API carries", "PartsToAssemble"),
    (
        "a wrapper named for the request",
        "CompleteMultipartUploadRequest",
    ),
];

/// A `Tagging` document whose ROOT element is `root` and which states one tag.
fn tag_set_document(root: &str, key: &str, value: &str) -> String {
    format!("<{root}><TagSet><Tag><Key>{key}</Key><Value>{value}</Value></Tag></TagSet></{root}>")
}

/// A completion's parts list whose ROOT element is `root` and which names one part.
fn parts_list_document(root: &str, part_number: i32, etag: &str) -> String {
    format!(
        "<{root}><Part><PartNumber>{part_number}</PartNumber><ETag>{etag}</ETag></Part></{root}>"
    )
}

/// Assert `answer` is the refusal S3 answers a document that does not validate with.
fn assert_schema_refusal(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        MALFORMED_XML,
        "case {case:?}: expected the code {MALFORMED_XML:?}, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        MALFORMED_XML_MESSAGE,
        "case {case:?}: expected the fixed sentence that code publishes, got {:?}",
        answer.error_message()
    );
}

#[tokio::test]
async fn a_tag_set_write_reads_its_container_under_whatever_name_the_root_carries() {
    let router = router();
    let name = "document-root-tagging";
    bucket(&router, name).await;
    let object_key = "tagged.txt";
    let written = send(
        &router,
        "PUT",
        &format!("/{name}/{object_key}"),
        &[],
        "payload",
    )
    .await;
    assert_eq!(
        written.status, 200,
        "the object to tag must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (index, (case, root)) in TAG_SET_ROOTS.iter().enumerate() {
        // A tag of this row's own, so a row cannot pass on the tag another row left behind.
        let key = format!("root-{index}");
        let value = format!("spelled-{root}");
        let document = tag_set_document(root, &key, &value);
        // (which write, the address it is made at, the status its success carries)
        for (call, address, success) in [
            ("PutBucketTagging", format!("/{name}?tagging"), 204),
            (
                "PutObjectTagging",
                format!("/{name}/{object_key}?tagging"),
                200,
            ),
        ] {
            let written = send(&router, "PUT", &address, &[], &document).await;
            assert_eq!(
                written.status, success,
                "case {case:?} on {call}: expected HTTP {success} for a tag set spelled under the \
                 root {root:?}, got {} with body {:?}",
                written.status,
                text(&written)
            );
            // And the tag set the children spelled is what the resource now carries, which is
            // the whole of what the write was about.
            let read = send(&router, "GET", &address, &[], "").await;
            assert_eq!(
                tag_set_of(&read),
                vec![(key.clone(), value.clone())],
                "case {case:?} on {call}: the resource must carry the tag the document stated, \
                 got body {:?}",
                text(&read)
            );
        }
    }
}

#[tokio::test]
async fn a_tag_set_whose_contents_do_not_validate_is_refused_under_every_root() {
    let router = router();
    let name = "document-root-tagging-contents";
    bucket(&router, name).await;

    for (case, root) in TAG_SET_ROOTS {
        // A child the published schema declares nowhere inside a tag: the CONTENTS are judged
        // exactly as they are under the published container name, so the root's name changes
        // nothing about this refusal.
        let document = format!(
            "<{root}><TagSet><Tag><Key>team</Key><Value>s3</Value><Colour>red</Colour></Tag>\
             </TagSet></{root}>"
        );
        let refused = send(&router, "PUT", &format!("/{name}?tagging"), &[], &document).await;
        assert_schema_refusal(&refused, &format!("{case} ({root})"));
    }

    // And nothing any of those documents described was recorded.
    let read = send(&router, "GET", &format!("/{name}?tagging"), &[], "").await;
    assert!(
        tag_set_of(&read).is_empty(),
        "no refused tagging document may leave a tag behind, got body {:?}",
        text(&read)
    );
}

/// `POST /<bucket>/<key>?uploadId=<id>` carrying `payload` — `CompleteMultipartUpload`.
async fn complete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    payload: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[],
        payload,
    )
    .await
}

#[tokio::test]
async fn a_completion_resolves_its_parts_under_whatever_name_the_root_carries() {
    let router = router();
    let name = "document-root-completion";
    bucket(&router, name).await;

    for (index, (case, root)) in PARTS_LIST_ROOTS.iter().enumerate() {
        let key = format!("assembled-{index}.bin");
        let upload_id = initiate(&router, name, &key).await;
        let body = format!("the bytes of part {index}").into_bytes();
        let etag = upload_part(&router, name, &key, &upload_id, 1, &body).await;

        let completed = complete(
            &router,
            name,
            &key,
            &upload_id,
            &parts_list_document(root, 1, &etag),
        )
        .await;
        assert_eq!(
            completed.status, 200,
            "case {case:?}: a parts list spelled under the root {root:?} must complete the \
             upload, got {} with body {:?}",
            completed.status,
            text(&completed)
        );
        // And the object the list described is there to read, which is what "the parts were
        // resolved" means.
        let read = send(&router, "GET", &format!("/{name}/{key}"), &[], "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the assembled object must be readable, got {}",
            read.status
        );
        assert_eq!(
            read.body.as_ref(),
            body.as_slice(),
            "case {case:?}: the assembled object must hold the part's bytes"
        );
    }
}

#[tokio::test]
async fn a_completion_naming_a_part_the_upload_does_not_hold_names_that_part() {
    let router = router();
    let name = "document-root-unresolved-part";
    bucket(&router, name).await;

    for (index, (case, root)) in PARTS_LIST_ROOTS.iter().enumerate() {
        let key = format!("unresolved-{index}.bin");
        let upload_id = initiate(&router, name, &key).await;
        let held = upload_part(&router, name, &key, &upload_id, 1, b"the one part held").await;
        // A number the upload holds no part under, so the list names a part that was never
        // uploaded — the entity tag being the one the part write DID answer, so what is
        // unresolved is the number alone.
        let named_number = 2 + i32::try_from(index).unwrap_or_default();
        let refused = complete(
            &router,
            name,
            &key,
            &upload_id,
            &parts_list_document(root, named_number, &held),
        )
        .await;
        let case = format!("{case} ({root})");
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_PART,
            "case {case:?}: expected the code {INVALID_PART:?}, got {:?} in {:?}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            INVALID_PART_MESSAGE,
            "case {case:?}: expected the fixed sentence that code publishes, got {:?}",
            refused.error_message()
        );
        // The three members that say WHICH part was rejected, each taken from the request: the
        // upload it addressed, the number the list named and the entity tag it named it by —
        // the tag as its own VALUE, without the quotes HTTP's `ETag` header wraps it in.
        let named_etag = held.trim_matches('"').to_string();
        for (member, expected) in [
            ("UploadId", upload_id.clone()),
            ("PartNumber", named_number.to_string()),
            ("ETag", named_etag),
        ] {
            assert_eq!(
                refused.element(member).as_deref(),
                Some(expected.as_str()),
                "case {case:?}: the envelope must name the part by its {member}, got {:?} in {:?}",
                refused.element(member),
                text(&refused)
            );
        }
    }
}
