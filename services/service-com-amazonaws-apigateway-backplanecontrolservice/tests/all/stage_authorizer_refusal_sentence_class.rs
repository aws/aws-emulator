// SPDX-License-Identifier: CC0-1.0

//! WHOSE sentence a request an API Gateway authorizer decided against is refused with, end to
//! end: what a client reads in the `403` body of a method gated by a Lambda authorizer, for both
//! kinds of authorizer that IS a Lambda function.
//!
//! THE RULE UNDER TEST: **a request to a deployed method whose `authorizationType` is `CUSTOM`
//! that the policy its authorizer returned does not admit is refused through the `ACCESS_DENIED`
//! gateway response with the GATEWAY's own sentence for the class — `User is not authorized to
//! access this resource`, closed by the explicit-deny clause naming the IDENTITY-BASED class of
//! the document when a `Deny` statement of that policy matched the method addressed and by
//! nothing when no statement of it allows the invoke — whatever the authorizer's `type` and
//! however the statement is written. The sentence names no principal and no action, because
//! neither is available to it: the caller is whoever the authorizer's `principalId` says, and the
//! policy evaluated is that function's return value, which carries no `Principal` of its own and
//! is therefore an identity-based document.**
//!
//! `Authorizer$authorizerUri` is "the authorizer's Uniform Resource Identifier (URI) … For
//! `TOKEN` or `REQUEST` authorizers, this must be a well-formed Lambda function URI", and
//! `AuthorizerType` has a `TOKEN` authorizer receive "the caller's identity in a bearer token"
//! and a `REQUEST` one "in a request context" — two ways of handing the same function the same
//! decision to take, so the refusal of a call neither admits cannot differ by type. The
//! REQUEST-AUTHORIZATION sentence of a method authorized by `AWS_IAM` or by the api's resource
//! policy is a different class, which names the principal that signed, the action asked about
//! and the document that withheld it; the suites spanning it are
//! `tests/all/stage_invoke_identity_policy.rs` and `tests/all/private_api_resource_policy.rs`,
//! and no fragment of its wording may reach this one — which every row asserts, so a refusal
//! worded from a policy evaluator's own vocabulary fails here.
//!
//! The rows differ along what the rule generalises over: the authorizer's `type` (`TOKEN` and
//! `REQUEST`, each over its own method), and WHAT the returned document states about the method
//! addressed — a `Deny` of its own ARN, a `Deny` of every resource, a `Deny` beside an `Allow`
//! of it, an `Allow` of another method, a document stating nothing at all, and the `Allow` that
//! admits it (the integration answers, so no row's refusal can be the gate failing open).
//!
//! Why it matters: the body is all a client of a gated stage gets. A sentence carrying a policy
//! evaluator's internal vocabulary tells that client to go and look for an account policy that
//! does not exist, and a client matching the refusal it was recorded against stops recognising
//! it at all.
//!
//! Only a cross-service suite can pin this: the authorizer's function is AWS Lambda's, and the
//! api, the authorizer records, the methods and the stage are API Gateway's.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The function both authorizers name.
const FUNCTION: &str = "refusal-sentence-authorizer";

/// The role the created function names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The handler the deployment package declares.
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long this suite waits for Lambda's own clock-owed transition (a created function becoming
/// `Active`), and how often it looks. Generous: the wait is on the CONDITION, and nothing here is
/// graded on how fast the host runs.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// The header both authorizers declare as their identity source.
const IDENTITY_HEADER: &str = "authorization";

/// The body the `MOCK` integration behind each gated method answers an admitted call with.
const ADMITTED_BODY: &str = r#"{"admitted":true}"#;

/// The status API Gateway refuses an authorized-but-not-admitted call at.
const REFUSED_STATUS: u16 = 403;

/// The member an authorization refusal states its sentence under.
const MESSAGE_MEMBER: &str = "Message";

/// The sentence a call an explicit `Deny` of the returned policy matched is refused with: the
/// returned document carries no `Principal`, so it is evaluated as an identity-based one and the
/// clause names that class.
const EXPLICIT_DENY: &str = "User is not authorized to access this resource with an explicit deny \
                            in an identity-based policy";

