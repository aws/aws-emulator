// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH of the things a `CompleteMultipartUpload`'s parts list gets
//! wrong S3 answers for, when it gets several wrong at once.
//!
//! Every assertion drives a real HTTP request through the router (the harness and the
//! completion helpers are the ones [`super::bucket_lifecycle`] and
//! [`super::multipart_upload_completion`] already own), so what is pinned is the wire
//! behaviour — status, error code, the error document's sentence and members, and what the
//! bucket holds afterwards — rather than any handler's internals.
//!
//! The rule under test, the same one every write of this service judges its request headers by
//! (`crate::service::object_write`'s header states it), applied to the `Checksum*` members a
//! completion states for ONE part: each value is read for its SHAPE first — a value that is not
//! Base64 of the width the algorithm's digest has cannot be the digest of anything, and a part
//! stating several states more than the one checksum a part carries — then COMPARED against the
//! bytes that part holds, and only after both does the composition's own requirement that every
//! part of a composed upload state its checksum answer. The `x-amz-checksum-type` the request
//! carries is judged the same way: a value the member does not publish is a header the request
//! could not state, answered before anything is assembled.
//!
//! The rows differ along what the rule generalises over: WHICH of the three a part gets wrong
//! (an unreadable value, several values, a well-formed value under another algorithm), and each
//! is driven against a list that ALSO leaves out the checksum the composed upload requires, so
//! what the row pins is which of the two is answered. The last two rows are the controls: the
//! composition requirement still answers for a list that gets nothing else wrong, and a list
//! stating the digest the part really has completes.
//!
//! One rule beyond the checksums, stated here because it is the same order: everything the
//! request DOCUMENT states about its parts is judged before what those parts COME TO, so a
//! list that both left a part's checksum out and names a part under the published minimum part
//! size is answered for the checksum, and the same list with every checksum stated is answered
//! for the size.
//!
//! The WHOLE-OBJECT checksum a completion states in a header is read the same way: its SHAPE
//! first — a value that is not Base64 of the width the algorithm's digest has is a header whose
//! value S3 cannot use at all — and only then as the statement about the object it is, compared
//! against the checksum the assembly carries whichever member carried the value.

use service_com_amazonaws_s3_amazons3::state::{composite_checksum, full_object_checksum};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_upload_completion::complete;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "completion-part-checksum-bucket";

/// The bytes the one part of every upload in this suite holds.
const PART_BODY: &[u8] = b"the bytes one part of a composed upload holds";

/// The algorithm every upload in this suite is initiated under, so its object-level checksum
/// is COMPOSED of its parts' checksums and the completion owes one per part.
const ALGORITHM: &str = "CRC32";

/// The `CompletedPart` member that algorithm's digest arrives in.
const PART_ELEMENT: &str = "ChecksumCRC32";

/// The member a digest under ANOTHER algorithm arrives in, and the algorithm it names as the
/// `x-amz-checksum-*` headers spell it (lower case), which is how a refusal about it reads.
const OTHER_ELEMENT: &str = "ChecksumSHA1";
/// See [`OTHER_ELEMENT`].
const OTHER_ALGORITHM: &str = "sha1";
/// The `ChecksumAlgorithm` value that member carries, as the model publishes it
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumAlgorithm")`) — the spelling
/// the list of submitted checksums names each value by.
const OTHER_ALGORITHM_VALUE: &str = "SHA1";

/// The request field S3 reports a refused checksum against: the checksum itself, named without
/// an algorithm — the sentence names neither the part nor the member, so the pair beside it is
/// what says which value to fix.
const CHECKSUM_ARGUMENT: &str = "Checksum";

/// The `<ArgumentValue>` such a refusal carries: the checksums submitted, each as its
/// `ChecksumAlgorithm` value, a colon, the value as sent and a semicolon, in the model's own
/// member order (`CompletedPart` declares `ChecksumCRC32` first and `ChecksumSHA1` after the
/// CRC members).
fn submitted_checksums(submitted: &[(&str, &str)]) -> String {
    submitted
        .iter()
        .map(|(algorithm, value)| format!("{algorithm}:{value};"))
        .collect()
}

