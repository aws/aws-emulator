// SPDX-License-Identifier: CC0-1.0

//! What a REFUSAL's envelope says the request got wrong: the code it goes out under, the
//! sentence that code publishes, and the contextual members that name the field, the resource
//! or the method at fault.
//!
//! The rules under test, each asserted over a table whose rows differ along what the rule
//! generalises over rather than over one recorded request:
//!
//! 1. **A fault in a request DOCUMENT is reported as the document not validating against the
//!    published schema** — `MalformedXML` (400) under that code's own fixed sentence — whether
//!    the fault is a container naming none of the element it is about or bytes no XML reader can
//!    walk at all, and never through a code S3 does not publish for its XML plane.
//! 2. **A refusal of the DOCUMENT AS A WHOLE answers ahead of any sentence S3 publishes for one
//!    FIELD of it**: nothing was read out of a body that is no XML document, so no field of it
//!    was refused and a sentence about one would name a value the caller never sent.
//! 3. **A tag set is judged on its own KEY UNIQUENESS before the restrictions one of its tags
//!    breaks**: a set naming one key twice is refused for the duplicate, naming the duplicated
//!    key, whatever else any of its tags carries.
//! 4. **A refusal S3 answers with the code HTTP itself defines a status for names the METHOD it
//!    refused and the RESOURCE TYPE it refused it against**: that code's sentence is fixed and
//!    names neither, so the pair is the whole of what says which method and which resource class
//!    the 405 is about.
//! 5. **A header the operation binds no member of is refused for the header**, naming it and
//!    echoing the value as sent — rather than ignored and the call served, which would claim the
//!    service recorded something it did not.
//! 6. **A refusal of a declared integrity VALUE names the header that carried the value it
//!    rejected**: a value that could be the digest of nothing is judged before the request's
//!    algorithm hint is judged against it.
//! 7. **A conditional field a batch-delete entry states EMPTY is refused for that field** rather
//!    than evaluated, which would tell the caller its object had changed.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object, tagging, Object Lock, encryption and multipart suites in this crate
//! own), so what is pinned is the wire document rather than any handler's internals.

