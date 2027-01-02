// SPDX-License-Identifier: CC0-1.0

//! WHO a gateway's policy engine lets call a tool: the IAM identity a statement's PRINCIPAL
//! position names, matched against the identity the `tools/call` was signed by.
//!
//! > **RULE: a policy statement whose principal position names an IAM identity by ARN decides
//! > only the calls THAT identity makes, and the identity a call signed by an assumed-role
//! > session presents is the ROLE it was assumed from — so a statement naming that role covers
//! > every session of it whatever session name it was opened under, while one naming a single
//! > SESSION names an identity no call presents and covers none. A `tools/call` no `permit`
//! > applies to is denied by default: nothing runs, and the caller is answered the JSON-RPC
//! > error `-32002` carrying the default-deny reason.**
//!
//! Four services have to agree for the rule to hold: IAM holds the roles, the token service
//! mints the sessions the calls are signed with, this control plane publishes the endpoint and
//! takes the decision, and Lambda owns the function a permitted call goes on to invoke. All
//! four are in this crate's own test closure — IAM and the token service are its dependencies
//! (the authorization decision reads their records) and Lambda is mounted beside it by the
//! gateway-interceptor suite — so the four are mounted here on one shared engine exactly as
//! `core/router/src/lib.rs` mounts them. Everything is driven the way a client reaches it —
//! `iam:CreateRole`, `sts:AssumeRole`, then the signed JSON-RPC call at the published
//! `gatewayUrl` — so the principal the decision is taken for is the one the credential was
//! minted for.
//!
//! The rows span what the rule generalises over: a statement naming a session, one naming the
//! role as IAM holds it and one naming it in the namespace its sessions are named in; and, for
//! each, the session the statement was written around, another session of the SAME role, and a
//! session of ANOTHER role — so an identity a statement covers is told from one it does not, in
//! both directions.
//!
//! The function the targets are backed by holds no readable deployment package, so a
//! PERMITTED call is answered with the tool error a failed invocation carries: what each row
//! asserts is whether the call reached the invocation at all, which is exactly what the
//! decision decides.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// An access key id neither the token service nor IAM holds a record for: the position the
/// account's own published credential is in, which every setup call is signed with.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The awsQuery API versions the identity services are called at.
const IAM_VERSION: &str = "2010-05-08";
const STS_VERSION: &str = "2011-06-15";

/// A role ARN inside `RoleArn`'s pattern, which the gateway and the function are created
/// with — not one of the roles whose sessions call below.
const SERVICE_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/gateway-exec";

/// A deployment package as `Code.ZipFile` carries it: base64 in a `restJson1` JSON body.
const ZIP_FILE: &str = "UEsDBAoAAAAAAAAAAAA=";

/// The one target each gateway of this suite serves, the tool it declares, and the separator
/// a gateway qualifies its tools with.
const TARGET: &str = "notes";
const TOOL: &str = "postNote";
const SEPARATOR: &str = "___";

/// The JSON-RPC error code a call the gateway's policies denied is answered under.
const TOOL_EXECUTION_DENIED: i64 = -32002;

/// The reason a call no policy applies to is denied for.
const NO_POLICY_APPLIES: &str = "No policy applies to the request (denied by default).";

/// How long a wait for a clock-owed transition looks again before giving up, and how long it
/// waits between two looks. Generous: a wait is for the CONDITION, so it finishes as soon as
/// the transition is due.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The four services the rule needs, over one engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification belongs to the emulator's front door, not to this suite: what is
    // under test is the AUTHORIZATION of a credential, not its signature.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(EmulatedService::new(engine));
    router
}

/// Percent-encode one `application/x-www-form-urlencoded` component, through the crate's own
/// `percent-encoding` dependency.
fn form_encode(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The text of the first `<name>` element of an awsQuery XML answer.
fn element(xml: &str, name: &str) -> String {
    let opened = format!("<{name}>");
    let closed = format!("</{name}>");
    xml.split_once(&opened)
        .and_then(|(_, rest)| rest.split_once(&closed))
        .map(|(inner, _)| inner.to_string())
        .unwrap_or_default()
}

/// A SigV4 `Authorization` whose credential names `access_key_id` and whose scope names
/// `signing_name` and [`REGION`] — which is what routes the request and what identity the
/// decision is taken for.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Where ONE request is addressed and what it carries.
struct Call<'c> {
    /// The host the request is addressed to: a service endpoint, or the host a gateway
    /// publishes its own endpoint on.
    host: &'c str,
    /// The service the credential scope names, which is what routes the request.
    signing_name: &'c str,
    /// The credential the request is signed with, which is the identity the decision is taken
    /// for.
    access_key_id: &'c str,
    method: &'c str,
    path: &'c str,
    content_type: &'c str,
    body: Vec<u8>,
}