/// The sentence a call no statement of the returned policy allows is refused with: the same
/// sentence with nothing after it.
const NOT_AUTHORIZED: &str = "User is not authorized to access this resource";

/// Fragments of the OTHER class's sentence — the request-authorization refusal of a method
/// authorized by `AWS_IAM` or by the api's resource policy, which names the principal, the action
/// and the OTHER documents in force. None of them belongs to an authorizer's refusal, so every
/// refused row asserts their absence. The identity-based class is not among them: the document an
/// authorizer returns IS one, so its explicit deny names that class.
const FOREIGN_FRAGMENTS: &[&str] = &[
    "is not authorized to perform",
    "on resource:",
    "resource-based policy",
    "session policy",
    "permissions boundary",
    "execute-api:Invoke",
];

/// The two kinds of `Authorizer` that ARE a Lambda function, as `Authorizer$type` spells them.
const TOKEN: &str = "TOKEN";
const REQUEST: &str = "REQUEST";

/// The ONE function both authorizers name: it reads the presented value out of whichever event
/// its authorizer type handed it — `authorizationToken` for a `TOKEN` authorizer, the request's
/// own headers for a `REQUEST` one — and chooses what to return from that value alone. Every
/// resource it names is built from the event's own `methodArn`, so no row carries a literal id of
/// this run.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    token = event.get("authorizationToken")
    if token is None:
        for name, value in (event.get("headers") or {}).items():
            if name.lower() == "authorization":
                token = value
    token = token or ""
    arn = event["methodArn"]
    other = arn.rsplit("/", 1)[0] + "/elsewhere"
    invoke = "execute-api:Invoke"
    statements = {
        "allow-the-method": [{"Action": invoke, "Effect": "Allow", "Resource": arn}],
        "allow-another-method": [{"Action": invoke, "Effect": "Allow", "Resource": other}],
        "state-nothing": [],
        "deny-the-method": [{"Action": invoke, "Effect": "Deny", "Resource": arn}],
        "deny-everything": [{"Action": invoke, "Effect": "Deny", "Resource": "*"}],
        "deny-over-allow": [
            {"Action": invoke, "Effect": "Allow", "Resource": arn},
            {"Action": invoke, "Effect": "Deny", "Resource": arn},
        ],
    }[token]
    return {
        "principalId": "principal-" + token,
        "policyDocument": {"Version": "2012-10-17", "Statement": statements},
    }
"#;

/// One row: which gated method the request addresses, the value it presents at the identity
/// source, and what the data plane must answer for the policy the function returns for it.
struct Row {
    case: &'static str,
    /// The authorizer type gating the method this row calls.
    kind: &'static str,
    token: &'static str,
    status: u16,
    /// The `Message` the refusal states, or `None` for a row the integration answers.
    refused: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a TOKEN authorizer denying the method's own ARN",
        kind: TOKEN,
        token: "deny-the-method",
        status: REFUSED_STATUS,
        refused: Some(EXPLICIT_DENY),
    },
    Row {
        case: "a TOKEN authorizer denying every resource",
        kind: TOKEN,
        token: "deny-everything",
        status: REFUSED_STATUS,
        refused: Some(EXPLICIT_DENY),
    },
    Row {
        case: "a TOKEN authorizer denying the method beside allowing it",
        kind: TOKEN,
        token: "deny-over-allow",
        status: REFUSED_STATUS,
        refused: Some(EXPLICIT_DENY),
    },
    Row {
        case: "a TOKEN authorizer allowing another method only",
        kind: TOKEN,
        token: "allow-another-method",
        status: REFUSED_STATUS,
        refused: Some(NOT_AUTHORIZED),
    },
    Row {
        case: "a TOKEN authorizer stating nothing at all",
        kind: TOKEN,
        token: "state-nothing",
        status: REFUSED_STATUS,
        refused: Some(NOT_AUTHORIZED),
    },
    Row {
        case: "a TOKEN authorizer allowing the method",
        kind: TOKEN,
        token: "allow-the-method",
        status: 200,
        refused: None,
    },
    Row {
        case: "a REQUEST authorizer denying the method's own ARN",
        kind: REQUEST,
        token: "deny-the-method",
        status: REFUSED_STATUS,
        refused: Some(EXPLICIT_DENY),
    },
    Row {
        case: "a REQUEST authorizer denying every resource",
        kind: REQUEST,
        token: "deny-everything",
        status: REFUSED_STATUS,
        refused: Some(EXPLICIT_DENY),
    },
    Row {
        case: "a REQUEST authorizer denying the method beside allowing it",
        kind: REQUEST,
        token: "deny-over-allow",
        status: REFUSED_STATUS,
        refused: Some(EXPLICIT_DENY),
    },
    Row {
        case: "a REQUEST authorizer allowing another method only",
        kind: REQUEST,
        token: "allow-another-method",
        status: REFUSED_STATUS,
        refused: Some(NOT_AUTHORIZED),
    },
    Row {
        case: "a REQUEST authorizer stating nothing at all",
        kind: REQUEST,
        token: "state-nothing",
        status: REFUSED_STATUS,
        refused: Some(NOT_AUTHORIZED),
    },
    Row {
        case: "a REQUEST authorizer allowing the method",
        kind: REQUEST,
        token: "allow-the-method",
        status: 200,
        refused: None,
    },
];

