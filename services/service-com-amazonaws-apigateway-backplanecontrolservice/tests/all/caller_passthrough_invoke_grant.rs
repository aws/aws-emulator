// SPDX-License-Identifier: CC0-1.0

//! A deployed method whose integration passes the CALLER's own identity through to AWS Lambda:
//! whose permissions decide the invocation, and what a caller without them is answered.
//!
//! The rule under test, one level above the recorded case:
//!
//! > `Integration$credentials` documents three choices, and the middle one — "to require that
//! > the caller's identity be passed through from the request, specify the string
//! > `arn:aws:iam::*:user/*`" — makes the integration's backend call AS THE PRINCIPAL THE
//! > REQUEST SPEAKS FOR. So what admits that call is THAT principal's own permissions:
//! > `lambda:InvokeFunction` on the function the `uri` names has to be allowed by the
//! > identity-based policies in force on the caller, with an explicit `Deny` refusing whatever
//! > any allow says. No role is assumed and the grant the function's own resource policy
//! > carries API Gateway decides nothing, because the call is not made as API Gateway. A caller
//! > whose policies do not allow it has the invocation WITHHELD — the function is never
//! > invoked and the request is answered through the api's `API_CONFIGURATION_ERROR` gateway
//! > response (`500` with `{"message":"Internal server error"}`) — and the same caller, once
//! > granted the action, is served the function's own answer.
//!
//! Only a cross-service suite can pin this: the api, the integration and the gate are API
//! Gateway's, the caller's access key and its identity-based policies are IAM's, and the
//! function is AWS Lambda's — all on ONE engine, as `core/router/src/lib.rs` mounts them. The
//! function's own resource policy is deliberately left EMPTY: no `AddPermission` grants this
//! service anything, so a served row can only have been admitted by the caller's own grant.
//!
//! The rows span what the rule generalises over: WHAT the caller's identity-based policies say
//! about the function's invocation (nothing, the function's own ARN, every function, another
//! function, an explicit deny) and WHICH credential signs the request (an IAM user's long-term
//! key, and the account's own published credential, which no identity policy bounds) — each
//! driven through BOTH integration types that carry such a record, the proxy one (`AWS_PROXY`)
//! and the one whose answer this service maps (`AWS`).

use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::test_invoke_method_lambda_permission::{member, package};

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "prod";

/// The function every method here is integrated with, and the role the created function names.
/// That role is provisioned through IAM's own `CreateRole` below, because `CreateFunction`
/// resolves a function's execution role against this account's IAM records before it stores
/// one; nothing in this suite assumes that role.
const FUNCTION: &str = "caller-passthrough-orders";
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";
const EXECUTION_ROLE_NAME: &str = "lambda-exec";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The trust policy that execution role carries, written without the characters that are
/// significant in an `application/x-www-form-urlencoded` body (`&`, `=`, `+`, `%`, space),
/// which is how this suite spells its IAM calls.
const LAMBDA_TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\
     \"Allow\",\"Principal\":{\"Service\":\"lambda.amazonaws.com\"},\"Action\":\
     \"sts:AssumeRole\"}]}";

/// The `credentials` spelling that asks for the caller's own identity to be passed through, as
/// `Integration$credentials` documents it.
const CALLER_CREDENTIALS: &str = "arn:aws:iam::*:user/*";

/// The IAM action a function's invocation is authorized by, and the one an `AWS_IAM` method's
/// own invoke is.
const INVOKE_FUNCTION: &str = "lambda:InvokeFunction";
const INVOKE_METHOD: &str = "execute-api:Invoke";

/// The api version every awsQuery call to IAM carries.
const IAM_VERSION: &str = "2010-05-08";

/// The access key id this emulator publishes, which IAM holds no user for and so speaks for the
/// account's own identity.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The marker the handler answers with, which is how a served body is told from one the api
/// itself rendered.
const MARKER: &str = "the-handler-ran";

/// The body API Gateway answers a method whose integration it could not perform with.
const INTERNAL_SERVER_ERROR: &str = "Internal server error";

/// How long this suite waits for another service's clock-owed transition (a created function
/// becoming `Active`), and how often it looks. Generous: the wait is for the CONDITION and no
/// assertion here is on how long anything took.
const WAIT: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_millis(100);

/// The handler behind every method: it answers the proxy response envelope carrying the marker,
/// which the proxy type passes through as the method response and the non-proxy type hands to
/// the integration response that maps it.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"marker": "the-handler-ran"}),
    }
"#;

/// One answered request: its status and its body verbatim.
struct Answered {
    status: u16,
    body: Bytes,
}

impl Answered {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// The three services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts
/// them.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: a request carries the credential scope that
    // names the key it speaks for, and the signature itself is never checked here.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(std::sync::Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `access_key_id` and `signing_name` —
/// the key the request speaks for, and the service it is routed to.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Dispatch one request as it arrives on the wire.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answered {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(body).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        body,
    }
}

