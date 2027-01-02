// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the requests S3 REFUSES that this emulator used to perform: a bucket
//! name outside the published naming rules, a bucket-region filter stated to another Region's
//! endpoint, a part whose checksum algorithm is not the upload's, a configuration document
//! outside the schema the API publishes for it, and a governance bypass asked of a bucket with
//! no Object Lock.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, error code, message, recorded state) rather than any handler's internals.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! 1. A general purpose bucket name is a series of LABELS separated by periods, and each label
//!    begins and ends with a lowercase letter or a number (Amazon S3 User Guide, the
//!    DNS-compliance rules of *Bucket naming rules*) — so a name whose inner label ends in or
//!    begins with a separator is a name S3 holds no bucket under, however well the name's own
//!    two ends are spelled.
//! 2. A Region's endpoint serves that Region, so a `bucket-region` filter naming another
//!    Region is refused for the parameter rather than answered with a listing
//!    (`ListBucketsRequest$BucketRegion`).
//! 3. A part's checksum algorithm "must be the same for all parts and it match the algorithm
//!    that you specified for the multipart upload request"
//!    (`UploadPartRequest$ChecksumAlgorithm`), so a part declaring another one is refused.
//! 4. A request document that does not validate against the schema the API publishes for it —
//!    an element the schema does not declare where it arrived, a single member named twice, a
//!    container naming none of a child it requires — is refused `MalformedXML`, whichever
//!    operation's document it is.
//! 5. A governance bypass asks for a retention only an Object Lock enabled bucket can hold, so
//!    a request asking for one against a bucket without Object Lock is refused for the field.

use service_com_amazonaws_s3_amazons3::state::full_object_checksum;

use super::bucket_lifecycle::{create_bucket, router, send, send_bytes, send_in_region};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The code S3 answers a bucket name it holds no bucket under with, and its status (Amazon S3
/// *Error responses*: "InvalidBucketName — The specified bucket is not valid", HTTP 400).
const INVALID_BUCKET_NAME: &str = "InvalidBucketName";
/// See [`INVALID_BUCKET_NAME`] — the fixed sentence that code publishes.
const INVALID_BUCKET_NAME_MESSAGE: &str = "The specified bucket is not valid.";

/// The code S3 answers a request parameter it cannot accept with.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The code S3 answers a request it cannot carry out as given with.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a document that does not validate against its published schema with.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`] — the fixed sentence that code publishes, written out here rather than
/// imported so a wording regression fails this suite.
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The sentence S3 refuses a `bucket-region` filter stated to another Region's endpoint with.
const BUCKET_REGION_ENDPOINT_MESSAGE: &str =
    "Requests with bucket-region specified must be made to the corresponding regional endpoint";

/// The sentence S3 refuses a governance bypass asked of a bucket without Object Lock with.
const BYPASS_WITHOUT_LOCK_MESSAGE: &str =
    "x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.";

/// The sentence S3 refuses a request stating SEVERAL checksums for one object with.
const SEVERAL_CHECKSUMS_MESSAGE: &str = "Invalid Base64 or multiple checksums present in request";

/// The order the completion declares its `Checksum*` members in, which is the order a refusal
/// about several of them echoes their values in. Source:
/// `smithy_query(query="operation",operation="CompleteMultipartUpload")`.
const CHECKSUM_MEMBER_ORDER: [&str; 10] = [
    "CRC32",
    "CRC32C",
    "CRC64NVME",
    "SHA1",
    "SHA256",
    "SHA512",
    "MD5",
    "XXHASH64",
    "XXHASH3",
    "XXHASH128",
];

/// The sentence S3 refuses a part whose checksum algorithm is not the upload's with: the two
/// algorithms, each as the `x-amz-checksum-*` headers spell them (lower case).
fn checksum_type_mismatch_message(expected: &str, actual: &str) -> String {
    format!(
        "Checksum Type mismatch occurred, expected checksum Type: {}, actual checksum Type: {}",
        expected.to_ascii_lowercase(),
        actual.to_ascii_lowercase()
    )
}

/// RULE 1: every LABEL of a bucket name begins and ends with a letter or a number, so a create
/// naming one that does not is refused `InvalidBucketName` with the rejected name in its
/// `<BucketName>`, and no bucket comes into being.
#[tokio::test]
async fn a_bucket_name_whose_label_ends_in_a_separator_is_refused() {
    let router = router();
    // Rows differing in WHICH label breaks the rule and HOW: a label ending in a hyphen before
    // the period, one beginning with a hyphen after it, a three-label name whose middle label
    // is the one at fault, and a name whose inner label is empty.
    let refused: [&str; 5] = [
        "ledger-.b",
        "ledger.-b",
        "ledger.-mid.b",
        "ledger.mid-.b",
        "ledger..b",
    ];
    for name in refused {
        let answered = create_bucket(&router, name, None, None).await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {name:?}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_BUCKET_NAME,
            "case {name:?}: expected the code {INVALID_BUCKET_NAME}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            INVALID_BUCKET_NAME_MESSAGE,
            "case {name:?}: expected the fixed sentence that code publishes, got {:?}",
            answered.error_message()
        );
        assert_eq!(
            answered.element("BucketName").as_deref(),
            Some(name),
            "case {name:?}: the envelope must name the rejected name, got body {body:?}",
            );
    }

    // The controls: names whose every label is well formed, including one with a hyphen INSIDE
    // a label and one with several labels — so the refusals above are about the label ends and
    // not about periods or hyphens as such.
    for name in ["ledger.b", "a-b.c-d", "ledger.mid.b"] {
        let answered = create_bucket(&router, name, None, None).await;
        assert_eq!(
            answered.status, 200,
            "case {name:?}: every label is well formed, so the create must be served, got {} \
             with body {:?}",
            answered.status,
            text(&answered)
        );
    }
}

