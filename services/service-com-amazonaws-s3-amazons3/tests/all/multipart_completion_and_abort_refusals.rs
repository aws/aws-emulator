// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what the close of the multipart loop REFUSES, and for the reads of an
//! object a completion assembled.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (status, error code, `<Message>`, bound headers, payload elements) rather
//! than any handler's internals.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! 1. A `Part` entry of the completion's list has to SPELL both of the elements that identify
//!    the part: an entry leaving out its `ETag`, its `PartNumber` or both does not validate
//!    against the schema S3 publishes for this payload, which is 400 `MalformedXML` with that
//!    code's own sentence — whichever element is missing, wherever in the list the entry sits,
//!    and whether the part was written by an upload or by a server-side copy.
//! 2. A completion whose DOCUMENT names NO part does not validate against the schema S3
//!    publishes for this payload, which requires at least one `Part`: 400 `MalformedXML` with
//!    that code's own sentence, whatever shape the container that names none has. A request
//!    that carried no document at all is the other half of that class and earns the refusal
//!    [`super::multipart_completion_absent_part_list`] pins.
//! 3. An `x-amz-mp-object-size` that is not the size the named parts come to is 400
//!    `InvalidRequest` naming the header and BOTH byte counts — the one declared and the one
//!    computed — whichever side of the real size the declared value falls on.
//! 4. A completion whose `Checksum*` member names an algorithm the upload was not created
//!    with asks for a digest of a kind the object has none of: 400 `InvalidRequest` naming the
//!    kind the upload was created with (`null` for an upload created with none) and the kind
//!    the completion named. A member under the object's OWN algorithm is judged by its value
//!    instead, so the right value completes and a wrong one is still `BadDigest`.
//! 5. The `Location` a completion publishes names the assembled object with the whole key as
//!    ONE form-encoded component: every character outside the unreserved set as `%XX`, the `/`
//!    of a key prefix included, and a space as `+`.
//! 6. A part-scoped read addresses the parts of the ASSEMBLED object by position: a completion
//!    naming a subset of the uploaded parts discards the rest, and `GetObject` / `HeadObject`
//!    with `partNumber` answer the parts of what was assembled for 1..`PartsCount` — whatever
//!    numbers those parts were uploaded under — and 416 `InvalidPartNumber` above that count.
//! 7. A part-scoped read reports a per-part checksum only for an object whose checksum is
//!    COMPOSED of its parts' digests; an object carrying a whole-object (`FULL_OBJECT`)
//!    checksum holds no digest of any part of it, so such a read reports none.
//! 8. A call on one multipart upload that states no object KEY addresses no object, and is
//!    refused 400 `InvalidRequest` 'A key must be specified' — for every method of the loop,
//!    never served as the bucket-level call bound to the same method and the bare path.
//! 9. An abort naming `x-amz-if-match-initiated-time` discards the upload only if it was
//!    initiated at that instant: another instant is 412 `PreconditionFailed` and leaves the
//!    upload in progress with every part it held.

use aws_smithy_types::base64;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{head_bucket, router, send, Answer};
use super::multipart_part_checksums::{digest, initiate};
use super::multipart_part_copy::upload_part_copy;
use super::multipart_upload_completion::{complete, completion_payload, upload_part};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// "Part size: 5 MiB to 5 GiB. There is no minimum size limit on the last part of your
/// multipart upload" (Amazon S3 User Guide, *Amazon S3 multipart upload limits*) — every part
/// but the last of a completed list has to reach this size, so a case that completes several
/// parts sizes all but its last one here.
const MIN_MULTIPART_PART_BYTES: usize = 5 * 1024 * 1024;

/// The code S3 answers a request whose content it cannot carry out as given (Amazon S3 *Error
/// responses*, list of error codes).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a payload that does not validate against the schema it publishes, and
/// that code's own fixed sentence, from the same published list.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// `len` bytes that depend on `seed`, so each part of each case carries its own bytes.
fn filler(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|index| (index as u8).wrapping_mul(37).wrapping_add(seed))
        .collect()
}

/// `GET /<bucket>/<key>?uploadId=<id>&x-id=ListParts` — `ListParts`, which is how every case
/// here asks whether the upload a refusal named is still in progress with its parts.
async fn list_parts(router: &MultiServiceRouter, name: &str, key: &str, upload_id: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
        &[],
        "",
    )
    .await
}

/// How many `<Part>` elements a read reports.
fn reported_parts(answer: &Answer) -> usize {
    text(answer).matches("<Part>").count()
}

