// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of `CopyJobTemplate`: the job template this service copies into an
//! Amazon S3 bucket.
//!
//! The rule under test: a service told to copy a document into an object store WRITES that
//! document where objects live, so the object the copy names is one Amazon S3's own
//! `GetObject` then serves — the job's stored template text byte for byte, under the object
//! metadata the write declared (no media type, so the store's own default for an object
//! stored without one) and the metadata the store itself decides (the entity tag and the
//! checksum of those bytes, the modification instant, the bucket's default encryption). A
//! copy whose destination the store refuses is a copy that did not happen, and this
//! operation reports it as a refusal rather than as a success nothing stored.
//!
//! So the tables below drive that rule over a SET of inputs rather than one request: the
//! language the template is written in, what its text holds, where in the bucket it lands,
//! whether the job's document is its own or inherited from a source job, and a destination
//! the object store does not hold. Every object is read back through Amazon S3's OWN front
//! door — this suite mounts that service beside this one on the shared engine and writes
//! nothing into its store by hand.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, id_of, string_at, Emulator};

/// The Region every request of this suite is signed for, which is therefore the Region the
/// copy addresses the object store in.
const REGION: &str = "us-east-1";

/// The media type Amazon S3 records for an object stored without one, which is what a copy
/// declaring no media type leaves on the object (`GetObjectOutput$ContentType`).
const STORED_WITHOUT_A_MEDIA_TYPE: &str = "binary/octet-stream";

/// The one value `GetObjectOutput$AcceptRanges` carries.
const ACCEPT_RANGES: &str = "bytes";

/// The checksum type a one-shot write stores: there are no parts to compose one from
/// (`smithy_query(query="shape",shape="ChecksumType")` reports `[COMPOSITE, FULL_OBJECT]`).
const FULL_OBJECT: &str = "FULL_OBJECT";

/// The `ServerSideEncryption` value of SSE-S3, which a general purpose bucket encrypts with
/// by default.
const SSE_S3: &str = "AES256";

/// An OpenJD job template written in JSON, carrying a parameter space and a step.
fn parameterised_json(name: &str) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "parameterDefinitions": [
            {"name": "Greeting", "type": "STRING", "default": "hello"},
            {"name": "FrameCount", "type": "INT", "default": 2, "minValue": 1, "maxValue": 10},
        ],
        "steps": [{
            "name": "EchoStep",
            "script": {"actions": {"onRun": {"command": "/bin/echo", "args": ["done"]}}},
        }],
    })
    .to_string()
}

/// The same shape of template written in YAML, whose bytes are therefore nothing like the
/// JSON one's.
fn parameterised_yaml(name: &str) -> String {
    format!(
        "specificationVersion: jobtemplate-2023-09\n\
         name: {name}\n\
         parameterDefinitions:\n\
         - name: Greeting\n  \
           type: STRING\n  \
           default: hello\n\
         steps:\n\
         - name: EchoStep\n  \
           script:\n    \
             actions:\n      \
               onRun:\n        \
                 command: /bin/echo\n"
    )
}

/// One request to Amazon S3's own front door, path-style, answered whole.
async fn s3(
    emulator: &Emulator,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> http::Response<Bytes> {
    let host = format!("s3.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20231012/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::copy_from_slice(body))
        .expect("a well-formed S3 request");
    emulator.responded(request).await
}

/// Create `bucket` through Amazon S3's own front door.
///
/// With no `CreateBucketConfiguration` at all, which is the call for a bucket in the Region
/// `LocationConstraint` has no value for ("us-east-1 … Do not specify a location
/// constraint", `CreateBucketConfiguration$LocationConstraint`) — the Region every request
/// of this suite is signed for.
async fn create_bucket(emulator: &Emulator, case: &str, bucket: &str) {
    let answer = s3(emulator, "PUT", &format!("/{bucket}"), &[], &[]).await;
    assert_eq!(
        answer.status().as_u16(),
        200,
        "case {case:?}: CreateBucket {bucket} expected 200, got {}",
        answer.status()
    );
}

/// What Amazon S3 answers a `GetObject` of `bucket`/`key` with, asking for the stored
/// checksum the way an SDK's own default integrity check does.
async fn get_object(emulator: &Emulator, bucket: &str, key: &str) -> (u16, Vec<(String, String)>, Bytes) {
    let answer = s3(
        emulator,
        "GET",
        &format!("/{bucket}/{key}"),
        &[("x-amz-checksum-mode", "ENABLED")],
        &[],
    )
    .await;
    let status = answer.status().as_u16();
    let headers = answer
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).to_string(),
            )
        })
        .collect();
    (status, headers, answer.into_body())
}

