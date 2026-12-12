// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation-deployed Firehose stream whose destination declares a `Lambda` processor
//! delivers the TRANSFORMED records to its Amazon S3 destination, inside the session that put
//! them.
//!
//! RULE: a buffer a destination's enabled `ProcessingConfiguration` is going to hand to the
//! function its `LambdaArn` parameter names has the TRANSFORMATION's own buffering conditions
//! in force beside the destination's `BufferingHints` — "Firehose buffers incoming data before
//! invoking the Lambda function", whose hint is the processor's own `BufferIntervalInSeconds`
//! ("Currently the following default values are supported: 3 for `NumberOfRetries` and 60 for
//! the `BufferIntervalInSeconds`" — `ProcessorParameter$ParameterName`) — and the FIRST
//! condition satisfied is what flushes the buffer ("Firehose buffers data up to 5 MB or for 5
//! minutes, whichever condition is satisfied first" — `CreateDeliveryStream`). Every one of
//! those conditions is a HINT and not a wait — "These options are treated as hints, and
//! therefore Firehose might choose to use different values when it is optimal"
//! (`BufferingHints`) — so the span such a buffer is held for is the service's own, bounded by
//! the shortest hint in force: a destination that transforms its records delivers what the
//! function returned promptly, whatever interval its hints or its processor asked for, while a
//! destination that transforms NOTHING is still held for the whole interval it asked for.
//!
//! Only a cross-service suite can ask this: the flow spans CloudFormation (which deploys), IAM
//! (which holds the two roles and decides the write), Lambda (which RUNS the processor),
//! Firehose (which buffers, transforms and delivers) and Amazon S3 (which holds the delivered
//! object), mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! The rows differ along what the rule generalises over: the window the destination asks for
//! (the shortest its member admits, a second, a minute, the member left out so the documented
//! default stands unstated, and the published maximum), the interval the PROCESSOR asks for
//! (none, so its documented default stands, one shorter than the span this emulator chooses,
//! and a minute), whether the destination transforms its records at all, and how the stack
//! brings the pipeline into being — the bucket declared by the template or created before it,
//! roles the template names or leaves CloudFormation to name, and the delivery grant made as an
//! inline policy text, an inline policy object or a separate `AWS::IAM::Policy` resource.
//!
//! Nothing here sleeps a window out or reads the wall clock: the destinations that are due are
//! polled until they hold their object, and the destination that must hold nothing is re-read at
//! every one of those readings and once more afterwards.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_metric_stream_exports_to_s3::{cloudformation, send};
use crate::query_wire::{element, elements, outputs_of};

/// How long a stack is given to report itself settled, and how often it is asked. The spans the
/// services behind a stack choose take the time they take, so the bound is a generous
/// wall-clock deadline whose only job is that the wait TERMINATES.
const DEPLOY_DEADLINE: Duration = Duration::from_secs(120);

/// How long a delivery that IS due is waited for before a row fails: far longer than the
/// emulator's own delivery span, so a loaded machine does not fail a row the clock would have
/// served.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);

/// How long the destination that must hold NOTHING goes on being re-read once every due
/// destination holds its object — spent re-reading it rather than sleeping once, so what the
/// assertion judges is the latest reading.
const SILENCE_WINDOW: Duration = Duration::from_secs(2);

/// How often a stack, or a destination, is read while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `StackStatus` a deployment the template declares correctly settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The suffix the deployed processor appends to every record it is handed.
const SUFFIX: &str = "-TRANSFORMED";

/// The bytes every row's producer puts on its stream.
const RECORD: &[u8] = b"cfn-deployed-lambda-record";

/// The processor every transforming row's destination names: it appends [`SUFFIX`] to the
/// record's own data and answers `Ok` for it, which is the documented transformation reply.
const HANDLER_SOURCE: &str = r#"
import base64


def handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        answered.append({
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload + b"-TRANSFORMED").decode("utf-8"),
        })
    return {"records": answered}
