// SPDX-License-Identifier: CC0-1.0

//! A destination whose data TRANSFORMATION runs under a real delivery ROLE: what the function
//! placed is delivered, and what it did not place reaches the error output.
//!
//! The rule under test: a delivery whose destination enables a `Lambda` processor is made like
//! any other — the buffer is handed to the function, the records it answers `Ok` for are written
//! under the destination's `Prefix` and the records it did not place are written under its
//! `ErrorOutputPrefix` with the error output type expanded — and the ROLE the destination names
//! decides only whether the objects may be written, exactly as it does for a destination with no
//! processing at all. A transformation is not an extra permission gate: nothing of the delivery
//! is withheld because the function was invoked.
//!
//! This is the shape a client deploys: IAM holds the delivery role, Lambda RUNS the
//! transformation, Amazon S3 holds both objects, and Firehose buffers, transforms and delivers —
//! the four mounted on ONE engine as `core/router/src/lib.rs` mounts them. The sibling
//! `lambda_transform_delivery.rs` tables the verdicts with no IAM mounted; this suite is the same
//! flow with the role in force, and it also covers the one failure the verdict table cannot
//! state: an invocation whose own run RAISES.
//!
//! The rows differ along what the rule generalises over: HOW the transformation fails to place
//! the poisoned record — the function's run raises, its answer never mentions the record's id,
//! and its answer mentions one id twice — which are three distinct error codes under one output
//! type.
//!
//! Nothing here sleeps a window out or reads the wall clock: each destination is polled until it
//! holds what it is to hold, under a generous deadline whose only job is that the wait
//! terminates.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::delivery_stream_lifecycle::REGION;
use crate::destination_delivery_errors::{authorization, form_encode};
use crate::lambda_transform_delivery::package;

/// The endpoint every request here reaches the emulator on.
const HOST: &str = "127.0.0.1:9297";

/// The bucket every row delivers into.
const BUCKET: &str = "firehose-transform-role-sink";

/// `BucketARN` of [`BUCKET`], in the form that member's pattern requires.
const BUCKET_ARN: &str = "arn:aws:s3:::firehose-transform-role-sink";

/// The delivery role every row's destination names, and its one inline policy.
const ROLE_NAME: &str = "firehose-transform-role";
const POLICY_NAME: &str = "transform-delivery-access";

/// The runtime, handler and timeout of every row's transform function.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";
const FUNCTION_TIMEOUT: u64 = 20;

/// The function's own execution role, satisfying the model's `RoleArn` pattern, and the path
/// and name IAM holds it under ([`Emulator::create_execution_role`] provisions it).
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";
const EXECUTION_ROLE_PATH: &str = "/service-role/";
const EXECUTION_ROLE_NAME: &str = "lambda-exec";

/// The record every row puts first, which its function places.
const CONTROL: &str = "control-record";

/// The record every row's function then fails to place. The handlers tell it apart by this
/// prefix.
const POISON: &str = "poison-record";

/// What the `firehose:error-output-type` namespace expands to for a record the destination's
/// data processing did not place.
const PROCESSING_FAILED_OUTPUT_TYPE: &str = "processing-failed";

/// How long an outcome is waited for before a row fails: far longer than the emulator's own
/// delivery spans, so a loaded machine delays a row instead of failing it.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a destination or a status is read while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Raises for the poisoned payload, answers `Ok` for everything else.
const RAISING: &str = r#"
import base64


def lambda_handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        if payload.startswith(b"poison-"):
            raise RuntimeError("poisoned record")
        answered.append({
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        })
    return {"records": answered}
"#;

/// Omits the poisoned record's own id from the answer.
const OMITTING: &str = r#"
import base64


def lambda_handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        if payload.startswith(b"poison-"):
            continue
        answered.append({
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        })
    return {"records": answered}
"#;

/// Answers the poisoned record's id twice.
const REPEATING: &str = r#"
import base64


def lambda_handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        entry = {
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        }
        answered.append(entry)
        if payload.startswith(b"poison-"):
            answered.append(dict(entry))
    return {"records": answered}