/// The value of `name` among `headers`, failing the case when the answer carries none.
fn header<'a>(case: &str, headers: &'a [(String, String)], name: &str) -> &'a str {
    headers
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| value.as_str())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the object's {name} header, got {headers:?}")
        })
}

/// Create a job under `farm_id`/`queue_id` from `template`, written in `template_type`, and
/// report its id.
async fn job_from_template(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    template: &str,
    template_type: &str,
) -> String {
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
            json!({
                "template": template,
                "templateType": template_type,
                "priority": 50,
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateJob expected 201, got {status} with {body}"
    );
    id_of(&body, "jobId")
}

/// `CopyJobTemplate` of `job_id` into `bucket`/`key`.
async fn copy(
    emulator: &Emulator,
    farm_id: &str,
    queue_id: &str,
    job_id: &str,
    bucket: &str,
    key: &str,
) -> (u16, Value) {
    emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}/template"),
            json!({"targetS3Location": {"bucketName": bucket, "key": key}}),
        )
        .await
}

/// A farm, a queue and a bucket, ready for a copy.
async fn arranged(emulator: &Emulator, case: &str, bucket: &str) -> (String, String) {
    let farm_id = emulator.farm("copy-farm").await;
    let queue_id = emulator.queue(&farm_id, "copy-queue").await;
    create_bucket(emulator, case, bucket).await;
    (farm_id, queue_id)
}

/// Assert the object metadata every copied template carries, and report the entity tag and
/// the stored checksum so a caller can compare two objects' own.
fn assert_object_metadata(case: &str, headers: &[(String, String)]) -> (String, String) {
    assert_eq!(
        header(case, headers, "content-type"),
        STORED_WITHOUT_A_MEDIA_TYPE,
        "case {case:?}: the copy declares no media type, so the store's own default stands"
    );
    assert_eq!(
        header(case, headers, "accept-ranges"),
        ACCEPT_RANGES,
        "case {case:?}: expected the object read to advertise byte ranges"
    );
    assert_eq!(
        header(case, headers, "x-amz-checksum-type"),
        FULL_OBJECT,
        "case {case:?}: a one-shot write stores a whole-object checksum"
    );
    assert_eq!(
        header(case, headers, "x-amz-server-side-encryption"),
        SSE_S3,
        "case {case:?}: expected the bucket's default encryption on the stored object"
    );
    let last_modified = header(case, headers, "last-modified");
    assert!(
        !last_modified.is_empty(),
        "case {case:?}: expected the object to date its last modification"
    );
    let etag = header(case, headers, "etag").to_string();
    let checksum = header(case, headers, "x-amz-checksum-crc32").to_string();
    assert!(
        !etag.is_empty() && !checksum.is_empty(),
        "case {case:?}: expected an entity tag and a CRC32 checksum, got {etag:?} / {checksum:?}"
    );
    (etag, checksum)
}

