// SPDX-License-Identifier: CC0-1.0

//! WHEN a request's authorization, its preconditions and the existence of the object it
//! addresses are decided, against when the key the object would be encrypted under is
//! resolved.
//!
//! Every assertion drives real HTTP requests through a router holding S3 beside KMS over one
//! shared engine (the harness [`super::kms_key_references`] owns), so the key a bucket's
//! default encryption names is resolved against the KMS store that really holds it — or does
//! not — and what is pinned is the wire answer rather than any handler's internals.
//!
//! RULE under test: S3 decides a request from the REQUEST itself and from the state it
//! addresses — who is asking, the conditions the request states, and whether the address holds
//! anything — BEFORE it resolves any encryption key, so a request a policy denies, a
//! precondition refuses or an address holds nothing for is answered with THAT refusal
//! whatever key the object would have been encrypted under. The key work is not removed, only
//! ordered: the same call with nothing else wrong with it still relays KMS's own answer about
//! the reference the bucket named.
//!
//! Why it matters: a caller told "this KMS key does not exist" goes looking for a broken
//! configuration instead of reading the explicit deny or retrying its conditional write, and a
//! 404 answered as a 400 breaks every "does this object exist" probe.
//!
//! The rows differ along what the rule generalises over: WHICH decision comes first (an
//! explicit deny in a resource-based policy, a copy-source precondition, the absence of the
//! addressed object), WHICH operation is asked (a write, a copy, a metadata read, an
//! attributes read), and WHICH encryption parameters the request carries beside it. Each
//! table carries the control row that shows the key is still resolved for a request with
//! nothing else wrong with it.

use service_com_amazonaws_s3_amazons3::state::{
    COPY_SOURCE_IF_MATCH_CONDITION, COPY_SOURCE_IF_NONE_MATCH_CONDITION, PRECONDITION_FAILED_CODE,
    PRECONDITION_FAILED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_encryption::{put_encryption, Rule};
use super::bucket_lifecycle::{put_bucket_policy, send_bytes, Answer};
use super::kms_key_references::{kms_arn, router_with_kms};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_conditional_reads::head_object;
use super::object_customer_key_encryption::{borrowed, customer_key, key_digest, presenting};

/// The code and status S3 answers an authorization refusal with, and the clause IAM's own
/// sentence carries for a request an explicit `Deny` in a RESOURCE-based policy refuses.
///
/// Written out here rather than imported so the service and this suite cannot agree on a
/// wrong wording.
const ACCESS_DENIED_CODE: &str = "AccessDenied";
/// See [`ACCESS_DENIED_CODE`].
const ACCESS_DENIED_STATUS: u16 = 403;
/// See [`ACCESS_DENIED_CODE`].
const RESOURCE_POLICY_DENY: &str = "with an explicit deny in a resource-based policy";

/// The code KMS words for a reference it holds no key for, which S3 relays as its own answer
/// (HTTP 400): what a request whose OTHER halves are all in order is still answered with.
const KMS_NOT_FOUND_CODE: &str = "KMS.NotFoundException";

/// The code and sentence S3 answers an `x-amz-object-attributes` naming no published field
/// with.
const INVALID_ARGUMENT_CODE: &str = "InvalidArgument";
/// See [`INVALID_ARGUMENT_CODE`].
const INVALID_ATTRIBUTE_SENTENCE: &str = "Invalid attribute name specified.";
/// The header that names the fields an attributes read is to report.
const OBJECT_ATTRIBUTES_HEADER: &str = "x-amz-object-attributes";

/// The SSE-KMS algorithm a bucket's default encryption configuration names its key with.
const KMS_ALGORITHM: &str = "aws:kms";

/// A key id of the published form (the hyphenated 8-4-4-4-12 text of a UUID) that no
/// `CreateKey` of this endpoint ever minted, so every reference to it resolves to no key.
const UNMINTED_KEY: &str = "7c1f0a52-9b64-4d2e-8f31-20ac5d6e7b84";

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"access-check-order-payload";

/// A bucket policy with one EXPLICIT DENY of `action` on everything `bucket` holds, for every
/// principal — the document that makes a request refused whatever grant the caller holds.
fn denying(bucket: &str, action: &str) -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": action,
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }],
    })
    .to_string()
}