"#;

/// One transformation: how its function fails to place the poisoned record, and the code the
/// error-output document of that record then names.
struct Row {
    case: &'static str,
    /// The first segment of this row's own prefixes, and the stem of its function and stream
    /// names — so one bucket holds every row without one row reading another's objects.
    slug: &'static str,
    /// The handler this row's function runs.
    source: &'static str,
    /// The `errorCode` the error-output document of the record it did not place carries, as
    /// Firehose's own data-transformation failure table publishes it.
    error_code: &'static str,
}

impl Row {
    fn function(&self) -> String {
        format!("fh-{}-transform", self.slug)
    }

    fn stream(&self) -> String {
        format!("fh-{}-stream", self.slug)
    }

    /// Where this row's delivered objects go.
    fn prefix(&self) -> String {
        format!("landed/{}/", self.slug)
    }

    /// The `ErrorOutputPrefix` the destination configures, which names the output type itself.
    fn configured_error_prefix(&self) -> String {
        format!("refused/{}/!{{firehose:error-output-type}}/", self.slug)
    }

    /// Where the records its transformation did not place go, once that namespace is expanded.
    fn error_prefix(&self) -> String {
        format!("refused/{}/{PROCESSING_FAILED_OUTPUT_TYPE}/", self.slug)
    }
}

/// The transformations under test. Each places the control record and fails to place the
/// poisoned one, so neither answer can be had by a delivery that writes everything it is given
/// or by one that writes nothing.
const ROWS: &[Row] = &[
    Row {
        case: "a transform whose own run raises",
        slug: "raising",
        source: RAISING,
        error_code: "Lambda.FunctionError",
    },
    Row {
        case: "a transform that omits a record id",
        slug: "omitting",
        source: OMITTING,
        error_code: "Lambda.MissingRecordId",
    },
    Row {
        case: "a transform that repeats a record id",
        slug: "repeating",
        source: REPEATING,
        error_code: "Lambda.DuplicatedRecordId",
    },
];

/// Firehose, Lambda, Amazon S3 and IAM on ONE shared engine, exactly as the router mounts them.
struct Aws {
    router: MultiServiceRouter,
    /// The shared engine, for the register of owed deliveries a put records its hand-over in.
    engine: Arc<engine::InMemoryEngine>,
}