/// A copied job template is the object Amazon S3 then serves: the stored document byte for
/// byte, under the metadata a write that declared none leaves on it.
#[tokio::test]
async fn a_copied_job_template_is_served_back_byte_for_byte() {
    // Rows differ along the language the template is written in, what its text holds, and
    // where in the bucket the copy lands — a key at the root, a nested one, and one whose
    // name carries no extension at all.
    let cases: [(&str, String, &str, &str); 4] = [
        (
            "a parameterised JSON template at a nested key",
            parameterised_json("ParameterisedEcho"),
            "JSON",
            "templates/jobs/echo.json",
        ),
        (
            "the same template in YAML, at the bucket root",
            parameterised_yaml("ParameterisedEcho"),
            "YAML",
            "template.yaml",
        ),
        (
            "a template whose text carries non-ASCII and quoting",
            json!({
                "specificationVersion": "jobtemplate-2023-09",
                "name": "Rendu \"éclairage\" — 1/2",
                "description": "nested \"quotes\", a tab\tand a newline\n",
                "steps": [],
            })
            .to_string(),
            "JSON",
            "deep/a/b/c/template",
        ),
        (
            "a minimal template",
            json!({
                "specificationVersion": "jobtemplate-2023-09",
                "name": "Minimal",
                "steps": [],
            })
            .to_string(),
            "JSON",
            "minimal",
        ),
    ];

    for (case, template, template_type, key) in cases {
        let emulator = Emulator::with_object_store();
        let bucket = "deadline-templates";
        let (farm_id, queue_id) = arranged(&emulator, case, bucket).await;
        let job_id =
            job_from_template(&emulator, case, &farm_id, &queue_id, &template, template_type).await;

        let (status, body) = copy(&emulator, &farm_id, &queue_id, &job_id, bucket, key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CopyJobTemplate expected 200, got {status} with {body}"
        );
        assert_eq!(
            string_at(&body, "templateType"),
            template_type,
            "case {case:?}: expected the language the copied document is written in"
        );

        let (status, headers, served) = get_object(&emulator, bucket, key).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: GetObject of the copied template expected 200, got {status} with {}",
            String::from_utf8_lossy(&served)
        );
        assert_eq!(
            String::from_utf8_lossy(&served),
            template,
            "case {case:?}: expected the stored template byte for byte"
        );
        assert_object_metadata(case, &headers);
    }
}

/// The entity tag and the checksum the object carries are properties of the BYTES copied:
/// two copies of one document agree on both, and copies of different documents do not.
#[tokio::test]
async fn the_stored_tag_and_checksum_describe_the_copied_bytes() {
    // Rows differ along the pair of documents compared: two languages of one template, and
    // two JSON templates differing in one character.
    let cases: [(&str, String, &str, String, &str); 2] = [
        (
            "one template in each language",
            parameterised_json("ParameterisedEcho"),
            "JSON",
            parameterised_yaml("ParameterisedEcho"),
            "YAML",
        ),
        (
            "two JSON templates differing in one character",
            json!({"specificationVersion": "jobtemplate-2023-09", "name": "A", "steps": []})
                .to_string(),
            "JSON",
            json!({"specificationVersion": "jobtemplate-2023-09", "name": "B", "steps": []})
                .to_string(),
            "JSON",
        ),
    ];

    for (case, first, first_type, second, second_type) in cases {
        let emulator = Emulator::with_object_store();
        let bucket = "deadline-digests";
        let (farm_id, queue_id) = arranged(&emulator, case, bucket).await;

        let one = job_from_template(&emulator, case, &farm_id, &queue_id, &first, first_type).await;
        let other =
            job_from_template(&emulator, case, &farm_id, &queue_id, &second, second_type).await;

        for (job_id, key) in [(&one, "first"), (&one, "first-again"), (&other, "second")] {
            let (status, body) = copy(&emulator, &farm_id, &queue_id, job_id, bucket, key).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CopyJobTemplate to {key} expected 200, got {status} with {body}"
            );
        }

        let (_, headers, _) = get_object(&emulator, bucket, "first").await;
        let same_bytes = assert_object_metadata(case, &headers);
        let (_, headers, _) = get_object(&emulator, bucket, "first-again").await;
        let copied_again = assert_object_metadata(case, &headers);
        let (_, headers, _) = get_object(&emulator, bucket, "second").await;
        let other_bytes = assert_object_metadata(case, &headers);

        assert_eq!(
            same_bytes, copied_again,
            "case {case:?}: two copies of one document carry one tag and one checksum"
        );
        assert_ne!(
            same_bytes, other_bytes,
            "case {case:?}: copies of different documents carry different tags and checksums, \
             got {same_bytes:?} for both"
        );
    }
}