/// Dispatch one request as it arrives on the wire, and answer `(status, body text)`.
async fn dispatch(router: &MultiServiceRouter, call: Call<'_>) -> (u16, String) {
    let response = router
        .dispatch(
            http::Request::builder()
                .method(call.method)
                .uri(format!("https://{}{}", call.host, call.path))
                .header("host", call.host)
                .header(
                    "authorization",
                    authorization(call.access_key_id, call.signing_name),
                )
                .header("content-type", call.content_type)
                .body(bytes::Bytes::from(call.body))
                .expect("the test request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body().as_ref()).to_string(),
    )
}

/// One awsQuery call the account's own credential must be served, answered with its XML.
async fn served_query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let mut form = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        form.push('&');
        form.push_str(&form_encode(name));
        form.push('=');
        form.push_str(&form_encode(value));
    }
    let (status, text) = dispatch(
        router,
        Call {
            host: &format!("{signing_name}.{REGION}.amazonaws.com"),
            signing_name,
            access_key_id: ACCOUNT_KEY_ID,
            method: "POST",
            path: "/",
            content_type: "application/x-www-form-urlencoded",
            body: form.into_bytes(),
        },
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: {signing_name} {action} must answer 200, got {status} with {text}"
    );
    text
}

/// One `restJson1` call the account's own credential makes, answered with its document.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (u16, Value) {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    let (status, text) = dispatch(
        router,
        Call {
            host: &format!("{signing_name}.{REGION}.amazonaws.com"),
            signing_name,
            access_key_id: ACCOUNT_KEY_ID,
            method,
            path,
            content_type: "application/json",
            body: payload,
        },
    )
    .await;
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The string member `member` of `body`, or the empty string where it carries none.
fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The trust policy of a role the account's own credential assumes.
fn account_trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {
                "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()),
            },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Hold one role named `role_name` through IAM's own `CreateRole`, and answer its ARN.
async fn given_role(router: &MultiServiceRouter, role_name: &str) -> String {
    let created = served_query(
        router,
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", &account_trust_policy()),
        ],
    )
    .await;
    element(&created, "Arn")
}

/// Mint a session of `role_arn` through the token service's own `AssumeRole`, and answer the
/// access key id it was minted under beside the principal ARN it speaks for.
async fn assumed_session(
    router: &MultiServiceRouter,
    role_arn: &str,
    session_name: &str,
) -> (String, String) {
    let assumed = served_query(
        router,
        "sts",
        STS_VERSION,
        "AssumeRole",
        &[("RoleArn", role_arn), ("RoleSessionName", session_name)],
    )
    .await;
    (element(&assumed, "AccessKeyId"), element(&assumed, "Arn"))
}

/// Look again until `ready` holds of what the read at `uri` answers, or the deadline passes.
async fn settled<F>(router: &MultiServiceRouter, what: &str, uri: &str, ready: F)
where
    F: Fn(&Value) -> bool,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "bedrock-agentcore", "GET", uri, Value::Null).await;
        if status == 200 && ready(&body) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: {what} must settle, last read {status} with {body}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Hold the EXECUTION role [`SERVICE_ROLE_ARN`] names through IAM's own `CreateRole`, under
/// the path and the name that ARN writes and with a trust policy that lets Lambda assume it:
/// `CreateFunction` resolves the execution role against this account's IAM records before it
/// stores a function, so the role has to be there first.
async fn given_execution_role(router: &MultiServiceRouter) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = served_query(
        router,
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[
            ("RoleName", "gateway-exec"),
            ("Path", "/service-role/"),
            ("AssumeRolePolicyDocument", &document),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    assert_eq!(
        arn, SERVICE_ROLE_ARN,
        "setup: IAM must hold the execution role at {SERVICE_ROLE_ARN}, got {arn:?}"
    );
}

/// Create the function every target here is backed by, and answer its ARN.
async fn create_function(router: &MultiServiceRouter, name: &str) -> String {
    given_execution_role(router).await;
    let (status, created) = call(
        router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": name,
            "Role": SERVICE_ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": ZIP_FILE},
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: Lambda CreateFunction({name:?}) must answer 201, got {status} with {created}"
    );
    text(&created, "FunctionArn")
}

/// Create a policy engine and answer `(policyEngineId, policyEngineArn)` once it is `ACTIVE`.
async fn create_policy_engine(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/policy-engines",
        json!({"name": name}),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicyEngine({name:?}) must be accepted, got {status} with {created}"
    );
    let engine_id = text(&created, "policyEngineId");
    settled(
        router,
        "the policy engine",
        &format!("/policy-engines/{engine_id}"),
        |read| text(read, "status") == "ACTIVE",
    )
    .await;
    (engine_id, text(&created, "policyEngineArn"))
}

