// SPDX-License-Identifier: CC0-1.0

//! A running function's own Athena submissions, under a workgroup whose enforced results
//! location is a bucket hardened against plaintext access.
//!
//! RULE: a call this emulator makes to another service's resource on a caller's behalf is a
//! request made over an encrypted transport, exactly like every request arriving at one of its
//! endpoints, so the global condition key stating whether a request was sent using SSL carries
//! `true` for it — and a destination policy clause written over that key is decided against
//! that value rather than left undecided. Applied to the Amazon S3 read of where a results
//! bucket resides, which Athena makes with the caller's identity before it accepts a
//! submission: a results bucket whose policy denies access whenever the transport is NOT
//! encrypted denies nothing about that read, so the submission is accepted and the query runs
//! to SUCCEEDED and writes its results at the location the workgroup enforces.
//!
//! Why the suite lives here rather than in one crate: the guardrail is what a deployment
//! framework writes for a bucket it is told to require TLS on, so the client that meets it is a
//! STACK that declares the bucket, its policy, the workgroup and the function that queries
//! through it — and the failure it caused was a handler fault, which only the function's own
//! caller sees. Six crates have to agree for the rule to hold end to end: CloudFormation
//! provisions the estate and archives the inline handler into a deployment package, IAM holds
//! the execution role, Lambda runs the handler and supplies it the SDK of its runtime, Amazon
//! S3 holds the bucket and its policy, AWS Glue holds the catalog the statements name, and
//! Athena takes the decision and runs the queries.
//!
//! What only this suite reaches: the athena crate's own
//! `output_location_verification_transport` pins the rule as a table over the clause's
//! operator, value spelling and effect, directly on the submission. This one pins the half a
//! crate-local suite cannot see: that a FUNCTION submitting through such a destination runs to
//! completion, with no `X-Amz-Function-Error` at all, and that both ids its handler answered
//! resolve to succeeded executions at the workgroup's enforced location.
//!
//! No expected value is read out of the answer being checked: the result location is built from
//! the bucket the stack declares and the ids the handler reported, and the handler's own output
//! is compared against the two ordinals it was asked to start.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, physical_ids_of};

/// The Region the stack is deployed in, and so the Region every resource below belongs to.
const REGION: &str = "us-east-1";

/// The account this emulator serves, which the stack's catalog records name.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The stack that declares the whole estate.
const STACK: &str = "athena-tls-results-estate";

/// The `StackStatus` it must reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The names the stack gives the resources this suite addresses by name.
const RESULTS_BUCKET: &str = "athena-tls-results-estate-results";
const DATA_BUCKET: &str = "athena-tls-results-estate-data";
const WORK_GROUP: &str = "athena-tls-results-estate-group";
const DATABASE: &str = "athena_tls_results_estate_db";
const TABLE: &str = "analytics_events";
const FUNCTION: &str = "athena-tls-results-estate-executor";

/// The prefix the workgroup's enforced results location names, which every execution's own
/// output location is built under.
const PREFIX: &str = "results";

/// How often to look while waiting for work the clock owes — a stack completing, a function
/// reaching `Active`, a query settling — and how many looks to take. Each span is its own
/// service's, so no fixed sleep names the instant it ends, and the deadline is generous enough
/// that a loaded host cannot decide the outcome.
const LOOK: Duration = Duration::from_millis(100);
const LOOKS: usize = 1_200;

/// The states a query is still working in.
const PENDING_STATES: [&str; 2] = ["QUEUED", "RUNNING"];

/// The handler: it starts the estate's two statements under the stack's workgroup, naming no
/// results location of its own — the workgroup enforces one — and answers the id each
/// submission minted, keyed by the ordinal it was started as.
const HANDLER: &str = r##"
import json
import os

import boto3

athena = boto3.client("athena")

DATABASE = os.environ["DATABASE"]
TABLE = os.environ["TABLE"]
WORKGROUP = os.environ["WORKGROUP"]

QUERIES = [
    "SELECT COUNT(*) FROM %s.%s" % (DATABASE, TABLE),
    "SELECT * FROM %s.%s LIMIT 10" % (DATABASE, TABLE),
]


def handler(event, context):
    started = []
    for ordinal, statement in enumerate(QUERIES, start=1):
        answered = athena.start_query_execution(
            QueryString=statement,
            QueryExecutionContext={"Database": DATABASE},
            WorkGroup=WORKGROUP,
        )
        started.append({"query": ordinal, "query_id": answered["QueryExecutionId"]})
    return {"statusCode": 200, "body": json.dumps(started)}
"##;

/// The emulator as it is ASSEMBLED, on one engine: the handler's own SDK call is dispatched
/// back into this same router, so the query it submits is decided by the bucket this stack
/// declared.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature is never checked here, as in every other suite of this crate; the
    // credential scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One awsQuery call of `service`, answered with the HTTP status and the XML body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One Amazon Athena call on its own `restJson1` routes, built by the shared wire module.