/// One API Gateway control-plane call that has to be accepted with `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("apigateway.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization(ACCOUNT_KEY_ID, "apigateway")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answered.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One AWS Lambda call over its `restJson1` wire, answering its status and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("lambda.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization(ACCOUNT_KEY_ID, "lambda")),
        ],
        Bytes::from(payload),
    )
    .await;
    (answered.status, answered.json())
}

/// One awsQuery call to IAM, which must succeed; answers the XML body.
async fn iam(router: &MultiServiceRouter, action: &str, parameters: &[(&str, &str)]) -> String {
    let mut form = format!("Action={action}&Version={IAM_VERSION}");
    for (name, value) in parameters {
        form.push_str(&format!("&{name}={value}"));
    }
    let answered = dispatch(
        router,
        "POST",
        "iam.amazonaws.com",
        "/",
        &[
            ("content-type", "application/x-www-form-urlencoded"),
            ("authorization", &authorization(ACCOUNT_KEY_ID, "iam")),
        ],
        Bytes::from(form),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup iam {action}: expected HTTP 200, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.text()
}

/// The text of one XML element of an awsQuery answer.
fn xml_text(body: &str, element: &str) -> String {
    let open = format!("<{element}>");
    let close = format!("</{element}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("setup: no {open} in {body}"))
        + open.len();
    let end = body[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("setup: no {close} in {body}"))
        + start;
    body[start..end].to_string()
}

/// One statement of an identity-based policy document.
///
/// Compact and free of the characters an `application/x-www-form-urlencoded` body treats
/// specially (`&`, `=`, `+`, `%`, space), so the document needs no encoding.
fn statement(effect: &str, action: &str, resource: &str) -> String {
    format!(
        "{{\"Effect\":\"{effect}\",\"Action\":\"{action}\",\"Resource\":\"{resource}\"}}"
    )
}

/// An identity-based policy document carrying `statements`.
fn policy(statements: &[String]) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
        statements.join(",")
    )
}

/// An IAM user holding `statements` as its one inline policy, with a long-term access key;
/// answers that key's id, which is what a request signed by this caller carries.
async fn caller(router: &MultiServiceRouter, name: &str, statements: &[String]) -> String {
    iam(router, "CreateUser", &[("UserName", name)]).await;
    iam(
        router,
        "PutUserPolicy",
        &[
            ("UserName", name),
            ("PolicyName", "invoke"),
            ("PolicyDocument", &policy(statements)),
        ],
    )
    .await;
    let created = iam(router, "CreateAccessKey", &[("UserName", name)]).await;
    xml_text(&created, "AccessKeyId")
}

/// The `uri` of an integration to the function-invoking action of `function_arn`.
fn invocation_uri(function_arn: &str) -> String {
    format!("arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/invocations")
}

/// Create the function and answer the ARN Lambda minted for it, once that service first reports
/// it `Active` — "the function is ready to be invoked" (`FunctionConfiguration$State`) — so an
/// answer a row reads later is the integration's and never the lifecycle's.
async fn active_function(router: &MultiServiceRouter) -> String {
    // `CreateFunction` resolves the execution role against this account's IAM records before it
    // stores a function, so the role the create names is held first.
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE_NAME),
            ("AssumeRolePolicyDocument", LAMBDA_TRUST_POLICY),
        ],
    )
    .await;
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": EXECUTION_ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {created}"
    );
    let arn = member("CreateFunction", &created, "FunctionArn");
    let looks = WAIT.as_millis() / LOOK.as_millis().max(1);
    for _ in 0..looks {
        let (_, reported) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            None,
        )
        .await;
        if reported.get("State").and_then(Value::as_str) == Some("Active") {
            return arn;
        }
        tokio::time::sleep(LOOK).await;
    }
    panic!("setup CreateFunction: the function never became Active");
}

