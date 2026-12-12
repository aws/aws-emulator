// SPDX-License-Identifier: CC0-1.0

//! Which BACKEND an integration may ask to be called with the CALLER's own identity for.
//!
//! The rule under test, one level above the recorded case:
//!
//! > `Integration$credentials` is "the credentials required for the integration, if any. For
//! > Amazon Web Services integrations, three options are available. To specify an IAM Role for
//! > API Gateway to assume, use the role's Amazon Resource Name (ARN). To require that the
//! > caller's identity be passed through from the request, specify the string
//! > `arn:aws:iam::*:user/*`. To use resource-based permissions on supported Amazon Web
//! > Services services, specify null." That PASSTHROUGH spelling is honoured by only some of
//! > the backends an AWS integration may address — the ones the service's own refusal
//! > enumerates — so a `credentials` of that value on an integration whose `uri` names any
//! > other service is refused `BadRequestException` (HTTP 400) with the fixed sentence
//! > [`UNSUPPORTED`], and the refused call leaves the method's integration exactly as it was.
//!
//! Which service a `uri` names is the ARN field `Integration$uri` documents as
//! `{subdomain.service|service}`, so the rule is about THAT field however the `uri` spells it:
//! the service alone, a subdomain in front of it, any letter casing, and either of the two
//! resource forms (`path`/`action`).
//!
//! The rows span what the rule generalises over: each supported backend (addressed through
//! both resource forms, and one through the subdomain spelling), several unsupported ones the
//! recorded case did not name (the state-machine, event-bus and delivery-stream services
//! beside the recorded stream one), the letter casing of the service field, both integration
//! type words that carry such a `uri` (`AWS`, `AWS_PROXY`), a `uri` whose service field is a
//! stage variable no control-plane call can resolve, and the ROLE ARN arm of the same member —
//! the control the recorded case was told apart from.
//!
//! Only this service is needed: what is under test is which record `PutIntegration` and
//! `UpdateIntegration` store, read back through `GetIntegration`.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{assert_failure, create_api, resource_under, Gateway};

/// The `credentials` value that asks for the caller's own identity to be passed through, as
/// `Integration$credentials` documents it.
const CALLER: &str = "arn:aws:iam::*:user/*";

/// A role of this account, which is the other arm of the same member and the control every
/// refused row is told apart from.
const ROLE: &str = "arn:aws:iam::000000000000:role/apigateway-integration";

/// The sentence API Gateway refuses caller-passthrough credentials against a backend that does
/// not take them with: fixed text, naming the backends that do and quoting back nothing of the
/// request.
const UNSUPPORTED: &str =
    "Caller provided credentials are only supported for Lambda, SNS, SQS, DynamoDB, and S3.";

/// The error shape a refused `PutIntegration`/`UpdateIntegration` carries
/// (`smithy_query(query="operation", operation="PutIntegration")`: `BadRequestException` at
/// `@httpError 400`).
const BAD_REQUEST: &str = "BadRequestException";

/// One row: the integration a request asks for, and whether the caller-passthrough
/// `credentials` is admitted against the backend its `uri` names.
struct Row {
    case: &'static str,
    /// The path part the row's method hangs off, one per row.
    path_part: &'static str,
    /// The `type` the integration declares.
    integration_type: &'static str,
    /// The `uri` it addresses its backend by.
    uri: &'static str,
    /// Whether the passthrough spelling is admitted for that backend.
    admitted: bool,
}