/// The sentence S3 refuses a part checksum that is no digest at all, or a part stating several
/// of them, with.
const INVALID_PART_CHECKSUM_MESSAGE: &str = "Invalid Base64 or multiple checksums present in request";

/// The sentence S3 refuses a `x-amz-checksum-type` whose value it cannot use with — the
/// checksum family's own wording, which names the header and nothing of the value.
const INVALID_CHECKSUM_TYPE_MESSAGE: &str = "Value for x-amz-checksum-type header is invalid.";

/// A value no `ChecksumType` publishes
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumType")` reports
/// `[COMPOSITE, FULL_OBJECT]`).
const UNPUBLISHED_CHECKSUM_TYPE: &str = "WHOLE_OBJECT";

/// A value that is not Base64 at all, so it is the digest of nothing.
const NOT_A_DIGEST: &str = "not base64 at all!";

/// A well-formed SHA1 digest value: the Base64 of 20 zero bytes (27 characters and a pad),
/// which is the digest of no non-empty payload — so it is readable AS a digest and is not this
/// part's.
fn well_formed_sha1_of_other_bytes() -> String {
    format!("{}=", "A".repeat(27))
}

/// The sentence S3 refuses a part digest that does not describe the part's bytes with.
fn mismatched_part_checksum_message(algorithm: &str, part_number: i32) -> String {
    format!("The {algorithm} you specified for part {part_number} did not match what we received.")
}

/// The sentence S3 refuses a composed upload's completion that left one part's checksum out
/// with.
fn missing_part_checksum_message(algorithm: &str, part_number: i32) -> String {
    format!(
        "The upload was created using a {} checksum. The complete request must include the \
         checksum for each part. It was missing for part {part_number} in the request.",
        algorithm.to_ascii_lowercase()
    )
}

/// One upload of this suite: the key it is initiated under, its id, the entity tag its one part
/// answered and the digest that part really has.
struct Staged {
    key: String,
    upload_id: String,
    etag: String,
    digest: String,
}

/// Initiate an upload under [`ALGORITHM`] at `key` and upload its one part.
async fn staged(router: &MultiServiceRouter, key: &str) -> Staged {
    let initiated = send(
        router,
        "POST",
        &format!("/{BUCKET}/{key}?uploads"),
        &[("x-amz-checksum-algorithm", ALGORITHM)],
        "",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "case {key:?}: the initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        PART_BODY,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "case {key:?}: the part upload must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    Staged {
        key: key.to_string(),
        upload_id,
        etag: uploaded
            .header("etag")
            .expect("a part upload must report an ETag header"),
        digest: uploaded
            .header("x-amz-checksum-crc32")
            .expect("a part of an upload initiated under CRC32 must report its digest"),
    }
}

/// The parts list naming part 1 by `etag` and carrying the `(element, value)` pairs given.
fn parts_list(etag: &str, checksums: &[(&str, String)]) -> String {
    let mut payload = format!("<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>");
    for (element, value) in checksums {
        payload.push_str(&format!("<{element}>{value}</{element}>"));
    }
    payload.push_str("</Part></CompleteMultipartUpload>");
    payload
}

/// Assert the code, the status and the sentence `answer` carries, and that `key` holds no
/// object afterwards.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    answer: &Answer,
    code: &str,
    message: &str,
    key: &str,
) {
    let body = text(answer);
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {body:?}",
        answer.status
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?} in body {body:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
    let read = send(router, "HEAD", &format!("/{BUCKET}/{key}"), &[], "").await;
    assert_eq!(
        read.status, 404,
        "case {case:?}: a refused completion must store nothing, got {} for the read",
        read.status
    );
}

