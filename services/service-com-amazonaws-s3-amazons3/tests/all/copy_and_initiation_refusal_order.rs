// SPDX-License-Identifier: CC0-1.0

//! WHICH of two faults a copy and a multipart initiation report, when a request carries both.
//!
//! A write that carries two faults S3 would each refuse earns exactly ONE refusal, and the
//! order the checks run in decides which — so the status a client branches on follows from
//! that order rather than from the request. The rules under test:
//!
//! 1. A request header in the COPY SOURCE namespace (`x-amz-copy-source-…`) that the
//!    operation binds no member to asks the copy for a qualification it has no form for, so
//!    it is refused — 400 `InvalidArgument` with the fixed `Illegal copy header`, naming the
//!    header and echoing the value — BEFORE the copy source is resolved. WHICH headers an
//!    operation takes is the model's: a whole-object copy binds the four conditions and the
//!    source's own SSE-C members, a part copy binds `x-amz-copy-source-range` beside them, so
//!    one header is illegal on the first and served by the second.
//! 2. The copy SOURCE is resolved before the copy-source SSE-C members are judged AGAINST it:
//!    a reference naming a key the source bucket does not hold is 404 `NoSuchKey` naming that
//!    key, where the same members against a source that is there are judged for the key they
//!    present.
//! 3. The COPY-SOURCE conditions a request states are evaluated BEFORE the key its destination
//!    would be encrypted under is resolved against KMS: a condition states what the caller
//!    expected the SOURCE to be, which is settled by the version the copy already read, so the
//!    412 and the `<Condition>` naming the header that did not hold are what such a request
//!    earns — where the DESTINATION's own precondition is judged at the write, after that key
//!    has been resolved, and a reference KMS holds no key for is answered with KMS's own
//!    `KMS.NotFoundException` (400).
//! 4. A multipart initiation answers the ENCRYPTION it asks for, then what it states about
//!    the VALUE of its checksum TYPE, then the tag set it carries — so a request faulting in
//!    two of the three is told about the earlier one. The one statement about that header
//!    which reports the ALGORITHM header as MISSING rather than a value as wrong is answered
//!    after the tag set instead.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object, multipart and KMS suites in this crate own), so what is pinned is
//! the wire document a client sees: the status, the `<Code>`, the `<Message>` and the
//! `<ArgumentName>` / `<ArgumentValue>` pair.

use super::bucket_lifecycle::{router, Answer};
use super::kms_key_references::{
    copy_object, create_multipart_upload, created_key, kms_arn, router_with_kms,
};
use super::multipart_part_copy::upload_part_copy;
use super::multipart_upload_completion::initiate;
use super::object_and_tagging_roundtrip::{bucket, expected_etag, put_object, text};

/// The bytes every source object in this suite holds.
const BODY: &[u8] = b"refusal-order-subject";

/// The codes these refusals carry (Amazon S3 API Reference, *Error responses*).
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INVALID_REQUEST: &str = "InvalidRequest";
const NO_SUCH_KEY: &str = "NoSuchKey";
const PRECONDITION_FAILED: &str = "PreconditionFailed";

/// The code S3 answers a write whose KMS key reference resolves to no key with — the KMS
/// exception's name qualified by the service that raised it.
const KMS_NOT_FOUND: &str = "KMS.NotFoundException";

/// The published sentence a copy header the operation does not take earns.
const ILLEGAL_COPY_HEADER: &str = "Illegal copy header";

/// The published sentence a key the source bucket does not hold earns.
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// The published sentence an unmet precondition earns.
const PRECONDITION_FAILED_MESSAGE: &str =
    "At least one of the pre-conditions you specified did not hold";

/// The sentence S3 answers a copy presenting a customer key for a source stored under no
/// encryption of that form.
const KEY_NOT_APPLICABLE: &str = "The encryption parameters are not applicable to this object.";

/// The header every encryption refusal of a write names.
const ENCRYPTION_HEADER: &str = "x-amz-server-side-encryption";

/// The published sentence an encryption method S3 does not implement earns.
const UNSUPPORTED_ENCRYPTION: &str = "The encryption method specified is not supported";

