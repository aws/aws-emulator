// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the WHOLE-OBJECT checksum a `CompleteMultipartUpload` declares.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, error code, message, stored object) rather than any handler's internals.
//!
//! RULE: a completion's `x-amz-checksum-<algorithm>` header carries "the Base64 encoded …
//! checksum of the object" and "can be used as a data integrity check to verify that the data
//! received is the same data that was originally sent"
//! (`CompleteMultipartUploadRequest$ChecksumCRC32C` and its nine siblings), so a value that is
//! not the checksum the assembled object carries is refused 400 `BadDigest` — "The <algorithm>
//! you specified did not match the calculated checksum.", naming the algorithm the object's
//! checksum is computed in — and nothing is stored, while a value that IS that checksum
//! completes the upload.
//!
//! WHICH checksum of the object it is judged against is the one the composition THIS REQUEST
//! states produces: the `x-amz-checksum-type` header "determines how part-level checksums are
//! combined to create an object-level checksum for multipart objects"
//! (`CompleteMultipartUploadRequest$ChecksumType`), and a completion that states no type has
//! stated the default composition for the upload's algorithm — the composite over its parts
//! wherever the algorithm has one, and the whole object's own digest for the algorithm whose
//! checksum "is always a full object checksum" (`ChecksumCRC64NVME`). So a whole-object digest
//! declared without the `FULL_OBJECT` type it belongs to is refused even on an upload created
//! with that type (recorded behaviour).
//!
//! The rows differ along what the rule generalises over: the ALGORITHM the upload was created
//! under (one that is always a full-object checksum, two whose parts' checksums combine, a hash
//! algorithm, and none at all), the checksum TYPE the upload settled (composed over the parts or
//! taken over the whole object, each both by default and asked for), the type the COMPLETION
//! states (the upload's own or none at all), and the VALUE declared (the object's own digest, the
//! digest of other bytes, the digest under another algorithm, the composition where the object
//! carries the whole-object digest and the other way round).

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_part_checksums::digest;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The code S3 answers a declared digest that does not describe what it received with:
/// `BadDigest`, HTTP 400 (Amazon S3 *Error responses*, list of error codes).
const BAD_DIGEST: &str = "BadDigest";

/// The bytes every upload of this suite is completed from — one part, which the published
/// minimum part size does not apply to ("There is no minimum size limit on the last part of your
/// multipart upload", Amazon S3 User Guide, *Amazon S3 multipart upload limits*).
const PART: &[u8] = b"one part, completed under a declared object checksum";

/// Bytes the upload never carried, so a digest over them is a digest the object does not have
/// whatever algorithm it is taken under.
const OTHER: &[u8] = b"bytes this upload never carried";

/// The sentence S3 refuses such a value with: fixed text around the algorithm the OBJECT's
/// checksum is computed in, rendered lower case — the spelling the `x-amz-checksum-*` header
/// names carry it in. Written out here from the published wording rather than read off the
/// handler, so a wording regression fails this suite.
fn mismatch_message(algorithm: &str) -> String {
    format!(
        "The {} you specified did not match the calculated checksum.",
        algorithm.to_ascii_lowercase()
    )
}

/// The composition S3 publishes for a COMPOSITE checksum: "concatenates the … checksums … and
/// then calculates the checksum of these concatenated values", reported "with the total number
/// of parts" after a dash (Amazon S3 User Guide, *Checking object integrity*). Derived here from
/// the part's bytes rather than read back out of the service.
fn composite(algorithm: &str, parts: &[&[u8]]) -> String {
    let mut digests: Vec<u8> = Vec::new();
    for part in parts {
        digests.extend_from_slice(
            &aws_smithy_types::base64::decode(digest(algorithm, part)).expect("a Base64 digest"),
        );
    }
    format!("{}-{}", digest(algorithm, &digests), parts.len())
}

/// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload`, carrying the checksum headers a row
/// names (each absent where the row names none).
async fn initiate(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    algorithm: Option<&str>,
    requested_type: Option<&str>,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(algorithm) = algorithm {
        headers.push(("x-amz-checksum-algorithm", algorithm));
    }
    if let Some(requested) = requested_type {
        headers.push(("x-amz-checksum-type", requested));
    }
    send(router, "POST", &format!("/{name}/{key}?uploads"), &headers, "").await
}