"#;

/// How the row's delivery role is granted the write the delivery makes and the invocation the
/// transformation makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// An inline `Policies` entry whose `PolicyDocument` is the document's TEXT.
    InlineText,
    /// An inline `Policies` entry whose `PolicyDocument` is a template OBJECT.
    InlineObject,
    /// A separate `AWS::IAM::Policy` resource naming the role.
    SeparatePolicy,
}

/// What the row's destination holds once its records are put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// One object, carrying what the function returned for the record.
    Transformed,
    /// One object, carrying the record its producer put: this row transforms nothing.
    AsPut,
    /// Nothing at all: the row transforms nothing and the window it asked for is still
    /// running.
    HoldsNothing,
}

/// One deployed pipeline.
struct Row {
    case: &'static str,
    /// The stack this row deploys, which every other name it uses is derived from.
    stack: &'static str,
    /// Whether the destination bucket is declared by the stack, or created by the client
    /// before it.
    bucket_in_stack: bool,
    /// Whether the template NAMES its resources, or leaves the names to CloudFormation.
    named_resources: bool,
    grant: Grant,
    /// `BufferingHints` as `(SizeInMBs, IntervalInSeconds)`; `None` leaves the member out
    /// altogether, which is the documented defaults ("The default value is 5", "The default
    /// value is 300").
    hints: Option<(i64, i64)>,
    /// Whether the destination's `ProcessingConfiguration` is enabled with the `Lambda`
    /// processor.
    transforms: bool,
    /// The `BufferIntervalInSeconds` the processor states, or `None` where it states none —
    /// which is its own documented default.
    processor_interval: Option<&'static str>,
    outcome: Outcome,
}

impl Row {
    fn bucket(&self) -> String {
        format!("{}-data", self.stack)
    }

    /// What this row's destination must hold for the record that was put.
    fn expected_body(&self) -> Option<String> {
        let put = String::from_utf8_lossy(RECORD).to_string();
        match self.outcome {
            Outcome::Transformed => Some(format!("{put}{SUFFIX}")),
            Outcome::AsPut => Some(put),
            Outcome::HoldsNothing => None,
        }
    }
}

/// The deployed pipelines under test.
///
/// Five rows must deliver and one must hold nothing, so neither answer can be had by a store
/// that never delivers or by one that writes everything it is given.
const ROWS: &[Row] = &[
    Row {
        case: "a named stack over its own bucket, the shortest window its member admits",
        stack: "cfn-fh-lambda-prompt",
        bucket_in_stack: true,
        named_resources: true,
        grant: Grant::InlineText,
        hints: Some((1, 0)),
        transforms: true,
        processor_interval: Some("60"),
        outcome: Outcome::Transformed,
    },
    Row {
        case: "a transforming destination asking to buffer for a minute",
        stack: "cfn-fh-lambda-minute",
        bucket_in_stack: false,
        named_resources: false,
        grant: Grant::InlineObject,
        hints: Some((1, 60)),
        transforms: true,
        processor_interval: Some("60"),
        outcome: Outcome::Transformed,
    },
    Row {
        case: "a transforming destination stating no BufferingHints at all, and a processor \
               stating no interval either",
        stack: "cfn-fh-lambda-default",
        bucket_in_stack: false,
        named_resources: false,
        grant: Grant::SeparatePolicy,
        hints: None,
        transforms: true,
        processor_interval: None,
        outcome: Outcome::Transformed,
    },
    Row {
        case: "a transforming destination at the published maximum window, whose processor \
               asks for one second",
        stack: "cfn-fh-lambda-max",
        bucket_in_stack: true,
        named_resources: false,
        grant: Grant::InlineObject,
        hints: Some((128, 900)),
        transforms: true,
        processor_interval: Some("1"),
        outcome: Outcome::Transformed,
    },
    Row {
        case: "a destination transforming nothing, at the shortest window its member admits",
        stack: "cfn-fh-lambda-plain",
        bucket_in_stack: true,
        named_resources: true,
        grant: Grant::InlineText,
        hints: Some((1, 0)),
        transforms: false,
        processor_interval: None,
        outcome: Outcome::AsPut,
    },
    Row {
        case: "a destination transforming nothing, at the published maximum window",
        stack: "cfn-fh-lambda-held",
        bucket_in_stack: false,
        named_resources: false,
        grant: Grant::InlineObject,
        hints: Some((1, 900)),
        transforms: false,
        processor_interval: None,
        outcome: Outcome::HoldsNothing,
    },
];