/// The published sentence a customer-provided key with no secret key beside it earns.
const NEEDS_SECRET_KEY: &str = "Requests specifying Server Side Encryption with Customer \
                                provided keys must provide an appropriate secret key.";

/// The published sentence a checksum-type header whose value names no type earns.
const CHECKSUM_TYPE_INVALID: &str = "Value for x-amz-checksum-type header is invalid.";

/// The published sentence a checksum type stated with no algorithm beside it earns.
const CHECKSUM_TYPE_WITHOUT_ALGORITHM: &str =
    "The x-amz-checksum-type header can only be used with the x-amz-checksum-algorithm header.";

/// The published sentence a tag-set header outside its grammar earns.
const TAGGING_ENCODING: &str = "The header 'x-amz-tagging' shall be encoded as UTF-8 then \
                                URLEncoded URL query parameters without tag name duplicates.";

/// A tag-set header outside that grammar: a query string naming one tag twice, which maps one
/// parameter to two values.
const MALFORMED_TAGGING: &str = "team=blue&team=green";

/// Assert `answer` is the refusal `(status, code, message)` names, and that its document
/// carries the `<ArgumentName>` / `<ArgumentValue>` pair `argument` names (`None` for a
/// refusal class that names no argument at all).
fn assert_refused(
    answer: &Answer,
    case: &str,
    status: u16,
    code: &str,
    message: &str,
    argument: Option<(&str, Option<&str>)>,
) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the {code:?} code, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the published sentence {message:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        argument.map(|(name, _)| name),
        "case {case:?}: expected the document to name {:?} as its argument, got {:?} in {:?}",
        argument.map(|(name, _)| name),
        answer.element("ArgumentName"),
        text(answer)
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        argument.and_then(|(_, value)| value),
        "case {case:?}: expected the document to echo {:?} as that argument's value, got {:?} \
         in {:?}",
        argument.and_then(|(_, value)| value),
        answer.element("ArgumentValue"),
        text(answer)
    );
}

/// The three members a copy presents the SOURCE object's own customer-provided key in, as the
/// model binds them (`smithy_query(query="operation",operation="CopyObject")` reports
/// `CopySourceSSECustomerAlgorithm`, `CopySourceSSECustomerKey` and
/// `CopySourceSSECustomerKeyMD5`).
const COPY_SOURCE_SSE_C_ALGORITHM: &str =
    "x-amz-copy-source-server-side-encryption-customer-algorithm";
const COPY_SOURCE_SSE_C_KEY: &str = "x-amz-copy-source-server-side-encryption-customer-key";
const COPY_SOURCE_SSE_C_KEY_MD5: &str =
    "x-amz-copy-source-server-side-encryption-customer-key-MD5";

