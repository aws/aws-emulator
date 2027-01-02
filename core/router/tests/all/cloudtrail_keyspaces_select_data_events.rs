// SPDX-License-Identifier: CC0-1.0

//! What a LOGGING trail delivers for a READ of the Amazon Keyspaces control plane: the `SELECT`
//! that read ran over the service's own published catalog, as against the control-plane calls
//! that change what the account holds.
//!
//! Three services are mounted on ONE engine, because the behaviour spans them: Amazon Keyspaces
//! serves the read, CloudTrail holds the trail and decides the delivery, and Amazon S3 is where
//! the log file lands. Every call goes over the wire the way a client makes it, and the log
//! bucket is created, policied and listed through Amazon S3's own API over the same router, so a
//! delivered log file counts only if the object store itself answers with it.
//!
//! RULE: a call that REPORTS what an Amazon Keyspaces account holds is answered by running a
//! `SELECT` over the catalog the service publishes, and CloudTrail records that statement as a
//! DATA event of the catalog TABLE it read — delivered as a log file into the bucket of each
//! trail whose advanced event selectors admit it (the `Data` category, the
//! `AWS::Cassandra::Table` resource type and the `Select` event name) and into no other, while a
//! call that CHANGES what the account holds is a management event and reaches no such trail.
//!
//! What a delivered record CARRIES is pinned in the serving crate's own suite
//! (`src/service/data_events.rs`, which holds the record to its event name, source, category,
//! read/write class, resource and the request id the caller was answered under); what this adds
//! is the channel it travels — the trail's selectors deciding it and the object store holding
//! the file.
//!
//! The rows span what the rule generalises over: which fields a trail's selector pins and which
//! values it pins them to, so that the one trail whose selector admits the statement receives it
//! and the trails pinning another resource type or another statement name receive nothing.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, which is the Region the trails are homed in and
/// so the Region their log files land under.
const REGION: &str = "us-east-1";

/// The account every emulated resource and every delivered record belongs to.
const ACCOUNT: &str = "000000000000";

/// The `eventCategory` of a data event, and the resource type a Keyspaces table is named by.
const DATA_CATEGORY: &str = "Data";
const TABLE_RESOURCE_TYPE: &str = "AWS::Cassandra::Table";

/// The name the statement a read runs is recorded under, and another statement name for the
/// trail that must receive nothing.
const SELECT_EVENT_NAME: &str = "Select";
const OTHER_STATEMENT_NAME: &str = "Insert";

/// A data-event resource type this account never acts on here, for the same purpose.
const OBJECT_RESOURCE_TYPE: &str = "AWS::S3::Object";

/// The segments of a log file's key, and what its name ends with.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// The bucket every trail below delivers into, each under its own key prefix so what one trail
/// delivered is never read as another's.
const LOG_BUCKET: &str = "keyspaces-select-data-event-logs";

/// The keyspace the read below reports.
const KEYSPACE: &str = "keyspaces_select_data_event";

/// How often, and for how long at most, a poll looks for a delivery. The deadline is far above
/// the span a delivery takes, so a loaded host waits longer rather than failing.
const LOOK: Duration = Duration::from_millis(50);
const LOOKS: usize = 400;

/// One answer as its caller reads it: the status, the raw body and the body parsed as JSON.
struct Answered {
    status: u16,
    text: String,
    body: Value,
}

/// Amazon Keyspaces, CloudTrail and Amazon S3 over one shared engine, exactly as
/// `core/router/src/lib.rs` mounts them.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is not the subject here, so requests are unauthenticated; the credential scope is
    // still carried, because it is what names the Region and the caller.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_keyspaces_keyspacesservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` whose credential scope names `service` and [`REGION`], which is what
/// routes the request and what names the Region it was signed for. The signature is never
/// checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, \
         Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One request over the shared router, as a client makes it.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    signing_name: &str,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
    headers: &[(&str, &str)],
) -> Answered {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header("content-type", content_type);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body))
                .expect("the test request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Answered { status, text, body }
}

/// One CloudTrail call (`awsJson1_1`, `CloudTrail_20131101.<Operation>`) that must be served.
async fn cloudtrail(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        "cloudtrail",
        "/",
        "application/x-amz-json-1.1",
        body.to_string().into_bytes(),
        &[(
            "x-amz-target",
            &format!("CloudTrail_20131101.{operation}"),
        )],
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected HTTP 200 from CloudTrail {operation}, got {} with {}",
        answered.status, answered.text
    );
    answered.body
}