impl Aws {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's concern, not any of these services'.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        // The role a delivery is made under is IAM's to decide about, so IAM holds it and
        // answers the question each delivery puts to it.
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Dispatch one request as it arrives on the wire, answering its status and body.
    async fn send(
        &self,
        service: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, Vec<u8>) {
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{HOST}{path}"))
            .header("host", HOST)
            .header("authorization", authorization(service));
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(body))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// One Firehose `awsJson1_1` operation, answering its status and parsed body.
    async fn firehose(&self, operation: &str, body: &Value) -> (u16, Value) {
        let (status, answered) = self
            .send(
                "firehose",
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("Firehose_20150804.{operation}")),
                ],
                serde_json::to_vec(body).expect("the request body serializes"),
            )
            .await;
        let text = String::from_utf8_lossy(&answered).to_string();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// One Lambda `restJson1` control-plane call.
    async fn lambda(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("the request body serializes"))
            .unwrap_or_default();
        let (status, answered) = self
            .send(
                "lambda",
                method,
                path,
                &[("content-type", "application/json")],
                payload,
            )
            .await;
        let text = String::from_utf8_lossy(&answered).to_string();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// One awsQuery call to IAM that must succeed.
    async fn iam(&self, action: &str, params: &[(&str, String)]) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, answered) = self
            .send(
                "iam",
                "POST",
                "/",
                &[("content-type", "application/x-www-form-urlencoded")],
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "setup: {action} must succeed, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// `PUT /<bucket>` — Amazon S3's `CreateBucket`, naming the Region this suite signs for.
    async fn create_bucket(&self) {
        let payload = format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        );
        let (status, answered) = self
            .send("s3", "PUT", &format!("/{BUCKET}"), &[], payload.into_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "setup: CreateBucket must succeed, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Every key the destination bucket holds under `prefix`, read through `ListObjectsV2`.
    async fn keys_under(&self, case: &str, prefix: &str) -> Vec<String> {
        let (status, body) = self
            .send(
                "s3",
                "GET",
                &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
                &[],
                Vec::new(),
            )
            .await;
        let text = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: listing {prefix:?} must succeed, got {status} {text}"
        );
        let mut keys = keys_of(&text);
        keys.sort();
        keys
    }

    /// Everything the bucket holds under `prefix`, concatenated in key order.
    async fn blob(&self, case: &str, prefix: &str) -> String {
        let mut whole = String::new();
        for key in self.keys_under(case, prefix).await {
            let (status, body) = self
                .send("s3", "GET", &format!("/{BUCKET}/{key}"), &[], Vec::new())
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: reading {key:?} must succeed, got {status}"
            );
            whole.push_str(&String::from_utf8_lossy(&body));
        }
        whole
    }

    /// Poll `prefix` until its blob holds `expected`, answering what it then holds.
    async fn await_blob(&self, case: &str, prefix: &str, expected: &str) -> String {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let whole = self.blob(case, prefix).await;
            if whole.contains(expected) {
                return whole;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {expected:?} under {prefix:?} within {DEADLINE:?}, saw \
                 {whole:?}; the bucket holds {:?}",
                self.keys_under(case, "").await
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Put one record on `stream` through Firehose's own `PutRecordBatch`.
    async fn put(&self, case: &str, stream: &str, data: &str) {
        let (status, answered) = self
            .firehose(
                "PutRecordBatch",
                &json!({
                    "DeliveryStreamName": stream,
                    "Records": [{ "Data": aws_smithy_types::base64::encode(data) }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRecordBatch of {data:?} must be accepted, got {status} {answered}"
        );
        assert_eq!(
            answered["FailedPutCount"],
            json!(0),
            "case {case:?}: expected no failed put, got {answered}"
        );
    }

    /// Create the delivery role every row's destination names and answer its ARN: Amazon S3's own
    /// writes of the destination bucket, and the invocation of the transform functions.
    async fn create_role(&self) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "firehose.amazonaws.com"},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        self.iam(
            "CreateRole",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Effect": "Allow",
                    "Action": [
                        "s3:AbortMultipartUpload",
                        "s3:GetBucketLocation",
                        "s3:GetObject",
                        "s3:ListBucket",
                        "s3:ListBucketMultipartUploads",
                        "s3:PutObject",
                    ],
                    "Resource": [BUCKET_ARN, format!("{BUCKET_ARN}/*")],
                },
                {
                    "Effect": "Allow",
                    "Action": ["lambda:InvokeFunction", "lambda:GetFunctionConfiguration"],
                    "Resource": "*",
                },
            ],
        })
        .to_string();
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("PolicyName", POLICY_NAME.to_string()),
                ("PolicyDocument", policy),
            ],
        )
        .await;
        format!(
            "arn:aws:iam::{}:role/{ROLE_NAME}",
            engine::emulator_account_id()
        )
    }

    /// Create the EXECUTION role [`EXECUTION_ROLE`] names, under the path and the name that ARN
    /// writes, with a trust policy that lets Lambda assume it: `CreateFunction` resolves a
    /// function's execution role against this account's IAM records before it stores one, so
    /// every row's transform function needs that record to exist first.
    async fn create_execution_role(&self) {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "lambda.amazonaws.com"},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        self.iam(
            "CreateRole",
            &[
                ("RoleName", EXECUTION_ROLE_NAME.to_string()),
                ("Path", EXECUTION_ROLE_PATH.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
    }

    /// Create `row`'s transform function, wait until Lambda reports it `Active` and answer the
    /// ARN Lambda minted for it.
    async fn create_function(&self, row: &Row) -> String {
        let name = row.function();
        let (status, created) = self
            .lambda(
                "POST",
                "/2015-03-31/functions",
                Some(json!({
                    "FunctionName": name,
                    "Role": EXECUTION_ROLE,
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Timeout": FUNCTION_TIMEOUT,
                    "Code": {
                        "ZipFile": aws_smithy_types::base64::encode(package(row.source)),
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {:?}: CreateFunction must succeed, got {status} {created}",
            row.case
        );
        let arn = created["FunctionArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the create must answer a FunctionArn, got {created}",
                    row.case
                )
            })
            .to_string();
        let deadline = Instant::now() + DEADLINE;
        loop {
            let (status, reported) = self
                .lambda(
                    "GET",
                    &format!("/2015-03-31/functions/{name}/configuration"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: GetFunctionConfiguration must succeed, got {status} {reported}",
                row.case
            );
            if reported["State"].as_str() == Some("Active") {
                return arn;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: Lambda never reported {name} Active within {DEADLINE:?}",
                row.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Create `row`'s delivery stream and wait until Firehose reports it `ACTIVE`, which is when
    /// it takes a put.
    async fn create_stream(&self, row: &Row, role_arn: &str, function_arn: &str) {
        let stream = row.stream();
        let (status, answered) = self
            .firehose(
                "CreateDeliveryStream",
                &json!({
                    "DeliveryStreamName": stream,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": {
                        "RoleARN": role_arn,
                        "BucketARN": BUCKET_ARN,
                        "Prefix": row.prefix(),
                        "ErrorOutputPrefix": row.configured_error_prefix(),
                        "CompressionFormat": "UNCOMPRESSED",
                        "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
                        "ProcessingConfiguration": {
                            "Enabled": true,
                            "Processors": [{
                                "Type": "Lambda",
                                "Parameters": [
                                    {
                                        "ParameterName": "LambdaArn",
                                        "ParameterValue": function_arn,
                                    },
                                    { "ParameterName": "NumberOfRetries", "ParameterValue": "0" },
                                    { "ParameterName": "BufferSizeInMBs", "ParameterValue": "1" },
                                    {
                                        "ParameterName": "BufferIntervalInSeconds",
                                        "ParameterValue": "0",
                                    },
                                ],
                            }],
                        },
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateDeliveryStream must be accepted, got {status} {answered}",
            row.case
        );
        let deadline = Instant::now() + DEADLINE;
        loop {
            let (_, described) = self
                .firehose(
                    "DescribeDeliveryStream",
                    &json!({ "DeliveryStreamName": stream }),
                )
                .await;
            if described["DeliveryStreamDescription"]["DeliveryStreamStatus"] == json!("ACTIVE") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the stream to reach ACTIVE within {DEADLINE:?}, last saw \
                 {described}",
                row.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// Every `<Key>` of a `ListObjectsV2` answer, read with an XML reader rather than by slicing the
/// body.
fn keys_of(document: &str) -> Vec<String> {
    let mut reader = quick_xml::Reader::from_str(document);
    let mut keys = Vec::new();
    let mut inside = false;
    let mut current = String::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("the listing must be well-formed XML: {error}"))
        {
            quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == b"Key";
                current.clear();
            }
            quick_xml::events::Event::Text(text) if inside => {
                current.push_str(&text.xml10_content().unwrap_or_default());
            }
            quick_xml::events::Event::End(end) => {
                if end.name().as_ref() == b"Key" {
                    keys.push(current.clone());
                }
                inside = false;
                current.clear();
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    keys
}

#[tokio::test]
async fn a_transformed_delivery_under_its_role_lands_and_routes_what_it_refused() {
    let aws = Aws::new();
    aws.create_bucket().await;
    let role_arn = aws.create_role().await;
    aws.create_execution_role().await;

    let mut legs: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let function_arn = aws.create_function(row).await;
        aws.create_stream(row, &role_arn, &function_arn).await;
        legs.push((row, function_arn));
    }

    // The control record: every row's function places it, so the destination's own prefix
    // receives it.
    for (row, _) in &legs {
        aws.put(row.case, &row.stream(), CONTROL).await;
    }
    for (row, _) in &legs {
        aws.await_blob(row.case, &row.prefix(), CONTROL).await;
    }

    // The poisoned record: no row's function places it, so the error output receives it instead,
    // under the output type its prefix names.
    for (row, _) in &legs {
        aws.put(row.case, &row.stream(), POISON).await;
    }
    for (row, function_arn) in &legs {
        let prefix = row.error_prefix();
        let written = aws.await_blob(row.case, &prefix, row.error_code).await;
        let document: Value = serde_json::from_str(written.trim()).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the error output is one JSON document per record, got {error} for \
                 {written:?}",
                row.case
            )
        });
        assert_eq!(
            document["errorCode"].as_str(),
            Some(row.error_code),
            "case {:?}: expected errorCode {:?}, got {document}",
            row.case,
            row.error_code
        );
        let raw = document["rawData"].as_str().unwrap_or_default();
        let decoded = aws_smithy_types::base64::decode(raw).unwrap_or_else(|error| {
            panic!(
                "case {:?}: rawData is base64, got {error} for {raw:?}",
                row.case
            )
        });
        assert_eq!(
            String::from_utf8_lossy(&decoded),
            POISON,
            "case {:?}: the document carries the record's own bytes, got {document}",
            row.case
        );
        assert_eq!(
            document["lambdaARN"].as_str(),
            Some(function_arn.as_str()),
            "case {:?}: the document names the function that judged the record, got {document}",
            row.case
        );

        // And that record reached no data prefix: the destination's own `Prefix` holds the
        // record its function placed and nothing else.
        let delivered = aws.blob(row.case, &row.prefix()).await;
        assert!(
            !delivered.contains(POISON),
            "case {:?}: a record the transformation did not place is delivered nowhere, the data \
             prefix holds {delivered:?}",
            row.case
        );
    }
}

/// RULE: the request that READS the destination hands over what the stream's clock has already
/// made due, so a producer that puts a record and then calls nothing but Amazon S3 sees the
/// transformed record — with no further Firehose call and no pump of this store's own.
///
/// The put is served on a runtime of its own, which is then DROPPED: the pump the put started
/// goes with it, exactly as it does wherever this emulator performs no work of its own between
/// requests. What is left is the stored due instant and the hand-over recorded for it
/// (`service_common::due_object_deliveries`), which the destination's own reads ask for.
#[test]
fn a_destination_read_hands_over_the_transformed_delivery_with_no_pump() {
    let row = &ROWS[0];
    let case = "a put whose runtime is gone before the buffer is due";
    let aws = Aws::new();

    let putting = ::tokio::runtime::Runtime::new().expect("a runtime to serve the put on");
    putting.block_on(async {
        aws.create_bucket().await;
        let role_arn = aws.create_role().await;
        aws.create_execution_role().await;
        let function_arn = aws.create_function(row).await;
        aws.create_stream(row, &role_arn, &function_arn).await;
        // The record is put LAST, so nothing of it is due while this runtime — and the pump the
        // put started on it — is still alive.
        aws.put(case, &row.stream(), CONTROL).await;
        let register = ::service_common::due_object_deliveries::DueObjectDeliveries::of(
            &*aws.engine,
        )
        .expect("the shared engine vends the register");
        assert_eq!(
            register.owners(),
            vec!["firehose.amazonaws.com"],
            "case {case:?}: expected the put to record exactly one hand-over, got {:?}",
            register.owners()
        );
    });
    // And the pump goes with the runtime it was spawned on, before the buffer is due.
    drop(putting);

    let reading = ::tokio::runtime::Runtime::new().expect("a runtime to read the destination on");
    reading.block_on(async {
        // Amazon S3 only: not one Firehose request is made in here, so a read that answers the
        // record is the call that handed its delivery over.
        let whole = aws.await_blob(case, &row.prefix(), CONTROL).await;
        assert!(
            whole.contains(CONTROL),
            "case {case:?}: expected the destination's own prefix to hold {CONTROL:?}, got \
             {whole:?}"
        );
    });
}