/// One row of the illegal-copy-header table: the case, the header as sent and its value.
type IllegalHeaderRow = (&'static str, &'static str, &'static str);

/// The copy-source headers a WHOLE-OBJECT copy binds no member to. Each name is read off the
/// model (`smithy_query(query="operation",operation="CopyObject,UploadPartCopy")` lists every
/// `httpHeader` the two bind), so the rows differ along what makes a name unbound: a header
/// only the PART copy takes, the source's own SSE-C member spelled under the namespace twice,
/// a near-miss on a bound condition, and a qualification that travels inside the copy
/// source's own value rather than in a header of its own.
const ILLEGAL_COPY_HEADERS: [IllegalHeaderRow; 4] = [
    (
        "the byte range only a part copy takes",
        "x-amz-copy-source-range",
        "bytes=0-4",
    ),
    (
        "the source's SSE-C algorithm spelled under the namespace twice",
        "x-amz-copy-source-x-amz-server-side-encryption-customer-algorithm",
        "AES256",
    ),
    (
        "a near-miss on the bound If-Match condition",
        "x-amz-copy-source-if-match-etag",
        "\"d41d8cd98f00b204e9800998ecf8427e\"",
    ),
    (
        "a version id asked for in a header of its own",
        "x-amz-copy-source-version-id",
        "3sL4kqtJlcpXroDTDmJ+rmSpXd3dIbrHY+MTRCxf3vjVBH40Nr8X8gdRQBpUMLUo",
    ),
];

#[tokio::test]
async fn a_copy_source_header_the_operation_does_not_bind_is_an_illegal_copy_header() {
    let router = router();
    bucket(&router, "illegal-copy-origin").await;
    bucket(&router, "illegal-copy-target").await;
    let written = put_object(&router, "illegal-copy-origin", "source.bin", BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the copy source must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (index, (case, header, value)) in ILLEGAL_COPY_HEADERS.iter().enumerate() {
        // The same header against a source that IS there, against one that is NOT, and beside
        // a copy-source SSE-C trio that is itself unusable: the header is refused whatever the
        // store holds and whatever else the request carries, because no copy could be served
        // under it.
        let sources = [
            ("a source that exists", "illegal-copy-origin/source.bin"),
            ("a source key nothing was written to", "illegal-copy-origin/absent.bin"),
        ];
        let extras: [(&str, Vec<(&str, &str)>); 2] = [
            ("no other fault", Vec::new()),
            (
                "an incomplete copy-source SSE-C trio beside it",
                vec![(COPY_SOURCE_SSE_C_ALGORITHM, "AES256")],
            ),
        ];
        for (source_case, copy_source) in sources {
            for (extra_case, extra) in &extras {
                let case = format!("{case} ({source_case}, {extra_case})");
                let mut headers: Vec<(&str, &str)> = vec![(header, value)];
                headers.extend_from_slice(extra);
                let copied = copy_object(
                    &router,
                    "illegal-copy-target",
                    &format!("copies/{index}.bin"),
                    copy_source,
                    &headers,
                )
                .await;
                assert_refused(
                    &copied,
                    &case,
                    400,
                    INVALID_ARGUMENT,
                    ILLEGAL_COPY_HEADER,
                    Some((header, Some(value))),
                );
            }
        }
    }

    // The bound half of the same namespace is NOT swept up: a copy stating the conditions the
    // model binds, each holding, is served.
    let etag = expected_etag(BODY);
    let conditional = copy_object(
        &router,
        "illegal-copy-target",
        "copies/conditional.bin",
        "illegal-copy-origin/source.bin",
        &[
            ("x-amz-copy-source-if-match", etag.as_str()),
            ("x-amz-copy-source-if-none-match", "\"not-the-source\""),
            (
                "x-amz-copy-source-if-unmodified-since",
                "Fri, 01 Jan 2100 00:00:00 GMT",
            ),
        ],
    )
    .await;
    assert_eq!(
        conditional.status, 200,
        "a copy stating only the conditions the model binds must be served, got {} with body \
         {:?}",
        conditional.status,
        text(&conditional)
    );
}

#[tokio::test]
async fn the_part_copy_serves_the_source_range_a_whole_object_copy_calls_illegal() {
    let router = router();
    bucket(&router, "range-copy-origin").await;
    bucket(&router, "range-copy-target").await;
    put_object(&router, "range-copy-origin", "source.bin", BODY, &[]).await;

    // `x-amz-copy-source-range` is bound on `UploadPartCopy` and on no other copy, so the one
    // header is served here and refused by the whole-object copy above.
    let upload_id = initiate(&router, "range-copy-target", "assembled.bin").await;
    let part = upload_part_copy(
        &router,
        "range-copy-target",
        "assembled.bin",
        &upload_id,
        1,
        "range-copy-origin/source.bin",
        &[("x-amz-copy-source-range", "bytes=0-4")],
    )
    .await;
    assert_eq!(
        part.status, 200,
        "a part copy must serve the source range it binds, got {} with body {:?}",
        part.status,
        text(&part)
    );

    // And a header THIS operation binds no member to is illegal here too, with the same
    // envelope.
    for (case, header, value) in ILLEGAL_COPY_HEADERS
        .iter()
        .filter(|(_, header, _)| *header != "x-amz-copy-source-range")
    {
        let refused = upload_part_copy(
            &router,
            "range-copy-target",
            "assembled.bin",
            &upload_id,
            2,
            "range-copy-origin/source.bin",
            &[(header, value)],
        )
        .await;
        assert_refused(
            &refused,
            case,
            400,
            INVALID_ARGUMENT,
            ILLEGAL_COPY_HEADER,
            Some((header, Some(value))),
        );
    }
}

#[tokio::test]
async fn a_copy_resolves_its_source_before_judging_the_copy_source_sse_c_members_against_it() {
    let router = router();
    bucket(&router, "source-first-origin").await;
    bucket(&router, "source-first-target").await;
    let written = put_object(&router, "source-first-origin", "present.bin", BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the source the control rows name must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // Thirty-two bytes of key material base64-encoded — the length the algorithm takes — and a
    // digest that is not the digest of it: the rows differ along WHICH well-formed member set
    // the copy presents, each of them a set the source object itself is what decides the fate
    // of.
    let key = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
    let digest = "WlNZcT9XKzdnbFlDQUFBQQ==";
    let rows: [(&str, Vec<(&str, &str)>); 3] = [
        (
            "an algorithm and a key with no digest of it",
            vec![
                (COPY_SOURCE_SSE_C_ALGORITHM, "AES256"),
                (COPY_SOURCE_SSE_C_KEY, key),
            ],
        ),
        (
            "an algorithm, a key and a digest that is not the digest of it",
            vec![
                (COPY_SOURCE_SSE_C_ALGORITHM, "AES256"),
                (COPY_SOURCE_SSE_C_KEY, key),
                (COPY_SOURCE_SSE_C_KEY_MD5, digest),
            ],
        ),
        (
            "the same members in the order an SDK sends them last",
            vec![
                (COPY_SOURCE_SSE_C_KEY_MD5, digest),
                (COPY_SOURCE_SSE_C_KEY, key),
                (COPY_SOURCE_SSE_C_ALGORITHM, "AES256"),
            ],
        ),
    ];

    for (index, (case, headers)) in rows.iter().enumerate() {
        // The source key nothing was written to: the answer is about the object that is
        // missing, not about the members.
        let refused = copy_object(
            &router,
            "source-first-target",
            &format!("copies/{index}.bin"),
            "source-first-origin/never-written.bin",
            headers,
        )
        .await;
        assert_refused(&refused, case, 404, NO_SUCH_KEY, NO_SUCH_KEY_MESSAGE, None);
        assert_eq!(
            refused.element("Key").as_deref(),
            Some("never-written.bin"),
            "case {case:?}: the document must name the source key that is missing, got {:?} in \
             {:?}",
            refused.element("Key"),
            text(&refused)
        );

        // The control: the SAME members against a source that IS there are judged for the key
        // they present, which is what proves the 404 above is the ORDER rather than the
        // members being served.
        let presented = copy_object(
            &router,
            "source-first-target",
            &format!("copies/{index}-present.bin"),
            "source-first-origin/present.bin",
            headers,
        )
        .await;
        assert_refused(
            &presented,
            &format!("{case} against a source that exists"),
            400,
            INVALID_REQUEST,
            KEY_NOT_APPLICABLE,
            None,
        );
    }
}

/// One row of the precondition table: the case, the headers that state a condition which does
/// not hold, whether the condition is about the COPY SOURCE, and whether the DESTINATION key has
/// to hold an object for it to be judged against.
///
/// A condition about the copy SOURCE is judged BEFORE the destination's key is resolved, so a
/// request stating one that does not hold is answered about that condition whatever key it names;
/// a condition about the DESTINATION is judged after, so such a request is answered about a key
/// the key store holds none for.
struct ConditionRow {
    case: &'static str,
    headers: Vec<(&'static str, String)>,
    source_condition: bool,
    needs_destination_object: bool,
}

#[tokio::test]
async fn a_copy_judges_its_source_conditions_before_resolving_its_destination_key() {
    let router = router_with_kms();
    bucket(&router, "kms-order-origin").await;
    bucket(&router, "kms-order-target").await;
    let written = put_object(&router, "kms-order-origin", "source.bin", BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the copy source must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let etag = expected_etag(BODY);
    // A key id KMS could have issued that no `CreateKey` of this endpoint minted, and a key it
    // really holds — made with KMS's own operation over the same engine.
    let unminted = kms_arn("key/1f0b8c7a-6d52-4e39-9a11-7c8de5f06b42");
    let (_, resolvable) = created_key(&router, "the key this suite's control rows name").await;
    let absent_key_message = format!("Key '{unminted}' does not exist");

    // The rows differ along WHICH precondition the request states and which object it is
    // judged against — the source's entity tag both ways, the source's last-modified time both
    // ways, and the DESTINATION's own entity tag, which is the other family of conditions a
    // copy carries.
    let rows = [
        ConditionRow {
            case: "a copy-source If-Match naming a tag the source does not have",
            headers: vec![(
                "x-amz-copy-source-if-match",
                "\"d41d8cd98f00b204e9800998ecf8427e\"".to_string(),
            )],
            source_condition: true,
            needs_destination_object: false,
        },
        ConditionRow {
            case: "a copy-source If-None-Match naming the tag the source does have",
            headers: vec![("x-amz-copy-source-if-none-match", etag.clone())],
            source_condition: true,
            needs_destination_object: false,
        },
        ConditionRow {
            case: "a copy-source If-Unmodified-Since before the source was written",
            headers: vec![(
                "x-amz-copy-source-if-unmodified-since",
                "Sat, 01 Jan 2000 00:00:00 GMT".to_string(),
            )],
            source_condition: true,
            needs_destination_object: false,
        },
        ConditionRow {
            case: "a destination If-Match naming a tag the destination does not have",
            headers: vec![(
                "If-Match",
                "\"d41d8cd98f00b204e9800998ecf8427e\"".to_string(),
            )],
            source_condition: false,
            needs_destination_object: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let destination_key = format!("copies/{index}.bin");
        if row.needs_destination_object {
            let held = put_object(
                &router,
                "kms-order-target",
                &destination_key,
                b"the object the destination already holds",
                &[],
            )
            .await;
            assert_eq!(
                held.status, 200,
                "case {:?}: the destination object must be written first, got {} with body {:?}",
                row.case,
                held.status,
                text(&held)
            );
        }
        // Both KMS algorithms, so neither answer is keyed to one of the two values a key id
        // may accompany.
        for algorithm in ["aws:kms", "aws:kms:dsse"] {
            let mut absent: Vec<(&str, &str)> = vec![
                (ENCRYPTION_HEADER, algorithm),
                (
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    unminted.as_str(),
                ),
            ];
            let stated: Vec<(&str, &str)> = row
                .headers
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            absent.extend_from_slice(&stated);
            let refused = copy_object(
                &router,
                "kms-order-target",
                &destination_key,
                "kms-order-origin/source.bin",
                &absent,
            )
            .await;
            // A condition about the copy SOURCE is judged BEFORE the destination's key is
            // resolved, so such a request is answered about the condition; one about the
            // DESTINATION is judged after, so the key the key store holds none for is what
            // that request is answered about.
            match row.source_condition {
                true => assert_refused(
                    &refused,
                    &format!("{} with a key KMS holds none for ({algorithm})", row.case),
                    412,
                    PRECONDITION_FAILED,
                    PRECONDITION_FAILED_MESSAGE,
                    None,
                ),
                false => assert_refused(
                    &refused,
                    &format!("{} with a key KMS holds none for ({algorithm})", row.case),
                    400,
                    KMS_NOT_FOUND,
                    absent_key_message.as_str(),
                    None,
                ),
            }

            // The control: the SAME request with a key KMS does hold is refused for the
            // condition, which is what proves the condition really did not hold.
            let mut resolved: Vec<(&str, &str)> = vec![
                (ENCRYPTION_HEADER, algorithm),
                (
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    resolvable.as_str(),
                ),
            ];
            resolved.extend_from_slice(&stated);
            let conditional = copy_object(
                &router,
                "kms-order-target",
                &destination_key,
                "kms-order-origin/source.bin",
                &resolved,
            )
            .await;
            assert_refused(
                &conditional,
                &format!("{} with a key KMS holds ({algorithm})", row.case),
                412,
                PRECONDITION_FAILED,
                PRECONDITION_FAILED_MESSAGE,
                None,
            );
        }
    }

    // And a copy whose condition HOLDS and whose key resolves is served, so neither refusal
    // above is what this request earns by default.
    let served = copy_object(
        &router,
        "kms-order-target",
        "copies/served.bin",
        "kms-order-origin/source.bin",
        &[
            (ENCRYPTION_HEADER, "aws:kms"),
            (
                "x-amz-server-side-encryption-aws-kms-key-id",
                resolvable.as_str(),
            ),
            ("x-amz-copy-source-if-match", etag.as_str()),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a copy whose condition holds under a key KMS resolves must be served, got {} with \
         body {:?}",
        served.status,
        text(&served)
    );
}

/// One row of the initiation table: the case, the headers it carries, and the refusal it
/// earns — the status, the code, the sentence and the argument pair the document names.
struct InitiationRow {
    case: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    code: &'static str,
    message: &'static str,
    argument: Option<(&'static str, Option<&'static str>)>,
}

#[tokio::test]
async fn an_initiation_answers_its_encryption_then_its_checksum_type_then_its_tag_set() {
    let router = router();
    bucket(&router, "initiation-order-bucket").await;

    // The rows differ along WHICH pair of faults the initiation carries — an encryption
    // method S3 does not implement, a customer-provided key with no secret key, a checksum
    // type whose value names no type, a type stated with no algorithm, a type the algorithm
    // does not admit, and a tag-set header outside its grammar — and each fault appears both
    // alone and beside a later one, so what is pinned is the order rather than one pairing.
    let rows = [
        InitiationRow {
            case: "an unsupported encryption method alone",
            headers: vec![(ENCRYPTION_HEADER, "AES512")],
            code: INVALID_ARGUMENT,
            message: UNSUPPORTED_ENCRYPTION,
            argument: Some((ENCRYPTION_HEADER, Some("AES512"))),
        },
        InitiationRow {
            case: "an unsupported encryption method beside a checksum type that names none",
            headers: vec![
                (ENCRYPTION_HEADER, "AES512"),
                ("x-amz-checksum-algorithm", "CRC32"),
                ("x-amz-checksum-type", "PARTIAL"),
            ],
            code: INVALID_ARGUMENT,
            message: UNSUPPORTED_ENCRYPTION,
            argument: Some((ENCRYPTION_HEADER, Some("AES512"))),
        },
        InitiationRow {
            case: "an unsupported encryption method beside a malformed tag set",
            headers: vec![
                (ENCRYPTION_HEADER, "AES512"),
                ("x-amz-tagging", MALFORMED_TAGGING),
            ],
            code: INVALID_ARGUMENT,
            message: UNSUPPORTED_ENCRYPTION,
            argument: Some((ENCRYPTION_HEADER, Some("AES512"))),
        },
        InitiationRow {
            case: "a customer-provided key with no secret key alone",
            headers: vec![
                ("x-amz-server-side-encryption-customer-algorithm", "AES256"),
                (
                    "x-amz-server-side-encryption-customer-key-MD5",
                    "4QrcOUm6Wau+VuBX8g+IPg==",
                ),
            ],
            code: INVALID_ARGUMENT,
            message: NEEDS_SECRET_KEY,
            argument: Some((ENCRYPTION_HEADER, None)),
        },
        InitiationRow {
            case: "a customer-provided key with no secret key beside a checksum type that \
                   names none",
            headers: vec![
                ("x-amz-server-side-encryption-customer-algorithm", "AES256"),
                (
                    "x-amz-server-side-encryption-customer-key-MD5",
                    "4QrcOUm6Wau+VuBX8g+IPg==",
                ),
                ("x-amz-checksum-algorithm", "CRC32"),
                ("x-amz-checksum-type", "PARTIAL"),
            ],
            code: INVALID_ARGUMENT,
            message: NEEDS_SECRET_KEY,
            argument: Some((ENCRYPTION_HEADER, None)),
        },
        InitiationRow {
            case: "a customer-provided key with no secret key beside a malformed tag set",
            headers: vec![
                ("x-amz-server-side-encryption-customer-algorithm", "AES256"),
                (
                    "x-amz-server-side-encryption-customer-key-MD5",
                    "4QrcOUm6Wau+VuBX8g+IPg==",
                ),
                ("x-amz-tagging", MALFORMED_TAGGING),
            ],
            code: INVALID_ARGUMENT,
            message: NEEDS_SECRET_KEY,
            argument: Some((ENCRYPTION_HEADER, None)),
        },
        InitiationRow {
            case: "a checksum type that names none alone",
            headers: vec![
                ("x-amz-checksum-algorithm", "CRC32"),
                ("x-amz-checksum-type", "PARTIAL"),
            ],
            code: INVALID_REQUEST,
            message: CHECKSUM_TYPE_INVALID,
            argument: None,
        },
        InitiationRow {
            case: "a checksum type that names none beside a malformed tag set",
            headers: vec![
                ("x-amz-checksum-algorithm", "CRC32"),
                ("x-amz-checksum-type", "PARTIAL"),
                ("x-amz-tagging", MALFORMED_TAGGING),
            ],
            code: INVALID_REQUEST,
            message: CHECKSUM_TYPE_INVALID,
            argument: None,
        },
        InitiationRow {
            case: "a checksum type with no algorithm beside a malformed tag set",
            headers: vec![
                ("x-amz-checksum-type", "FULL_OBJECT"),
                ("x-amz-tagging", MALFORMED_TAGGING),
            ],
            // The statement that the ALGORITHM header is missing is answered AFTER the tag
            // set, where the two about the type's own VALUE are answered before it.
            code: INVALID_ARGUMENT,
            message: TAGGING_ENCODING,
            argument: Some(("x-amz-tagging", Some(MALFORMED_TAGGING))),
        },
        InitiationRow {
            case: "a checksum type with no algorithm alone",
            headers: vec![("x-amz-checksum-type", "FULL_OBJECT")],
            code: INVALID_REQUEST,
            message: CHECKSUM_TYPE_WITHOUT_ALGORITHM,
            argument: None,
        },
        InitiationRow {
            case: "a checksum type the algorithm does not admit beside a malformed tag set",
            headers: vec![
                ("x-amz-checksum-algorithm", "SHA256"),
                ("x-amz-checksum-type", "FULL_OBJECT"),
                ("x-amz-tagging", MALFORMED_TAGGING),
            ],
            code: INVALID_REQUEST,
            // The sentence names the pair the request stated, which is what says which of the
            // two headers has to change; S3 words the algorithm half of it in the spelling the
            // checksum header carries it in.
            message: "The FULL_OBJECT checksum type cannot be used with the sha256 checksum \
                      algorithm.",
            argument: None,
        },
        InitiationRow {
            case: "a malformed tag set alone",
            headers: vec![("x-amz-tagging", MALFORMED_TAGGING)],
            code: INVALID_ARGUMENT,
            message: TAGGING_ENCODING,
            argument: Some(("x-amz-tagging", Some(MALFORMED_TAGGING))),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let initiated = create_multipart_upload(
            &router,
            "initiation-order-bucket",
            &format!("uploads/{index}.bin"),
            &row.headers,
        )
        .await;
        assert_refused(
            &initiated,
            row.case,
            400,
            row.code,
            row.message,
            row.argument,
        );
    }

    // A request carrying NONE of those faults is initiated, so the refusals above are the
    // faults' own and not this surface refusing every initiation.
    let served = create_multipart_upload(
        &router,
        "initiation-order-bucket",
        "uploads/served.bin",
        &[
            ("x-amz-checksum-algorithm", "CRC32"),
            ("x-amz-checksum-type", "FULL_OBJECT"),
            ("x-amz-tagging", "team=blue"),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "an initiation stating a well-formed pair and tag set must be served, got {} with body \
         {:?}",
        served.status,
        text(&served)
    );
    assert!(
        served.element("UploadId").is_some(),
        "the initiation must report the upload id it minted, got {:?}",
        text(&served)
    );
}