/// RULE 2: a `bucket-region` filter is served by the endpoint of the Region it names and
/// refused by every other, with the `<ArgumentName>` naming the parameter.
#[tokio::test]
async fn a_bucket_region_filter_belongs_to_its_own_endpoint() {
    let router = router();
    // One bucket per Region, so a served listing has something to report and the refusals
    // below are not about an empty account.
    let regions: [&str; 3] = ["us-east-1", "us-west-2", "eu-west-1"];
    for region in regions {
        let constraint = match region {
            "us-east-1" => None,
            other => Some(other),
        };
        let created = create_bucket(&router, &format!("listing-{region}"), constraint, None).await;
        assert_eq!(
            created.status, 200,
            "the bucket for {region} must be created first, got {} with body {:?}",
            created.status,
            text(&created)
        );
    }

    // Every pairing of an endpoint with a filter: the matching ones are served, and the rest
    // are refused for the parameter.
    for endpoint in regions {
        for filter in regions {
            let case = format!("the {endpoint} endpoint asked for bucket-region={filter}");
            let answered = send_in_region(
                &router,
                endpoint,
                "GET",
                &format!("/?x-id=ListBuckets&bucket-region={filter}"),
                &[],
                "",
            )
            .await;
            let body = text(&answered);
            if endpoint == filter {
                assert_eq!(
                    answered.status, 200,
                    "case {case}: the endpoint serves its own Region, got {} with body {body:?}",
                    answered.status
                );
                assert_eq!(
                    answered.elements("Name"),
                    vec![format!("listing-{filter}")],
                    "case {case}: expected the one bucket of that Region, got body {body:?}"
                );
                continue;
            }
            assert_eq!(
                answered.status, 400,
                "case {case}: expected HTTP 400, got {} with body {body:?}",
                answered.status
            );
            assert_eq!(
                answered.error_code(),
                INVALID_ARGUMENT,
                "case {case}: expected the code {INVALID_ARGUMENT}, got {:?} in body {body:?}",
                answered.error_code()
            );
            assert_eq!(
                answered.error_message(),
                BUCKET_REGION_ENDPOINT_MESSAGE,
                "case {case}: expected the sentence naming the rule, got {:?}",
                answered.error_message()
            );
            assert_eq!(
                answered.element("ArgumentName").as_deref(),
                Some("bucket-region"),
                "case {case}: the envelope must name the parameter, got body {body:?}"
            );
        }
    }
}