/// RULE: a part's stated digest is read for its SHAPE, then compared against the part's bytes,
/// and only then does the composed upload's own requirement that every part state its checksum
/// answer — so a list that gets two of them wrong is told about the earlier one.
#[tokio::test]
async fn a_parts_list_is_told_about_the_earlier_of_the_things_it_gets_wrong() {
    let router = router();
    bucket(&router, BUCKET).await;

    // A value that is no digest at all, on a list that also states nothing under the algorithm
    // the composition needs: the shape answers.
    let unreadable = staged(&router, "unreadable-digest.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &unreadable.key,
        &unreadable.upload_id,
        &parts_list(
            &unreadable.etag,
            &[(OTHER_ELEMENT, NOT_A_DIGEST.to_string())],
        ),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating a value that is no digest at all",
        &answered,
        "InvalidArgument",
        INVALID_PART_CHECKSUM_MESSAGE,
        &unreadable.key,
    )
    .await;
    assert_eq!(
        answered.element("ArgumentName").as_deref(),
        Some(CHECKSUM_ARGUMENT),
        "case \"a part stating a value that is no digest at all\": the document must name the \
         checksum argument, got {:?}",
        answered.element("ArgumentName")
    );
    assert_eq!(
        answered.element("ArgumentValue").as_deref(),
        Some(submitted_checksums(&[(OTHER_ALGORITHM_VALUE, NOT_A_DIGEST)]).as_str()),
        "case \"a part stating a value that is no digest at all\": the document must list the \
         checksums submitted, got {:?}",
        answered.element("ArgumentValue")
    );

    // SEVERAL digests for one part, both of them readable and one of them the part's own: a
    // part carries ONE checksum, so the pair is refused rather than either value judged.
    let several = staged(&router, "several-digests.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &several.key,
        &several.upload_id,
        &parts_list(
            &several.etag,
            &[
                (PART_ELEMENT, several.digest.clone()),
                (OTHER_ELEMENT, well_formed_sha1_of_other_bytes()),
            ],
        ),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating two digests",
        &answered,
        "InvalidArgument",
        INVALID_PART_CHECKSUM_MESSAGE,
        &several.key,
    )
    .await;
    // Both of them, in the model's member order: the argument reported is the checksum of the
    // part rather than either member, so the value lists every checksum submitted for it.
    assert_eq!(
        answered.element("ArgumentValue").as_deref(),
        Some(
            submitted_checksums(&[
                (ALGORITHM, several.digest.as_str()),
                (OTHER_ALGORITHM_VALUE, &well_formed_sha1_of_other_bytes()),
            ])
            .as_str()
        ),
        "case \"a part stating two digests\": the document must list both checksums submitted, \
         got {:?}",
        answered.element("ArgumentValue")
    );

    // A well-formed digest under ANOTHER algorithm, and nothing under the one the composition
    // needs: the value IS a digest, so it is computed over the part and compared — and that
    // comparison answers rather than the checksum the list left out.
    let other = staged(&router, "other-algorithm.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &other.key,
        &other.upload_id,
        &parts_list(
            &other.etag,
            &[(OTHER_ELEMENT, well_formed_sha1_of_other_bytes())],
        ),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating a well-formed digest under another algorithm",
        &answered,
        "BadDigest",
        &mismatched_part_checksum_message(OTHER_ALGORITHM, 1),
        &other.key,
    )
    .await;

    // The control: a list that gets nothing else wrong and states no checksum for the part is
    // told about the one the composition needs.
    let missing = staged(&router, "missing-digest.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &missing.key,
        &missing.upload_id,
        &parts_list(&missing.etag, &[]),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating no digest at all",
        &answered,
        "InvalidRequest",
        &missing_part_checksum_message(ALGORITHM, 1),
        &missing.key,
    )
    .await;
}

/// RULE: the `x-amz-checksum-type` a completion carries has to name a value the member
/// publishes, and a value it does not is answered before the upload is assembled.
#[tokio::test]
async fn a_checksum_type_outside_the_published_set_is_refused_and_assembles_nothing() {
    let router = router();
    bucket(&router, BUCKET).await;

    let staged = staged(&router, "unpublished-checksum-type.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &staged.key,
        &staged.upload_id,
        &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
        &[("x-amz-checksum-type", UNPUBLISHED_CHECKSUM_TYPE)],
    )
    .await;
    assert_refused(
        &router,
        "a completion naming a checksum type the member does not publish",
        &answered,
        "InvalidRequest",
        INVALID_CHECKSUM_TYPE_MESSAGE,
        &staged.key,
    )
    .await;
}