/// Create one policy carrying `statement` and answer its `policyId`.
async fn create_policy(
    router: &MultiServiceRouter,
    engine_id: &str,
    name: &str,
    statement: &str,
) -> String {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        json!({
            "name": name,
            "definition": {"policy": {"statement": statement}},
            "enforcementMode": "ACTIVE",
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicy({name:?}) must be accepted, got {status} with {created}"
    );
    text(&created, "policyId")
}

/// Create a gateway whose policy engine is `engine_arn` in `ENFORCE` mode, and answer
/// `(gatewayId, gatewayArn, gatewayUrl)`.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    engine_arn: &str,
) -> (String, String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/gateways/",
        json!({
            "name": name,
            "roleArn": SERVICE_ROLE_ARN,
            "protocolType": "MCP",
            "authorizerType": "AWS_IAM",
            "policyEngineConfiguration": {"arn": engine_arn, "mode": "ENFORCE"},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGateway({name:?}) must be accepted, got {status} with {created}"
    );
    (
        text(&created, "gatewayId"),
        text(&created, "gatewayArn"),
        text(&created, "gatewayUrl"),
    )
}

/// Create the one Lambda target declaring [`TOOL`] on `gateway_id`, and answer its id.
async fn create_target(router: &MultiServiceRouter, gateway_id: &str, lambda_arn: &str) -> String {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": TARGET,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "targetConfiguration": {"mcp": {"lambda": {
                "lambdaArn": lambda_arn,
                "toolSchema": {"inlinePayload": [{
                    "name": TOOL,
                    "description": "answer what it was handed",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                    },
                }]},
            }}},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGatewayTarget({TARGET:?}) must be accepted, got {status} with {created}"
    );
    text(&created, "targetId")
}

/// One JSON-RPC `tools/call` at the published `gatewayUrl`, signed by the credential
/// `access_key_id` was minted under.
async fn tools_call(router: &MultiServiceRouter, url: &str, access_key_id: &str) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let message = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": format!("{TARGET}{SEPARATOR}{TOOL}"),
            "arguments": {"text": "the quarterly inventory count finished"},
        },
    });
    let (status, body) = dispatch(
        router,
        Call {
            host,
            signing_name: "bedrock-agentcore",
            access_key_id,
            method: "POST",
            path,
            content_type: "application/json",
            body: message.to_string().into_bytes(),
        },
    )
    .await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// A statement permitting `named` to call this suite's tool on the gateway `gateway_arn`.
fn permit(named: &str, gateway_arn: &str) -> String {
    format!(
        "permit (principal == AgentCore::IamEntity::\"{named}\", action == \
         AgentCore::Action::\"{TARGET}{SEPARATOR}{TOOL}\", resource == \
         AgentCore::Gateway::\"{gateway_arn}\");"
    )
}

/// The message a denied call is answered with, around the reason the decision was taken for.
fn denied(reason: &str) -> String {
    format!("Tool Execution Denied: Tool call not allowed due to policy enforcement [{reason}]")
}

/// Which gateway of the suite a row calls, which tells which statement decides it.
#[derive(Clone, Copy, Debug)]
enum Scoped {
    /// The gateway whose policy names one assumed-role SESSION.
    Session,
    /// The gateway whose policy names the role as IAM holds it.
    Role,
    /// The gateway whose policy names that same role in the namespace its sessions are named
    /// in: the assumed-role ARN every session ARN of it extends.
    AssumedRole,
}