/// The rows. Each supported service is named by the subdomain an AWS integration `uri` names
/// it with, and each unsupported one by its own — every service field here is one AWS
/// documents for that service's integration `uri`.
const ROWS: &[Row] = &[
    // The five backends the refusal itself enumerates, addressed as each is addressed.
    Row {
        case: "the function-invoking path of AWS Lambda",
        path_part: "lambda",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:lambda:path/2015-03-31/functions/\
              arn:aws:lambda:us-east-1:000000000000:function:handler/invocations",
        admitted: true,
    },
    Row {
        case: "the same path under the proxy type",
        path_part: "lambda-proxy",
        integration_type: "AWS_PROXY",
        uri: "arn:aws:apigateway:us-east-1:lambda:path/2015-03-31/functions/\
              arn:aws:lambda:us-east-1:000000000000:function:handler/invocations",
        admitted: true,
    },
    Row {
        case: "a topic action of Amazon SNS",
        path_part: "sns",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:sns:action/Publish",
        admitted: true,
    },
    Row {
        case: "a queue path of Amazon SQS",
        path_part: "sqs",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:sqs:path/000000000000/orders",
        admitted: true,
    },
    Row {
        case: "a table action of Amazon DynamoDB",
        path_part: "dynamodb",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:dynamodb:action/PutItem",
        admitted: true,
    },
    Row {
        case: "an object path of Amazon S3",
        path_part: "s3",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:s3:path/uploads/object.json",
        admitted: true,
    },
    // The SUBDOMAIN spelling of a supported service: the field names the same service, so the
    // passthrough is admitted for it too.
    Row {
        case: "a subdomain in front of a supported service",
        path_part: "streams-dynamodb",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:streams.dynamodb:action/GetRecords",
        admitted: true,
    },
    // The recorded case, and three other unsupported backends.
    Row {
        case: "a stream action of Amazon Kinesis",
        path_part: "kinesis",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:kinesis:action/PutRecord",
        admitted: false,
    },
    Row {
        case: "the same stream action under the proxy type",
        path_part: "kinesis-proxy",
        integration_type: "AWS_PROXY",
        uri: "arn:aws:apigateway:us-east-1:kinesis:action/PutRecord",
        admitted: false,
    },
    Row {
        case: "a state-machine action of AWS Step Functions",
        path_part: "states",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:states:action/StartExecution",
        admitted: false,
    },
    Row {
        case: "an event-bus action of Amazon EventBridge",
        path_part: "events",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:events:action/PutEvents",
        admitted: false,
    },
    Row {
        case: "a delivery-stream action of Amazon Data Firehose",
        path_part: "firehose",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:firehose:action/PutRecord",
        admitted: false,
    },
    Row {
        case: "an unsupported service field in upper case",
        path_part: "kinesis-upper",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:KINESIS:action/PutRecord",
        admitted: false,
    },
    Row {
        case: "a supported service field in upper case",
        path_part: "sqs-upper",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:SQS:path/000000000000/orders",
        admitted: true,
    },
    // What the service field resolves to is the STAGE's, so no control-plane call can hold
    // this `uri` to the rule at all.
    Row {
        case: "a service field a stage variable names",
        path_part: "stage-variable",
        integration_type: "AWS",
        uri: "arn:aws:apigateway:us-east-1:${stageVariables.backend}:action/PutRecord",
        admitted: true,
    },
];

/// The integration `row` asks for, under `credentials`.
fn requested(row: &Row, credentials: &str) -> Value {
    json!({
        "type": row.integration_type,
        "httpMethod": "POST",
        "uri": row.uri,
        "credentials": credentials,
        "passthroughBehavior": "NEVER",
        "requestTemplates": { "application/json": "{}" },
    })
}

/// Stand one row's method up and store its integration under the ROLE, which every row's
/// backend takes: the record a refused passthrough has to leave untouched. Answers the
/// `.../integration` path of that method.
async fn given_integration(gateway: &Gateway, api: &str, root: &str, row: &Row) -> String {
    let resource = resource_under(gateway, api, root, row.path_part).await;
    let method = format!("/restapis/{api}/resources/{resource}/methods/POST");
    let put = gateway
        .call("PUT", &method, Some(json!({ "authorizationType": "AWS_IAM" })))
        .await;
    assert_eq!(
        put.status, 201,
        "case {case:?}: setup PutMethod expected 201, got {} with {:?}",
        put.status,
        put.body,
        case = row.case
    );
    let integration = format!("{method}/integration");
    let stored = gateway
        .call("PUT", &integration, Some(requested(row, ROLE)))
        .await;
    assert_eq!(
        stored.status, 201,
        "case {case:?}: PutIntegration with a role ARN expected 201, got {} with {:?}",
        stored.status,
        stored.body,
        case = row.case
    );
    integration
}