/// RULE 3: a part carries the checksum algorithm the upload was created with, so a part
/// declaring another one is refused and nothing is recorded under its part number.
#[tokio::test]
async fn a_part_must_carry_the_uploads_own_checksum_algorithm() {
    let router = router();
    let name = "part-checksum-algorithm-bucket";
    bucket(&router, name).await;

    // Rows differing in the algorithm the upload was created with and the one the part
    // declares — two digest families, each in both directions, plus the matching pair as the
    // control. Source for the values: `ChecksumAlgorithm`
    // (`smithy_query(query="shape",shape="ChecksumAlgorithm")`).
    let pairs: [(&str, &str); 5] = [
        ("CRC32", "SHA256"),
        ("SHA256", "CRC32"),
        ("CRC32", "CRC32C"),
        ("SHA1", "CRC64NVME"),
        ("CRC32", "CRC32"),
    ];
    for (created_with, declared) in pairs {
        let case = format!("an upload created with {created_with}, a part declaring {declared}");
        let key = format!("{created_with}-{declared}.bin");
        let initiated = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploads"),
            &[("x-amz-checksum-algorithm", created_with)],
            "",
        )
        .await;
        assert_eq!(
            initiated.status, 200,
            "case {case}: the upload must be initiated first, got {} with body {:?}",
            initiated.status,
            text(&initiated)
        );
        let upload_id = initiated
            .element("UploadId")
            .expect("an initiation must report an UploadId");

        // The part carries the digest its declared algorithm really produces over these
        // bytes, computed the way the store computes one, so what the refusal is about is the
        // ALGORITHM the part names and not a value that describes nothing.
        let body: &[u8] = b"the bytes of one part";
        let digest = full_object_checksum(declared, body)
            .unwrap_or_else(|| panic!("case {case}: {declared} must have an implementation"));
        let header = format!("x-amz-checksum-{}", declared.to_ascii_lowercase());
        let answered = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
            &[
                ("x-amz-sdk-checksum-algorithm", declared),
                (header.as_str(), digest.as_str()),
            ],
            body,
        )
        .await;
        let body = text(&answered);
        if created_with == declared {
            assert_eq!(
                answered.status, 200,
                "case {case}: the algorithms agree, so the part must be stored, got {} with \
                 body {body:?}",
                answered.status
            );
            continue;
        }
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_REQUEST,
            "case {case}: expected the code {INVALID_REQUEST}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            checksum_type_mismatch_message(created_with, declared),
            "case {case}: expected the sentence naming both kinds, got {:?}",
            answered.error_message()
        );

        // Nothing was recorded under that part number: a refused part leaves the slot as it
        // was, which is what the upload's own part listing reports.
        let parts = send(
            &router,
            "GET",
            &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
            &[],
            "",
        )
        .await;
        assert!(
            parts.elements("PartNumber").is_empty(),
            "case {case}: a refused part must record nothing, got body {:?}",
            text(&parts)
        );
    }
}

/// One document case: the request that carries it, and what makes it fail to validate.
struct DocumentCase {
    /// What the case is, for the assertion messages.
    case: &'static str,
    /// The method of the request carrying it.
    method: &'static str,
    /// The path, with the subresource the document is for.
    path: &'static str,
    /// The document itself, as the request spells it.
    document: &'static str,
}