async fn athena(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request =
        crate::athena_rest_wire::athena_request(REGION, "AKIAIOSFODNN7EXAMPLE", operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One AWS Lambda `restJson1` call, as its status, its headers and its parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
) -> (u16, http::HeaderMap, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"))
        .body(Bytes::from(body.to_vec()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
    };
    (parts.status.as_u16(), parts.headers, parsed)
}

/// The template the suite deploys: the two buckets, the results bucket's own policy denying
/// every request that did not arrive over TLS, the catalog records the statements name, the
/// workgroup that enforces the results location, the execution role and the function.
fn stack_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "ResultsBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": RESULTS_BUCKET},
            },
            // The guardrail this suite is about: every request that did not arrive over an
            // encrypted transport is denied, which is what a deployment framework writes for a
            // bucket it is told to require TLS on.
            "ResultsBucketPolicy": {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": {"Ref": "ResultsBucket"},
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Deny",
                            "Principal": {"AWS": "*"},
                            "Action": "s3:*",
                            "Resource": [
                                {"Fn::GetAtt": ["ResultsBucket", "Arn"]},
                                {"Fn::Sub": "${ResultsBucket.Arn}/*"},
                            ],
                            "Condition": {"Bool": {"aws:SecureTransport": "false"}},
                        }],
                    },
                },
            },
            "DataBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": DATA_BUCKET},
            },
            "Database": {
                "Type": "AWS::Glue::Database",
                "Properties": {
                    "CatalogId": ACCOUNT,
                    "DatabaseInput": {"Name": DATABASE},
                },
            },
            "Table": {
                "Type": "AWS::Glue::Table",
                "DependsOn": "Database",
                "Properties": {
                    "CatalogId": ACCOUNT,
                    "DatabaseName": DATABASE,
                    "TableInput": {
                        "Name": TABLE,
                        "TableType": "EXTERNAL_TABLE",
                        "StorageDescriptor": {
                            "Columns": [
                                {"Name": "name", "Type": "string"},
                                {"Name": "created_date", "Type": "string"},
                            ],
                            "Location": format!("s3://{DATA_BUCKET}/data/"),
                            "InputFormat": "org.apache.hadoop.mapred.TextInputFormat",
                            "OutputFormat":
                                "org.apache.hadoop.hive.ql.io.HiveIgnoreKeyTextOutputFormat",
                            "SerdeInfo": {
                                "SerializationLibrary":
                                    "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe",
                                "Parameters": {"field.delim": ","},
                            },
                        },
                    },
                },
            },
            "WorkGroup": {
                "Type": "AWS::Athena::WorkGroup",
                "Properties": {
                    "Name": WORK_GROUP,
                    "WorkGroupConfiguration": {
                        "EnforceWorkGroupConfiguration": true,
                        "ResultConfiguration": {
                            "OutputLocation": {"Fn::Sub": format!("s3://${{ResultsBucket}}/{PREFIX}/")},
                        },
                    },
                },
            },
            "ExecutorRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            "ExecutorPolicy": {
                "Type": "AWS::IAM::Policy",
                "Properties": {
                    "PolicyName": "ExecutorRoleDefaultPolicy",
                    "Roles": [{"Ref": "ExecutorRole"}],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Action": ["logs:CreateLogGroup", "logs:CreateLogStream",
                                           "logs:PutLogEvents"],
                                "Resource": "*",
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["athena:StartQueryExecution",
                                           "athena:GetQueryExecution",
                                           "athena:GetQueryResults"],
                                "Resource": {"Fn::Sub":
                                    "arn:aws:athena:${AWS::Region}:${AWS::AccountId}:workgroup/*"},
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["glue:GetDatabase", "glue:GetTable",
                                           "glue:GetPartitions"],
                                "Resource": "*",
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["s3:GetObject*", "s3:GetBucket*", "s3:List*",
                                           "s3:PutObject", "s3:Abort*"],
                                "Resource": [
                                    {"Fn::GetAtt": ["ResultsBucket", "Arn"]},
                                    {"Fn::Sub": "${ResultsBucket.Arn}/*"},
                                    {"Fn::GetAtt": ["DataBucket", "Arn"]},
                                    {"Fn::Sub": "${DataBucket.Arn}/*"},
                                ],
                            },
                        ],
                    },
                },
            },
            "Executor": {
                "Type": "AWS::Lambda::Function",
                "DependsOn": "ExecutorPolicy",
                "Properties": {
                    "FunctionName": FUNCTION,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": ["ExecutorRole", "Arn"]},
                    "Timeout": 60,
                    "Environment": {"Variables": {
                        "WORKGROUP": WORK_GROUP,
                        "DATABASE": DATABASE,
                        "TABLE": TABLE,
                    }},
                    "Code": {"ZipFile": HANDLER},
                },
            },
        },
    })
    .to_string()
}

/// Poll the stack until it settles, and answer the status it settled at.
async fn settled_stack(router: &MultiServiceRouter) -> String {
    for _ in 0..LOOKS {
        let (_, body) = query(
            router,
            "cloudformation",
            "2010-05-15",
            "DescribeStacks",
            &[("StackName", STACK)],
        )
        .await;
        let status = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
        if status.ends_with("_COMPLETE") || status.ends_with("_FAILED") {
            return status;
        }
        tokio::time::sleep(LOOK).await;
    }
    panic!("setup: the stack never settled");
}