/// One row: what the upload was created with, the `ChecksumType` the COMPLETION states (`None`
/// for one that states none), the algorithm the completion declares the object's checksum under,
/// the value it declares, and the algorithm the object's own checksum is computed in — `None`
/// where the declared value IS the checksum that composition produces and the completion is
/// served.
struct Row {
    case: &'static str,
    created_algorithm: Option<&'static str>,
    created_type: Option<&'static str>,
    completed_type: Option<&'static str>,
    declared_algorithm: &'static str,
    declared: String,
    refused_for: Option<&'static str>,
}

/// The table. Every expected value is DERIVED from the part's bytes through the hash crate that
/// implements the algorithm, so no assertion reads a value back out of the code under test.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a full-object upload, the object's own digest under the type it belongs to",
            created_algorithm: Some("CRC32C"),
            created_type: Some("FULL_OBJECT"),
            completed_type: Some("FULL_OBJECT"),
            declared_algorithm: "CRC32C",
            declared: digest("CRC32C", PART),
            refused_for: None,
        },
        Row {
            // The recorded case: the same value with no type stated is judged against the
            // default composition for the algorithm, which is the composite over the parts.
            case: "a full-object upload, the object's own digest with no type stated",
            created_algorithm: Some("CRC32C"),
            created_type: Some("FULL_OBJECT"),
            completed_type: None,
            declared_algorithm: "CRC32C",
            declared: digest("CRC32C", PART),
            refused_for: Some("CRC32C"),
        },
        Row {
            case: "a full-object upload, the digest of other bytes",
            created_algorithm: Some("CRC32C"),
            created_type: Some("FULL_OBJECT"),
            completed_type: Some("FULL_OBJECT"),
            declared_algorithm: "CRC32C",
            declared: digest("CRC32C", OTHER),
            refused_for: Some("CRC32C"),
        },
        Row {
            case: "a full-object upload, the composition over its parts",
            created_algorithm: Some("CRC32"),
            created_type: Some("FULL_OBJECT"),
            completed_type: Some("FULL_OBJECT"),
            declared_algorithm: "CRC32",
            declared: composite("CRC32", &[PART]),
            refused_for: Some("CRC32"),
        },
        Row {
            // And that same composition IS what a completion stating no type declares, so it
            // is the value that one is judged against.
            case: "a full-object upload, its parts' composition with no type stated",
            created_algorithm: Some("CRC32"),
            created_type: Some("FULL_OBJECT"),
            completed_type: None,
            declared_algorithm: "CRC32",
            declared: composite("CRC32", &[PART]),
            refused_for: None,
        },
        Row {
            case: "the algorithm that is always a full-object checksum, its own digest",
            created_algorithm: Some("CRC64NVME"),
            created_type: None,
            completed_type: None,
            declared_algorithm: "CRC64NVME",
            declared: digest("CRC64NVME", PART),
            refused_for: None,
        },
        Row {
            case: "the algorithm that is always a full-object checksum, another digest",
            created_algorithm: Some("CRC64NVME"),
            created_type: None,
            completed_type: None,
            declared_algorithm: "CRC64NVME",
            declared: digest("CRC64NVME", OTHER),
            refused_for: Some("CRC64NVME"),
        },
        Row {
            case: "a composite upload, the composition over its parts",
            created_algorithm: Some("CRC32C"),
            created_type: None,
            completed_type: None,
            declared_algorithm: "CRC32C",
            declared: composite("CRC32C", &[PART]),
            refused_for: None,
        },
        Row {
            case: "a composite upload, the whole object's digest",
            created_algorithm: Some("CRC32C"),
            created_type: None,
            completed_type: None,
            declared_algorithm: "CRC32C",
            declared: digest("CRC32C", PART),
            refused_for: Some("CRC32C"),
        },
        Row {
            case: "a composite upload under a hash algorithm, its composition",
            created_algorithm: Some("SHA256"),
            created_type: Some("COMPOSITE"),
            completed_type: Some("COMPOSITE"),
            declared_algorithm: "SHA256",
            declared: composite("SHA256", &[PART]),
            refused_for: None,
        },
        Row {
            case: "a composite upload under a hash algorithm, the whole object's digest",
            created_algorithm: Some("SHA256"),
            created_type: Some("COMPOSITE"),
            completed_type: None,
            declared_algorithm: "SHA256",
            declared: digest("SHA256", PART),
            refused_for: Some("SHA256"),
        },
        Row {
            case: "an upload created under no algorithm, a digest under another one",
            created_algorithm: None,
            created_type: None,
            completed_type: None,
            declared_algorithm: "CRC32C",
            declared: digest("CRC32C", PART),
            // Such an upload's object carries the checksum of the algorithm every object S3
            // stores is protected by, whose checksum "is always a full object checksum"
            // (`ChecksumCRC64NVME`) — so a value declared under any other algorithm is not the
            // one the object has, and the sentence names the algorithm it IS computed in.
            refused_for: Some("CRC64NVME"),
        },
        Row {
            case: "an upload created under no algorithm, its object's own digest",
            created_algorithm: None,
            created_type: None,
            completed_type: None,
            declared_algorithm: "CRC64NVME",
            declared: digest("CRC64NVME", PART),
            refused_for: None,
        },
    ]
}

