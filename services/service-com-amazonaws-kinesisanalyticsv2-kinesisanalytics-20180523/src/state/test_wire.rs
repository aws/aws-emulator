// SPDX-License-Identifier: CC0-1.0

//! The wire harness this crate's IN-SOURCE suites drive the service through: `awsJson1_1`,
//! `POST /` with `X-Amz-Target: KinesisAnalytics_20180523.<Operation>`, dispatched by the same
//! `MultiServiceRouter` the emulator boots — the shape `core/router/src/lib.rs` mounts the
//! services in.
//!
//! It holds ONLY the plumbing: build a router (with Amazon S3 beside this service where a rule
//! resolves an object through it), call an operation, read a member of the answer, stage an
//! object. Every assertion about behaviour lives in the suite that makes it, and every suite
//! reads one response envelope here, so two suites cannot drift apart on what `__type` or a
//! message member is.
//!
//! Compiled only under `cfg(test)`.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the one the services are addressed in.
pub(crate) const REGION: &str = "us-east-1";

/// The emulator account id every ARN this service mints carries, and the account its refusals
/// name.
pub(crate) const ACCOUNT: &str = "000000000000";

/// An IAM role ARN of the shape `ServiceExecutionRole` takes. No IAM is mounted in these
/// suites, so nothing is known about it and it decides nothing.
pub(crate) const ROLE: &str = "arn:aws:iam::000000000000:role/kda-service-role";

/// A runtime of the Apache Flink family this API creates applications on, new enough for every
/// rule these suites drive.
pub(crate) const FLINK: &str = "FLINK-1_20";

/// This service alone, on a fresh engine: there is no Amazon S3 to ask about an object, so a
/// rule that resolves one establishes nothing and refuses nothing.
pub(crate) fn router() -> MultiServiceRouter {
    router_on(Arc::new(engine::InMemoryEngine::new()))
}

