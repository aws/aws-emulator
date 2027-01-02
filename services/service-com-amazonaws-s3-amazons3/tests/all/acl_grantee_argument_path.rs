// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the NAME an `InvalidArgument` gives a refused ACL grantee.
//!
//! RULE: when S3 refuses an access control list for the grantee's own identity, the
//! `<ArgumentName>` of the `InvalidArgument` document is the PATH that identity travels on
//! within the access control policy document — the grantee's `Type`, a `/`, and the element of
//! that type which carries the identity — and the `<ArgumentValue>` beside it is the value as
//! the request spelled it. The sentence of such a refusal states the rule alone ("Invalid id",
//! "Invalid group uri"), so the path is the whole of what says WHICH grantee of the document
//! the caller must change; a bare lower-cased local name matches no element of it.
//!
//! The rows span what the rule generalises over: the grantee TYPE (the two types whose identity
//! S3 judges — `CanonicalUser` by its `ID`, `Group` by its `URI`), the VALUE (its length, its
//! characters and its spelling), the FORM the ACL arrives in (an `AccessControlPolicy` document
//! and the `x-amz-grant-*` headers) and the OPERATION it is judged by (a bucket's ACL and an
//! object's). Every assertion drives a real HTTP request through the router.

use service_com_amazonaws_s3_amazons3::state::{
    canonical_user_id, grantee_argument_name, ALL_USERS_GROUP_URI, CANONICAL_USER_ID_DIGITS,
    GRANTEE_CANONICAL_USER, GRANTEE_GROUP, INVALID_ARGUMENT_CODE, LOG_DELIVERY_GROUP_URI,
    PERMISSION_READ,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_acl::{access_control_policy, put_acl, GrantXml};
use super::bucket_lifecycle::{create_bucket, router, Answer};
use super::bucket_ownership_controls::put_ownership_controls;
use super::bucket_public_access_block::allow_public_access;
use super::object_acl::put_object_acl;
use super::object_and_tagging_roundtrip::put_object;

/// The key the object every row's `PutObjectAcl` is sent for is written under.
const KEY: &str = "grantee-argument-subject.bin";

/// The `<ArgumentName>` S3 names a refused `CanonicalUser` grantee by — recorded behaviour of
/// such a put, and the path the `Grantee` shape lays out for that type
/// (`smithy_query(query="shape",shape="Grantee")`: a `CanonicalUser` is named by `ID`). Spelled
/// out here as the wire text a client reads rather than taken from the code under test.
const CANONICAL_USER_ARGUMENT: &str = "CanonicalUser/ID";
/// The same path for a `Group` grantee, which that shape names by its `URI` — the entry the
/// recorded refusal did not carry. See [`CANONICAL_USER_ARGUMENT`].
const GROUP_ARGUMENT: &str = "Group/URI";

/// A bucket whose ACLs affect permissions, holding one object.
///
/// A fresh bucket disables ACLs and blocks public ones, so both postures are lifted first and
/// each refusal below is about the grantee rather than about the bucket.
async fn acl_bucket(router: &MultiServiceRouter, bucket: &str) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status,
        200,
        "the bucket {bucket:?} must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let enabled = put_ownership_controls(router, bucket, &["ObjectWriter"]).await;
    assert_eq!(
        enabled.status,
        200,
        "the bucket {bucket:?} must take the ownership setting that enables ACLs, got {} with \
         body {:?}",
        enabled.status,
        String::from_utf8_lossy(&enabled.body)
    );
    allow_public_access(router, bucket).await;
    let stored = put_object(router, bucket, KEY, b"grantee-argument", &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the object must be stored first, got {} with body {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
}

/// Assert `answer` is an `InvalidArgument` naming `argument` and echoing `value`.
fn assert_names_the_grantee(case: &str, answer: &Answer, argument: &str, value: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT_CODE,
        "case {case:?}: expected the code S3 publishes for a grantee that is not valid, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        Some(argument),
        "case {case:?}: expected the grantee's path within the ACL document, got {:?}",
        answer.element("ArgumentName")
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        Some(value),
        "case {case:?}: expected the value as sent, got {:?}",
        answer.element("ArgumentValue")
    );
}

#[tokio::test]
async fn a_refused_grantee_is_named_by_its_path_within_the_access_control_policy() {
    let router = router();
    let bucket = "acl-grantee-argument";
    acl_bucket(&router, bucket).await;

    let owner = canonical_user_id();
    // Values outside the two published identity sets, differing in HOW they miss: an id a digit
    // short, one a digit long, one carrying a character that is not hexadecimal, one of another
    // shape entirely, and the account id (which is no canonical user id); a group URI off by one
    // character of the group name, one off by its scheme, one off by a trailing separator, and
    // one that is no URI at all.
    let one_short = "a".repeat(CANONICAL_USER_ID_DIGITS - 1);
    let one_long = "a".repeat(CANONICAL_USER_ID_DIGITS + 1);
    let not_hexadecimal = format!("{}z", "b".repeat(CANONICAL_USER_ID_DIGITS - 1));
    let account_id = ::engine::emulator_account_id().to_string();
    let https_group = ALL_USERS_GROUP_URI.replace("http://", "https://");
    let trailing_separator = format!("{LOG_DELIVERY_GROUP_URI}/");
    let longer_group_name = format!("{ALL_USERS_GROUP_URI}Group");

    // (case, the grantee's Type, the element it is named by, the value, the expected
    // `<ArgumentName>`).
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "an id one digit short of the published form",
            GRANTEE_CANONICAL_USER,
            "ID",
            one_short.as_str(),
            CANONICAL_USER_ARGUMENT,
        ),
        (
            "an id one digit past the published form",
            GRANTEE_CANONICAL_USER,
            "ID",
            one_long.as_str(),
            CANONICAL_USER_ARGUMENT,
        ),
        (
            "an id carrying a character that is not hexadecimal",
            GRANTEE_CANONICAL_USER,
            "ID",
            not_hexadecimal.as_str(),
            CANONICAL_USER_ARGUMENT,
        ),
        (
            "an id of another shape entirely",
            GRANTEE_CANONICAL_USER,
            "ID",
            "grantee-one",
            CANONICAL_USER_ARGUMENT,
        ),
        (
            "the account id, which is no canonical user id",
            GRANTEE_CANONICAL_USER,
            "ID",
            account_id.as_str(),
            CANONICAL_USER_ARGUMENT,
        ),
        (
            "a group URI off by one character of the group name",
            GRANTEE_GROUP,
            "URI",
            longer_group_name.as_str(),
            GROUP_ARGUMENT,
        ),
        (
            "a group URI off by its scheme",
            GRANTEE_GROUP,
            "URI",
            https_group.as_str(),
            GROUP_ARGUMENT,
        ),
        (
            "a group URI off by a trailing separator",
            GRANTEE_GROUP,
            "URI",
            trailing_separator.as_str(),
            GROUP_ARGUMENT,
        ),
        (
            "a value that is no group URI at all",
            GRANTEE_GROUP,
            "URI",
            "AllUsers",
            GROUP_ARGUMENT,
        ),
    ];

    for (case, grantee_type, element, value, argument) in rows {
        // The path the service publishes for that grantee type is the one written out above, so
        // a type whose identity element moved cannot leave this expectation behind.
        assert_eq!(
            grantee_argument_name(grantee_type).as_deref(),
            Some(argument),
            "case {case:?}: the service must publish {argument:?} as the path of a \
             {grantee_type:?} grantee, got {:?}",
            grantee_argument_name(grantee_type)
        );

        let body = access_control_policy(
            Some(&owner),
            &[GrantXml {
                grantee_type,
                named_by: Some((element, value)),
                permission: Some(PERMISSION_READ),
            }],
        );
        // The same grantee as one `type=value` pair of a grant header, the other form an
        // explicit ACL arrives in.
        let pair = match grantee_type {
            GRANTEE_GROUP => format!("uri={value}"),
            _ => format!("id={value}"),
        };
        let header: [(&str, &str); 1] = [("x-amz-grant-read", pair.as_str())];

        let answers: Vec<(&str, Answer)> = vec![
            (
                "PutBucketAcl with a document",
                put_acl(&router, bucket, &[], &body).await,
            ),
            (
                "PutBucketAcl with a grant header",
                put_acl(&router, bucket, &header, "").await,
            ),
            (
                "PutObjectAcl with a document",
                put_object_acl(&router, bucket, KEY, "", &[], &body).await,
            ),
            (
                "PutObjectAcl with a grant header",
                put_object_acl(&router, bucket, KEY, "", &header, "").await,
            ),
        ];
        for (form, answer) in answers {
            assert_names_the_grantee(&format!("{case} named by {form}"), &answer, argument, value);
        }
    }
}