/// RULE 4: a document outside the schema the API publishes for it is refused `MalformedXML`,
/// whichever operation's document it is, and records nothing.
#[tokio::test]
async fn a_document_outside_the_published_schema_is_refused() {
    let router = router();
    let name = "document-schema-bucket";
    bucket(&router, name).await;

    // Rows spanning the three families of fault — an element the schema declares nowhere, a
    // single member named twice, and a container naming none of a child it requires — across
    // the documents of three operations, so the rule is pinned where it holds rather than for
    // one payload.
    let cases: [DocumentCase; 7] = [
        DocumentCase {
            case: "a request-payment document naming an element the schema does not declare",
            method: "PUT",
            path: "?requestPayment",
            document: "<RequestPaymentConfiguration><Payer>Requester</Payer>\
                       <Unknown>x</Unknown></RequestPaymentConfiguration>",
        },
        DocumentCase {
            case: "a request-payment document naming its single member twice",
            method: "PUT",
            path: "?requestPayment",
            document: "<RequestPaymentConfiguration><Payer>Requester</Payer>\
                       <Payer>BucketOwner</Payer></RequestPaymentConfiguration>",
        },
        DocumentCase {
            case: "a request-payment document naming none of the child it requires",
            method: "PUT",
            path: "?requestPayment",
            document: "<RequestPaymentConfiguration></RequestPaymentConfiguration>",
        },
        DocumentCase {
            case: "a request-payment document whose root names another container",
            method: "PUT",
            path: "?requestPayment",
            document: "<AccelerateConfiguration><Status>Enabled</Status>\
                       </AccelerateConfiguration>",
        },
        DocumentCase {
            case: "an accelerate document naming an element the schema does not declare",
            method: "PUT",
            path: "?accelerate",
            document: "<AccelerateConfiguration><Status>Enabled</Status>\
                       <Unknown>x</Unknown></AccelerateConfiguration>",
        },
        DocumentCase {
            case: "an accelerate document naming its single member twice",
            method: "PUT",
            path: "?accelerate",
            document: "<AccelerateConfiguration><Status>Enabled</Status>\
                       <Status>Suspended</Status></AccelerateConfiguration>",
        },
        DocumentCase {
            case: "an accelerate document whose root names another container",
            method: "PUT",
            path: "?accelerate",
            document: "<RequestPaymentConfiguration><Payer>Requester</Payer>\
                       </RequestPaymentConfiguration>",
        },
    ];

    for row in cases {
        let answered = send(
            &router,
            row.method,
            &format!("/{name}{}", row.path),
            &[],
            row.document,
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {}: expected HTTP 400, got {} with body {body:?}",
            row.case, answered.status
        );
        assert_eq!(
            answered.error_code(),
            MALFORMED_XML,
            "case {}: expected the code {MALFORMED_XML}, got {:?} in body {body:?}",
            row.case,
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {}: expected the fixed sentence that code publishes, got {:?}",
            row.case,
            answered.error_message()
        );
    }

    // Nothing the refused puts asked for was recorded: both subresources still read as the
    // bucket's defaults.
    let payment = send(&router, "GET", &format!("/{name}?requestPayment"), &[], "").await;
    assert_eq!(
        payment.element("Payer").as_deref(),
        Some("BucketOwner"),
        "a refused put must record no payer, got body {:?}",
        text(&payment)
    );
    let accelerate = send(&router, "GET", &format!("/{name}?accelerate"), &[], "").await;
    assert_eq!(
        accelerate.element("Status"),
        None,
        "a refused put must record no acceleration state, got body {:?}",
        text(&accelerate)
    );
}

/// RULE 4, for the document a CREATE carries: a `CreateBucketConfiguration` outside the
/// published schema is refused `MalformedXML`, and no bucket comes into being.
#[tokio::test]
async fn a_create_configuration_outside_the_published_schema_is_refused() {
    let router = router();
    // Rows spanning the same three families of fault over this document's own containers.
    let cases: [(&str, &str, &str); 4] = [
        (
            "a configuration naming an element the schema does not declare",
            "create-document-undeclared",
            "<CreateBucketConfiguration><Unknown>x</Unknown></CreateBucketConfiguration>",
        ),
        (
            "a configuration naming its location constraint twice",
            "create-document-doubled",
            "<CreateBucketConfiguration><LocationConstraint>us-east-1</LocationConstraint>\
             <LocationConstraint>us-west-2</LocationConstraint></CreateBucketConfiguration>",
        ),
        (
            "a tag naming none of the children it requires",
            "create-document-bare-tag",
            "<CreateBucketConfiguration><Tags><Tag></Tag></Tags></CreateBucketConfiguration>",
        ),
        (
            "a bucket container stating no type",
            "create-document-typeless-bucket",
            "<CreateBucketConfiguration><Bucket><DataRedundancy>SingleAvailabilityZone\
             </DataRedundancy></Bucket></CreateBucketConfiguration>",
        ),
    ];

    for (case, name, document) in cases {
        let answered = send_in_region(
            &router,
            "us-east-1",
            "PUT",
            &format!("/{name}"),
            &[],
            document,
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            MALFORMED_XML,
            "case {case}: expected the code {MALFORMED_XML}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case}: expected the fixed sentence that code publishes, got {:?}",
            answered.error_message()
        );

        // No bucket came into being under that name: the read of it is the absence every
        // bucket-scoped read answers for a bucket this emulator does not hold.
        let head = send(&router, "HEAD", &format!("/{name}"), &[], "").await;
        assert_eq!(
            head.status, 404,
            "case {case}: a refused create must leave no bucket, got {} for the read",
            head.status
        );
    }
}