/// The emulator this suite drives: the five services the flow spans, on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's concern, not any of these services'.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// The trust policy of a row's processor execution role: Lambda assumes it, so the service
/// principal has to be able to.
const LAMBDA_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"#,
    r#"{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The trust policy of a row's delivery role: Firehose assumes the role a destination names.
const FIREHOSE_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"#,
    r#"{"Service":"firehose.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The delivery policy a row puts on its delivery role, as a template object: Amazon S3's own
/// writes of the destination's bucket, and the invocation of the processor.
fn delivery_document(row: &Row) -> Value {
    json!({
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
                "Resource": [
                    format!("arn:aws:s3:::{}", row.bucket()),
                    format!("arn:aws:s3:::{}/*", row.bucket()),
                ],
            },
            {
                "Effect": "Allow",
                "Action": ["lambda:InvokeFunction", "lambda:GetFunctionConfiguration"],
                "Resource": "*",
            },
        ],
    })
}

/// The `ProcessingConfiguration` a transforming row declares: enabled, with the `Lambda`
/// processor naming the function the same template deploys.
fn processing_configuration(row: &Row) -> Value {
    let mut parameters = vec![json!({
        "ParameterName": "LambdaArn",
        "ParameterValue": { "Fn::GetAtt": ["Processor", "Arn"] },
    })];
    parameters.push(json!({ "ParameterName": "BufferSizeInMBs", "ParameterValue": "1" }));
    parameters.push(json!({ "ParameterName": "NumberOfRetries", "ParameterValue": "3" }));
    if let Some(interval) = row.processor_interval {
        parameters.push(json!({
            "ParameterName": "BufferIntervalInSeconds",
            "ParameterValue": interval,
        }));
    }
    json!({
        "Enabled": true,
        "Processors": [{ "Type": "Lambda", "Parameters": parameters }],
    })
}