/// Wait until Lambda reports `name` `Active` — "the function is ready to be invoked"
/// (`FunctionConfiguration$State`) — which is the state an invocation needs.
async fn wait_until_active(router: &MultiServiceRouter, name: &str) {
    let mut last = Value::Null;
    for _ in 0..LOOKS {
        let (_, _, configuration) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            &[],
        )
        .await;
        if configuration["State"].as_str() == Some("Active") {
            return;
        }
        last = configuration;
        tokio::time::sleep(LOOK).await;
    }
    panic!("setup: Lambda must report {name:?} Active, last reported {last}");
}

/// Athena's own report of `query_id`, once that query is terminal.
async fn settled_query(router: &MultiServiceRouter, query_id: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..LOOKS {
        let (status, reported) =
            athena(router, "GetQueryExecution", &json!({"QueryExecutionId": query_id})).await;
        assert_eq!(
            status, 200,
            "GetQueryExecution({query_id:?}) must be served, got {status} with {reported}"
        );
        let state = reported["QueryExecution"]["Status"]["State"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if !PENDING_STATES.contains(&state.as_str()) {
            return reported;
        }
        last = reported;
        tokio::time::sleep(LOOK).await;
    }
    panic!("expected {query_id:?} to settle, last reported {last}");
}

/// RULE: the Amazon S3 read Athena verifies a results location with is made over an encrypted
/// transport, so a results bucket that denies every request which did NOT arrive over TLS
/// denies nothing about it — a function submitting through such a destination runs to
/// completion with no function error, and every id it answered resolves to a succeeded
/// execution at the location the workgroup enforces.
#[tokio::test]
async fn a_function_queries_through_a_results_bucket_that_requires_encrypted_transport() {
    let router = build_router();

    let template = stack_template();
    let (status, answered) = query(
        &router,
        "cloudformation",
        "2010-05-15",
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateStack({STACK:?}) must be accepted, got {status} with {answered}"
    );
    let settled = settled_stack(&router).await;
    if settled != CREATE_COMPLETE {
        let (_, events) = query(
            &router,
            "cloudformation",
            "2010-05-15",
            "DescribeStackEvents",
            &[("StackName", STACK)],
        )
        .await;
        panic!(
            "setup: the stack must reach {CREATE_COMPLETE}, got {settled} with resource failures \
             {:?}",
            elements(&events, "ResourceStatusReason")
        );
    }
    let (_, resources) = query(
        &router,
        "cloudformation",
        "2010-05-15",
        "DescribeStackResources",
        &[("StackName", STACK)],
    )
    .await;
    let function = physical_ids_of(&resources)
        .get("Executor")
        .cloned()
        .unwrap_or_else(|| panic!("setup: the stack must report the function's physical id"));
    wait_until_active(&router, &function).await;

    // The invocation itself: served, and the handler ran to completion — a submission the
    // destination's policy refused would have come back as a function error with no payload of
    // the handler's own at all.
    let case = "a function submitting through a bucket that requires encrypted transport";
    let (status, headers, payload) = lambda(
        &router,
        "POST",
        &format!("/2015-03-31/functions/{function}/invocations"),
        b"{}",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the invocation must be served, got {status} with {payload}"
    );
    let faulted = headers
        .get("x-amz-function-error")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    assert_eq!(
        faulted, None,
        "case {case:?}: the handler must run to completion, got {faulted:?} with {payload}"
    );

    // What the handler answered: one entry per statement it was asked to start, keyed by the
    // ordinal it started it as.
    assert_eq!(
        payload["statusCode"].as_i64(),
        Some(200),
        "case {case:?}: expected the handler's own 200, got {payload}"
    );
    let body = payload["body"].as_str().unwrap_or_default();
    let started: Vec<Value> = serde_json::from_str(body)
        .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON body, got {body:?}"));
    let ordinals: Vec<i64> = started
        .iter()
        .filter_map(|entry| entry["query"].as_i64())
        .collect();
    assert_eq!(
        ordinals,
        vec![1, 2],
        "case {case:?}: expected one entry per statement, keyed 1 and 2, got {body:?}"
    );

    // And what those ids resolve to: a succeeded execution apiece, each written at the
    // location the workgroup enforces rather than one the handler named.
    for entry in &started {
        let ordinal = entry["query"].as_i64().unwrap_or_default();
        let id = entry["query_id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: query {ordinal} must report an id, got {entry}"))
            .to_string();
        let reported = settled_query(&router, &id).await;
        let execution = &reported["QueryExecution"];
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: query {ordinal} must succeed, got {reported}"
        );
        assert_eq!(
            execution["WorkGroup"].as_str(),
            Some(WORK_GROUP),
            "case {case:?}: query {ordinal} must have run in the stack's workgroup, got {reported}"
        );
        let location = format!("s3://{RESULTS_BUCKET}/{PREFIX}/{id}.csv");
        assert_eq!(
            execution["ResultConfiguration"]["OutputLocation"].as_str(),
            Some(location.as_str()),
            "case {case:?}: query {ordinal} must report {location:?}, got {reported}"
        );
    }
}
