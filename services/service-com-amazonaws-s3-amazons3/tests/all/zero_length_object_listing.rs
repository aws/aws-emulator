// SPDX-License-Identifier: CC0-1.0

//! A ZERO-LENGTH object is an ordinary object of a bucket, over the wire.
//!
//! The rule under test: `ListObjectsV2` "returns some or all (up to 1,000) of the objects in a
//! bucket with each request" and `KeyCount` "is the number of keys returned with this request"
//! (`smithy_query(query="operation",operation="ListObjectsV2")`), while `Object$Size` is "size in
//! bytes of the object" — so the LENGTH of an object's body decides nothing about whether it is
//! enumerated. A key written with an empty body is counted in `KeyCount`, carries one `Contents`
//! entry of its own reporting `Size` 0 and the digest of the empty body, is enumerated inside a
//! prefix window like any other key, and answers a read with no bytes.
//!
//! Why it matters: list-after-write is how a client confirms a write landed, and the zero-byte
//! marker — a probe an access check leaves behind, the "folder" object a console creates — is
//! exactly the object such a confirmation is made of. A listing that drops it reports an empty
//! bucket, which a client cannot tell from a bucket that legitimately holds nothing.
//!
//! The rows differ along what the rule generalises over: the number of bytes the body carries
//! (none, one, several), and the shape of the key it is written at (top level, under a prefix,
//! ending in the delimiter).

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The bucket every row of this suite writes into.
const BUCKET: &str = "zero-length-object-listing";

/// The digest of the empty body, which is the entity tag Amazon S3 records for an object stored
/// with no bytes (RFC 1321's MD5 of the empty string, as every S3 client computes it).
const EMPTY_BODY_ETAG: &str = "\"d41d8cd98f00b204e9800998ecf8427e\"";

/// `GET /<bucket>?list-type=2<query>` — `ListObjectsV2`, with whatever window a row asks for.
async fn listing(router: &MultiServiceRouter, bucket: &str, query: &str) -> Answer {
    let listed = send(
        router,
        "GET",
        &format!("/{bucket}?list-type=2{query}"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "a listing of {bucket:?} with {query:?} must answer HTTP 200, got {} with body {:?}",
        listed.status,
        text(&listed)
    );
    listed
}

/// RULE: every key the bucket holds is enumerated with its own byte count, whatever that count
/// is, and `KeyCount` is the number of entries the page carries.
#[tokio::test]
async fn a_zero_length_object_is_enumerated_like_any_other() {
    let router = router();
    bucket(&router, BUCKET).await;

    // (case, the key written, how many bytes its body carries).
    let rows: [(&str, &str, usize); 6] = [
        ("the empty body at a top-level key", "marker", 0),
        ("the empty body under a prefix", "ml-output/_CHECK", 0),
        ("the empty body at a second prefix", "ml-output-b/_CHECK", 0),
        (
            "the empty body at a key ending in the delimiter",
            "folder/",
            0,
        ),
        ("one byte, the smallest body that is not empty", "one", 1),
        ("several bytes beside the empty ones", "many", 17),
    ];

    for (case, key, length) in rows {
        let body = vec![b'o'; length];
        let written = put_object(&router, BUCKET, key, &body, &[]).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write of {key:?} must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    let listed = listing(&router, BUCKET, "").await;
    assert_eq!(
        listed.element("KeyCount").unwrap_or_default(),
        rows.len().to_string(),
        "the listing must count every key the bucket holds, got {:?}",
        text(&listed)
    );
    let keys = listed.elements("Key");
    let sizes = listed.elements("Size");
    for (case, key, length) in rows {
        let at = keys.iter().position(|reported| reported == key);
        let Some(at) = at else {
            panic!(
                "case {case:?}: {key:?} must be enumerated, got {keys:?} in {:?}",
                text(&listed)
            );
        };
        assert_eq!(
            sizes.get(at).map(String::as_str),
            Some(length.to_string().as_str()),
            "case {case:?}: expected {key:?} to report Size {length}, got {:?} in {:?}",
            sizes.get(at),
            text(&listed)
        );
    }

    // The entity tag of an object stored with no bytes is the digest of the empty body, which is
    // what tells a client the key holds nothing rather than something it failed to read.
    let tags = listed.elements("ETag");
    let empty_at = keys
        .iter()
        .position(|reported| reported == "ml-output/_CHECK")
        .expect("the zero-byte key is enumerated");
    assert_eq!(
        tags.get(empty_at).map(String::as_str),
        Some(EMPTY_BODY_ETAG),
        "expected the zero-byte object to carry the empty-body entity tag, got {:?} in {:?}",
        tags.get(empty_at),
        text(&listed)
    );

    // And the zero-byte object reads back as the object it is: a served representation carrying
    // no bytes, not a key the store does not hold.
    let read = get_object(&router, BUCKET, "ml-output/_CHECK", "", &[]).await;
    assert_eq!(
        (read.status, read.body.is_empty()),
        (200, true),
        "the zero-byte object must be served with no bytes, got {} with body {:?}",
        read.status,
        text(&read)
    );
}

/// RULE, the same one through a narrowed window: a prefix selects the keys that begin with it, and
/// a zero-length key inside the window is enumerated and counted there too.
#[tokio::test]
async fn a_zero_length_object_is_enumerated_inside_a_prefix_window() {
    let router = router();
    let name = "zero-length-prefix-window";
    bucket(&router, name).await;

    for key in ["ml-output-a/_CHECK", "ml-output-b/_CHECK", "elsewhere/one"] {
        let written = put_object(&router, name, key, b"", &[]).await;
        assert_eq!(
            written.status, 200,
            "the write of {key:?} must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    // (case, the window the request names, the keys it must enumerate).
    let rows: [(&str, &str, &[&str]); 4] = [
        (
            "no window at all",
            "",
            &["elsewhere/one", "ml-output-a/_CHECK", "ml-output-b/_CHECK"],
        ),
        (
            "a prefix naming one of the two markers",
            "&prefix=ml-output-a%2F",
            &["ml-output-a/_CHECK"],
        ),
        (
            "a prefix naming both markers",
            "&prefix=ml-output",
            &["ml-output-a/_CHECK", "ml-output-b/_CHECK"],
        ),
        (
            "a start token past the first marker",
            "&start-after=ml-output-a%2F_CHECK",
            &["ml-output-b/_CHECK"],
        ),
    ];

    for (case, query, expected) in rows {
        let listed = listing(&router, name, query).await;
        assert_eq!(
            listed.elements("Key"),
            expected.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "case {case:?}: expected {expected:?}, got {:?}",
            text(&listed)
        );
        assert_eq!(
            listed.element("KeyCount").unwrap_or_default(),
            expected.len().to_string(),
            "case {case:?}: KeyCount must be the number of entries, got {:?}",
            text(&listed)
        );
    }
}