/// RULE 4, for the parts list a COMPLETION carries: a list outside the published schema is
/// refused `MalformedXML`, and the upload is still in progress with every part it held.
#[tokio::test]
async fn a_parts_list_outside_the_published_schema_is_refused() {
    let router = router();
    let name = "parts-list-schema-bucket";
    bucket(&router, name).await;
    let key = "assembled.bin";

    let initiated = send(&router, "POST", &format!("/{name}/{key}?uploads"), &[], "").await;
    assert_eq!(
        initiated.status, 200,
        "the upload must be initiated first, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let part = send_bytes(
        &router,
        "PUT",
        &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        b"the bytes of one part",
    )
    .await;
    let etag = part
        .header("etag")
        .expect("a part upload must report an ETag header");

    // Rows spanning the families of fault this document can carry: an element the schema
    // declares nowhere, a single member of a part named twice, and a part misnested inside
    // another part. The CONTAINER's own name is not one of them — S3 reads this payload under
    // whatever name the document spells its root with, which
    // [`super::request_document_root_elements`] pins.
    let documents: [(&str, String); 3] = [
        (
            "a part naming an element the schema does not declare",
            format!(
                "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
                 <Unknown>x</Unknown></Part></CompleteMultipartUpload>"
            ),
        ),
        (
            "a part naming its entity tag twice",
            format!(
                "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
                 <ETag>{etag}</ETag></Part></CompleteMultipartUpload>"
            ),
        ),
        (
            "a part misnested inside another part",
            format!(
                "<CompleteMultipartUpload><Part><Part><PartNumber>1</PartNumber>\
                 <ETag>{etag}</ETag></Part></Part></CompleteMultipartUpload>"
            ),
        ),
    ];

    for (case, document) in documents {
        let answered = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &[],
            &document,
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            MALFORMED_XML,
            "case {case}: expected the code {MALFORMED_XML}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case}: expected the fixed sentence that code publishes, got {:?}",
            answered.error_message()
        );
    }

    // The upload is still in progress with the part it held, so a refused completion assembled
    // nothing and took nothing away — and the list the published schema DOES admit completes
    // it, which is what tells the refusals above from a completion that could never be served.
    let parts = send(
        &router,
        "GET",
        &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        parts.elements("PartNumber"),
        vec!["1".to_string()],
        "a refused completion must leave the upload's parts as they were, got body {:?}",
        text(&parts)
    );
    let completed = send(
        &router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[],
        &format!(
            "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
             </Part></CompleteMultipartUpload>"
        ),
    )
    .await;
    assert_eq!(
        completed.status, 200,
        "the list the published schema admits must complete the upload, got {} with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// RULE: one object carries ONE checksum, so a completion stating SEVERAL whole-object
/// checksums is refused for the `Checksum` argument and the upload is still in progress.
#[tokio::test]
async fn a_completion_states_one_whole_object_checksum() {
    let router = router();
    let name = "whole-object-checksum-bucket";
    bucket(&router, name).await;
    let body: &[u8] = b"the bytes of one part";

    // Rows differing in WHICH kinds the completion names and in which ORDER it names them, so
    // what is pinned is "several, whichever they are" rather than one pair.
    let several: [[&str; 2]; 3] = [
        ["CRC32", "SHA256"],
        ["SHA256", "CRC32"],
        ["CRC32C", "CRC64NVME"],
    ];
    for kinds in several {
        let case = format!("a completion stating {kinds:?}");
        let key = format!("{}-{}.bin", kinds[0], kinds[1]);
        let initiated = send(&router, "POST", &format!("/{name}/{key}?uploads"), &[], "").await;
        assert_eq!(
            initiated.status, 200,
            "case {case}: the upload must be initiated first, got {} with body {:?}",
            initiated.status,
            text(&initiated)
        );
        let upload_id = initiated
            .element("UploadId")
            .expect("an initiation must report an UploadId");
        let part = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
            &[],
            body,
        )
        .await;
        let etag = part
            .header("etag")
            .expect("a part upload must report an ETag header");

        // Each header carries the digest its own algorithm really produces over the assembled
        // bytes, so the refusal is about there being SEVERAL of them and not about a value.
        let digests: Vec<String> = kinds
            .iter()
            .map(|algorithm| {
                full_object_checksum(algorithm, body)
                    .unwrap_or_else(|| panic!("case {case}: {algorithm} must have an implementation"))
            })
            .collect();
        let headers: Vec<(String, String)> = kinds
            .iter()
            .zip(digests.iter())
            .map(|(algorithm, digest)| {
                (
                    format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase()),
                    digest.clone(),
                )
            })
            .collect();
        let sent: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let answered = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &sent,
            &format!(
                "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
                 </Part></CompleteMultipartUpload>"
            ),
        )
        .await;
        let answered_body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {answered_body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_ARGUMENT,
            "case {case}: expected the code {INVALID_ARGUMENT}, got {:?} in body {answered_body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            SEVERAL_CHECKSUMS_MESSAGE,
            "case {case}: expected the sentence that refusal publishes, got {:?}",
            answered.error_message()
        );
        assert_eq!(
            answered.element("ArgumentName").as_deref(),
            Some("Checksum"),
            "case {case}: the envelope must name the checksum argument, got body \
             {answered_body:?}"
        );
        // The checksums as the request sent them, each named by its `ChecksumAlgorithm` value
        // and terminated by a semicolon, in the order the members are DECLARED — the model's
        // member order on the completion, not the order the headers arrived in.
        let expected: String = CHECKSUM_MEMBER_ORDER
            .iter()
            .filter_map(|algorithm| {
                kinds
                    .iter()
                    .position(|named| named == algorithm)
                    .map(|index| format!("{algorithm}:{};", digests[index]))
            })
            .collect();
        assert_eq!(
            answered.element("ArgumentValue").as_deref(),
            Some(expected.as_str()),
            "case {case}: the envelope must list the submitted checksums, got body \
             {answered_body:?}"
        );

        // The upload is still in progress with the part it held: a refused completion assembles
        // no object and takes no upload away.
        let parts = send(
            &router,
            "GET",
            &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            parts.elements("PartNumber"),
            vec!["1".to_string()],
            "case {case}: a refused completion must leave the upload's parts as they were, got \
             body {:?}",
            text(&parts)
        );
    }
}