/// The ARN of the object `key` of `bucket`, as an authorization refusal quotes the resource it
/// was taken over.
fn object_arn(bucket: &str, key: &str) -> String {
    format!("arn:aws:s3:::{bucket}/{key}")
}

/// `bucket`, created with a default encryption configuration naming a KMS key that resolves to
/// no key at all.
async fn bucket_defaulting_to_an_unresolvable_key(router: &MultiServiceRouter, name: &str) {
    bucket(router, name).await;
    let dangling = kms_arn(&format!("key/{UNMINTED_KEY}"));
    let configured = put_encryption(
        router,
        name,
        &[Rule::by_default(KMS_ALGORITHM).with_key(&dangling)],
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "bucket {name:?}: the default encryption naming {dangling:?} must be accepted, got {} \
         with body {:?}",
        configured.status,
        text(&configured)
    );
}

/// `GET /<bucket>/<key>?attributes` — `GetObjectAttributes` with `headers`.
async fn get_object_attributes(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{bucket}/{key}?attributes"),
        headers,
        b"",
    )
    .await
}

/// One row of the write table: the case, the encryption headers the write names, and what the
/// same write earns where no policy denies it, as `(status, code)`.
type WriteRow = (
    &'static str,
    Vec<(&'static str, String)>,
    (u16, &'static str),
);

/// One row of the metadata-read table: the case, the encryption headers the read carries, the
/// status a HEAD of an EXISTING object stored under no customer key answers it with, and the
/// status a HEAD of an address holding NOTHING answers it with.
type HeaderSetRow = (&'static str, Vec<(&'static str, String)>, u16, u16);

/// Assert `answer` is the authorization refusal naming `action` on `resource`.
fn assert_explicit_deny(case: &str, answer: &Answer, action: &str, resource: &str) {
    assert_eq!(
        answer.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        ACCESS_DENIED_CODE,
        "case {case:?}: expected error code {ACCESS_DENIED_CODE}, got {:?}",
        answer.error_code()
    );
    let message = answer.error_message();
    for expected in [
        &format!("is not authorized to perform: {action}"),
        &format!("on resource: \"{resource}\""),
        &RESOURCE_POLICY_DENY.to_string(),
    ] {
        assert!(
            message.contains(expected.as_str()),
            "case {case:?}: expected the refusal to state {expected:?}, got {message:?}"
        );
    }
}

/// RULE, on a WRITE: a write an explicit deny refuses is answered about the DENY, before the
/// key its destination bucket's default encryption names is resolved — and the same write into
/// a bucket with no such deny still relays KMS's answer about that key.
///
/// The rows differ along the encryption the write itself names: none at all (so the bucket's
/// default decides), the same SSE-KMS algorithm the default names, S3-managed encryption, and a
/// customer-provided key — the four ways a write can state what it is to be encrypted with.
#[tokio::test]
async fn a_write_an_explicit_deny_refuses_is_answered_before_its_encryption_key_is_resolved() {
    let router = router_with_kms();
    let denied = "deny-before-the-key";
    let open = "no-deny-before-the-key";
    for name in [denied, open] {
        bucket_defaulting_to_an_unresolvable_key(&router, name).await;
    }
    let document = denying(denied, "s3:PutObject");
    let stored = put_bucket_policy(&router, denied, &document).await;
    assert_eq!(
        stored.status, 204,
        "the deny policy must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    let key = customer_key(11);
    let sse_c = presenting(&key);
    // (case, the encryption headers the write names, and what the same write earns where no
    // policy denies it: the dangling default key for a write that states no encryption of its
    // own, KMS asked nothing for a write that names its own algorithm, and this bucket's
    // configuration blocking uploads that supply their own key)
    let rows: [WriteRow; 4] = [
        (
            "naming no encryption at all",
            Vec::new(),
            (400, KMS_NOT_FOUND_CODE),
        ),
        (
            "naming the bucket's own SSE-KMS algorithm",
            vec![("x-amz-server-side-encryption", KMS_ALGORITHM.to_string())],
            (200, ""),
        ),
        (
            "naming S3-managed encryption of its own",
            vec![("x-amz-server-side-encryption", "AES256".to_string())],
            (200, ""),
        ),
        (
            "supplying its own key",
            sse_c.clone(),
            (403, ACCESS_DENIED_CODE),
        ),
    ];

    for (case, headers, control) in rows {
        let headers = borrowed(&headers);
        let answer = put_object(&router, denied, "written.txt", BODY, &headers).await;
        assert_explicit_deny(
            &format!("a denied write {case}"),
            &answer,
            "s3:PutObject",
            &object_arn(denied, "written.txt"),
        );

        // The CONTROL: the same write where no policy denies it. A write that would be stored
        // under the bucket's dangling default key is still refused for that key — the
        // resolution is ordered after the deny, not dropped.
        let answer = put_object(&router, open, "written.txt", BODY, &headers).await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            control,
            "case {case:?} with no deny in force: expected HTTP {} {:?}, got {} {:?} with body \
             {:?}",
            control.0,
            control.1,
            answer.status,
            answer.error_code(),
            text(&answer)
        );
    }
}

/// RULE, on a COPY: a copy's copy-source precondition is judged BEFORE its destination encryption
/// key is resolved, so a copy whose source condition does not hold is answered about that
/// condition — 412 with the code's fixed sentence and the header in `<Condition>` — whatever key
/// the destination object would have been encrypted under, and a copy whose conditions DO hold is
/// still answered about a destination key the key store holds nothing for.
///
/// The rows differ along which condition is stated and in which sense, which is what the rule
/// generalises over: the entity tag the source carries and one it does not, in both the
/// `if-match` and the `if-none-match` reading — each driven at BOTH destinations, the one whose
/// default key resolves to nothing and the one that asks for no key at all.
#[tokio::test]
async fn a_copy_judges_its_source_condition_before_resolving_its_destination_key() {
    let router = router_with_kms();
    let source = "copy-source-before-the-key";
    let dangling = "copy-destination-before-the-key";
    let resolvable = "copy-destination-with-no-default-key";
    bucket(&router, source).await;
    bucket_defaulting_to_an_unresolvable_key(&router, dangling).await;
    bucket(&router, resolvable).await;
    let written = put_object(&router, source, "original.txt", BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the source object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let etag = written
        .header("etag")
        .expect("the stored source must report an entity tag");
    // A tag of the right form that is NOT the source's: the digest of no bytes this suite
    // ever stored, so a condition naming it names a representation the source does not carry.
    let other_tag = "\"d41d8cd98f00b204e9800998ecf8427e\"";

    // (case, the copy-source condition the copy states, the `<Condition>` the refusal names, or
    // `None` for a copy whose conditions hold)
    let rows: [(&str, (&str, String), Option<&str>); 4] = [
        (
            "if-match naming another representation",
            ("x-amz-copy-source-if-match", other_tag.to_string()),
            Some(COPY_SOURCE_IF_MATCH_CONDITION),
        ),
        (
            "if-none-match naming the source's own tag",
            ("x-amz-copy-source-if-none-match", etag.clone()),
            Some(COPY_SOURCE_IF_NONE_MATCH_CONDITION),
        ),
        (
            "if-match naming the source's own tag",
            ("x-amz-copy-source-if-match", etag.clone()),
            None,
        ),
        (
            "if-none-match naming another representation",
            ("x-amz-copy-source-if-none-match", other_tag.to_string()),
            None,
        ),
    ];

    for (case, (header, value), condition) in rows {
        // The destination whose own default names a key the key store holds nothing for: a row
        // whose condition does not hold is answered about THAT condition, and only a row whose
        // conditions hold reaches the key.
        let answer = send_bytes(
            &router,
            "PUT",
            &format!("/{dangling}/copied.txt"),
            &[
                ("x-amz-copy-source", &format!("/{source}/original.txt")),
                (header, value.as_str()),
            ],
            b"",
        )
        .await;
        let expected = match condition {
            Some(_) => (412, PRECONDITION_FAILED_CODE.to_string()),
            None => (400, KMS_NOT_FOUND_CODE.to_string()),
        };
        assert_eq!(
            (answer.status, answer.error_code()),
            expected,
            "case {case:?}: expected HTTP {} {:?}, got {} {:?} with body {:?}",
            expected.0,
            expected.1,
            answer.status,
            answer.error_code(),
            text(&answer)
        );
        if let Some(condition) = condition {
            assert_eq!(
                answer.element("Condition").as_deref(),
                Some(condition),
                "case {case:?}: expected <Condition> {condition:?}, got {:?}",
                answer.element("Condition")
            );
        }

        // The destination that asks for no key at all: the condition is what the copy is
        // answered about.
        let answer = send_bytes(
            &router,
            "PUT",
            &format!("/{resolvable}/copied.txt"),
            &[
                ("x-amz-copy-source", &format!("/{source}/original.txt")),
                (header, value.as_str()),
            ],
            b"",
        )
        .await;
        match condition {
            Some(condition) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (412, PRECONDITION_FAILED_CODE.to_string()),
                    "case {case:?}: expected HTTP 412 {PRECONDITION_FAILED_CODE}, got {} {:?} \
                     with body {:?}",
                    answer.status,
                    answer.error_code(),
                    text(&answer)
                );
                assert_eq!(
                    answer.error_message(),
                    PRECONDITION_FAILED_MESSAGE,
                    "case {case:?}: expected the code's fixed sentence, got {:?}",
                    answer.error_message()
                );
                assert_eq!(
                    answer.element("Condition").as_deref(),
                    Some(condition),
                    "case {case:?}: expected <Condition> {condition:?}, got {:?}",
                    answer.element("Condition")
                );
            }
            // The CONTROL: a copy whose conditions hold and whose destination asks for no key
            // is carried out.
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the copy to be served, got {} with body {:?}",
                answer.status,
                text(&answer)
            ),
        }
    }
}