/// A job created from a SOURCE job holds that job's document, and copying it writes those
/// same bytes: the copy reads the template the store holds for the job it names.
#[tokio::test]
async fn a_job_copied_from_another_copies_the_document_it_inherited() {
    // Rows differ along the language of the inherited document, which the derived job stores
    // as its own.
    let cases: [(&str, String, &str); 2] = [
        ("an inherited JSON template", parameterised_json("Inherited"), "JSON"),
        ("an inherited YAML template", parameterised_yaml("Inherited"), "YAML"),
    ];

    for (case, template, template_type) in cases {
        let emulator = Emulator::with_object_store();
        let bucket = "deadline-inherited";
        let (farm_id, queue_id) = arranged(&emulator, case, bucket).await;
        let source =
            job_from_template(&emulator, case, &farm_id, &queue_id, &template, template_type).await;

        let (status, body) = emulator
            .post(
                &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
                json!({"sourceJobId": source, "priority": 50}),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateJob from a source job expected 201, got {status} with {body}"
        );
        let derived = id_of(&body, "jobId");

        let (status, body) = copy(
            &emulator,
            &farm_id,
            &queue_id,
            &derived,
            bucket,
            "inherited",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CopyJobTemplate expected 200, got {status} with {body}"
        );
        assert_eq!(
            string_at(&body, "templateType"),
            template_type,
            "case {case:?}: expected the inherited document's own language"
        );

        let (status, headers, served) = get_object(&emulator, bucket, "inherited").await;
        assert_eq!(status, 200, "case {case:?}: GetObject expected 200");
        assert_eq!(
            String::from_utf8_lossy(&served),
            template,
            "case {case:?}: expected the inherited document byte for byte"
        );
        assert_object_metadata(case, &headers);
    }
}

/// A copy REPLACES whatever the key held: the object a later read serves is the document of
/// the job the last copy named.
#[tokio::test]
async fn a_second_copy_to_one_key_replaces_the_object() {
    // Rows differ along whether the replacing document is longer or shorter than the one it
    // replaces, which is what a partial overwrite would show.
    let long = parameterised_json("LongerTemplateName-0123456789");
    let short =
        json!({"specificationVersion": "jobtemplate-2023-09", "name": "S", "steps": []}).to_string();
    let cases: [(&str, &String, &String); 2] = [
        ("a shorter document replacing a longer one", &long, &short),
        ("a longer document replacing a shorter one", &short, &long),
    ];

    for (case, first, second) in cases {
        let emulator = Emulator::with_object_store();
        let bucket = "deadline-replaced";
        let (farm_id, queue_id) = arranged(&emulator, case, bucket).await;
        let one = job_from_template(&emulator, case, &farm_id, &queue_id, first, "JSON").await;
        let other = job_from_template(&emulator, case, &farm_id, &queue_id, second, "JSON").await;

        for job_id in [&one, &other] {
            let (status, body) =
                copy(&emulator, &farm_id, &queue_id, job_id, bucket, "one-key").await;
            assert_eq!(
                status, 200,
                "case {case:?}: CopyJobTemplate expected 200, got {status} with {body}"
            );
        }

        let (status, _, served) = get_object(&emulator, bucket, "one-key").await;
        assert_eq!(status, 200, "case {case:?}: GetObject expected 200");
        assert_eq!(
            String::from_utf8_lossy(&served),
            **second,
            "case {case:?}: expected the document of the job the last copy named"
        );
    }
}