/// The parts-list payload for one entry, spelling only the elements `elements` names — which
/// is how a case leaves `ETag`, `PartNumber` or both OUT of the entry.
fn part_entry(part_number: Option<i32>, etag: Option<&str>) -> String {
    let mut entry = String::from("<CompleteMultipartUpload><Part>");
    if let Some(number) = part_number {
        entry.push_str(&format!("<PartNumber>{number}</PartNumber>"));
    }
    if let Some(etag) = etag {
        entry.push_str(&format!("<ETag>{etag}</ETag>"));
    }
    entry.push_str("</Part></CompleteMultipartUpload>");
    entry
}

/// RULE (1): an entry of the completion's part list that leaves out either of the elements
/// identifying the part does not validate against the published schema, which is 400
/// `MalformedXML` — and the upload keeps every part it held.
///
/// The rows differ along WHICH element the entry leaves out, WHERE in the list the entry sits,
/// and HOW the part it names was written: by `UploadPart` or by `UploadPartCopy`, whose
/// answer carries the tag inside a `CopyPartResult`.
#[tokio::test]
async fn a_part_entry_missing_an_identifying_element_is_refused_for_the_schema() {
    let router = router();
    let name = "mpu-schema-refusals";
    bucket(&router, name).await;

    // The source of the COPIED part, written whole so a copy of it has bytes to take.
    let source_key = "sources/copied-part.bin";
    let source_bytes = filler(MIN_MULTIPART_PART_BYTES, 11);
    let written = put_object(&router, name, source_key, &source_bytes, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the copy source must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, whether the second part is a COPY, the payload built from the two tags)
    type Row = (&'static str, bool, fn(&str, &str) -> String);
    let rows: [Row; 6] = [
        (
            "the only entry carries no ETag",
            false,
            |_, _| part_entry(Some(1), None),
        ),
        (
            "the only entry carries no PartNumber",
            false,
            |first, _| part_entry(None, Some(first)),
        ),
        (
            "the only entry carries neither element",
            false,
            |_, _| part_entry(None, None),
        ),
        (
            "the SECOND of two entries carries no ETag",
            false,
            |first, _| {
                format!(
                    "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber>\
                     <ETag>{first}</ETag></Part><Part><PartNumber>2</PartNumber></Part>\
                     </CompleteMultipartUpload>"
                )
            },
        ),
        (
            "the FIRST of two entries carries no PartNumber",
            false,
            |first, second| {
                format!(
                    "<CompleteMultipartUpload><Part><ETag>{first}</ETag></Part>\
                     <Part><PartNumber>2</PartNumber><ETag>{second}</ETag></Part>\
                     </CompleteMultipartUpload>"
                )
            },
        ),
        (
            "the entry naming a COPIED part carries no ETag",
            true,
            |first, _| {
                format!(
                    "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber>\
                     <ETag>{first}</ETag></Part><Part><PartNumber>2</PartNumber></Part>\
                     </CompleteMultipartUpload>"
                )
            },
        ),
    ];

    for (index, (case, copied, payload)) in rows.iter().enumerate() {
        let key = format!("schema/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key, &[]).await;
        let first = upload_part(
            &router,
            name,
            &key,
            &upload_id,
            1,
            &filler(MIN_MULTIPART_PART_BYTES, index as u8),
        )
        .await;
        let second = match copied {
            true => {
                let copy = upload_part_copy(
                    &router,
                    name,
                    &key,
                    &upload_id,
                    2,
                    &format!("/{name}/{source_key}"),
                    &[],
                )
                .await;
                copy.element("ETag").unwrap_or_else(|| {
                    panic!("case {case:?}: a copied part must report an ETag, got {:?}", text(&copy))
                })
            }
            false => upload_part(&router, name, &key, &upload_id, 2, b"the tail bytes").await,
        };

        let refused = complete(&router, name, &key, &upload_id, &payload(&first, &second), &[]).await;
        assert_eq!(
            refused.status, 400,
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
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
        // Nothing was assembled, and the upload still holds both parts.
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused completion must store no object, got {} with body {:?}",
            read.status,
            text(&read)
        );
        let parts = list_parts(&router, name, &key, &upload_id).await;
        assert_eq!(
            reported_parts(&parts),
            2,
            "case {case:?}: the upload must still hold both parts, got body {:?}",
            text(&parts)
        );
    }

    // And the control: the same list with both elements on every entry assembles the object.
    let key = "schema/complete/assembled.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    let first = upload_part(
        &router,
        name,
        key,
        &upload_id,
        1,
        &filler(MIN_MULTIPART_PART_BYTES, 99),
    )
    .await;
    let second = upload_part(&router, name, key, &upload_id, 2, b"the tail bytes").await;
    let completed = complete(
        &router,
        name,
        key,
        &upload_id,
        &completion_payload(&[(1, first), (2, second)]),
        &[],
    )
    .await;
    assert_eq!(
        completed.status,
        200,
        "case \"every entry carries both elements\": expected HTTP 200, got {} with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// RULE (2): a completion whose document names no part at all is refused for the payload's
/// schema — 400 `MalformedXML` with that code's fixed sentence — whatever shape the container
/// that names none has.
#[tokio::test]
async fn a_completion_naming_no_part_is_refused_for_the_part_list() {
    let router = router();
    let name = "mpu-no-part-list";
    bucket(&router, name).await;

    let rows: [(&str, &str); 3] = [
        ("an empty container", "<CompleteMultipartUpload></CompleteMultipartUpload>"),
        ("a self-closed container", "<CompleteMultipartUpload/>"),
        (
            "a container carrying only whitespace",
            "<CompleteMultipartUpload>\n  \n</CompleteMultipartUpload>",
        ),
    ];

    for (index, (case, payload)) in rows.iter().enumerate() {
        let key = format!("no-parts/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key, &[]).await;
        let etag = upload_part(&router, name, &key, &upload_id, 1, b"a handful of bytes").await;
        let refused = complete(&router, name, &key, &upload_id, payload, &[]).await;
        assert_eq!(
            refused.status, 400,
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
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
        // The upload is untouched, so the same completion succeeds once it names the part.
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

/// RULE (3): a declared object size that is not the assembled size is refused naming the
/// header and both byte counts.
///
/// The rows differ along WHERE the declared value falls relative to the real size: one byte
/// over, one byte under, zero, and far above — and the row that declares the real size
/// completes.
#[tokio::test]
async fn a_declared_object_size_that_is_not_the_assembled_size_names_both_counts() {
    let router = router();
    let name = "mpu-object-size";
    bucket(&router, name).await;

    let body = b"the bytes one part carries".to_vec();
    let assembled = body.len() as i64;
    let rows: [(&str, i64); 4] = [
        ("one byte over the parts' total", assembled + 1),
        ("one byte under the parts' total", assembled - 1),
        ("no bytes at all", 0),
        ("far above the parts' total", assembled * 1_000),
    ];

    for (index, (case, declared)) in rows.iter().enumerate() {
        let key = format!("object-size/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key, &[]).await;
        let etag = upload_part(&router, name, &key, &upload_id, 1, &body).await;
        let stated = declared.to_string();
        let refused = complete(
            &router,
            name,
            &key,
            &upload_id,
            &completion_payload(&[(1, etag)]),
            &[("x-amz-mp-object-size", stated.as_str())],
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
            INVALID_REQUEST,
            "case {case:?}: expected the wire code {INVALID_REQUEST:?}, got {:?}",
            refused.error_code()
        );
        let expected = format!(
            "The provided 'x-amz-mp-object-size' header value {declared} does not match what \
             was computed: {assembled}"
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }

    // And the size the parts really come to completes the same upload.
    let key = "object-size/matching/assembled.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    let etag = upload_part(&router, name, key, &upload_id, 1, &body).await;
    let stated = assembled.to_string();
    let completed = complete(
        &router,
        name,
        key,
        &upload_id,
        &completion_payload(&[(1, etag)]),
        &[("x-amz-mp-object-size", stated.as_str())],
    )
    .await;
    assert_eq!(
        completed.status,
        200,
        "case \"the size the parts come to\": expected HTTP 200, got {} with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// RULE (4): a completion's checksum member under an algorithm the upload was not created
/// with is refused for the KIND, naming both kinds; one under the object's own algorithm is
/// judged by its VALUE.
///
/// The rows differ along the algorithm the upload was CREATED with — none, and three the
/// model publishes — and the algorithm the completion names.
#[tokio::test]
async fn a_checksum_under_another_algorithm_is_refused_for_the_kind() {
    let router = router();
    let name = "mpu-checksum-kind";
    bucket(&router, name).await;

    let body = b"the bytes the upload assembles".to_vec();
    // (case, the algorithm the initiation names, the algorithm the completion names, the
    // `expected`/`actual` pair the sentence must state)
    let rows: [(&str, Option<&str>, &str, &str, &str); 5] = [
        (
            "no algorithm at create, SHA512 at completion",
            None,
            "SHA512",
            "null",
            "sha512",
        ),
        (
            "no algorithm at create, SHA256 at completion",
            None,
            "SHA256",
            "null",
            "sha256",
        ),
        (
            "CRC32 at create, SHA256 at completion",
            Some("CRC32"),
            "SHA256",
            "crc32",
            "sha256",
        ),
        (
            "SHA256 at create, CRC32 at completion",
            Some("SHA256"),
            "CRC32",
            "sha256",
            "crc32",
        ),
        (
            "CRC64NVME at create, XXHASH64 at completion",
            Some("CRC64NVME"),
            "XXHASH64",
            "crc64nvme",
            "xxhash64",
        ),
    ];

    for (index, (case, created_with, named, expected, actual)) in rows.iter().enumerate() {
        let key = format!("checksum-kind/{index}/assembled.bin");
        let create_headers: Vec<(&str, &str)> = created_with
            .map(|algorithm| vec![("x-amz-checksum-algorithm", algorithm)])
            .unwrap_or_default();
        let upload_id = initiate(&router, name, &key, &create_headers).await;
        let etag = upload_part(&router, name, &key, &upload_id, 1, &body).await;
        // The part's own checksum, which a COMPOSED upload requires on every entry of the
        // list — so what the row is about is the OBJECT-level member alone.
        let part_checksum = created_with.map(|algorithm| {
            (
                format!("Checksum{algorithm}"),
                digest(algorithm, &body),
            )
        });
        let payload = super::multipart_upload_completion::checksummed_completion_payload(&[(
            1,
            etag,
            part_checksum,
        )]);
        let header = format!("x-amz-checksum-{}", named.to_ascii_lowercase());
        let value = digest(named, &body);
        let refused = complete(
            &router,
            name,
            &key,
            &upload_id,
            &payload,
            &[(header.as_str(), value.as_str())],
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
            INVALID_REQUEST,
            "case {case:?}: expected the wire code {INVALID_REQUEST:?}, got {:?}",
            refused.error_code()
        );
        let sentence = format!(
            "Checksum Type mismatch occurred, expected checksum Type: {expected}, actual \
             checksum Type: {actual}"
        );
        assert_eq!(
            refused.error_message(),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            refused.error_message()
        );
    }

    // The member under the object's OWN algorithm is judged by its value instead: an upload
    // created with no algorithm stores the object under the default S3 protects every object
    // with, so a completion stating THAT digest completes and a wrong value under the same
    // member is still a digest refusal.
    let key = "checksum-kind/own-algorithm/assembled.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    let etag = upload_part(&router, name, key, &upload_id, 1, &body).await;
    let wrong = base64::encode(vec![0u8; 8]);
    let refused = complete(
        &router,
        name,
        key,
        &upload_id,
        &completion_payload(&[(1, etag.clone())]),
        &[("x-amz-checksum-crc64nvme", wrong.as_str())],
    )
    .await;
    assert_eq!(
        refused.error_code(),
        "BadDigest",
        "case \"a wrong value under the object's own algorithm\": expected a digest refusal, \
         got {:?} with body {:?}",
        refused.error_code(),
        text(&refused)
    );
    let right = digest("CRC64NVME", &body);
    let completed = complete(
        &router,
        name,
        key,
        &upload_id,
        &completion_payload(&[(1, etag)]),
        &[("x-amz-checksum-crc64nvme", right.as_str())],
    )
    .await;
    assert_eq!(
        completed.status,
        200,
        "case \"the right value under the object's own algorithm\": expected HTTP 200, got {} \
         with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// RULE (5): the `Location` a completion publishes carries the whole key as ONE form-encoded
/// component — `%XX` for every character outside the unreserved set, the `/` of a prefix
/// included, and `+` for a space.
///
/// The rows differ along the SHAPE of the key, which is what the encoding generalises over: a
/// plain name, a nested prefix, a space, characters a path cannot hold verbatim, a literal
/// `+`, and text that is not ASCII.
#[tokio::test]
async fn the_location_names_the_assembled_object_in_the_published_encoding() {
    let router = router();
    let name = "mpu-location-encoding";
    bucket(&router, name).await;

    // (case, the path a request addresses the key by, the key, the component the `Location`
    // must carry)
    let rows: [(&str, &str, &str, &str); 6] = [
        ("a plain key", "assembled.bin", "assembled.bin", "assembled.bin"),
        (
            "a nested prefix",
            "archive/2026/assembled.bin",
            "archive/2026/assembled.bin",
            "archive%2F2026%2Fassembled.bin",
        ),
        (
            "a key carrying spaces",
            "archive/two%20parts/assembled.bin",
            "archive/two parts/assembled.bin",
            "archive%2Ftwo+parts%2Fassembled.bin",
        ),
        (
            "a key carrying characters a path cannot hold verbatim",
            "quarterly%20report%20(final).bin",
            "quarterly report (final).bin",
            "quarterly+report+%28final%29.bin",
        ),
        (
            "a key carrying a literal plus",
            "a+b/assembled.bin",
            "a+b/assembled.bin",
            "a%2Bb%2Fassembled.bin",
        ),
        (
            "a key that is not ASCII",
            "caf%C3%A9/na%C3%AFve.bin",
            "café/naïve.bin",
            "caf%C3%A9%2Fna%C3%AFve.bin",
        ),
    ];

    for (case, path, key, component) in rows {
        let upload_id = initiate(&router, name, path, &[]).await;
        let etag = upload_part(&router, name, path, &upload_id, 1, b"assembled bytes").await;
        let completed = complete(
            &router,
            name,
            path,
            &upload_id,
            &completion_payload(&[(1, etag)]),
            &[],
        )
        .await;
        assert_eq!(
            completed.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            completed.status,
            text(&completed)
        );
        let location = completed
            .element("Location")
            .unwrap_or_else(|| panic!("case {case:?}: the completion published no Location"));
        assert!(
            location.ends_with(&format!("/{component}")),
            "case {case:?}: expected a Location ending in {:?}, got {location:?}",
            format!("/{component}")
        );
        // The member identifies the object, so the key it names is the key the completion
        // reports it assembled.
        assert_eq!(
            completed.element("Key").as_deref(),
            Some(key),
            "case {case:?}: expected the completion to report the key it assembled, got {:?}",
            completed.element("Key")
        );
    }
}

/// One row of the part-number table: the case, the parts to upload as `(number, bytes)`, and
/// the numbers the completion's list names of them.
struct PartNumberCase {
    case: &'static str,
    key: &'static str,
    uploaded: Vec<(i32, Vec<u8>)>,
    completed: Vec<i32>,
}

/// RULE (6): a completion keeps only the parts its list names, and a part-scoped read
/// addresses the parts of what was assembled by position.
///
/// The rows differ along what the rule generalises over: how many parts were uploaded, how
/// many of them the completion names, where the omitted part sits, and whether the numbers
/// the parts were uploaded under are consecutive or sparse.
#[tokio::test]
async fn part_number_reads_address_the_parts_of_the_assembled_object() {
    let router = router();
    let name = "mpu-part-number-reads";
    bucket(&router, name).await;

    let cases = vec![
        PartNumberCase {
            case: "three consecutive parts completed without the middle one",
            key: "subset/middle-omitted.bin",
            uploaded: vec![
                (1, filler(MIN_MULTIPART_PART_BYTES, 1)),
                (2, filler(MIN_MULTIPART_PART_BYTES, 2)),
                (3, b"the tail bytes".to_vec()),
            ],
            completed: vec![1, 3],
        },
        PartNumberCase {
            case: "three consecutive parts completed without the last one",
            key: "subset/last-omitted.bin",
            uploaded: vec![
                (1, filler(MIN_MULTIPART_PART_BYTES, 3)),
                (2, filler(MIN_MULTIPART_PART_BYTES, 4)),
                (3, b"the tail bytes".to_vec()),
            ],
            completed: vec![1, 2],
        },
        PartNumberCase {
            case: "sparsely numbered parts, all of them completed",
            key: "sparse/all.bin",
            uploaded: vec![
                (2, filler(MIN_MULTIPART_PART_BYTES, 5)),
                (7, filler(MIN_MULTIPART_PART_BYTES, 6)),
                (9, b"the tail bytes".to_vec()),
            ],
            completed: vec![2, 7, 9],
        },
        PartNumberCase {
            case: "one part at a number far above the first",
            key: "sparse/one.bin",
            uploaded: vec![(500, b"a single part".to_vec())],
            completed: vec![500],
        },
    ];

    for case in &cases {
        let PartNumberCase {
            case,
            key,
            uploaded,
            completed,
        } = case;
        let upload_id = initiate(&router, name, key, &[]).await;
        let mut tags: Vec<(i32, String)> = Vec::new();
        for (number, body) in uploaded {
            let etag = upload_part(&router, name, key, &upload_id, *number, body).await;
            tags.push((*number, etag));
        }
        let named: Vec<(i32, String)> = tags
            .iter()
            .filter(|(number, _)| completed.contains(number))
            .cloned()
            .collect();
        let answer = complete(
            &router,
            name,
            key,
            &upload_id,
            &completion_payload(&named),
            &[],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: completing must answer HTTP 200, got {} with body {:?}",
            answer.status,
            text(&answer)
        );

        // The bytes the object holds are the named parts', in the order they were named —
        // every omitted part discarded.
        let assembled: Vec<u8> = uploaded
            .iter()
            .filter(|(number, _)| completed.contains(number))
            .flat_map(|(_, body)| body.clone())
            .collect();
        let whole = get_object(&router, name, key, "", &[]).await;
        assert_eq!(
            whole.body.as_ref(),
            assembled.as_slice(),
            "case {case:?}: the object must hold the named parts alone, got {} bytes",
            whole.body.len()
        );

        // And a part-scoped read answers the parts of THAT object, addressed 1..PartsCount.
        let kept: Vec<&Vec<u8>> = uploaded
            .iter()
            .filter(|(number, _)| completed.contains(number))
            .map(|(_, body)| body)
            .collect();
        let mut first = 0usize;
        for (position, body) in kept.iter().enumerate() {
            let number = position + 1;
            let read = get_object(
                &router,
                name,
                key,
                &format!("?partNumber={number}"),
                &[],
            )
            .await;
            assert_eq!(
                read.status, 206,
                "case {case:?}, part {number}: expected HTTP 206, got {} with body {:?}",
                read.status,
                text(&read)
            );
            assert_eq!(
                read.body.as_ref(),
                body.as_slice(),
                "case {case:?}, part {number}: expected that part's own bytes, got {} bytes",
                read.body.len()
            );
            assert_eq!(
                read.element("PartsCount")
                    .or_else(|| read.header("x-amz-mp-parts-count")),
                Some(kept.len().to_string()),
                "case {case:?}, part {number}: expected a parts count of {}, got {:?}",
                kept.len(),
                read.header("x-amz-mp-parts-count")
            );
            let expected_range = format!(
                "bytes {first}-{}/{}",
                first + body.len() - 1,
                assembled.len()
            );
            assert_eq!(
                read.header("content-range").as_deref(),
                Some(expected_range.as_str()),
                "case {case:?}, part {number}: expected {expected_range:?}, got {:?}",
                read.header("content-range")
            );
            // A HEAD of the same part describes exactly what that GET returned.
            let headed = send(
                &router,
                "HEAD",
                &format!("/{name}/{key}?partNumber={number}"),
                &[],
                "",
            )
            .await;
            assert_eq!(
                headed.status, 206,
                "case {case:?}, part {number}: expected a HEAD to answer HTTP 206, got {}",
                headed.status
            );
            assert_eq!(
                headed.header("content-length").as_deref(),
                Some(body.len().to_string().as_str()),
                "case {case:?}, part {number}: expected a Content-Length of {}, got {:?}",
                body.len(),
                headed.header("content-length")
            );
            first += body.len();
        }

        // One past the count the object has is satisfiable by nothing.
        let above = kept.len() + 1;
        let refused = get_object(&router, name, key, &format!("?partNumber={above}"), &[]).await;
        assert_eq!(
            refused.status, 416,
            "case {case:?}, part {above}: expected HTTP 416, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            "InvalidPartNumber",
            "case {case:?}, part {above}: expected InvalidPartNumber, got {:?}",
            refused.error_code()
        );
        let headed = send(
            &router,
            "HEAD",
            &format!("/{name}/{key}?partNumber={above}"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            headed.status, 416,
            "case {case:?}, part {above}: expected a HEAD to answer HTTP 416, got {}",
            headed.status
        );
    }
}

/// RULE (7): a read narrowed to one part reports a per-part digest only for an object whose
/// checksum is COMPOSED of its parts' digests; an object carrying a whole-object checksum
/// reports none.
///
/// The rows differ along the algorithm and the type the upload was created with, which is what
/// decides the composition: a type named explicitly, the default an algorithm settles, and an
/// algorithm whose checksum is always a whole-object one.
#[tokio::test]
async fn a_part_read_reports_a_checksum_only_for_a_composed_object() {
    let router = router();
    let name = "mpu-part-read-checksums";
    bucket(&router, name).await;

    // (case, the initiation's checksum headers, the algorithm, whether the object's checksum
    // is composed of its parts')
    type ChecksumRow = (&'static str, Vec<(&'static str, &'static str)>, &'static str, bool);
    let rows: [ChecksumRow; 3] = [
        (
            "a CRC32 upload created FULL_OBJECT",
            vec![
                ("x-amz-checksum-algorithm", "CRC32"),
                ("x-amz-checksum-type", "FULL_OBJECT"),
            ],
            "CRC32",
            false,
        ),
        (
            "a CRC32 upload created with no type, which composes",
            vec![("x-amz-checksum-algorithm", "CRC32")],
            "CRC32",
            true,
        ),
        (
            "a SHA256 upload, which composes",
            vec![("x-amz-checksum-algorithm", "SHA256")],
            "SHA256",
            true,
        ),
    ];

    for (index, (case, headers, algorithm, composed)) in rows.iter().enumerate() {
        let key = format!("part-checksums/{index}/assembled.bin");
        let upload_id = initiate(&router, name, &key, headers).await;
        let parts: Vec<Vec<u8>> = vec![
            filler(MIN_MULTIPART_PART_BYTES, 20 + index as u8),
            b"the tail bytes".to_vec(),
        ];
        let mut named: Vec<super::multipart_upload_completion::NamedPart> = Vec::new();
        for (position, body) in parts.iter().enumerate() {
            let number = position as i32 + 1;
            let etag = upload_part(&router, name, &key, &upload_id, number, body).await;
            named.push((
                number,
                etag,
                Some((format!("Checksum{algorithm}"), digest(algorithm, body))),
            ));
        }
        let completed = complete(
            &router,
            name,
            &key,
            &upload_id,
            &super::multipart_upload_completion::checksummed_completion_payload(&named),
            &[],
        )
        .await;
        assert_eq!(
            completed.status, 200,
            "case {case:?}: completing must answer HTTP 200, got {} with body {:?}",
            completed.status,
            text(&completed)
        );

        let element = format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase());
        let read = get_object(
            &router,
            name,
            &key,
            "?partNumber=2",
            &[("x-amz-checksum-mode", "ENABLED")],
        )
        .await;
        assert_eq!(
            read.status, 206,
            "case {case:?}: a part read must answer HTTP 206, got {} with body {:?}",
            read.status,
            text(&read)
        );
        match composed {
            true => {
                assert_eq!(
                    read.header(&element).as_deref(),
                    Some(digest(algorithm, &parts[1]).as_str()),
                    "case {case:?}: expected the part's own digest on {element}, got {:?}",
                    read.header(&element)
                );
            }
            false => {
                assert_eq!(
                    read.header(&element),
                    None,
                    "case {case:?}: a whole-object checksum describes no part, so a part read \
                     must report none, got {:?}",
                    read.header(&element)
                );
                assert_eq!(
                    read.header("x-amz-checksum-type"),
                    None,
                    "case {case:?}: a read reporting no checksum reports no type either, got \
                     {:?}",
                    read.header("x-amz-checksum-type")
                );
            }
        }
        // A read of the WHOLE object reports the object's own checksum either way: those
        // bytes are the ones it describes.
        let whole = get_object(
            &router,
            name,
            &key,
            "",
            &[("x-amz-checksum-mode", "ENABLED")],
        )
        .await;
        assert!(
            whole.header(&element).is_some(),
            "case {case:?}: a whole-object read must report the object's checksum on \
             {element}, got none"
        );
    }
}

/// RULE (8): a call on one multipart upload that states no object key is refused for the key,
/// never served as the bucket-level call bound to the same method and the bare path.
///
/// The rows differ along the METHOD, which is what the rule generalises over: the abort, the
/// read of the parts, the completion and a part write all address their upload by `uploadId`.
#[tokio::test]
async fn an_upload_addressed_with_no_key_is_refused_for_the_key() {
    let router = router();
    let name = "mpu-empty-key";
    bucket(&router, name).await;

    // One live upload with two parts, so every row can be judged against an upload that is
    // still in progress afterwards.
    let key = "live/assembled.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    let first = upload_part(
        &router,
        name,
        key,
        &upload_id,
        1,
        &filler(MIN_MULTIPART_PART_BYTES, 42),
    )
    .await;
    let second = upload_part(&router, name, key, &upload_id, 2, b"the tail bytes").await;

    // (case, method, the query beside the upload id, the body)
    let rows: [(&str, &str, &str, &str); 4] = [
        ("the abort", "DELETE", "", ""),
        ("the read of the parts", "GET", "&x-id=ListParts", ""),
        ("the completion", "POST", "", "<CompleteMultipartUpload/>"),
        ("a part write", "PUT", "&partNumber=1&x-id=UploadPart", "bytes"),
    ];

    for (case, method, query, body) in rows {
        let refused = send(
            &router,
            method,
            &format!("/{name}/?uploadId={upload_id}{query}"),
            &[],
            body,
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
            INVALID_REQUEST,
            "case {case:?}: expected the wire code {INVALID_REQUEST:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            "A key must be specified",
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
    }

    // Nothing of the bucket or of the upload was touched by any of them: the bucket is still
    // there — the `DELETE` row addresses the same path `DeleteBucket` is bound to — and the
    // upload still holds both parts, so it completes.
    let bucket_head = head_bucket(&router, name).await;
    assert_eq!(
        bucket_head.status, 200,
        "an upload addressed with no key must leave the bucket alone, got {}",
        bucket_head.status
    );
    let parts = list_parts(&router, name, key, &upload_id).await;
    assert_eq!(
        reported_parts(&parts),
        2,
        "an upload addressed with no key must keep its parts, got body {:?}",
        text(&parts)
    );
    let completed = complete(
        &router,
        name,
        key,
        &upload_id,
        &completion_payload(&[(1, first), (2, second)]),
        &[],
    )
    .await;
    assert_eq!(
        completed.status,
        200,
        "the upload must still complete afterwards, got {} with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// `GET /<bucket>?uploads` — `ListMultipartUploads`, which is where the instant an upload was
/// initiated on is read from: the condition below is judged against it, and nothing in this
/// suite knows it otherwise.
async fn initiated_instant(router: &MultiServiceRouter, name: &str) -> String {
    let listed = send(router, "GET", &format!("/{name}?uploads"), &[], "").await;
    listed
        .element("Initiated")
        .unwrap_or_else(|| panic!("a listed upload must report an Initiated, got {:?}", text(&listed)))
}

/// RULE (9): an abort naming `x-amz-if-match-initiated-time` discards the upload only if it
/// was initiated at that instant — another instant is 412 `PreconditionFailed` and leaves the
/// upload in progress with every part it held.
#[tokio::test]
async fn a_conditional_abort_holds_only_for_the_instant_the_upload_was_initiated() {
    let router = router();
    let name = "mpu-conditional-abort";
    bucket(&router, name).await;

    let key = "conditional/assembled.bin";
    let upload_id = initiate(&router, name, key, &[]).await;
    upload_part(
        &router,
        name,
        key,
        &upload_id,
        1,
        &filler(MIN_MULTIPART_PART_BYTES, 7),
    )
    .await;
    upload_part(&router, name, key, &upload_id, 2, b"the tail bytes").await;
    let initiated = initiated_instant(&router, name).await;

    // The instants that are NOT the one the initiation recorded, which is what the condition
    // refuses: an hour off either way, and the epoch.
    let rows: [(&str, &str); 3] = [
        ("an hour later", "2031-06-01T13:00:00Z"),
        ("an hour earlier", "2019-06-01T11:00:00Z"),
        ("the epoch", "1970-01-01T00:00:00Z"),
    ];
    for (case, stated) in rows {
        let refused = send(
            &router,
            "DELETE",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &[("x-amz-if-match-initiated-time", stated)],
            "",
        )
        .await;
        assert_eq!(
            refused.status, 412,
            "case {case:?}: expected HTTP 412, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            "PreconditionFailed",
            "case {case:?}: expected PreconditionFailed, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            "At least one of the pre-conditions you specified did not hold",
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("Condition").as_deref(),
            Some("x-amz-if-match-initiated-time"),
            "case {case:?}: expected the refusal to name the header that did not hold, got {:?}",
            refused.element("Condition")
        );
        let parts = list_parts(&router, name, key, &upload_id).await;
        assert_eq!(
            reported_parts(&parts),
            2,
            "case {case:?}: a refused abort must leave the upload its parts, got body {:?}",
            text(&parts)
        );
    }

    // And the instant the initiation recorded discards it.
    let aborted = send(
        &router,
        "DELETE",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[("x-amz-if-match-initiated-time", initiated.as_str())],
        "",
    )
    .await;
    assert_eq!(
        aborted.status,
        204,
        "case \"the instant the upload was initiated on\": expected HTTP 204, got {} with body \
         {:?}",
        aborted.status,
        text(&aborted)
    );
    let parts = list_parts(&router, name, key, &upload_id).await;
    assert_eq!(
        parts.status, 404,
        "case \"the instant the upload was initiated on\": the upload must be gone, got {} \
         with body {:?}",
        parts.status,
        text(&parts)
    );
}