/// RULE 5: a governance bypass asked of a bucket without Object Lock is refused for the field,
/// and the object it named is still there.
#[tokio::test]
async fn a_governance_bypass_needs_a_bucket_with_object_lock() {
    let router = router();
    let name = "bypass-without-lock-bucket";
    bucket(&router, name).await;

    // Rows differing in the KEY the delete names and the bytes behind it, so the refusal is
    // about the field rather than about one object.
    let keys: [&str; 3] = ["ledger.txt", "nested/ledger.txt", "ledger-2.txt"];
    for key in keys {
        let written = put_object(&router, name, key, b"the object's bytes", &[]).await;
        assert_eq!(
            written.status, 200,
            "case {key:?}: the object must be written first, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    for key in keys {
        let answered = send(
            &router,
            "DELETE",
            &format!("/{name}/{key}"),
            &[("x-amz-bypass-governance-retention", "true")],
            "",
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {key:?}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_ARGUMENT,
            "case {key:?}: expected the code {INVALID_ARGUMENT}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            BYPASS_WITHOUT_LOCK_MESSAGE,
            "case {key:?}: expected the sentence naming the field, got {:?}",
            answered.error_message()
        );

        // The object is still there: a refused delete takes nothing away.
        let read = send(&router, "HEAD", &format!("/{name}/{key}"), &[], "").await;
        assert_eq!(
            read.status, 200,
            "case {key:?}: a refused delete must leave the object, got {} for the read",
            read.status
        );
    }

    // The control: the same delete without the field is served, so the refusals above are
    // about the bypass and not about the deletes.
    for key in keys {
        let answered = send(&router, "DELETE", &format!("/{name}/{key}"), &[], "").await;
        assert_eq!(
            answered.status, 204,
            "case {key:?} without the field: expected HTTP 204, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
    }
}