/// The `credentials` `GetIntegration` reports for the method at `integration`.
async fn reported_credentials(gateway: &Gateway, case: &str, integration: &str) -> Option<String> {
    let read = gateway.call("GET", integration, None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetIntegration expected 200, got {} with {:?}",
        read.status, read.body
    );
    read.body
        .get("credentials")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// The `message` a refused control-plane call carries.
fn message(body: &Value) -> Option<&str> {
    body.get("message").and_then(Value::as_str)
}

/// RULE: see the module docs — the caller-passthrough `credentials` is stored only against a
/// backend that takes it, and the refusal of any other one leaves the stored integration as it
/// was.
#[tokio::test]
async fn caller_credentials_are_stored_only_against_a_backend_that_takes_them() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "caller-credentials-backends").await;

    for row in ROWS {
        let case = row.case;
        let integration = given_integration(&gateway, &api, &root, row).await;
        let answer = gateway
            .call("PUT", &integration, Some(requested(row, CALLER)))
            .await;
        if row.admitted {
            assert_eq!(
                answer.status, 201,
                "case {case:?}: expected the passthrough credentials to be stored, got {} with \
                 {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body.get("credentials").and_then(Value::as_str),
                Some(CALLER),
                "case {case:?}: expected the stored passthrough credentials, got {:?}",
                answer.body
            );
            assert_eq!(
                reported_credentials(&gateway, case, &integration).await.as_deref(),
                Some(CALLER),
                "case {case:?}: GetIntegration must report the stored credentials"
            );
            continue;
        }
        assert_failure(&answer, 400, BAD_REQUEST, case);
        assert_eq!(
            message(&answer.body),
            Some(UNSUPPORTED),
            "case {case:?}: expected the fixed refusal sentence, got {:?}",
            answer.body
        );
        // The refused call wrote nothing: the integration still names the role it was
        // configured with.
        assert_eq!(
            reported_credentials(&gateway, case, &integration).await.as_deref(),
            Some(ROLE),
            "case {case:?}: a refused PutIntegration must leave the stored credentials alone"
        );
    }
}

/// RULE: the same rule over the PATCH that replaces the member — `UpdateIntegration` reaches
/// the same record, so a value a create refuses cannot be patched in either, and the refused
/// patch leaves the stored one alone.
#[tokio::test]
async fn patched_caller_credentials_are_held_to_the_same_rule() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "patched-caller-credentials").await;

    for row in ROWS {
        let case = row.case;
        let integration = given_integration(&gateway, &api, &root, row).await;
        let patched = gateway
            .call(
                "PATCH",
                &integration,
                Some(json!({
                    "patchOperations": [
                        { "op": "replace", "path": "/credentials", "value": CALLER },
                    ],
                })),
            )
            .await;
        let expected = match row.admitted {
            true => Some(CALLER),
            false => Some(ROLE),
        };
        if row.admitted {
            assert_eq!(
                patched.status, 200,
                "case {case:?}: expected the patch to be accepted, got {} with {:?}",
                patched.status, patched.body
            );
        } else {
            assert_failure(&patched, 400, BAD_REQUEST, case);
            assert_eq!(
                message(&patched.body),
                Some(UNSUPPORTED),
                "case {case:?}: expected the fixed refusal sentence, got {:?}",
                patched.body
            );
        }
        assert_eq!(
            reported_credentials(&gateway, case, &integration).await.as_deref(),
            expected,
            "case {case:?}: expected GetIntegration to report {expected:?}"
        );
    }
}

/// RULE: the rule is about the PASSTHROUGH spelling alone — the other arm of the same member,
/// a role ARN, is stored against every backend, including the ones the passthrough is refused
/// for. This is the control each refused row above is told apart from, asserted once over the
/// whole table.
#[tokio::test]
async fn a_role_arn_is_stored_against_every_backend() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "role-credentials-backends").await;

    for row in ROWS {
        let case = row.case;
        let integration = given_integration(&gateway, &api, &root, row).await;
        assert_eq!(
            reported_credentials(&gateway, case, &integration).await.as_deref(),
            Some(ROLE),
            "case {case:?}: expected the role ARN to be stored for this backend"
        );
    }
}