/// One answered request: its status and its body verbatim.
struct Answered {
    status: u16,
    body: Bytes,
}

impl Answered {
    /// The body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The sentence an authorization refusal states, empty when the body carries none.
    fn message(&self) -> String {
        serde_json::from_slice::<Value>(&self.body)
            .unwrap_or(Value::Null)
            .get(MESSAGE_MEMBER)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The two services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: the control-plane calls carry a credential
    // scope so the router can name the target service, and the invokes carry no credential at
    // all, as a client of a published invoke URL sends none.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request. The signature itself is never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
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
            ("authorization", &authorization("apigateway")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answered.status, expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    serde_json::from_slice(&answered.body).unwrap_or(Value::Null)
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
            ("authorization", &authorization("lambda")),
        ],
        Bytes::from(payload),
    )
    .await;
    (
        answered.status,
        serde_json::from_slice(&answered.body).unwrap_or(Value::Null),
    )
}

/// One request to the api's own invoke endpoint, carrying the identity source the authorizers
/// declare and no credential, as a client of a custom-authorized method sends none.
async fn invoke_as(router: &MultiServiceRouter, api: &str, kind: &str, token: &str) -> Answered {
    dispatch(
        router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{}", path_of(kind)),
        &[(IDENTITY_HEADER, token)],
        Bytes::new(),
    )
    .await
}

/// The resource path of the method gated by the authorizer of type `kind`.
fn path_of(kind: &str) -> String {
    format!("{}-gated", kind.to_lowercase())
}

/// A .zip deployment package holding `source` as the module the handler names, written in memory
/// the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active`.
async fn wait_until_active(router: &MultiServiceRouter) {
    let looks = WAIT.as_millis() / LOOK.as_millis().max(1);
    let mut last = Value::Null;
    for _ in 0..looks {
        let (_, configuration) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            None,
        )
        .await;
        if configuration.get("State").and_then(Value::as_str) == Some("Active") {
            return;
        }
        last = configuration;
        tokio::time::sleep(LOOK).await;
    }
    panic!("setup CreateFunction: the function never became Active, last read {last}");
}

