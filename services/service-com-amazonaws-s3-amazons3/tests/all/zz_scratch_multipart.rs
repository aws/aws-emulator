// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the WHOLE-OBJECT checksum of an upload assembled from SEVERAL parts.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour rather than any handler's internals.
//!
//! The same rule [`super::multipart_completion_object_checksum_values`] states over one part,
//! asserted where the object is assembled from MORE THAN ONE: the checksum a completion declares
//! is judged against the object the manifest's parts assemble into, so a digest taken over parts
//! the manifest does not name, and a digest taken over bytes a part no longer holds, are each
//! refused 400 `BadDigest` while the upload stays in progress.
//!
//! The rows differ along which parts the manifest names and which bytes the declared digest was
//! taken over.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_part_checksums::digest;
use super::object_and_tagging_roundtrip::{bucket, text};

/// "Part size: 5 MiB to 5 GiB. There is no minimum size limit on the last part of your multipart
/// upload" (Amazon S3 User Guide, *Amazon S3 multipart upload limits*) — the size every part but
/// the last of a completed upload has to reach.
const MIN_PART_BYTES: usize = 5 * 1024 * 1024;

/// The code S3 answers a declared digest that does not describe what it received with.
const BAD_DIGEST: &str = "BadDigest";

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>` — `UploadPart`, answering the entity tag.
async fn upload_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    number: i32,
    body: &[u8],
) -> String {
    let uploaded: Answer = send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?partNumber={number}&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        body,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "uploading part {number} must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    uploaded
        .header("etag")
        .expect("a part upload must report an ETag header")
}

/// One row: which parts the manifest names, the bytes the declared digest is taken over,
/// whether part one is re-uploaded with other bytes before the completion, and whether the
/// completion is served.
struct Row {
    case: &'static str,
    named: Vec<i32>,
    digested: Vec<u8>,
    replace: bool,
    served: bool,
}

#[tokio::test]
async fn a_declared_checksum_is_judged_against_the_parts_the_manifest_names() {
    let first = vec![b'a'; MIN_PART_BYTES];
    let second = b"the last part, under the minimum size".to_vec();
    let replacement = vec![b'z'; MIN_PART_BYTES];

    let rows: Vec<Row> = vec![
        Row {
            case: "both parts named, the digest of both",
            named: vec![1, 2],
            digested: [first.clone(), second.clone()].concat(),
            replace: false,
            served: true,
        },
        Row {
            case: "only the first named, the digest of both",
            named: vec![1],
            digested: [first.clone(), second.clone()].concat(),
            replace: false,
            served: false,
        },
        Row {
            case: "only the first named, the digest of that part",
            named: vec![1],
            digested: first.clone(),
            replace: false,
            served: true,
        },
        Row {
            case: "part one replaced, the digest of the bytes it no longer holds",
            named: vec![1, 2],
            digested: [first.clone(), second.clone()].concat(),
            replace: true,
            served: false,
        },
        Row {
            case: "part one replaced, the digest of the bytes it now holds",
            named: vec![1, 2],
            digested: [replacement.clone(), second.clone()].concat(),
            replace: true,
            served: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = router();
        let name = "multipart-many-part-checksum-bucket";
        bucket(&router, name).await;
        let key = format!("assembled/{index}.bin");
        let initiated = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploads"),
            &[
                ("x-amz-checksum-algorithm", "CRC32C"),
                ("x-amz-checksum-type", "FULL_OBJECT"),
            ],
            "",
        )
        .await;
        assert_eq!(
            initiated.status, 200,
            "case {case:?}: the initiation must answer HTTP 200, got {} with body {:?}",
            initiated.status,
            text(&initiated)
        );
        let upload_id = initiated
            .element("UploadId")
            .unwrap_or_else(|| panic!("case {case:?}: an initiation must report an UploadId"));

        let mut etags = [
            upload_part(&router, name, &key, &upload_id, 1, &first).await,
            upload_part(&router, name, &key, &upload_id, 2, &second).await,
        ];
        if row.replace {
            etags[0] = upload_part(&router, name, &key, &upload_id, 1, &replacement).await;
        }

        let mut payload = String::from("<CompleteMultipartUpload>");
        for number in &row.named {
            let etag = &etags[usize::try_from(*number - 1).expect("a part number")];
            payload.push_str(&format!(
                "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag></Part>"
            ));
        }
        payload.push_str("</CompleteMultipartUpload>");

        let declared = digest("CRC32C", &row.digested);
        let answered = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &[
                ("x-amz-checksum-crc32c", declared.as_str()),
                // The declared value is the digest of the WHOLE object, so the completion
                // states the composition it belongs to: the type the upload was created with
                // ([`super::multipart_completion_object_checksum_values`] pins that rule).
                ("x-amz-checksum-type", "FULL_OBJECT"),
            ],
            &payload,
        )
        .await;
        let body = text(&answered);
        if row.served {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected the completion to answer HTTP 200, got {} with body \
                 {body:?}",
                answered.status
            );
            assert_eq!(
                answered.element("ChecksumCRC32C").as_deref(),
                Some(declared.as_str()),
                "case {case:?}: expected the completion to report the digest it verified, got {:?}",
                answered.element("ChecksumCRC32C")
            );
            continue;
        }
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected the completion to be refused 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            BAD_DIGEST,
            "case {case:?}: expected the code {BAD_DIGEST}, got {:?} in body {body:?}",
            answered.error_code()
        );
        let read = send(&router, "HEAD", &format!("/{name}/{key}"), &[], "").await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused completion must store no object, got {} for the read",
            read.status
        );
    }
}
