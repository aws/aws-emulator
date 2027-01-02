// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ACL gate a bucket's OBJECT OWNERSHIP setting puts on every route
//! that creates an object: `PutObject`, `CopyObject` and `CreateMultipartUpload`.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire behaviour —
//! status, error code, message, and what the bucket holds afterwards.
//!
//! The rules under test, with their sources:
//!
//! * "Buckets that use this setting only accept PUT requests that don't specify an ACL or PUT
//!   requests that specify bucket owner full control ACLs, such as the
//!   `bucket-owner-full-control` canned ACL or an equivalent form of this ACL … PUT requests that
//!   contain other ACLs (for example, custom grants to certain Amazon Web Services accounts) fail
//!   and return a 400 error with the error code `AccessControlListNotSupported`"
//!   (`PutObjectRequest$ACL`, and `CopyObjectRequest$ACL` says the same of a copy). Disabling
//!   ACLs is what makes the bucket owner the owner of every object in the bucket, so the ACL such
//!   a bucket still takes is the one that leaves permissions exactly as the setting already has
//!   them. The two forms the member arrives in are read as each describes an ACL: a CANNED value
//!   names a row of the published *Canned ACL* table, which S3 composes around the object's own
//!   owner, so a row naming nobody else (`private`, `bucket-owner-read`,
//!   `bucket-owner-full-control`) is admitted and every row naming a predefined group or another
//!   account (`smithy_query(query="shape",shape="ObjectCannedACL")` for the published set) is
//!   refused; the explicit `x-amz-grant-*` headers STATE their grants, with no canned row behind
//!   them, so only exactly that owner's `FULL_CONTROL` is admitted and every other set they can
//!   describe — a lesser permission to that owner, a grant beside it, a group, another account —
//!   is one of the custom grants such a bucket refuses.
//! * The gate belongs to the WRITE, not to one operation: `CreateMultipartUpload`'s own `ACL`
//!   member is the same `x-amz-acl` header targeting the same enum, and "when you initiate a
//!   multipart upload, you specify the options you want on the finished object" — so an
//!   initiation naming an ACL the bucket does not allow is refused before any upload exists,
//!   which `ListMultipartUploads` is what shows.
//! * An ACL such a bucket admits leaves the object with the owner's `FULL_CONTROL` alone:
//!   "requests to read ACLs are still supported and return the bucket-owner-full-control ACL"
//!   (`GetObjectAcl`'s own documentation).
//! * A refusal is the published envelope: `AccessControlListNotSupported` with "The bucket
//!   does not allow ACLs" at HTTP 400 (Amazon S3 "Error responses", list of error codes), and
//!   it leaves nothing behind — no object at the key and no open upload.
//! * A bucket whose ownership setting ENABLES ACLs ("ObjectWriter") takes every one of those
//!   same ACLs, which is what makes the setting the guard rather than the value.

use service_com_amazonaws_s3_amazons3::state::{
    canonical_user_id, ACL_NOT_SUPPORTED_CODE, ACL_NOT_SUPPORTED_MESSAGE, ACL_REFUSAL_STATUS,
    ALL_USERS_GROUP_URI, BOTH_ACL_FORMS_MESSAGE, INVALID_REQUEST_CODE, INVALID_REQUEST_STATUS,
    LOG_DELIVERY_GROUP_URI, OBJECT_CANNED_A_C_L_VALUES, PERMISSION_FULL_CONTROL,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_acl::{reported_grants, user_grant};
use super::bucket_lifecycle::{create_bucket, head_bucket, router, send, send_bytes, Answer};
use super::bucket_ownership_controls::put_ownership_controls;
use super::bucket_public_access_block::put_public_access_block;
use super::kms_key_references::{copy_object, create_multipart_upload};
use super::multipart_upload_completion::{checksummed_completion_payload, complete, upload_part};
use super::object_acl::get_object_acl;
use super::object_and_tagging_roundtrip::{get_object, put_object, text};

/// The bytes every object in this suite is written with: the gate is about WHO may reach the
/// object, not about what is in it, so one payload serves every row.
const BODY: &[u8] = b"ownership-gated-write";

/// The key the copy source of every row is written at.
const SOURCE_KEY: &str = "source.bin";

/// One row of the ACL table: the case, the headers that name the ACL, and whether a bucket
/// whose ownership setting DISABLES ACLs accepts it.
type AclRow = (&'static str, Vec<(&'static str, String)>, bool);