#[tokio::test(flavor = "current_thread")]
async fn a_gateway_policy_decides_every_tool_call_by_the_principal_it_names() {
    let router = emulator();
    let lambda_arn = create_function(&router, "gatewayprincipalprobe").await;
    let named_role = given_role(&router, "gateway-principal-named").await;
    let other_role = given_role(&router, "gateway-principal-other").await;
    // Three callers: the session the session-scoped policy names, another session of the same
    // role, and a session of a role no policy names.
    let (named_session_key, named_session_arn) =
        assumed_session(&router, &named_role, "first-session").await;
    let (sibling_session_key, _) = assumed_session(&router, &named_role, "second-session").await;
    let (other_role_key, _) = assumed_session(&router, &other_role, "first-session").await;
    // The role in the namespace its sessions are named in: a session ARN is that ARN followed
    // by the session's own name, so it is read off the session the token service minted rather
    // than written out here.
    let named_assumed_role = named_session_arn
        .rsplit_once('/')
        .map(|(role, _session)| role.to_string())
        .expect("an assumed-role session ARN names the role it was assumed from");

    let (engine_id, engine_arn) = create_policy_engine(&router, "PrincipalProbe").await;
    let (session_gateway, session_gateway_arn, session_url) =
        create_gateway(&router, "principalsessiongw", &engine_arn).await;
    let (role_gateway, role_gateway_arn, role_url) =
        create_gateway(&router, "principalrolegw", &engine_arn).await;
    let (assumed_gateway, assumed_gateway_arn, assumed_url) =
        create_gateway(&router, "principalassumedgw", &engine_arn).await;
    let policies = [
        (
            "AllowSession",
            create_policy(
                &router,
                &engine_id,
                "AllowSession",
                &permit(&named_session_arn, &session_gateway_arn),
            )
            .await,
        ),
        (
            "AllowRole",
            create_policy(
                &router,
                &engine_id,
                "AllowRole",
                &permit(&named_role, &role_gateway_arn),
            )
            .await,
        ),
        (
            "AllowAssumedRole",
            create_policy(
                &router,
                &engine_id,
                "AllowAssumedRole",
                &permit(&named_assumed_role, &assumed_gateway_arn),
            )
            .await,
        ),
    ];
    for gateway in [&session_gateway, &role_gateway, &assumed_gateway] {
        settled(
            &router,
            &format!("the gateway {gateway:?}"),
            &format!("/gateways/{gateway}/"),
            |read| text(read, "status") == "READY",
        )
        .await;
    }
    let targets = [
        (
            session_gateway.clone(),
            create_target(&router, &session_gateway, &lambda_arn).await,
        ),
        (
            role_gateway.clone(),
            create_target(&router, &role_gateway, &lambda_arn).await,
        ),
        (
            assumed_gateway.clone(),
            create_target(&router, &assumed_gateway, &lambda_arn).await,
        ),
    ];
    for (gateway, target) in &targets {
        settled(
            &router,
            &format!("the target of {gateway:?}"),
            &format!("/gateways/{gateway}/targets/{target}/"),
            |read| text(read, "status") == "READY",
        )
        .await;
    }
    for (name, policy) in &policies {
        settled(
            &router,
            &format!("the policy {name:?}"),
            &format!("/policy-engines/{engine_id}/policies/{policy}"),
            |read| text(read, "status") == "ACTIVE",
        )
        .await;
    }

    // (case, which statement decides the call, the credential it is signed with, whether the
    // call reaches the tool)
    let rows: [(&str, Scoped, &str, bool); 9] = [
        (
            "the very session a session-naming statement names",
            Scoped::Session,
            &named_session_key,
            false,
        ),
        (
            "another session of that session's role",
            Scoped::Session,
            &sibling_session_key,
            false,
        ),
        (
            "a session of another role, where the statement names a session",
            Scoped::Session,
            &other_role_key,
            false,
        ),
        (
            "a session of the role the statement names",
            Scoped::Role,
            &named_session_key,
            true,
        ),
        (
            "another session of that same role",
            Scoped::Role,
            &sibling_session_key,
            true,
        ),
        (
            "a session of a role the statement does not name",
            Scoped::Role,
            &other_role_key,
            false,
        ),
        (
            "a session of the role the statement names as an assumed role",
            Scoped::AssumedRole,
            &named_session_key,
            true,
        ),
        (
            "another session of that same assumed role",
            Scoped::AssumedRole,
            &sibling_session_key,
            true,
        ),
        (
            "a session of an assumed role the statement does not name",
            Scoped::AssumedRole,
            &other_role_key,
            false,
        ),
    ];

    for (case, scoped, access_key_id, reaches_the_tool) in rows {
        let url = match scoped {
            Scoped::Session => &session_url,
            Scoped::Role => &role_url,
            Scoped::AssumedRole => &assumed_url,
        };
        let (status, answer) = tools_call(&router, url, access_key_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the JSON-RPC exchange is served, got {status} with {answer}"
        );
        if reaches_the_tool {
            // The function holds no readable deployment package, so a call that REACHED the
            // invocation is answered as the tool error that failure carries — a result, never
            // the policy refusal.
            assert_eq!(
                (answer["error"].clone(), answer["result"]["isError"].clone()),
                (Value::Null, json!(true)),
                "case {case:?}: the call must reach the tool, got {answer}"
            );
        } else {
            assert_eq!(
                (
                    answer["result"].clone(),
                    answer["error"]["code"].clone(),
                    answer["error"]["message"].clone(),
                ),
                (
                    Value::Null,
                    json!(TOOL_EXECUTION_DENIED),
                    json!(denied(NO_POLICY_APPLIES)),
                ),
                "case {case:?}: the call must be denied by default and run nothing, got {answer}"
            );
        }
    }
}