/// One part of a two-part upload: the entity tag it answered and the digest it really has.
struct StagedPart {
    etag: String,
    digest: String,
}

/// Initiate an upload under [`ALGORITHM`] at `key` and upload TWO parts to it, each a few
/// dozen bytes — so the first of them, which the list below does not end with, is under the
/// published minimum a part other than the last is held to.
async fn staged_two_parts(
    router: &MultiServiceRouter,
    key: &str,
) -> (String, Vec<StagedPart>) {
    let initiated = send(
        router,
        "POST",
        &format!("/{BUCKET}/{key}?uploads"),
        &[("x-amz-checksum-algorithm", ALGORITHM)],
        "",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "case {key:?}: the initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let mut parts = Vec::new();
    for number in 1..=2 {
        let uploaded = send_bytes(
            router,
            "PUT",
            &format!(
                "/{BUCKET}/{key}?partNumber={number}&uploadId={upload_id}&x-id=UploadPart"
            ),
            &[],
            PART_BODY,
        )
        .await;
        assert_eq!(
            uploaded.status,
            200,
            "case {key:?}: part {number} must answer HTTP 200, got {} with body {:?}",
            uploaded.status,
            text(&uploaded)
        );
        parts.push(StagedPart {
            etag: uploaded
                .header("etag")
                .expect("a part upload must report an ETag header"),
            digest: uploaded
                .header("x-amz-checksum-crc32")
                .expect("a part of an upload initiated under CRC32 must report its digest"),
        });
    }
    (upload_id, parts)
}

/// One part of a list this suite completes with: its number, the entity tag it answered and
/// the `(element, value)` checksum pairs the row states for it.
type ListedPart<'a> = (i32, &'a str, Vec<(&'a str, String)>);

/// The parts list naming each of `parts` in order, each with the `(element, value)` pairs the
/// row states for it.
fn multi_parts_list(parts: &[ListedPart<'_>]) -> String {
    let mut payload = String::from("<CompleteMultipartUpload>");
    for (number, etag, checksums) in parts {
        payload.push_str(&format!(
            "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag>"
        ));
        for (element, value) in checksums {
            payload.push_str(&format!("<{element}>{value}</{element}>"));
        }
        payload.push_str("</Part>");
    }
    payload.push_str("</CompleteMultipartUpload>");
    payload
}

/// The sentence S3 refuses a part other than the last one below the published minimum part
/// size with.
const ENTITY_TOO_SMALL_MESSAGE: &str = "Your proposed upload is smaller than the minimum allowed size";

/// RULE: what the request DOCUMENT states about its parts is judged before what those parts
/// COME TO — so a completion that both left a part's checksum out and names a part under the
/// published minimum part size is answered for the checksum it left out, and the same list
/// with every part's checksum stated is answered for the size.
#[tokio::test]
async fn a_list_that_left_a_checksum_out_is_told_that_before_a_part_under_the_floor() {
    let router = router();
    bucket(&router, BUCKET).await;

    // Both parts named, neither stating the checksum the composition needs: the first part is
    // also under the floor, and the checksum answers.
    let key = "missing-digest-and-small-part.txt";
    let (upload_id, parts) = staged_two_parts(&router, key).await;
    let answered = complete(
        &router,
        BUCKET,
        key,
        &upload_id,
        &multi_parts_list(&[
            (1, &parts[0].etag, Vec::new()),
            (2, &parts[1].etag, Vec::new()),
        ]),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a list leaving a checksum out and naming a part under the floor",
        &answered,
        "InvalidRequest",
        &missing_part_checksum_message(ALGORITHM, 1),
        key,
    )
    .await;

    // The control: the same list, with each part's own digest stated, is answered for the part
    // that is under the floor — so the row above is about the ORDER and not about the size
    // check having gone missing.
    let key = "small-part-with-digests.txt";
    let (upload_id, parts) = staged_two_parts(&router, key).await;
    let answered = complete(
        &router,
        BUCKET,
        key,
        &upload_id,
        &multi_parts_list(&[
            (1, &parts[0].etag, vec![(PART_ELEMENT, parts[0].digest.clone())]),
            (2, &parts[1].etag, vec![(PART_ELEMENT, parts[1].digest.clone())]),
        ]),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a list naming a part under the floor with every checksum stated",
        &answered,
        "EntityTooSmall",
        ENTITY_TOO_SMALL_MESSAGE,
        key,
    )
    .await;
}

/// RULE (the other side of it): a list stating the digest the part really has, under the
/// algorithm the upload was initiated with, completes — so every refusal above is about the
/// value and not about the member being there.
#[tokio::test]
async fn a_parts_list_stating_the_digest_the_part_really_has_completes() {
    let router = router();
    bucket(&router, BUCKET).await;

    let staged = staged(&router, "stated-correctly.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &staged.key,
        &staged.upload_id,
        &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
        &[],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"a list stating the part's own digest\": expected the completion to be served, \
         got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    let read = send(&router, "HEAD", &format!("/{BUCKET}/{}", staged.key), &[], "").await;
    assert_eq!(
        read.status, 200,
        "case \"a list stating the part's own digest\": the object must be readable afterwards, \
         got {}",
        read.status
    );
}

/// The header the `ChecksumAlgorithm` value `algorithm` arrives in on a completion: every
/// `Checksum*` member of this model binds `x-amz-checksum-` followed by the algorithm in lower
/// case (`smithy_query(query="operation",operation="CompleteMultipartUpload")` reports
/// `ChecksumCRC32 -> x-amz-checksum-crc32` and so on for all ten).
fn checksum_header(algorithm: &str) -> String {
    format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase())
}

/// The sentence S3 refuses a request header whose value it cannot use at all with: it names
/// the header the caller has to change and nothing of the value.
fn invalid_header_message(header: &str) -> String {
    format!("Value for {header} header is invalid.")
}

/// The sentence S3 refuses a whole-object checksum that IS a digest and is not the object's
/// with.
fn mismatched_object_checksum_message(algorithm: &str) -> String {
    format!(
        "The {} you specified did not match the calculated checksum.",
        algorithm.to_ascii_lowercase()
    )
}

/// A well-formed digest of the width `algorithm` produces, over bytes that are not this
/// suite's: the Base64 of as many zero bytes as the digest is wide, which is readable AS a
/// digest under that algorithm and is not the object's.
fn well_formed_digest_of_other_bytes(algorithm: &str) -> String {
    let width = ::aws_smithy_types::base64::decode(
        full_object_checksum(algorithm, b"".as_slice())
            .unwrap_or_else(|| panic!("{algorithm} must have an implementation")),
    )
    .expect("a computed checksum must be Base64")
    .len();
    ::aws_smithy_types::base64::encode(vec![0u8; width])
}

/// One row of the whole-object checksum table: the header the completion carries, the value it
/// carries in it, and the code and sentence S3 answers.
struct ObjectChecksumCase {
    case: &'static str,
    algorithm: &'static str,
    value: String,
    code: &'static str,
    message: String,
}

/// RULE: a whole-object checksum a completion states is read for its SHAPE first — a value
/// that is not Base64 of the width the named algorithm's digest has, apart from the `-<parts>`
/// suffix a composition is reported with, is a header whose value S3 cannot use at all — and
/// only then as the statement about the object it is, compared against the checksum the
/// assembly carries whichever member carried the value.
///
/// The rows differ along what the rule generalises over: WHICH member carries the value (the
/// upload's own algorithm, another algorithm), HOW it fails to be a digest (not Base64 at all,
/// Base64 of another algorithm's width, a part-count suffix that is no count), and — the two
/// controls — a readable digest under another algorithm and a readable digest under the
/// upload's own, each answered for the VALUE and named for the algorithm the object's checksum
/// is computed in.
#[tokio::test]
async fn a_whole_object_checksum_is_read_for_its_shape_before_its_kind_or_its_value() {
    let router = router();
    bucket(&router, BUCKET).await;

    let part_digest = full_object_checksum(ALGORITHM, PART_BODY)
        .unwrap_or_else(|| panic!("{ALGORITHM} must have an implementation"));
    let rows = vec![
        ObjectChecksumCase {
            case: "a value that is no Base64 at all",
            algorithm: ALGORITHM,
            value: NOT_A_DIGEST.to_string(),
            code: "InvalidRequest",
            message: invalid_header_message(&checksum_header(ALGORITHM)),
        },
        ObjectChecksumCase {
            case: "a value of another algorithm's width",
            algorithm: "SHA256",
            value: part_digest.clone(),
            code: "InvalidRequest",
            message: invalid_header_message(&checksum_header("SHA256")),
        },
        ObjectChecksumCase {
            case: "a part-count suffix that is no count",
            algorithm: ALGORITHM,
            value: format!("{part_digest}-one"),
            code: "InvalidRequest",
            message: invalid_header_message(&checksum_header(ALGORITHM)),
        },
        ObjectChecksumCase {
            case: "a readable digest under another algorithm",
            algorithm: OTHER_ALGORITHM_VALUE,
            value: well_formed_digest_of_other_bytes(OTHER_ALGORITHM_VALUE),
            code: "BadDigest",
            message: mismatched_object_checksum_message(ALGORITHM),
        },
        ObjectChecksumCase {
            case: "a readable digest that is not the object's",
            algorithm: ALGORITHM,
            value: well_formed_digest_of_other_bytes(ALGORITHM),
            code: "BadDigest",
            message: mismatched_object_checksum_message(ALGORITHM),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let key = format!("object-checksum/{index}.txt");
        let staged = staged(&router, &key).await;
        let header = checksum_header(row.algorithm);
        let answered = complete(
            &router,
            BUCKET,
            &staged.key,
            &staged.upload_id,
            &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
            &[(header.as_str(), row.value.as_str())],
        )
        .await;
        assert_refused(
            &router,
            row.case,
            &answered,
            row.code,
            &row.message,
            &staged.key,
        )
        .await;
    }
}

/// The sentence S3 refuses a header of the checksum family that names no algorithm with: it
/// names the PREFIX the suffix has to belong to and nothing of the suffix the request spelled.
const UNPUBLISHED_CHECKSUM_HEADER_MESSAGE: &str =
    "The algorithm type you specified in x-amz-checksum- header is invalid.";

/// RULE: a header of the checksum family whose suffix names no `ChecksumAlgorithm` the model
/// publishes states a digest under an algorithm nothing computes, so there is no object value
/// for it to be the checksum of: the completion is refused rather than served with the header
/// ignored, and assembles nothing.
///
/// The rows differ along HOW the suffix misses the published set — a coinage, a near-miss of a
/// published value, a digest algorithm the model does not list, and one spelled with the
/// separator a header name may not carry inside a value — while the three the family uses for
/// its own controls (`-algorithm`, `-type`, `-mode`) are not suffixes of this kind and are the
/// control row at the end.
#[tokio::test]
async fn a_checksum_header_naming_no_algorithm_is_refused_and_assembles_nothing() {
    let router = router();
    bucket(&router, BUCKET).await;

    for (index, suffix) in ["chacha20", "crc32d", "sha3-256", "crc-32"]
        .into_iter()
        .enumerate()
    {
        let case = format!("x-amz-checksum-{suffix}");
        let key = format!("unpublished-algorithm/{index}.txt");
        let staged = staged(&router, &key).await;
        let header = format!("x-amz-checksum-{suffix}");
        let answered = complete(
            &router,
            BUCKET,
            &staged.key,
            &staged.upload_id,
            &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
            &[(header.as_str(), "ImjKIA==")],
        )
        .await;
        assert_refused(
            &router,
            &case,
            &answered,
            "InvalidRequest",
            UNPUBLISHED_CHECKSUM_HEADER_MESSAGE,
            &staged.key,
        )
        .await;
    }

    // The control: the family's own `-type` control is no such suffix, so a completion carrying
    // it with the upload's own mode is served.
    let staged = staged(&router, "unpublished-algorithm/control.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &staged.key,
        &staged.upload_id,
        &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
        &[("x-amz-checksum-type", "COMPOSITE")],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"the family's own type control\": expected the completion to be served, got {} \
         with body {:?}",
        answered.status,
        text(&answered)
    );
}

/// RULE (the other side of it): the value the completion is ANSWERED with is accepted when the
/// request states it — the composition's own `-<parts>` form for an upload whose checksum is
/// composed of its parts', and the plain digest for one whose checksum is over the whole
/// object — so the refusals above are about the value and not about the member being there.
#[tokio::test]
async fn a_completion_stating_the_object_checksum_it_really_has_is_served() {
    let router = router();
    bucket(&router, BUCKET).await;

    // The COMPOSITE upload: the object's checksum is the digest of the parts' digests, reported
    // with the number of parts after a dash.
    let composed = staged(&router, "object-checksum/composed.txt").await;
    let composite = composite_checksum::<[u8]>(ALGORITHM, &[PART_BODY])
        .unwrap_or_else(|| panic!("{ALGORITHM} must have an implementation"));
    let answered = complete(
        &router,
        BUCKET,
        &composed.key,
        &composed.upload_id,
        &parts_list(&composed.etag, &[(PART_ELEMENT, composed.digest.clone())]),
        &[(
            checksum_header(ALGORITHM).as_str(),
            composite.as_str(),
        )],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"a completion stating the composition it is answered\": expected the completion \
         to be served, got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    assert_eq!(
        answered.element(PART_ELEMENT).as_deref(),
        Some(composite.as_str()),
        "case \"a completion stating the composition it is answered\": expected the composition \
         to be reported back, got {:?}",
        answered.element(PART_ELEMENT)
    );

    // The FULL_OBJECT upload: the object's checksum is the digest of the assembled bytes, with
    // no suffix at all, and a composed upload's per-part checksums are not owed.
    let key = "object-checksum/whole.txt";
    let initiated = send(
        &router,
        "POST",
        &format!("/{BUCKET}/{key}?uploads"),
        &[
            ("x-amz-checksum-algorithm", ALGORITHM),
            ("x-amz-checksum-type", "FULL_OBJECT"),
        ],
        "",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "the full-object initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let uploaded = send_bytes(
        &router,
        "PUT",
        &format!("/{BUCKET}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        PART_BODY,
    )
    .await;
    let etag = uploaded
        .header("etag")
        .expect("a part upload must report an ETag header");
    let whole = full_object_checksum(ALGORITHM, PART_BODY)
        .unwrap_or_else(|| panic!("{ALGORITHM} must have an implementation"));
    let answered = complete(
        &router,
        BUCKET,
        key,
        &upload_id,
        &parts_list(&etag, &[]),
        &[
            (checksum_header(ALGORITHM).as_str(), whole.as_str()),
            // The whole-object digest belongs to the FULL_OBJECT composition, so the completion
            // states it: a declared value is judged against the composition the request names
            // ([`super::multipart_completion_object_checksum_values`] pins that rule).
            ("x-amz-checksum-type", "FULL_OBJECT"),
        ],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"a completion stating the whole-object digest it is answered\": expected the \
         completion to be served, got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    assert_eq!(
        answered.element(PART_ELEMENT).as_deref(),
        Some(whole.as_str()),
        "case \"a completion stating the whole-object digest it is answered\": expected the \
         digest to be reported back, got {:?}",
        answered.element(PART_ELEMENT)
    );
}