/// The ACLs an object-creating write can name, each with whether a bucket whose ownership
/// setting disables ACLs accepts it.
///
/// The canned rows are every value `ObjectCannedACL` publishes, with the published *Canned ACL*
/// table's own rows deciding each: `private` ("owner gets FULL_CONTROL. No one else has access
/// rights"), `bucket-owner-read` and `bucket-owner-full-control` name nobody but the bucket owner,
/// which such a bucket accepts; `public-read`, `public-read-write` and `authenticated-read` name a
/// predefined group and `aws-exec-read` names the Amazon EC2 account, which it refuses.
///
/// The grant-header rows are the member's other form — "specify access permissions explicitly
/// to … grant access permissions to specific Amazon Web Services accounts or groups"
/// (`PutObjectRequest$GrantRead`) — which STATE their grants rather than naming a row: the owner's
/// own `FULL_CONTROL` is admitted, while a set leaving that owner anything less and a set naming a
/// group are the custom grants such a bucket refuses.
fn acl_rows() -> Vec<AclRow> {
    let owner = canonical_user_id();
    let mut rows: Vec<AclRow> = vec![
        ("the canned ACL private", vec![("x-amz-acl", "private".to_string())], true),
        (
            "the canned ACL bucket-owner-read",
            vec![("x-amz-acl", "bucket-owner-read".to_string())],
            true,
        ),
        (
            "the canned ACL bucket-owner-full-control",
            vec![("x-amz-acl", "bucket-owner-full-control".to_string())],
            true,
        ),
        (
            "the canned ACL public-read",
            vec![("x-amz-acl", "public-read".to_string())],
            false,
        ),
        (
            "the canned ACL public-read-write",
            vec![("x-amz-acl", "public-read-write".to_string())],
            false,
        ),
        (
            "the canned ACL authenticated-read",
            vec![("x-amz-acl", "authenticated-read".to_string())],
            false,
        ),
        (
            "the canned ACL aws-exec-read",
            vec![("x-amz-acl", "aws-exec-read".to_string())],
            false,
        ),
    ];
    rows.extend([
        ("no ACL at all", Vec::new(), true),
        (
            "the explicit grant of the owner's FULL_CONTROL",
            vec![("x-amz-grant-full-control", format!("id={owner}"))],
            true,
        ),
        (
            "the explicit grant of the owner's READ alone",
            vec![("x-amz-grant-read", format!("id={owner}"))],
            false,
        ),
        (
            "the explicit grant of the owner's FULL_CONTROL beside the owner's READ",
            vec![
                ("x-amz-grant-full-control", format!("id={owner}")),
                ("x-amz-grant-read", format!("id={owner}")),
            ],
            false,
        ),
        (
            "an explicit READ grant to every user",
            vec![("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}"))],
            false,
        ),
        (
            "an explicit WRITE_ACP grant to the log-delivery group",
            vec![("x-amz-grant-write-acp", format!("uri={LOG_DELIVERY_GROUP_URI}"))],
            false,
        ),
    ]);
    rows
}

/// The headers of one row, borrowed for a request.
fn headers_of<'a>(row: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    row.iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