use service_com_amazonaws_s3_amazons3::state::{
    ACL_RESOURCE_TYPE, EMAIL_GRANTEE_DISCONTINUED_REGIONS, MALFORMED_XML_CODE,
    MALFORMED_XML_MESSAGE, METHOD_NOT_ALLOWED_CODE, METHOD_NOT_ALLOWED_MESSAGE,
    METHOD_NOT_ALLOWED_STATUS, WEBSITE_REDIRECT_LOCATION_HEADER,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{elements_of, router, send, send_bytes, Answer};
use super::bucket_tagging::tagging_payload;
use super::kms_key_references::{created_key, router_with_kms};
use super::multipart_upload_completion::initiate;
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_encryption_update::update_object_encryption;
use super::object_legal_hold::{lock_enabled_bucket, put_object_legal_hold};

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The code S3 answers a tag that does not pass input validation with, and the fixed sentence it
/// words a set naming one key twice with.
const INVALID_TAG_CODE: &str = "InvalidTag";
const DUPLICATE_TAG_KEY_MESSAGE: &str = "Cannot provide multiple Tags with the same key";

/// The code S3 answers a request field carrying a value it cannot accept with, and the code it
/// answers a parameter or header it cannot carry out with.
const INVALID_ARGUMENT_CODE: &str = "InvalidArgument";
const INVALID_REQUEST_CODE: &str = "InvalidRequest";

/// The bytes every object these suites write holds.
const BODY: &[u8] = b"refusal-envelope-subject";

/// One row of the duplicate-key table: the case, the tags the set carries in the order the
/// document spells them, and the key the refusal must name.
type DuplicateRow = (&'static str, &'static [(&'static str, &'static str)], &'static str);

/// One part write a row drives: which operation it is, the query it is addressed with, and the
/// headers it carries.
type PartWrite = (&'static str, String, Vec<(&'static str, &'static str)>);

/// Assert `answer` is the refusal S3 answers a document that does not validate with: HTTP 400
/// `MalformedXML`, under that code's own fixed sentence.
fn assert_schema_refusal(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        MALFORMED_XML_CODE,
        "case {case:?}: expected the code {MALFORMED_XML_CODE:?}, got {:?} in {:?}",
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
async fn a_legal_hold_document_the_published_schema_does_not_accept_is_a_schema_refusal() {
    let router = router();
    let name = "legal-hold-document-schema";
    lock_enabled_bucket(&router, name).await;
    let key = "held.bin";
    let stored = put_object(&router, name, key, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along the FORM the container takes when it states no status S3 can apply:
    // the element left out, the container closed on itself, the element spelled out and left
    // empty, the element misspelled, and a body that is no XML document at all. `Status` is the
    // one member of the container (`smithy_query(query="shape",shape="ObjectLockLegalHold")`),
    // so none of these states a hold — and every one of them is a fault of the DOCUMENT.
    let documents: [(&str, String); 5] = [
        (
            "a container naming no status at all",
            format!("<LegalHold xmlns=\"{XMLNS}\"></LegalHold>"),
        ),
        (
            "a container closed on itself",
            format!("<LegalHold xmlns=\"{XMLNS}\"/>"),
        ),
        (
            "a status element spelled out and left empty",
            format!("<LegalHold xmlns=\"{XMLNS}\"><Status></Status></LegalHold>"),
        ),
        (
            "a misspelled status element",
            format!("<LegalHold xmlns=\"{XMLNS}\"><Statuss>ON</Statuss></LegalHold>"),
        ),
        (
            "bytes that are no XML document at all",
            "Status=ON".to_string(),
        ),
    ];

    for (case, document) in documents {
        let refused = put_object_legal_hold(&router, name, key, "", &[], &document).await;
        assert_schema_refusal(&refused, case);
    }

    // And no refused document placed a hold: the object reports no hold that is ON, which is
    // what a refusal leaving the version alone means.
    let read = send(
        &router,
        "GET",
        &format!("/{name}/{key}?legal-hold"),
        &[],
        "",
    )
    .await;
    assert!(
        !elements_of(&text(&read), "Status").contains(&"ON".to_string()),
        "no refused legal-hold document may place a hold, got {} with body {:?}",
        read.status,
        text(&read)
    );
}

#[tokio::test]
async fn a_body_that_is_no_xml_document_is_refused_for_the_document_and_not_for_a_field() {
    let router = router_with_kms();
    let name = "encryption-document-schema";
    bucket(&router, name).await;
    let key = "re-encrypted.bin";
    let stored = put_object(&router, name, key, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );
    // A key this account really holds, so nothing below is refused for the key it would have
    // named had the document parsed.
    let (_, key_arn) = created_key(&router, "encryption-document-schema-key").await;

    // The rows differ along the WAY the body fails to be an XML document: a start tag nothing
    // closes, an end tag naming another element, a second root element, content outside the one
    // root, and bytes that are not markup at all. None of them states a field for a refusal to
    // name, which is why each is the document's own refusal rather than the sentence this
    // payload's member publishes.
    let documents: [(&str, String); 5] = [
        (
            "an element nothing closes",
            format!("<ObjectEncryption><SSE-KMS><KMSKeyArn>{key_arn}</KMSKeyArn></SSE-KMS>"),
        ),
        (
            "an end tag naming another element",
            format!(
                "<ObjectEncryption><SSE-KMS><KMSKeyArn>{key_arn}</KMSKeyArn></SSE-KMS>\
                 </ObjectEncryptions>"
            ),
        ),
        (
            "a second root element",
            format!(
                "<ObjectEncryption><SSE-KMS><KMSKeyArn>{key_arn}</KMSKeyArn></SSE-KMS>\
                 </ObjectEncryption><ObjectEncryption/>"
            ),
        ),
        (
            "content outside the one root element",
            format!(
                "<ObjectEncryption><SSE-KMS><KMSKeyArn>{key_arn}</KMSKeyArn></SSE-KMS>\
                 </ObjectEncryption>trailing"
            ),
        ),
        (
            "bytes that are not markup at all",
            format!("SSE-KMS={key_arn}"),
        ),
    ];

    for (case, document) in documents {
        let refused = update_object_encryption(&router, name, key, "", &document).await;
        assert_schema_refusal(&refused, case);
    }
}

/// `POST /<bucket>?delete` — `DeleteObjects`, with the `Delete` container as the payload.
async fn delete_objects(router: &MultiServiceRouter, name: &str, entries: &str) -> Answer {
    let body = format!("<Delete xmlns=\"{XMLNS}\">{entries}</Delete>");
    send(router, "POST", &format!("/{name}?delete"), &[], &body).await
}

/// The `(key, code, message)` triples a batch delete reported as per-entry failures, in the
/// order the document carries them.
fn entry_errors(answer: &Answer) -> Vec<(String, String, String)> {
    elements_of(&text(answer), "Error")
        .iter()
        .map(|entry| {
            let one = |element: &str| {
                elements_of(entry, element)
                    .first()
                    .cloned()
                    .unwrap_or_default()
            };
            (one("Key"), one("Code"), one("Message"))
        })
        .collect()
}

#[tokio::test]
async fn a_batch_delete_entry_whose_entity_tag_states_nothing_is_refused_for_that_field() {
    let router = router();
    let name = "batch-delete-empty-etag";
    bucket(&router, name).await;

    // The rows differ along the FORM the entry's condition takes when it states no entity tag:
    // the element spelled out and left empty, closed on itself, and carrying only the whitespace
    // that surrounds markup. `ObjectIdentifier$ETag` "makes the request method conditional on
    // `ETags`" (`smithy_query(query="shape",shape="ObjectIdentifier")`), and a value to compare
    // against is what none of these states.
    let rows: [(&str, &str); 3] = [
        ("an entity tag spelled out and left empty", "<ETag></ETag>"),
        ("an entity tag closed on itself", "<ETag/>"),
        (
            "an entity tag carrying only layout whitespace",
            "<ETag>   </ETag>",
        ),
    ];
    let expected_message =
        "The value provided for the ETag field cannot be empty for this API.".to_string();

    for (index, (case, condition)) in rows.iter().enumerate() {
        // Two keys per row: the guarded one, whose condition states nothing, and a plain one
        // beside it — "for each key, Amazon S3 performs a delete operation and returns the
        // result of that delete, success or failure, in the response", so the entry beside the
        // refused one is carried out in the same call.
        let guarded = format!("batch/guarded-{index}.txt");
        let plain = format!("batch/plain-{index}.txt");
        for key in [&guarded, &plain] {
            let stored = put_object(&router, name, key, BODY, &[]).await;
            assert_eq!(
                stored.status, 200,
                "case {case:?}: {key} must be stored first, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
        }

        let answered = delete_objects(
            &router,
            name,
            &format!(
                "<Object><Key>{guarded}</Key>{condition}</Object>\
                 <Object><Key>{plain}</Key></Object>"
            ),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a batch delete answers HTTP 200 and reports per key, got {} with \
             body {:?}",
            answered.status,
            text(&answered)
        );
        assert_eq!(
            entry_errors(&answered),
            vec![(
                guarded.clone(),
                INVALID_ARGUMENT_CODE.to_string(),
                expected_message.clone(),
            )],
            "case {case:?}: the entry must be refused for the field it states nothing in, got \
             body {:?}",
            text(&answered)
        );

        // Nothing of the guarded key was taken away, and the key beside it was.
        for (key, expected, reason) in [
            (&guarded, 200, "a refused entry must take nothing away"),
            (&plain, 404, "the entry beside it must still be carried out"),
        ] {
            let read = send_bytes(&router, "GET", &format!("/{name}/{key}"), &[], b"").await;
            assert_eq!(
                read.status, expected,
                "case {case:?}: {reason}, got GetObject {} for {key}",
                read.status
            );
        }
    }
}

#[tokio::test]
async fn a_tag_set_naming_one_key_twice_is_refused_for_the_duplicate_it_names() {
    let router = router();
    let name = "tagging-duplicate-keys";
    bucket(&router, name).await;
    let object_key = "tagged.txt";
    let stored = put_object(&router, name, object_key, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the object to tag must be written first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along what the rule generalises over: WHICH key is duplicated (an ordinary
    // key, one in the namespace AWS keeps for its own tags, one whose characters the published
    // class admits at its edges), whether the two occurrences state the SAME value, how many
    // tags the set carries and WHERE in the set the repeat sits. A key a requester may not write
    // is the row that tells this rule from the reservation on that namespace: the set is refused
    // for the duplicate it names, not for the prefix one of its keys carries.
    let rows: [DuplicateRow; 5] = [
        (
            "one key stated twice with different values",
            &[("team", "s3"), ("team", "storage")],
            "team",
        ),
        (
            "one key stated twice with the same value",
            &[("team", "s3"), ("team", "s3")],
            "team",
        ),
        (
            "a repeat after several distinct keys",
            &[
                ("owner", "platform"),
                ("tier", "gold"),
                ("owner", "network"),
            ],
            "owner",
        ),
        (
            "a key in the namespace AWS keeps for its own tags, stated twice",
            &[("aws:reserved", "one"), ("aws:reserved", "two")],
            "aws:reserved",
        ),
        (
            "a key carrying the punctuation a tag key may hold, stated twice",
            &[("cost/centre-7", "alpha"), ("cost/centre-7", "beta")],
            "cost/centre-7",
        ),
    ];

    for (case, tags, duplicated) in rows {
        let owned: Vec<(String, String)> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let document = tagging_payload(&owned);
        for (call, address) in [
            ("PutBucketTagging", format!("/{name}?tagging")),
            (
                "PutObjectTagging",
                format!("/{name}/{object_key}?tagging"),
            ),
        ] {
            let refused = send(&router, "PUT", &address, &[], &document).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} on {call}: expected HTTP 400, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_code(),
                INVALID_TAG_CODE,
                "case {case:?} on {call}: expected the code {INVALID_TAG_CODE:?}, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                DUPLICATE_TAG_KEY_MESSAGE,
                "case {case:?} on {call}: expected the fixed sentence S3 words a duplicated key \
                 with, got {:?}",
                refused.error_message()
            );
            assert_eq!(
                refused.element("TagKey").as_deref(),
                Some(duplicated),
                "case {case:?} on {call}: the envelope must name the duplicated key, got {:?} in \
                 {:?}",
                refused.element("TagKey"),
                text(&refused)
            );
        }
    }
}

#[tokio::test]
async fn a_discontinued_email_grantee_names_the_method_and_the_resource_type_it_was_refused_against()
{
    let router = router();
    // A Region the discontinuation names, which is what makes the refusal the 405 rather than
    // the unresolvable-grantee 400 — both bounds of the published list and one inside it.
    let regions = [
        EMAIL_GRANTEE_DISCONTINUED_REGIONS[0],
        EMAIL_GRANTEE_DISCONTINUED_REGIONS[EMAIL_GRANTEE_DISCONTINUED_REGIONS.len() / 2],
        EMAIL_GRANTEE_DISCONTINUED_REGIONS[EMAIL_GRANTEE_DISCONTINUED_REGIONS.len() - 1],
    ];

    for (index, region) in regions.iter().enumerate() {
        let name = format!("acl-email-method-{index}");
        // ACLs affect permissions only under `ObjectWriter`: a bucket is created with
        // `BucketOwnerEnforced`, where every ACL write is refused for the posture instead.
        let created = super::bucket_lifecycle::create_bucket(
            &router,
            &name,
            (*region != "us-east-1").then_some(region),
            None,
        )
        .await;
        assert_eq!(
            created.status, 200,
            "the bucket must be created first in {region}, got {} with body {:?}",
            created.status,
            text(&created)
        );
        let enabled = super::bucket_ownership_controls::put_ownership_controls(
            &router,
            &name,
            &["ObjectWriter"],
        )
        .await;
        assert_eq!(
            enabled.status, 200,
            "the bucket must take the ownership setting that enables ACLs, got {} with body {:?}",
            enabled.status,
            text(&enabled)
        );

        // The rows differ along the OPERATION the grant header rides on, and so along the verb
        // the envelope's `<Method>` must report: the object write that names an ACL beside the
        // bytes it stores, and the ACL write of the `?acl` sub-resource itself — which names its
        // ACL in the grant header alone and so carries no body.
        let rows: [(&str, &str, String, &[u8]); 2] = [
            (
                "PutObject",
                "PUT",
                format!("/{name}/granted-{index}.bin"),
                BODY,
            ),
            (
                "PutObjectAcl",
                "PUT",
                format!("/{name}/granted-{index}.bin?acl"),
                b"",
            ),
        ];
        // The ACL write needs an object to write an ACL of.
        let stored = put_object(&router, &name, &format!("granted-{index}.bin"), BODY, &[]).await;
        assert_eq!(
            stored.status, 200,
            "the object must be stored first, got {} with body {:?}",
            stored.status,
            text(&stored)
        );

        for (call, method, address, body) in rows {
            let refused = send_bytes(
                &router,
                method,
                &address,
                &[(
                    "x-amz-grant-read",
                    "emailAddress=\"grantee@example.com\"",
                )],
                body,
            )
            .await;
            let case = format!("{call} in {region}");
            assert_eq!(
                refused.status, METHOD_NOT_ALLOWED_STATUS,
                "case {case:?}: expected HTTP {METHOD_NOT_ALLOWED_STATUS}, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_code(),
                METHOD_NOT_ALLOWED_CODE,
                "case {case:?}: expected the code {METHOD_NOT_ALLOWED_CODE:?}, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                METHOD_NOT_ALLOWED_MESSAGE,
                "case {case:?}: expected the fixed sentence that code publishes, got {:?}",
                refused.error_message()
            );
            // The pair that says WHICH method and which resource class: the verb the request
            // was made with, and the access control list it was refused against.
            assert_eq!(
                refused.element("Method").as_deref(),
                Some(method),
                "case {case:?}: the envelope must report the method it refused, got {:?} in {:?}",
                refused.element("Method"),
                text(&refused)
            );
            assert_eq!(
                refused.element("ResourceType").as_deref(),
                Some(ACL_RESOURCE_TYPE),
                "case {case:?}: the envelope must report the resource class it refused the \
                 method against, got {:?} in {:?}",
                refused.element("ResourceType"),
                text(&refused)
            );
        }
    }
}

#[tokio::test]
async fn a_part_write_carrying_an_object_only_header_is_refused_for_that_header() {
    let router = router();
    let name = "part-write-object-headers";
    bucket(&router, name).await;
    let source_key = "copy-source.bin";
    let stored = put_object(&router, name, source_key, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along the VALUE the header carries — the two forms a redirect location
    // takes ("if the value is prefixed by `/`, `http://` or `https://`", the shapes
    // `WebsiteRedirectLocation` publishes) — crossed with the two part writes that bind no
    // member for it.
    let values: [(&str, &str); 3] = [
        ("a redirect within the bucket", "/elsewhere/index.html"),
        ("an absolute redirect", "https://example.invalid/page"),
        ("a plain http redirect", "http://example.invalid/page"),
    ];

    for (index, (case, value)) in values.iter().enumerate() {
        let key = format!("part-written-{index}.bin");
        let upload_id = initiate(&router, name, &key).await;
        // (which part write, the query it is addressed with, the extra headers it carries)
        let writes: [PartWrite; 2] = [
            (
                "UploadPart",
                format!("?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
                vec![(WEBSITE_REDIRECT_LOCATION_HEADER, value)],
            ),
            (
                "UploadPartCopy",
                format!("?partNumber=1&uploadId={upload_id}&x-id=UploadPartCopy"),
                vec![
                    ("x-amz-copy-source", "part-write-object-headers/copy-source.bin"),
                    (WEBSITE_REDIRECT_LOCATION_HEADER, value),
                ],
            ),
        ];
        for (call, query, headers) in writes {
            let refused = send_bytes(
                &router,
                "PUT",
                &format!("/{name}/{key}{query}"),
                &headers,
                BODY,
            )
            .await;
            let case = format!("{case} on {call}");
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400 for a header the operation binds no member \
                 of, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_code(),
                INVALID_ARGUMENT_CODE,
                "case {case:?}: expected the code {INVALID_ARGUMENT_CODE:?}, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                format!("{WEBSITE_REDIRECT_LOCATION_HEADER} header is not supported for this \
                         operation."),
                "case {case:?}: the sentence must name the header the caller has to drop, got \
                 {:?}",
                refused.error_message()
            );
            assert_eq!(
                refused.element("ArgumentName").as_deref(),
                Some(WEBSITE_REDIRECT_LOCATION_HEADER),
                "case {case:?}: the envelope must name the header it refused, got {:?} in {:?}",
                refused.element("ArgumentName"),
                text(&refused)
            );
            assert_eq!(
                refused.element("ArgumentValue").as_deref(),
                Some(*value),
                "case {case:?}: the envelope must echo the value as sent, got {:?} in {:?}",
                refused.element("ArgumentValue"),
                text(&refused)
            );
        }
    }
}

#[tokio::test]
async fn a_declared_digest_that_is_no_digest_is_refused_naming_the_header_that_carried_it() {
    let router = router();
    let name = "part-write-checksum-headers";
    bucket(&router, name).await;

    // (case, the algorithm the hint names, the header carrying the value, the value, the header
    // the refusal must name). Every row names an algorithm in the hint that the value was NOT
    // computed under, which is the condition the hint's own refusal is about; the rows differ
    // along WHICH algorithm's header carried the value, the way it fails to be a digest (text
    // outside Base64's alphabet, Base64 of the wrong width), and — the last row — a value that
    // IS a digest, which is where the hint's own refusal still answers.
    //
    // The widths come from each algorithm's digest: `CRC32` is 4 bytes, `CRC64NVME` 8 and
    // `SHA256` 32 (`smithy_query(query="shape",shape="ChecksumAlgorithm")` names the
    // algorithms; the widths are each algorithm's own).
    let rows: [(&str, &str, &str, &str, &str); 5] = [
        (
            "a crc64nvme value outside Base64's alphabet",
            "CRC32",
            "x-amz-checksum-crc64nvme",
            "not-base64!!",
            "x-amz-checksum-crc64nvme",
        ),
        (
            "a crc64nvme value of the wrong width",
            "CRC32",
            "x-amz-checksum-crc64nvme",
            "AAAA",
            "x-amz-checksum-crc64nvme",
        ),
        (
            "a crc32 value of the wrong width",
            "SHA256",
            "x-amz-checksum-crc32",
            "AAAAAAAAAAA=",
            "x-amz-checksum-crc32",
        ),
        (
            "a sha256 value outside Base64's alphabet",
            "CRC32",
            "x-amz-checksum-sha256",
            "????????",
            "x-amz-checksum-sha256",
        ),
        (
            "a well-formed value under another algorithm",
            "CRC32",
            "x-amz-checksum-crc64nvme",
            "AAAAAAAAAAA=",
            "x-amz-sdk-checksum-algorithm",
        ),
    ];

    for (index, (case, hint, header, value, named)) in rows.iter().enumerate() {
        let key = format!("checksummed-{index}.bin");
        let upload_id = initiate(&router, name, &key).await;
        let refused = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
            &[("x-amz-sdk-checksum-algorithm", hint), (header, value)],
            BODY,
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST_CODE,
            "case {case:?}: expected the code {INVALID_REQUEST_CODE:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            format!("Value for {named} header is invalid."),
            "case {case:?}: the sentence must name the header at fault, got {:?}",
            refused.error_message()
        );
    }
}