/// The row's template: the processor and its execution role, the delivery role, the stream
/// delivering into the destination bucket, and the bucket itself where the row declares one.
fn template(row: &Row) -> String {
    let mut destination = json!({
        "BucketARN": format!("arn:aws:s3:::{}", row.bucket()),
        "RoleARN": { "Fn::GetAtt": ["DeliveryRole", "Arn"] },
        "Prefix": "transformed/",
        "CompressionFormat": "UNCOMPRESSED",
    });
    if let Some((size, interval)) = row.hints {
        destination["BufferingHints"] = json!({
            "SizeInMBs": size,
            "IntervalInSeconds": interval,
        });
    }
    if row.transforms {
        destination["ProcessingConfiguration"] = processing_configuration(row);
    }
    let mut resources = json!({
        "ProcessorRole": {
            "Type": "AWS::IAM::Role",
            "Properties": { "AssumeRolePolicyDocument": LAMBDA_TRUST },
        },
        "Processor": {
            "Type": "AWS::Lambda::Function",
            "Properties": {
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Timeout": 20,
                "Role": { "Fn::GetAtt": ["ProcessorRole", "Arn"] },
                "Code": { "ZipFile": HANDLER_SOURCE },
            },
        },
        "DeliveryRole": {
            "Type": "AWS::IAM::Role",
            "Properties": { "AssumeRolePolicyDocument": FIREHOSE_TRUST },
        },
        "Stream": {
            "Type": "AWS::KinesisFirehose::DeliveryStream",
            "Properties": {
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": destination,
            },
        },
    });
    if row.named_resources {
        resources["ProcessorRole"]["Properties"]["RoleName"] =
            json!(format!("{}-processor-role", row.stack));
        resources["DeliveryRole"]["Properties"]["RoleName"] =
            json!(format!("{}-delivery-role", row.stack));
        resources["Processor"]["Properties"]["FunctionName"] =
            json!(format!("{}-processor", row.stack));
        resources["Stream"]["Properties"]["DeliveryStreamName"] =
            json!(format!("{}-stream", row.stack));
    }
    if row.bucket_in_stack {
        resources["Bucket"] = json!({
            "Type": "AWS::S3::Bucket",
            "Properties": { "BucketName": row.bucket() },
        });
        // The destination names the bucket this template declares, so the stream is deployed
        // after it.
        resources["Stream"]["Properties"]["ExtendedS3DestinationConfiguration"]["BucketARN"] =
            json!({ "Fn::GetAtt": ["Bucket", "Arn"] });
    }
    match row.grant {
        Grant::InlineText => {
            resources["DeliveryRole"]["Properties"]["Policies"] = json!([{
                "PolicyName": "delivery",
                "PolicyDocument": delivery_document(row).to_string(),
            }]);
        }
        Grant::InlineObject => {
            resources["DeliveryRole"]["Properties"]["Policies"] = json!([{
                "PolicyName": "delivery",
                "PolicyDocument": delivery_document(row),
            }]);
        }
        Grant::SeparatePolicy => {
            resources["DeliveryPolicy"] = json!({
                "Type": "AWS::IAM::Policy",
                "Properties": {
                    "PolicyName": "delivery",
                    "PolicyDocument": delivery_document(row),
                    "Roles": [{ "Ref": "DeliveryRole" }],
                },
            });
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a Firehose stream transforming its records with a Lambda processor",
        "Resources": resources,
        "Outputs": { "StreamName": { "Value": { "Ref": "Stream" } } },
    })
    .to_string()
}