/// One Amazon Keyspaces call (`awsJson1_0`, `KeyspacesService.<Operation>`) that must be served.
async fn keyspaces(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        "cassandra",
        "/",
        "application/x-amz-json-1.0",
        body.to_string().into_bytes(),
        &[("x-amz-target", &format!("KeyspacesService.{operation}"))],
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected HTTP 200 from Amazon Keyspaces {operation}, got {} with {}",
        answered.status, answered.text
    );
    answered.body
}

/// Create the bucket the trails deliver into, carrying the policy that lets CloudTrail write its
/// log files there — exactly the two calls a client makes.
async fn log_bucket(router: &MultiServiceRouter) {
    let created = dispatch(
        router,
        "PUT",
        "s3",
        &format!("/{LOG_BUCKET}"),
        "application/xml",
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateBucket({LOG_BUCKET:?}) must succeed, got {} with {}",
        created.status, created.text
    );
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSCloudTrailAclCheck",
                "Effect": "Allow",
                "Principal": { "Service": "cloudtrail.amazonaws.com" },
                "Action": "s3:GetBucketAcl",
                "Resource": format!("arn:aws:s3:::{LOG_BUCKET}"),
            },
            {
                "Sid": "AWSCloudTrailWrite",
                "Effect": "Allow",
                "Principal": { "Service": "cloudtrail.amazonaws.com" },
                // Every trail below delivers into this one bucket under a key prefix of its own,
                // so the write is granted over the bucket's whole contents rather than over one
                // trail's area.
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{LOG_BUCKET}/*"),
                "Condition": {
                    "StringEquals": { "s3:x-amz-acl": "bucket-owner-full-control" },
                },
            },
        ],
    })
    .to_string();
    let policied = dispatch(
        router,
        "PUT",
        "s3",
        &format!("/{LOG_BUCKET}?policy"),
        "application/json",
        policy.into_bytes(),
        &[],
    )
    .await;
    assert!(
        (200..300).contains(&policied.status),
        "setup: PutBucketPolicy({LOG_BUCKET:?}) must succeed, got {} with {}",
        policied.status,
        policied.text
    );
}

/// One advanced event selector, as the field selectors it states.
fn advanced(fields: Vec<Value>) -> Value {
    json!({
        "AdvancedEventSelectors": [{ "Name": "the row's selector", "FieldSelectors": fields }],
    })
}

/// One field selector stating `Equals` over `values`, which is the only operator the category and
/// the resource type take.
fn equals(field: &str, values: &[&str]) -> Value {
    json!({ "Field": field, "Equals": values })
}

/// Point a trail at the log bucket under `key_prefix`, configure it with `selectors` and start it
/// logging: the calls a client makes, each of which must be served.
async fn logging_trail(
    router: &MultiServiceRouter,
    case: &str,
    trail: &str,
    key_prefix: &str,
    selectors: &Value,
) {
    let created = cloudtrail(
        router,
        case,
        "CreateTrail",
        &json!({
            "Name": trail,
            "S3BucketName": LOG_BUCKET,
            "S3KeyPrefix": key_prefix,
            "IsMultiRegionTrail": false,
            "IncludeGlobalServiceEvents": false,
        }),
    )
    .await;
    let trail_arn = created["TrailARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateTrail answers a TrailARN, got {created}"))
        .to_string();
    let mut body = json!({ "TrailName": trail_arn });
    for (member, value) in selectors
        .as_object()
        .expect("a row's selectors are a document")
    {
        body[member] = value.clone();
    }
    cloudtrail(router, case, "PutEventSelectors", &body).await;
    cloudtrail(router, case, "StartLogging", &json!({ "Name": trail_arn })).await;
    let status = cloudtrail(router, case, "GetTrailStatus", &json!({ "Name": trail_arn })).await;
    assert_eq!(
        status.get("IsLogging"),
        Some(&json!(true)),
        "case {case:?}: expected the trail to report itself logging, got {status}"
    );
}

/// The trail's whole delivery area under the key prefix it was created with, which is where a
/// consumer of that trail looks for its files.
fn delivery_prefix(key_prefix: &str) -> String {
    format!("{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{ACCOUNT}/{LOG_FILE_SERVICE_SEGMENT}/")
}

/// Every object key the log bucket holds under `prefix`, as Amazon S3's own `ListObjectsV2`
/// reports them.
async fn keys_under(router: &MultiServiceRouter, case: &str, prefix: &str) -> Vec<String> {
    let listed = dispatch(
        router,
        "GET",
        "s3",
        &format!("/{LOG_BUCKET}?list-type=2&prefix={prefix}"),
        "application/xml",
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: listing {LOG_BUCKET}/{prefix} must succeed, got {} with {}",
        listed.status, listed.text
    );
    let mut keys: Vec<String> = Vec::new();
    let mut rest = listed.text.as_str();
    while let Some(start) = rest.find("<Key>") {
        let after = &rest[start + "<Key>".len()..];
        let Some(end) = after.find("</Key>") else {
            break;
        };
        keys.push(after[..end].to_string());
        rest = &after[end..];
    }
    keys
}

/// Look under `prefix` until at least one log file is there, or the looks run out — the CONDITION
/// is what is waited for, and the count only bounds a wait that will never be satisfied.
async fn delivered_under(router: &MultiServiceRouter, case: &str, prefix: &str) -> Vec<String> {
    for _ in 0..LOOKS {
        let keys = keys_under(router, case, prefix).await;
        if !keys.is_empty() {
            return keys;
        }
        tokio::time::sleep(LOOK).await;
    }
    keys_under(router, case, prefix).await
}

#[tokio::test]
async fn a_keyspaces_read_is_delivered_as_a_select_data_event() {
    let router = router();
    log_bucket(&router).await;

    // The trail whose selector admits the statement a read runs, and the two that admit a data
    // event of another resource type and of another statement — each delivering into its own area
    // of the one bucket.
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "a selector naming the category, the table type and the statement",
            "admits-select",
            advanced(vec![
                equals("eventCategory", &[DATA_CATEGORY]),
                equals("resources.type", &[TABLE_RESOURCE_TYPE]),
                equals("eventName", &[SELECT_EVENT_NAME]),
            ]),
            true,
        ),
        (
            "a selector naming another resource type",
            "admits-objects",
            advanced(vec![
                equals("eventCategory", &[DATA_CATEGORY]),
                equals("resources.type", &[OBJECT_RESOURCE_TYPE]),
            ]),
            false,
        ),
        (
            "a selector naming another statement of the same table type",
            "admits-inserts",
            advanced(vec![
                equals("eventCategory", &[DATA_CATEGORY]),
                equals("resources.type", &[TABLE_RESOURCE_TYPE]),
                equals("eventName", &[OTHER_STATEMENT_NAME]),
            ]),
            false,
        ),
    ];
    for (case, prefix, selectors, _) in &rows {
        logging_trail(&router, case, prefix, prefix, selectors).await;
    }

    // A keyspace to read. The create CHANGES what the account holds, so it is a management event
    // and no trail above logs it — which is what makes the files found below the READ's.
    keyspaces(
        &router,
        "setup",
        "CreateKeyspace",
        &json!({ "keyspaceName": KEYSPACE }),
    )
    .await;
    let read = keyspaces(
        &router,
        "the read",
        "GetKeyspace",
        &json!({ "keyspaceName": KEYSPACE }),
    )
    .await;
    assert!(
        read["resourceArn"].as_str().is_some_and(|arn| arn.contains(KEYSPACE)),
        "setup: the read must report the keyspace, got {read}"
    );

    // The admitting trail is read first: once its file is there the whole delivery has run, so
    // the trails that must receive nothing are read after a file would have arrived.
    for (case, prefix, _, admits) in &rows {
        let area = delivery_prefix(prefix);
        let keys = match admits {
            true => delivered_under(&router, case, &area).await,
            false => keys_under(&router, case, &area).await,
        };
        if !admits {
            assert!(
                keys.is_empty(),
                "case {case:?}: expected no log file under {area:?}, got {keys:?}"
            );
            continue;
        }
        assert!(
            !keys.is_empty(),
            "case {case:?}: expected the statement delivered under {area:?}, got nothing"
        );
        for key in &keys {
            let file = key
                .rsplit('/')
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: a key has a last segment, got {key:?}"));
            let expected_start = format!("{ACCOUNT}_{LOG_FILE_SERVICE_SEGMENT}_{REGION}_");
            assert!(
                key.starts_with(&area)
                    && file.starts_with(&expected_start)
                    && file.ends_with(LOG_FILE_SUFFIX),
                "case {case:?}: expected a file {area}<date>/{expected_start}<minute>_<unique>\
                 {LOG_FILE_SUFFIX}, got {key:?}"
            );
        }
    }
}