#[tokio::test]
async fn a_declared_whole_object_checksum_is_verified_against_the_assembled_object() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = router();
        let name = "multipart-object-checksum-bucket";
        bucket(&router, name).await;
        let key = format!("completed/{index}.bin");

        let initiated = initiate(
            &router,
            name,
            &key,
            row.created_algorithm,
            row.created_type,
        )
        .await;
        assert_eq!(
            initiated.status,
            200,
            "case {:?}: the initiation must answer HTTP 200, got {} with body {:?}",
            row.case,
            initiated.status,
            text(&initiated)
        );
        let upload_id = initiated
            .element("UploadId")
            .unwrap_or_else(|| panic!("case {:?}: an initiation must report an UploadId", row.case));

        let uploaded = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
            &[],
            PART,
        )
        .await;
        assert_eq!(
            uploaded.status,
            200,
            "case {:?}: the part upload must answer HTTP 200, got {} with body {:?}",
            row.case,
            uploaded.status,
            text(&uploaded)
        );
        let etag = uploaded
            .header("etag")
            .unwrap_or_else(|| panic!("case {:?}: a part upload must report an ETag", row.case));

        // A completion of a COMPOSITE upload names each part's own digest, which is what its
        // object-level checksum is composed of; one of a full-object upload is asked for none.
        let manifest_digest = match (row.created_algorithm, row.created_type) {
            (Some(algorithm), Some("COMPOSITE") | None) if algorithm != "CRC64NVME" => format!(
                "<Checksum{algorithm}>{}</Checksum{algorithm}>",
                digest(algorithm, PART)
            ),
            _ => String::new(),
        };
        let payload = format!(
            "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
             {manifest_digest}</Part></CompleteMultipartUpload>"
        );
        let header = format!(
            "x-amz-checksum-{}",
            row.declared_algorithm.to_ascii_lowercase()
        );
        let mut headers: Vec<(&str, &str)> = vec![(header.as_str(), row.declared.as_str())];
        if let Some(stated) = row.completed_type {
            headers.push(("x-amz-checksum-type", stated));
        }
        let answered = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &headers,
            &payload,
        )
        .await;
        let body = text(&answered);

        let Some(computed_in) = row.refused_for else {
            assert_eq!(
                answered.status, 200,
                "case {:?}: expected the completion to answer HTTP 200, got {} with body {body:?}",
                row.case, answered.status
            );
            // And the object really is there, which is what makes the refusals below the only
            // thing that stopped the other rows.
            let read = send(&router, "HEAD", &format!("/{name}/{key}"), &[], "").await;
            assert_eq!(
                read.status, 200,
                "case {:?}: a served completion must store the object, got {} for the read",
                row.case, read.status
            );
            continue;
        };

        assert_eq!(
            answered.status, 400,
            "case {:?}: expected the completion to be refused 400, got {} with body {body:?}",
            row.case, answered.status
        );
        assert_eq!(
            answered.error_code(),
            BAD_DIGEST,
            "case {:?}: expected the code {BAD_DIGEST}, got {:?} in body {body:?}",
            row.case,
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            mismatch_message(computed_in),
            "case {:?}: expected the sentence naming {computed_in:?}, got {:?}",
            row.case,
            answered.error_message()
        );
        // Nothing was stored, and the upload is still there to be completed with the right
        // value: a refused completion assembles no object.
        let read = send(&router, "HEAD", &format!("/{name}/{key}"), &[], "").await;
        assert_eq!(
            read.status, 404,
            "case {:?}: a refused completion must store no object, got {} for the read",
            row.case, read.status
        );
        let parts = send(
            &router,
            "GET",
            &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            parts.status,
            200,
            "case {:?}: a refused completion must leave the upload in progress, got {} with body \
             {:?}",
            row.case,
            parts.status,
            text(&parts)
        );
    }
}