/// Every set of encryption headers a metadata read can carry, each paired with the status a
/// HEAD of an EXISTING object stored under no customer key answers it with.
///
/// The sets span what the rule generalises over: no header at all, the whole customer-key
/// triple, each incomplete subset of it, a digest that is not the key's, an algorithm outside
/// the published value, and a header a WRITE names its encryption in (which a read binds no
/// member for at all).
///
/// A metadata read whose parameters DO NOT DESCRIBE the version it addressed — a version
/// sealed under a customer-provided key read with none, or one sealed under none read with a
/// key — is answered the status the comparison earns, the same one the GET of that address
/// carries, since there IS a version there to be told about: this response carries no body to
/// state the code or the sentence in, so the status is the whole of the answer. Only a read
/// that names a PART of such a version is answered as a read of something that is not there,
/// there being no part to describe without the key. A member S3 cannot
/// USE keeps the class every reader of such a value answers, and a key that is not the
/// object's own is the authorization refusal; the GET of the same address carries S3's own
/// document for each (the customer-key suites beside this one pin those).
fn encryption_header_sets() -> Vec<HeaderSetRow> {
    let key = customer_key(23);
    let algorithm = "x-amz-server-side-encryption-customer-algorithm";
    let key_header = "x-amz-server-side-encryption-customer-key";
    let digest = "x-amz-server-side-encryption-customer-key-md5";
    vec![
        ("no encryption header at all", Vec::new(), 200, 404),
        (
            // Usable on the request's own terms, so the address decides: against the stored
            // object the parameters do not apply to it, and against an address holding nothing
            // there is no version to compare them with.
            "the whole customer-key triple, for an object stored under none",
            presenting(&key),
            400,
            404,
        ),
        (
            "the algorithm alone",
            vec![(algorithm, "AES256".to_string())],
            400,
            400,
        ),
        (
            "the key and its digest, with no algorithm",
            vec![
                (key_header, key.clone()),
                (digest, key_digest(&key)),
            ],
            400,
            400,
        ),
        (
            // Usable on the request's own terms as well: a digest is not required of a read.
            "the algorithm and the key, with no digest",
            vec![(algorithm, "AES256".to_string()), (key_header, key.clone())],
            400,
            404,
        ),
        (
            "a digest that is not the digest of the key beside it",
            vec![
                (algorithm, "AES256".to_string()),
                (key_header, key.clone()),
                (digest, key_digest(&customer_key(29))),
            ],
            400,
            400,
        ),
        (
            "an algorithm outside the published value",
            vec![
                (algorithm, "AES128".to_string()),
                (key_header, key.clone()),
                (digest, key_digest(&key)),
            ],
            400,
            400,
        ),
        (
            "the header a WRITE names its encryption in",
            vec![("x-amz-server-side-encryption", "AES256".to_string())],
            400,
            400,
        ),
    ]
}