/// A copy of a job the service does not hold is the 404 it answers for every missing
/// resource, named by the level that is missing — and nothing is written.
#[tokio::test]
async fn a_copy_of_a_missing_resource_is_refused_by_its_level() {
    // Rows differ along WHICH level of the farm/queue/job path is absent, which is what
    // decides the resource the refusal names.
    let absent_farm = "farm-00000000000000000000000000000000";
    let absent_queue = "queue-00000000000000000000000000000000";
    let absent_job = "job-00000000000000000000000000000000";
    let cases: [(&str, bool, bool, bool, &str, &str); 3] = [
        (
            "no such farm",
            false,
            false,
            false,
            "farm",
            absent_farm,
        ),
        ("no such queue", true, false, false, "queue", absent_queue),
        ("no such job", true, true, false, "job", absent_job),
    ];

    for (case, real_farm, real_queue, real_job, resource_type, resource_id) in cases {
        let emulator = Emulator::with_object_store();
        let bucket = "deadline-missing";
        let (farm_id, queue_id) = arranged(&emulator, case, bucket).await;
        let job_id = job_from_template(
            &emulator,
            case,
            &farm_id,
            &queue_id,
            &parameterised_json("Missing"),
            "JSON",
        )
        .await;

        let farm = if real_farm { &farm_id } else { absent_farm };
        let queue = if real_queue { &queue_id } else { absent_queue };
        let job = if real_job { &job_id } else { absent_job };
        let (status, body) = copy(&emulator, farm, queue, job, bucket, "never-written").await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the 404 for a missing resource, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected the modeled 404, got {body}"
        );
        assert_eq!(
            string_at(&body, "resourceType"),
            resource_type,
            "case {case:?}: expected the missing level to be named, got {body}"
        );
        assert_eq!(
            string_at(&body, "resourceId"),
            resource_id,
            "case {case:?}: expected the id the request named, got {body}"
        );
        assert_eq!(
            string_at(&body, "message"),
            format!("Resource of type {resource_type} with id {resource_id} does not exist."),
            "case {case:?}: expected this service's sentence for a missing resource"
        );

        let (status, _, _) = get_object(&emulator, bucket, "never-written").await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused copy writes no object"
        );
    }
}

/// A copy into a bucket the object store does not hold is refused with the member that
/// carried the destination named — not reported as a copy that happened.
#[tokio::test]
async fn a_copy_into_a_bucket_the_store_does_not_hold_is_refused() {
    // Rows differ along the destination the request named: a bucket nothing created, and one
    // created under a different name than the copy asks for.
    let cases: [(&str, bool, &str); 2] = [
        ("no bucket at all", false, "deadline-absent"),
        ("another bucket exists", true, "deadline-not-this-one"),
    ];

    for (case, create_another, bucket) in cases {
        let emulator = Emulator::with_object_store();
        let farm_id = emulator.farm("copy-farm").await;
        let queue_id = emulator.queue(&farm_id, "copy-queue").await;
        if create_another {
            create_bucket(&emulator, case, "deadline-some-other-bucket").await;
        }
        let job_id = job_from_template(
            &emulator,
            case,
            &farm_id,
            &queue_id,
            &parameterised_json("Unwritable"),
            "JSON",
        )
        .await;

        let (status, body) = copy(
            &emulator,
            &farm_id,
            &queue_id,
            &job_id,
            bucket,
            "template.json",
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the copy to be refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the modeled 400, got {body}"
        );
        assert_eq!(
            string_at(&body, "message"),
            format!("The Amazon S3 bucket {bucket} doesn't exist."),
            "case {case:?}: expected the destination to be named, got {body}"
        );
        let fields = body["fieldList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList, got {body}"));
        assert_eq!(
            fields
                .iter()
                .map(|field| field["name"].as_str().unwrap_or_default())
                .collect::<Vec<&str>>(),
            vec!["targetS3Location.bucketName"],
            "case {case:?}: expected the member that carried the destination, got {body}"
        );
    }
}