/// This service on `engine`, so a suite can mount another service on the same store.
pub(crate) fn router_on(engine: Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a front-door
    // setting, not part of what these suites are about.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// This service over the SAME engine as Amazon S3, so a rule that resolves an object resolves
/// it in the service that owns it and an object a suite stages is the object this service
/// reads.
pub(crate) fn router_with_s3() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(Arc::clone(&engine));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// This service over the same engine as Amazon S3 AND AWS KMS: what a suite needs when the
/// object store resolves the key a write is to be encrypted under, since that key lives in the
/// service that owns it.
pub(crate) fn router_with_s3_and_kms() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(Arc::clone(&engine));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// The `X-Amz-Target` prefix of AWS KMS, with the SigV4 signing name the router resolves its
/// route key from.
const KMS_SERVICE: (&str, &str) = ("TrentService", "kms");

/// A key of this account, as its key ARN: what a request names when it asks for data to be
/// encrypted under a key of the caller's own.
pub(crate) async fn create_kms_key(router: &MultiServiceRouter, case: &str) -> String {
    let (status, created) = send(router, KMS_SERVICE, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey must be served, got {status} {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the key's ARN, got {created}"))
        .to_string()
}

/// Call one operation of this service, as `(http status, parsed body)`.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    send(router, THIS_SERVICE, operation, body).await
}

/// The `X-Amz-Target` prefix of this service, with its SigV4 signing name.
const THIS_SERVICE: (&str, &str) = ("KinesisAnalytics_20180523", "kinesisanalytics");

/// Call one operation of the JSON service `service` names, as `(http status, parsed body)`.
pub(crate) async fn send(
    router: &MultiServiceRouter,
    service: (&str, &str),
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let (target_prefix, signing_name) = service;
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The wire error code of an error body (`__type` on `awsJson1_1`), as a bare shape name, or
/// the EMPTY string when the call succeeded — so one table row states what it expects whether
/// the case is served or refused.
pub(crate) fn error_code(body: &Value) -> String {
    let Some(kind) = body.get("__type").and_then(Value::as_str) else {
        return String::new();
    };
    kind.rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The message of an error body, wherever this service's envelope carries it: a MODELLED
/// exception declares `Message`, while the boundary validator's own refusal carries `message`.
pub(crate) fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A `CreateApplication` body on [`FLINK`] carrying `configuration`, or none at all.
pub(crate) fn create_body(name: &str, configuration: Option<Value>) -> Value {
    let mut body = json!({
        "ApplicationName": name,
        "RuntimeEnvironment": FLINK,
        "ApplicationMode": "STREAMING",
        "ServiceExecutionRole": ROLE,
    });
    if let Some(configuration) = configuration {
        body["ApplicationConfiguration"] = configuration;
    }
    body
}

/// Create an application that must be created, and answer its `ApplicationDetail`.
pub(crate) async fn create_application(
    router: &MultiServiceRouter,
    case: &str,
    body: &Value,
) -> Value {
    let (status, answered) = call(router, "CreateApplication", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateApplication must be served, got {status} {answered}"
    );
    answered["ApplicationDetail"].clone()
}

/// The `ApplicationDetail` `DescribeApplication` reports for `name` right now.
pub(crate) async fn describe_application(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Value {
    let (status, answered) = call(
        router,
        "DescribeApplication",
        &json!({ "ApplicationName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeApplication must be served, got {status} {answered}"
    );
    answered["ApplicationDetail"].clone()
}

/// The Amazon S3 bucket a suite stages its objects in, as a `BucketARN`.
pub(crate) fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// Create `bucket` in the emulator's own Amazon S3, over the same in-process hop this service
/// resolves an object through.
pub(crate) async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    s3_client(router)
        .create_bucket()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket {bucket} must be created, got {error:?}"));
}

/// Stage one object at `key`, so the object store holds something at that address.
///
/// The object carries no bytes: every rule these suites drive asks whether the address names
/// an object, never what the object holds.
pub(crate) async fn stage_object(router: &MultiServiceRouter, bucket: &str, key: &str) {
    s3_client(router)
        .put_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the object {key} must be stored, got {error:?}"));
}

/// Whether the object store holds an object at `key` — what a client that consumes an export
/// sees in the destination bucket.
pub(crate) async fn object_is_held(router: &MultiServiceRouter, bucket: &str, key: &str) -> bool {
    s3_client(router)
        .head_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .is_ok()
}

/// Look again until the object store holds an object at `key`, and answer whether it ever did
/// before `deadline` passed.
///
/// An object a write OWES the store lands when the clock makes it due, so what a suite waits
/// for is the CONDITION: a slow host waits longer rather than failing.
pub(crate) async fn await_object(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    deadline: ::std::time::Duration,
) -> bool {
    let give_up_at = tokio::time::Instant::now() + deadline;
    loop {
        if object_is_held(router, bucket, key).await {
            return true;
        }
        if tokio::time::Instant::now() >= give_up_at {
            return false;
        }
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
}

/// The server-side encryption the object store reports for one object, as the
/// `(ServerSideEncryption, SSEKMSKeyId)` pair a `HeadObject` heads back with — what an auditor
/// of the objects a write left behind reads.
pub(crate) async fn object_encryption(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> (Option<String>, Option<String>) {
    let headed = s3_client(router)
        .head_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the object {key} must be held, got {error:?}"));
    (
        headed
            .server_side_encryption()
            .map(|algorithm| algorithm.as_str().to_string()),
        headed.ssekms_key_id().map(str::to_string),
    )
}

/// The `SnapshotInfoDetails` `DescribeSnapshot` reports for one snapshot, read ONCE: what a
/// client that re-reads a snapshot sees at this instant, with no waiting of its own.
pub(crate) async fn snapshot_details(
    router: &MultiServiceRouter,
    case: &str,
    snapshot: &str,
) -> Value {
    let (status, answered) = call(router, "DescribeSnapshot", &json!({"SnapshotName": snapshot})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSnapshot got {status} {answered}"
    );
    answered["SnapshotInfoDetails"].clone()
}

/// The `ContentLength` the object store reports for one object — what a client that consumes
/// an export reads off a `HeadObject` before it fetches the bytes.
pub(crate) async fn object_content_length(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> i64 {
    s3_client(router)
        .head_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the object {key} must be held, got {error:?}"))
        .content_length()
        .unwrap_or_default()
}

/// The BYTES one object holds, read back through the object store that holds them.
pub(crate) async fn object_body(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> ::bytes::Bytes {
    let read = s3_client(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the object {key} must be readable, got {error:?}"));
    read.body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("the object {key} must stream, got {error:?}"))
        .into_bytes()
}

/// An Amazon S3 client over this emulator's own in-process callback — the same hop
/// (`::service_common::s3_client`) this service resolves a code object and a savepoint
/// through, so what a suite stages here is what the rule under test reads.
fn s3_client(router: &MultiServiceRouter) -> ::aws_sdk_s3::Client {
    let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    ::service_common::s3_client::s3_client(&callback, REGION)
}