/// A bucket carrying the copy source, with `setting` as its Object Ownership setting and
/// `BlockPublicAcls` OFF.
///
/// The three other Block Public Access switches stay ON: a bucket is created with all four on,
/// and with `BlockPublicAcls` among them a PUBLIC ACL would be refused by that guardrail
/// instead ("PUT Object calls fail if the request includes a public ACL",
/// `PublicAccessBlockConfiguration$BlockPublicAcls`), which would make the table say nothing
/// about the ownership setting under test.
async fn bucket_with_ownership(router: &MultiServiceRouter, name: &str, setting: &str) {
    let created = create_bucket(router, name, None, None).await;
    assert_eq!(
        created.status,
        200,
        "the bucket {name:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
    let ownership = put_ownership_controls(router, name, &[setting]).await;
    assert_eq!(
        ownership.status,
        200,
        "the bucket {name:?} must take the {setting:?} ownership setting, got {} with body {:?}",
        ownership.status,
        text(&ownership)
    );
    let guardrails = put_public_access_block(
        router,
        name,
        &[
            ("BlockPublicAcls", false),
            ("IgnorePublicAcls", true),
            ("BlockPublicPolicy", true),
            ("RestrictPublicBuckets", true),
        ],
        &[],
    )
    .await;
    assert_eq!(
        guardrails.status,
        200,
        "the bucket {name:?} must take the Block Public Access posture that leaves the \
         ownership setting the only guard, got {} with body {:?}",
        guardrails.status,
        text(&guardrails)
    );
    let written = put_object(router, name, SOURCE_KEY, BODY, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the copy source must be written into {name:?} first, got {} with body {:?}",
        written.status,
        text(&written)
    );
}

/// `GET /<bucket>?uploads` — `ListMultipartUploads`, which is what shows whether a refused
/// initiation left an upload behind.
async fn list_multipart_uploads(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send_bytes(router, "GET", &format!("/{bucket}?uploads"), &[], b"").await
}

/// `GET /<bucket>?list-type=2` — `ListObjectsV2`, which is what shows the keys a bucket holds.
async fn list_objects(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?list-type=2"), &[], "").await
}

/// What one route answered, and what the bucket holds at that key afterwards.
struct Attempt {
    /// The answer to the write itself.
    answer: Answer,
    /// Whether the bucket holds the thing the write would have created: an object at the key,
    /// or an open upload for it.
    created: bool,
}

/// `PutObject` of `key` carrying `headers`, and whether an object is then readable at it.
async fn attempt_put(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Attempt {
    let answer = put_object(router, bucket, key, BODY, headers).await;
    let read = get_object(router, bucket, key, "", &[]).await;
    Attempt {
        answer,
        created: read.status == 200,
    }
}

/// `CopyObject` from the suite's source key to `key` carrying `headers`, and whether an object
/// is then readable at it.
async fn attempt_copy(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Attempt {
    let answer = copy_object(
        router,
        bucket,
        key,
        &format!("/{bucket}/{SOURCE_KEY}"),
        headers,
    )
    .await;
    let read = get_object(router, bucket, key, "", &[]).await;
    Attempt {
        answer,
        created: read.status == 200,
    }
}

/// `CreateMultipartUpload` of `key` carrying `headers`, and whether an upload for that key is
/// then open.
async fn attempt_initiation(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Attempt {
    let answer = create_multipart_upload(router, bucket, key, headers).await;
    let listed = list_multipart_uploads(router, bucket).await;
    let created = listed.elements("Key").iter().any(|listed| listed == key);
    Attempt { answer, created }
}

/// The three routes that create an object from a request naming an ACL, each by its operation
/// name and the attempt it drives.
const ROUTES: [&str; 3] = ["PutObject", "CopyObject", "CreateMultipartUpload"];

/// One route's attempt at `key` with `headers`.
async fn attempt(
    router: &MultiServiceRouter,
    route: &str,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Attempt {
    match route {
        "PutObject" => attempt_put(router, bucket, key, headers).await,
        "CopyObject" => attempt_copy(router, bucket, key, headers).await,
        _ => attempt_initiation(router, bucket, key, headers).await,
    }
}

#[tokio::test]
async fn the_table_covers_every_canned_acl_the_model_publishes() {
    let rows = acl_rows();
    for canned in OBJECT_CANNED_A_C_L_VALUES {
        let covered = rows.iter().any(|(_, headers, _)| {
            headers
                .iter()
                .any(|(name, value)| *name == "x-amz-acl" && value == canned)
        });
        assert!(
            covered,
            "case {canned:?}: every published ObjectCannedACL value needs a row saying whether \
             a bucket with ACLs disabled accepts it, and the table has none"
        );
    }
}

#[tokio::test]
async fn a_bucket_with_acls_disabled_admits_an_acl_reaching_no_further_than_its_owner() {
    let router = router();
    let bucket = "ownership-gate-enforced";
    bucket_with_ownership(&router, bucket, "BucketOwnerEnforced").await;

    for (index, (case, headers, accepted)) in acl_rows().into_iter().enumerate() {
        let borrowed = headers_of(&headers);
        for route in ROUTES {
            let key = format!("gated/{index}-{route}.bin");
            let attempted = attempt(&router, route, bucket, &key, &borrowed).await;
            if accepted {
                assert_eq!(
                    attempted.answer.status,
                    200,
                    "case {case:?} on {route}: a write naming no ACL, or one reaching no further \
                     than the bucket owner, must be served, got {} with body {:?}",
                    attempted.answer.status,
                    text(&attempted.answer)
                );
                assert!(
                    attempted.created,
                    "case {case:?} on {route}: a served write must leave its object or its \
                     upload behind, and {key:?} holds neither"
                );
                continue;
            }
            assert_eq!(
                attempted.answer.status,
                ACL_REFUSAL_STATUS,
                "case {case:?} on {route}: expected HTTP {ACL_REFUSAL_STATUS}, got {} with body \
                 {:?}",
                attempted.answer.status,
                text(&attempted.answer)
            );
            assert_eq!(
                attempted.answer.error_code(),
                ACL_NOT_SUPPORTED_CODE,
                "case {case:?} on {route}: expected the code {ACL_NOT_SUPPORTED_CODE:?}, got {:?}",
                attempted.answer.error_code()
            );
            assert_eq!(
                attempted.answer.error_message(),
                ACL_NOT_SUPPORTED_MESSAGE,
                "case {case:?} on {route}: expected the message {ACL_NOT_SUPPORTED_MESSAGE:?}, \
                 got {:?}",
                attempted.answer.error_message()
            );
            assert!(
                !attempted.created,
                "case {case:?} on {route}: a refused write must leave nothing behind, and \
                 {key:?} has an object or an open upload"
            );
        }
    }
}

#[tokio::test]
async fn a_bucket_whose_ownership_setting_enables_acls_takes_every_one_of_them() {
    let router = router();
    let bucket = "ownership-gate-object-writer";
    bucket_with_ownership(&router, bucket, "ObjectWriter").await;

    for (index, (case, headers, _)) in acl_rows().into_iter().enumerate() {
        let borrowed = headers_of(&headers);
        for route in ROUTES {
            let key = format!("enabled/{index}-{route}.bin");
            let attempted = attempt(&router, route, bucket, &key, &borrowed).await;
            assert_eq!(
                attempted.answer.status,
                200,
                "case {case:?} on {route}: a bucket whose ownership setting enables ACLs takes \
                 any of them, got {} with body {:?}",
                attempted.answer.status,
                text(&attempted.answer)
            );
            assert!(
                attempted.created,
                "case {case:?} on {route}: a served write must leave its object or its upload \
                 behind, and {key:?} holds neither"
            );
        }
    }
}

#[tokio::test]
async fn an_owner_only_canned_acl_carries_a_copy_and_a_multipart_upload_through() {
    let router = router();
    let bucket = "ownership-gate-owner-only";
    bucket_with_ownership(&router, bucket, "BucketOwnerEnforced").await;

    // One of the canned values a bucket with ACLs disabled admits, carried through a copy and a
    // whole multipart upload.
    let canned = "bucket-owner-full-control";
    {
        let acl = [("x-amz-acl", canned)];
        let copied = "copied".to_string();
        let copy = copy_object(
            &router,
            bucket,
            &copied,
            &format!("/{bucket}/{SOURCE_KEY}"),
            &acl,
        )
        .await;
        assert_eq!(
            copy.status,
            200,
            "case {canned:?}: the copy must be served, got {} with body {:?}",
            copy.status,
            text(&copy)
        );
        let read = get_object(&router, bucket, &copied, "", &[]).await;
        assert_eq!(
            read.status,
            200,
            "case {canned:?}: the copy must be readable back, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.body.as_ref(),
            BODY,
            "case {canned:?}: the copy must carry the source's bytes, got {:?}",
            text(&read)
        );

        let multi = "multi".to_string();
        let initiated = create_multipart_upload(&router, bucket, &multi, &acl).await;
        assert_eq!(
            initiated.status,
            200,
            "case {canned:?}: the initiation must be served, got {} with body {:?}",
            initiated.status,
            text(&initiated)
        );
        let upload_id = initiated
            .element("UploadId")
            .expect("a served initiation reports an UploadId");
        let etag = upload_part(&router, bucket, &multi, &upload_id, 1, BODY).await;
        let completed = complete(
            &router,
            bucket,
            &multi,
            &upload_id,
            &checksummed_completion_payload(&[(1, etag, None)]),
            &[],
        )
        .await;
        assert_eq!(
            completed.status,
            200,
            "case {canned:?}: the completion must be served, got {} with body {:?}",
            completed.status,
            text(&completed)
        );
        let assembled = get_object(&router, bucket, &multi, "", &[]).await;
        assert_eq!(
            assembled.body.as_ref(),
            BODY,
            "case {canned:?}: the assembled object must carry the part's bytes, got {:?}",
            text(&assembled)
        );

        let listed = list_objects(&router, bucket).await;
        let mut held = listed.elements("Key");
        held.sort();
        let mut owed = vec![copied.clone(), multi.clone(), SOURCE_KEY.to_string()];
        owed.sort();
        assert!(
            owed.iter().all(|key| held.contains(key)),
            "case {canned:?}: the bucket must hold {owed:?}, got {held:?}"
        );
    }
}

/// RULE: an ACL such a bucket ADMITS leaves the object with the bucket owner's `FULL_CONTROL`
/// alone — "requests to read ACLs are still supported and return the bucket-owner-full-control
/// ACL with the owner being the account that created the bucket" (`GetObjectAcl`'s own
/// documentation) — so every admitted spelling stores one and the same access control list.
///
/// The rows are the ACLs the gate admits: no ACL at all, each canned value whose published row
/// names nobody but that owner, and that owner's own `FULL_CONTROL` stated explicitly.
#[tokio::test]
async fn an_admitted_acl_leaves_the_object_with_the_owners_full_control_alone() {
    let router = router();
    let bucket = "ownership-gate-stored-acl";
    bucket_with_ownership(&router, bucket, "BucketOwnerEnforced").await;
    let owner = canonical_user_id();
    let owed = vec![user_grant(&owner, PERMISSION_FULL_CONTROL)];

    let rows: Vec<(&str, Vec<(&str, String)>)> = vec![
        ("no ACL at all", Vec::new()),
        ("the canned ACL private", vec![("x-amz-acl", "private".to_string())]),
        (
            "the canned ACL bucket-owner-read",
            vec![("x-amz-acl", "bucket-owner-read".to_string())],
        ),
        (
            "the canned ACL bucket-owner-full-control",
            vec![("x-amz-acl", "bucket-owner-full-control".to_string())],
        ),
        (
            "the explicit grant of the owner's FULL_CONTROL",
            vec![("x-amz-grant-full-control", format!("id={owner}"))],
        ),
    ];

    for (index, (case, headers)) in rows.iter().enumerate() {
        let borrowed: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        for route in ["PutObject", "CopyObject"] {
            let key = format!("stored-acl/{index}-{route}.bin");
            let attempted = attempt(&router, route, bucket, &key, &borrowed).await;
            assert_eq!(
                attempted.answer.status,
                200,
                "case {case:?} on {route}: the write must be served, got {} with body {:?}",
                attempted.answer.status,
                text(&attempted.answer)
            );
            let read = get_object_acl(&router, bucket, &key, "", &[]).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} on {route}: the ACL must be readable, got {} with body {:?}",
                read.status,
                text(&read)
            );
            let grants = reported_grants(&read);
            assert_eq!(
                grants, owed,
                "case {case:?} on {route}: expected {owed:?}, got {grants:?}"
            );
        }
    }
}

/// RULE: an ACL arrives in ONE of the two header forms — "you can specify a canned ACL … or
/// specify access permissions explicitly" (`PutObjectRequest$ACL`, and `CopyObject`,
/// `CreateMultipartUpload` and `CreateBucket` each offer the same pair) — so a request naming both
/// describes two different ACLs for one resource and is refused `InvalidRequest` with the sentence
/// naming the two forms, whatever the bucket's Object Ownership setting is and whether or not
/// either form would have been admitted on its own.
///
/// The rows pair a canned value the enforced setting ADMITS with one it refuses, and pair each
/// with a grant header naming the owner and one naming a group, so no row can pass by the
/// ownership gate answering first.
#[tokio::test]
async fn naming_an_acl_in_both_header_forms_is_refused_on_every_write_that_takes_one() {
    let router = router();
    let bucket = "ownership-gate-both-forms";
    bucket_with_ownership(&router, bucket, "BucketOwnerEnforced").await;
    let owner = canonical_user_id();

    let rows: Vec<(&str, Vec<(&str, String)>)> = vec![
        (
            "an admitted canned ACL beside the owner's own grant",
            vec![
                ("x-amz-acl", "private".to_string()),
                ("x-amz-grant-full-control", format!("id={owner}")),
            ],
        ),
        (
            "an admitted canned ACL beside a group's grant",
            vec![
                ("x-amz-acl", "bucket-owner-full-control".to_string()),
                ("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}")),
            ],
        ),
        (
            "a refused canned ACL beside the owner's own grant",
            vec![
                ("x-amz-acl", "public-read".to_string()),
                ("x-amz-grant-read-acp", format!("id={owner}")),
            ],
        ),
        (
            "a refused canned ACL beside a group's grant",
            vec![
                ("x-amz-acl", "authenticated-read".to_string()),
                ("x-amz-grant-write-acp", format!("uri={LOG_DELIVERY_GROUP_URI}")),
            ],
        ),
    ];

    for (index, (case, headers)) in rows.iter().enumerate() {
        let borrowed = headers_of(headers);
        for route in ROUTES {
            let key = format!("both-forms/{index}-{route}.bin");
            let attempted = attempt(&router, route, bucket, &key, &borrowed).await;
            assert_eq!(
                attempted.answer.status,
                INVALID_REQUEST_STATUS,
                "case {case:?} on {route}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with \
                 body {:?}",
                attempted.answer.status,
                text(&attempted.answer)
            );
            assert_eq!(
                attempted.answer.error_code(),
                INVALID_REQUEST_CODE,
                "case {case:?} on {route}: expected the code {INVALID_REQUEST_CODE:?}, got {:?}",
                attempted.answer.error_code()
            );
            assert_eq!(
                attempted.answer.error_message(),
                BOTH_ACL_FORMS_MESSAGE,
                "case {case:?} on {route}: expected the message {BOTH_ACL_FORMS_MESSAGE:?}, got \
                 {:?}",
                attempted.answer.error_message()
            );
            assert!(
                !attempted.created,
                "case {case:?} on {route}: a refused write must leave nothing behind, and \
                 {key:?} has an object or an open upload"
            );
        }

        // And a CREATE naming both forms for the bucket it would bring into being: the same
        // refusal, and no bucket behind it. A create states its ACL over the BUCKET canned set
        // (`smithy_query(query="shape",shape="BucketCannedACL")`), so the canned half of the row
        // is one of those values here; the grant half is the row's own.
        let create_canned = match index % 2 {
            0 => "private",
            _ => "public-read",
        };
        let mut create_headers: Vec<(&str, &str)> = vec![("x-amz-acl", create_canned)];
        create_headers.extend(
            borrowed
                .iter()
                .filter(|(name, _)| *name != "x-amz-acl")
                .copied(),
        );
        let naming_both = format!("both-forms-create-{index}");
        let created = send(&router, "PUT", &format!("/{naming_both}"), &create_headers, "").await;
        assert_eq!(
            created.error_message(),
            BOTH_ACL_FORMS_MESSAGE,
            "case {case:?} on CreateBucket: expected the message {BOTH_ACL_FORMS_MESSAGE:?}, got \
             {:?} at HTTP {}",
            created.error_message(),
            created.status
        );
        assert_eq!(
            created.error_code(),
            INVALID_REQUEST_CODE,
            "case {case:?} on CreateBucket: expected the code {INVALID_REQUEST_CODE:?}, got {:?}",
            created.error_code()
        );
        let held = head_bucket(&router, &naming_both).await;
        assert_eq!(
            held.status,
            404,
            "case {case:?} on CreateBucket: a refused create must leave no bucket behind, and \
             {naming_both:?} answers HTTP {}",
            held.status
        );
    }
}

/// RULE: the ownership gate is a question about the BUCKET a multipart upload is initiated in
/// rather than about one of the values the request states, so `CreateMultipartUpload` answers it
/// ahead of what the initiation says about its CHECKSUM — an initiation that is both ACL-bearing
/// against an ACL-disabled bucket and naming a checksum algorithm outside the published set is
/// answered `AccessControlListNotSupported`, and no upload is left behind.
///
/// The rows vary what else the initiation gets wrong beside the ACL: the checksum algorithm's
/// value, the checksum type's value, and the type stated with no algorithm beside it.
#[tokio::test]
async fn the_ownership_gate_outranks_what_an_initiation_states_about_its_checksum() {
    let router = router();
    let bucket = "ownership-gate-before-checksum";
    bucket_with_ownership(&router, bucket, "BucketOwnerEnforced").await;
    let owner = canonical_user_id();

    // Each row is (case, the headers beside the ACL). The ACL itself is one the gate refuses in
    // each of the member's two forms, so the rule is pinned for both spellings.
    let faults: [(&str, Vec<(&str, &str)>); 3] = [
        (
            "a checksum algorithm outside the published set",
            vec![("x-amz-checksum-algorithm", "NOTANALGORITHM")],
        ),
        (
            "a checksum type outside the published set",
            vec![
                ("x-amz-checksum-algorithm", "CRC32"),
                ("x-amz-checksum-type", "NOTATYPE"),
            ],
        ),
        (
            "a checksum type with no algorithm beside it",
            vec![("x-amz-checksum-type", "FULL_OBJECT")],
        ),
    ];
    let acls: [(&str, Vec<(&str, String)>); 2] = [
        (
            "the canned ACL public-read",
            vec![("x-amz-acl", "public-read".to_string())],
        ),
        (
            "the explicit grant of the owner's READ alone",
            vec![("x-amz-grant-read", format!("id={owner}"))],
        ),
    ];

    for (acl_index, (acl_case, acl_headers)) in acls.iter().enumerate() {
        for (fault_index, (fault, fault_headers)) in faults.iter().enumerate() {
            let mut headers = headers_of(acl_headers);
            headers.extend_from_slice(fault_headers);
            let key = format!("checksum-order/{acl_index}-{fault_index}.bin");
            let attempted = attempt_initiation(&router, bucket, &key, &headers).await;
            assert_eq!(
                attempted.answer.status,
                ACL_REFUSAL_STATUS,
                "case {acl_case:?} beside {fault:?}: expected HTTP {ACL_REFUSAL_STATUS}, got {} \
                 with body {:?}",
                attempted.answer.status,
                text(&attempted.answer)
            );
            assert_eq!(
                attempted.answer.error_code(),
                ACL_NOT_SUPPORTED_CODE,
                "case {acl_case:?} beside {fault:?}: expected the code \
                 {ACL_NOT_SUPPORTED_CODE:?}, got {:?}",
                attempted.answer.error_code()
            );
            assert_eq!(
                attempted.answer.error_message(),
                ACL_NOT_SUPPORTED_MESSAGE,
                "case {acl_case:?} beside {fault:?}: expected the message \
                 {ACL_NOT_SUPPORTED_MESSAGE:?}, got {:?}",
                attempted.answer.error_message()
            );
            assert!(
                !attempted.created,
                "case {acl_case:?} beside {fault:?}: a refused initiation must leave no upload \
                 behind, and {key:?} has one"
            );
        }
    }
}