/// RULE, on a METADATA READ: what a HEAD's encryption headers say about the REQUEST is answered
/// before the address is resolved, so a header set S3 cannot use is refused for that header at
/// an address holding nothing just as it is at one holding an object; a set the request's own
/// terms admit leaves the HEAD of an address holding nothing the 404 it would be with no header
/// at all.
#[tokio::test]
async fn a_metadata_read_answers_its_own_headers_before_the_address_it_names() {
    let router = router_with_kms();
    let name = "head-before-the-key";
    bucket(&router, name).await;
    let written = put_object(&router, name, "stored.txt", BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object the control reads must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (case, headers, against_the_object, against_nothing) in encryption_header_sets() {
        let headers = borrowed(&headers);
        // The key this bucket holds nothing at, and a bucket this emulator does not hold:
        // both are an address that holds nothing.
        for (address, bucket_name, key) in [
            ("a key this bucket holds nothing at", name, "never-written.txt"),
            (
                "a bucket this emulator does not hold",
                "head-before-the-key-absent",
                "never-written.txt",
            ),
        ] {
            let answer = head_object(&router, bucket_name, key, "", &headers).await;
            assert_eq!(
                answer.status, against_nothing,
                "case {case:?} against {address}: expected HTTP {against_nothing}, got {}",
                answer.status
            );
        }

        // The CONTROL: the same headers against the object that IS there keep the answer the
        // headers earn — the judgement is unchanged, only its order.
        let answer = head_object(&router, name, "stored.txt", "", &headers).await;
        assert_eq!(
            answer.status, against_the_object,
            "case {case:?} against the stored object: expected HTTP {against_the_object}, got {}",
            answer.status
        );
    }
}

/// RULE, on an ATTRIBUTES READ: what a bucket policy DENIES is not reported, and a request
/// whose `x-amz-object-attributes` names none of the published fields is refused for that
/// argument instead of being served whatever projection naming nothing produces.
///
/// The rows differ along which fields the header names: each published field on its own, every
/// one of them at once, a name outside the published set, and the header sent empty.
#[tokio::test]
async fn an_attributes_read_is_authorized_and_has_to_name_a_published_field() {
    let router = router_with_kms();
    let name = "attributes-access-checks";
    bucket(&router, name).await;
    let written = put_object(&router, name, "stored.txt", BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // Every value the `ObjectAttributes` enum publishes
    // (`smithy_query(query="shape",shape="ObjectAttributes")` reports
    // `[ETag, Checksum, ObjectParts, StorageClass, ObjectSize]`), each of which names one
    // root-level field this read reports.
    let published = ["ETag", "Checksum", "ObjectParts", "StorageClass", "ObjectSize"];
    for field in published {
        let answer = get_object_attributes(
            &router,
            name,
            "stored.txt",
            &[(OBJECT_ATTRIBUTES_HEADER, field)],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {field:?}: expected the published field to be served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
    }
    let all = published.join(",");
    let answer = get_object_attributes(
        &router,
        name,
        "stored.txt",
        &[(OBJECT_ATTRIBUTES_HEADER, all.as_str())],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"every published field at once\": expected it served, got {} with body {:?}",
        answer.status,
        text(&answer)
    );

    // And the values that name no field this read reports: a name outside the published set,
    // the header sent empty or carrying nothing but separators, and an empty element among the
    // fields. A separator at the END of the value closes the list rather than introducing an
    // element, so a value ending in one names the fields before it and is served.
    let served = get_object_attributes(
        &router,
        name,
        "stored.txt",
        &[(OBJECT_ATTRIBUTES_HEADER, "ETag,")],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case \"a field and a trailing separator\": expected it served, got {} with body {:?}",
        served.status,
        text(&served)
    );
    // (the value the header carries, the text the refusal echoes as the value it refused)
    for (value, echoed) in [
        ("ObjectLock", "ObjectLock"),
        ("", ""),
        (" ", " "),
        (",", ","),
        (",ETag", ""),
        ("ETag,,ObjectSize", ""),
    ] {
        let answer = get_object_attributes(
            &router,
            name,
            "stored.txt",
            &[(OBJECT_ATTRIBUTES_HEADER, value)],
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, INVALID_ARGUMENT_CODE.to_string()),
            "case {value:?}: expected HTTP 400 {INVALID_ARGUMENT_CODE}, got {} {:?} with body \
             {:?}",
            answer.status,
            answer.error_code(),
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            INVALID_ATTRIBUTE_SENTENCE,
            "case {value:?}: expected the class's fixed sentence, got {:?}",
            answer.error_message()
        );
        // The document NAMES the header it refused and echoes what that header carried, which
        // is the only part of the refusal that says which input the caller must change: the
        // sentence beside it is the same fixed text for every value that breaks the rule.
        assert_eq!(
            (
                answer.element("ArgumentName").as_deref(),
                answer.element("ArgumentValue").as_deref()
            ),
            (Some(OBJECT_ATTRIBUTES_HEADER), Some(echoed)),
            "case {value:?}: expected the refusal to name the header and echo {echoed:?}, got \
             body {:?}",
            text(&answer)
        );
    }

    // And what a policy DENIES is not reported at all: the attributes read takes the
    // operation's own permission beside the read permission ("you need the `s3:GetObject` and
    // `s3:GetObjectAttributes` permissions" — this operation's own documentation), so an
    // explicit deny of either refuses it.
    for (case, action, bucket_suffix) in [
        ("the attributes action", "s3:GetObjectAttributes", "attributes"),
        ("the read action", "s3:GetObject", "read"),
        ("every action of this service", "s3:*", "everything"),
    ] {
        let denied = format!("attributes-denied-{bucket_suffix}");
        bucket(&router, &denied).await;
        let stored = put_object(&router, &denied, "stored.txt", BODY, &[]).await;
        assert_eq!(
            stored.status, 200,
            "case {case:?}: the object must be stored before the deny, got {} with body {:?}",
            stored.status,
            text(&stored)
        );
        let document = denying(&denied, action);
        let put = put_bucket_policy(&router, &denied, &document).await;
        assert_eq!(
            put.status, 204,
            "case {case:?}: the deny policy must be stored, got {} with body {:?}",
            put.status,
            text(&put)
        );
        let answer = get_object_attributes(
            &router,
            &denied,
            "stored.txt",
            &[(OBJECT_ATTRIBUTES_HEADER, "ETag")],
        )
        .await;
        assert_explicit_deny(
            &format!("an attributes read denied by {case}"),
            &answer,
            match action {
                "s3:GetObject" => "s3:GetObject",
                _ => "s3:GetObjectAttributes",
            },
            &object_arn(&denied, "stored.txt"),
        );
    }
}