/// Stand the function and the api up, and deploy the api to [`STAGE`]: one `CUSTOM` method per
/// authorizer type, each behind an authorizer that holds no result, so every row is decided by
/// its own invocation of the function. Answers the api's id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let (status, function) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(AUTHORIZER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {function}"
    );
    let function_arn = member("CreateFunction", &function, "FunctionArn");

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "authorizer-refusal-sentence" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api, "id");
    let resources = apigw(
        router,
        "GetResources",
        "GET",
        &format!("/restapis/{api}/resources"),
        None,
        200,
    )
    .await;
    let root = resources
        .get("item")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .map(|item| member("GetResources", item, "id"))
        .expect("the api's root resource");

    for kind in [TOKEN, REQUEST] {
        let authorizer = apigw(
            router,
            "CreateAuthorizer",
            "POST",
            &format!("/restapis/{api}/authorizers"),
            Some(json!({
                "name": format!("{}-authorizer", kind.to_lowercase()),
                "type": kind,
                "authorizerUri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                     {function_arn}/invocations"
                ),
                "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
                // Nothing is HELD, so each row's own invocation decides it: the rows differ in
                // the policy the function returns, not in what a cache kept.
                "authorizerResultTtlInSeconds": 0,
            })),
            201,
        )
        .await;
        let authorizer = member("CreateAuthorizer", &authorizer, "id");
        // "Grants a principal permission to use a function", scoped to the authorizer whose
        // function is invoked — without it the gateway obtains no decision at all.
        let (status, granted) = lambda(
            router,
            "POST",
            &format!("/2015-03-31/functions/{FUNCTION}/policy"),
            Some(json!({
                "StatementId": format!("apigateway-invoke-{}", kind.to_lowercase()),
                "Action": "lambda:InvokeFunction",
                "Principal": "apigateway.amazonaws.com",
                "SourceArn": format!(
                    "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
                    account = engine::emulator_account_id(),
                ),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "setup AddPermission for {kind}: expected HTTP 201, got {status} with {granted}"
        );

        let resource = apigw(
            router,
            "CreateResource",
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": path_of(kind) })),
            201,
        )
        .await;
        let resource = member("CreateResource", &resource, "id");
        apigw(
            router,
            "PutMethod",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET"),
            Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
            201,
        )
        .await;
        // A `MOCK` integration, so what an ADMITTED call is answered with is the api's own
        // records and nothing else: the decision is the only thing the rows vary.
        apigw(
            router,
            "PutIntegration",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
            Some(json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
            })),
            201,
        )
        .await;
        apigw(
            router,
            "PutMethodResponse",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            router,
            "PutIntegrationResponse",
            "PUT",
            &format!(
                "/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"
            ),
            Some(json!({ "responseTemplates": { "application/json": ADMITTED_BODY } })),
            201,
        )
        .await;
    }

    let deployment = apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "description": "the snapshot the stage serves" })),
        201,
    )
    .await;
    let deployment = member("CreateDeployment", &deployment, "id");
    apigw(
        router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": STAGE, "deploymentId": deployment })),
        201,
    )
    .await;

    wait_until_active(router).await;
    api
}

/// RULE: whichever type of Lambda authorizer took the decision, a call its returned policy does
/// not admit is answered `403` with the gateway's own sentence — closed by the explicit-deny
/// clause exactly when a `Deny` matched — and with no fragment of the request-authorization
/// sentence of the `AWS_IAM` class; a policy that allows the method runs the integration.
#[tokio::test]
async fn an_authorizers_refusal_states_the_gateways_own_sentence() {
    let router = emulator();
    let api = deployed(&router).await;

    for row in ROWS {
        let case = row.case;
        let answered = invoke_as(&router, &api, row.kind, row.token).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        match row.refused {
            Some(expected) => {
                assert_eq!(
                    answered.message(),
                    expected,
                    "case {case:?}: expected the refusal {expected:?}, got {:?}",
                    answered.text()
                );
                let text = answered.text();
                for fragment in FOREIGN_FRAGMENTS {
                    assert!(
                        !text.contains(fragment),
                        "case {case:?}: an authorizer's refusal must carry no {fragment:?} of \
                         the request-authorization class, got {text:?}"
                    );
                }
            }
            None => assert_eq!(
                answered.text(),
                ADMITTED_BODY,
                "case {case:?}: expected the integration's own body {ADMITTED_BODY:?}, got {:?}",
                answered.text()
            ),
        }
    }
}