#[tokio::test]
async fn a_stack_deployed_stream_delivers_what_its_lambda_processor_returned() {
    let router = emulator();

    // Every stack is created before any of them is awaited, so the suite spends ONE
    // provisioning span rather than one per row.
    for row in ROWS {
        if !row.bucket_in_stack {
            create_bucket(&router, row).await;
        }
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", row.stack),
                ("TemplateBody", &template(row)),
                // Some templates declare their IAM roles by name.
                ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from CreateStack, got {status} with body {body}",
            row.case
        );
    }

    let mut legs: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let described = await_settled(&router, row).await;
        let reported = element(&described, "StackStatus");
        assert_eq!(
            reported, CREATE_COMPLETE,
            "case {:?}: expected the stack to reach {CREATE_COMPLETE}, got {reported} in \
             {described}",
            row.case
        );
        let stream = outputs_of(&described)
            .get("StreamName")
            .cloned()
            .unwrap_or_default();
        assert!(
            !stream.is_empty(),
            "case {:?}: expected the stack to publish its stream's name, got {described}",
            row.case
        );
        legs.push((row, stream));
    }

    // Each record is put through Firehose's own wire: the stream a stack deployed takes data
    // like any other.
    for (row, stream) in &legs {
        let (status, body) = firehose(
            &router,
            "PutRecord",
            &json!({
                "DeliveryStreamName": stream,
                "Record": { "Data": ::aws_smithy_types::base64::encode(RECORD) },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected PutRecord against {stream:?} to be accepted, got {status} \
             with {body}",
            row.case
        );
        assert!(
            body["RecordId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {:?}: expected PutRecord to answer a RecordId, got {body}",
            row.case
        );
    }

    // The destinations that are due hold their object; the one whose window is still running
    // holds nothing at every reading taken meanwhile.
    await_delivered(&router).await;
    // And it still holds nothing after as long a wait again, re-read throughout it.
    let until = Instant::now() + SILENCE_WINDOW;
    while Instant::now() < until {
        assert_holding_nothing(&router).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_holding_nothing(&router).await;

    // Each delivered object carries what the row's destination was to receive: the data the
    // function returned where one transformed the record, and the producer's own bytes where
    // nothing did.
    for row in ROWS {
        let Some(expected) = row.expected_body() else {
            continue;
        };
        let keys = keys_of(&router, row).await;
        assert_eq!(
            keys.len(),
            1,
            "case {:?}: one flushed buffer is one object, got {keys:?}",
            row.case
        );
        let delivered = object(&router, row, &keys[0]).await;
        assert!(
            delivered == expected.as_bytes(),
            "case {:?}: expected the delivered object to hold {expected:?}, got {:?}",
            row.case,
            String::from_utf8_lossy(&delivered)
        );
    }
}

/// Wait until every destination that must be delivered to holds an object, requiring the
/// destination that must hold nothing to be empty at each reading taken meanwhile.
async fn await_delivered(router: &MultiServiceRouter) {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        assert_holding_nothing(router).await;
        let mut pending: Vec<&str> = Vec::new();
        for row in ROWS {
            if row.outcome != Outcome::HoldsNothing && keys_of(router, row).await.is_empty() {
                pending.push(row.case);
            }
        }
        if pending.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected a delivered object for each of {pending:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Require every destination that must hold nothing to be empty right now.
async fn assert_holding_nothing(router: &MultiServiceRouter) {
    for row in ROWS {
        if row.outcome != Outcome::HoldsNothing {
            continue;
        }
        let keys = keys_of(router, row).await;
        assert!(
            keys.is_empty(),
            "case {:?}: the window this destination asked for is still running, so it holds \
             nothing yet, got {keys:?}",
            row.case
        );
    }
}

/// Create the row's destination bucket through Amazon S3's own API.
async fn create_bucket(router: &MultiServiceRouter, row: &Row) {
    let (status, body) = send(
        router,
        "s3",
        "PUT",
        &format!("/{}", row.bucket()),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {:?}: expected the bucket to be created, got {status} with {}",
        row.case,
        String::from_utf8_lossy(&body)
    );
}

/// Poll the row's stack until it first reports a settled status, and answer the
/// `DescribeStacks` body that status was read from.
async fn await_settled(router: &MultiServiceRouter, row: &Row) -> String {
    let deadline = Instant::now() + DEPLOY_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}",
            row.case
        );
        let reported = element(&body, "StackStatus");
        if reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected the stack to settle, last saw {reported:?} in {body}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every key the row's destination bucket holds, read through Amazon S3's own `ListObjectsV2`.
///
/// Each row delivers at most one object, so the listing is read in one page; a row that
/// delivered more than one page would fail the assertions above rather than pass on a short
/// read.
async fn keys_of(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let (status, body) = send(
        router,
        "s3",
        "GET",
        &format!("/{}?list-type=2", row.bucket()),
        &[],
        Vec::new(),
    )
    .await;
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status,
        200,
        "case {:?}: expected HTTP 200 from ListObjectsV2 on {}, got {status} with {text}",
        row.case,
        row.bucket()
    );
    let mut keys = elements(&text, "Key");
    keys.sort();
    keys
}

/// The bytes one delivered object holds, read through `GetObject`.
async fn object(router: &MultiServiceRouter, row: &Row, key: &str) -> Vec<u8> {
    let (status, body) = send(
        router,
        "s3",
        "GET",
        &format!("/{}/{key}", row.bucket()),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {:?}: expected HTTP 200 from GetObject for {key:?}, got {status} with {}",
        row.case,
        String::from_utf8_lossy(&body)
    );
    body
}

/// One Firehose operation over its `awsJson1_1` wire.
async fn firehose(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let (status, body) = send(
        router,
        "firehose",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("Firehose_20150804.{operation}")),
        ],
        request.to_string().into_bytes(),
    )
    .await;
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}