/// One method of the api: an `AWS_IAM` `POST` on its own resource, behind an integration of
/// `integration_type` that invokes `function_arn` with the CALLER's own credentials.
///
/// The non-proxy type MAPS its backend's answer, so it carries the request template that
/// renders the event and the integration response that maps what the run returned; the proxy
/// type carries neither, which is what makes it a proxy.
async fn passthrough_method(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    path_part: &str,
    integration_type: &str,
    function_arn: &str,
) {
    let case = format!("{integration_type} method");
    let resource = member(
        &case,
        &apigw(
            router,
            &case,
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": path_part })),
            201,
        )
        .await,
        "id",
    );
    let method = format!("/restapis/{api}/resources/{resource}/methods/POST");
    apigw(
        router,
        &case,
        "PUT",
        &method,
        Some(json!({ "authorizationType": "AWS_IAM" })),
        201,
    )
    .await;
    let mut integration = json!({
        "type": integration_type,
        "httpMethod": "POST",
        "uri": invocation_uri(function_arn),
        "credentials": CALLER_CREDENTIALS,
    });
    if integration_type == "AWS" {
        integration["requestTemplates"] = json!({ "application/json": "{}" });
    }
    apigw(
        router,
        &case,
        "PUT",
        &format!("{method}/integration"),
        Some(integration),
        201,
    )
    .await;
    if integration_type == "AWS" {
        apigw(
            router,
            &case,
            "PUT",
            &format!("{method}/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            router,
            &case,
            "PUT",
            &format!("{method}/integration/responses/200"),
            Some(json!({ "statusCode": "200" })),
            201,
        )
        .await;
    }
}

/// One request to the api's own invoke endpoint, signed by the credential `access_key_id`
/// names.
async fn invoke(
    router: &MultiServiceRouter,
    api: &str,
    route: &str,
    access_key_id: &str,
) -> Answered {
    dispatch(
        router,
        "POST",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{route}"),
        &[
            ("content-type", "application/json"),
            (
                "authorization",
                &authorization(access_key_id, "execute-api"),
            ),
        ],
        Bytes::from(json!({ "name": "orders" }).to_string()),
    )
    .await
}

/// One row: the caller that signs the request, and whether its own policies admit the
/// function's invocation.
struct Row {
    case: &'static str,
    access_key_id: String,
    served: bool,
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_caller_passthrough_integration_is_admitted_by_the_callers_own_invoke_grant() {
    let router = emulator();
    let function_arn = active_function(&router).await;
    let another_function = format!("arn:aws:lambda:{REGION}:000000000000:function:other-orders");

    // The api: one method per integration type that carries such a record, both passing the
    // caller's identity through to the SAME function, released to one stage.
    let api_body = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "caller-passthrough" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api_body, "id");
    let root = member("CreateRestApi", &api_body, "rootResourceId");
    for (path_part, integration_type) in [("proxied", "AWS_PROXY"), ("custom", "AWS")] {
        passthrough_method(
            &router,
            &api,
            &root,
            path_part,
            integration_type,
            &function_arn,
        )
        .await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // Every row's caller may invoke the METHOD, so what a row turns on is the FUNCTION's
    // invocation alone.
    let invoke_method = statement("Allow", INVOKE_METHOD, "*");
    let rows: Vec<Row> = vec![
        Row {
            case: "a caller granted the method's invoke and nothing of the function's",
            access_key_id: caller(&router, "ungranted", std::slice::from_ref(&invoke_method))
                .await,
            served: false,
        },
        Row {
            case: "a caller granted the invocation of the function the uri names",
            access_key_id: caller(
                &router,
                "granted",
                &[
                    invoke_method.clone(),
                    statement("Allow", INVOKE_FUNCTION, &function_arn),
                ],
            )
            .await,
            served: true,
        },
        Row {
            case: "a caller granted the invocation of every function",
            access_key_id: caller(
                &router,
                "granted-every-function",
                &[
                    invoke_method.clone(),
                    statement("Allow", INVOKE_FUNCTION, "*"),
                ],
            )
            .await,
            served: true,
        },
        Row {
            case: "a caller granted the invocation of another function",
            access_key_id: caller(
                &router,
                "granted-another-function",
                &[
                    invoke_method.clone(),
                    statement("Allow", INVOKE_FUNCTION, &another_function),
                ],
            )
            .await,
            served: false,
        },
        Row {
            case: "a caller explicitly denied the invocation it is otherwise allowed",
            access_key_id: caller(
                &router,
                "denied",
                &[
                    invoke_method.clone(),
                    statement("Allow", INVOKE_FUNCTION, "*"),
                    statement("Deny", INVOKE_FUNCTION, "*"),
                ],
            )
            .await,
            served: false,
        },
        Row {
            case: "the account's own published credential, which no identity policy bounds",
            access_key_id: ACCOUNT_KEY_ID.to_string(),
            served: true,
        },
    ];

    for row in &rows {
        for route in ["proxied", "custom"] {
            let case = format!("{} through the {route} method", row.case);
            let answered = invoke(&router, &api, route, &row.access_key_id).await;
            if row.served {
                assert_eq!(
                    answered.status,
                    200,
                    "case {case:?}: expected the function's own answer, got {} with {:?}",
                    answered.status,
                    answered.text()
                );
                assert!(
                    answered.text().contains(MARKER),
                    "case {case:?}: expected the handler's marker {MARKER:?} in the answer, got \
                     {:?}",
                    answered.text()
                );
            } else {
                assert_eq!(
                    answered.status,
                    500,
                    "case {case:?}: expected the api's configuration error, got {} with {:?}",
                    answered.status,
                    answered.text()
                );
                assert_eq!(
                    answered.json().get("message").and_then(Value::as_str),
                    Some(INTERNAL_SERVER_ERROR),
                    "case {case:?}: expected the sentence {INTERNAL_SERVER_ERROR:?}, got {:?}",
                    answered.text()
                );
                assert!(
                    !answered.text().contains(MARKER),
                    "case {case:?}: expected the function never to have answered, got {:?}",
                    answered.text()
                );
            }
        }
    }
}
