// SPDX-License-Identifier: CC0-1.0

//! WHICH PRINCIPAL an `AWS_IAM` FUNCTION URL reports to the function behind it.
//!
//! RULE: a function URL whose `AuthType` is `AWS_IAM` reports, under the event's
//! `requestContext.authorizer.iam`, the principal the CREDENTIAL that signed the request
//! speaks for — the same principal `sts:GetCallerIdentity` answers for that credential: the
//! role session a temporary credential was minted for, the IAM user that owns a long-term
//! access key, or the account's own published principal for the key this emulator publishes.
//! It is never one fixed principal of the account, because a handler that authorizes on
//! `iam.userArn` (and a target reached by a service calling it under a role of its own) can
//! only tell callers apart if the member names the credential that actually arrived.
//!
//! The rows differ along what the rule generalises over: the KIND of credential presented —
//! the account's own published key, an IAM user's own long-term key, and a session of a role,
//! under two different session names — and every expected value is read back out of the
//! record the identity service itself minted, never written out here.
//!
//! The credentials are the REAL ones: the user and the role are made with IAM's own
//! `CreateUser` / `CreateAccessKey` / `CreateRole`, and the sessions with the token service's
//! own `AssumeRole`, all three services mounted on the one engine this Lambda is mounted on.
//! Nothing but the access key id travels with each request.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    control, given_configured_url, grant, send, statement, INVOKE_FUNCTION_URL_ACTION,
};
use crate::function_url_signed_caller::{echo_handler, ACCOUNT, BACKEND_HEADER, BACKEND_MARKER};
// This suite RUNS handlers, so it takes this target's shared invocation stream: see the
// helper's own documentation for why a suite that runs handlers holds it.
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// Where `CreateFunction` and the configuration read are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern. The role it
/// names is provisioned through IAM's own `CreateRole` by [`given_execution_role`], because
/// `CreateFunction` resolves the execution role against this account's IAM before it stores a
/// function.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The path and the name IAM holds [`ROLE`] under, which that ARN writes.
const ROLE_PATH: &str = "/service-role/";
const ROLE_NAME: &str = "lambda-exec";

/// The service principal a function's execution role has to admit for Lambda to assume it.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The runtime the function below is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The access key id neither IAM nor the token service holds a record for, which is the
/// emulator's own published long-term credential.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The IAM API version every `awsQuery` call to IAM carries.
const IAM_API_VERSION: &str = "2010-05-08";

/// The token service's API version, carried the same way.
const STS_API_VERSION: &str = "2011-06-15";

/// How long this suite waits for the provisioning window another component owes the function
/// before giving up. Generous: what is waited for is a CONDITION, looked at again until it
/// holds ([`poll_until_active`]), so a slow host makes this suite slower and never flakier.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look at that condition waits before the next.
const POLL: Duration = Duration::from_millis(50);

/// One row: the KIND of credential the request presents, and the principal the endpoint has to
/// report for it.
struct Presented {
    case: &'static str,
    /// The access key id the request's credential scope names.
    access_key_id: String,
    /// The principal that credential speaks for, as the service that minted it recorded it.
    user_arn: String,
    /// That principal's own identifier, likewise as it was recorded.
    user_id: String,
}

/// RULE: an `AWS_IAM` function URL reports to the function the principal the credential that
/// reached it speaks for, whichever kind of credential that is.
#[tokio::test]
async fn an_aws_iam_function_url_reports_the_principal_its_caller_presented() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_identity_services(&engine);
    let function = "url-reported-caller";
    given_running_function(&router, function).await;
    let endpoint = given_configured_url(&router, function, None, "AWS_IAM", &Value::Null).await;
    // Every principal of this account may reach the endpoint, so what each row shows is the
    // identity the endpoint REPORTED rather than an authorization decision about it.
    grant(
        &router,
        function,
        None,
        &statement(
            "url-any-principal",
            INVOKE_FUNCTION_URL_ACTION,
            "*",
            "AWS_IAM",
        ),
    )
    .await;

    let user = given_user(&router, "url-caller").await;
    let role = given_role(&router, "url-caller-role").await;
    let rows = vec![
        Presented {
            case: "the account's own published credential",
            access_key_id: ACCOUNT_KEY.to_string(),
            user_arn: ::service_common::caller_principal::ambient_user_arn(),
            user_id: ::service_common::caller_principal::ambient_user_id(),
        },
        user,
        given_session(&router, "a session of a role of this account", &role, "probe").await,
        given_session(
            &router,
            "another session of the same role",
            &role,
            "second.probe",
        )
        .await,
    ];

    for row in &rows {
        let case = row.case;
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential={}/20260101/{REGION}/lambda/aws4_request, \
             SignedHeaders=host, Signature=not-verified",
            row.access_key_id
        );
        let answer = send(
            &router,
            "GET",
            &endpoint.host,
            "/report",
            &[],
            &[("authorization", credential.as_str())],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the request must be served by the function, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.header(BACKEND_HEADER).as_deref(),
            Some(BACKEND_MARKER),
            "case {case:?}: expected the function's own answer, got {}",
            answer.summary()
        );
        let iam = answer
            .json()
            .get("authorizer")
            .and_then(|authorizer| authorizer.get("iam").cloned())
            .unwrap_or(Value::Null);
        // (the member the authorizer reports, the value this row's credential speaks for)
        let reported: [(&str, &str); 4] = [
            ("userArn", row.user_arn.as_str()),
            ("userId", row.user_id.as_str()),
            ("callerId", row.user_id.as_str()),
            ("accessKey", row.access_key_id.as_str()),
        ];
        for (member, expected) in reported {
            assert_eq!(
                iam.get(member).and_then(Value::as_str),
                Some(expected),
                "case {case:?}: expected {member} to be {expected:?}, got {iam}"
            );
        }
        assert_eq!(
            iam.get("accountId").and_then(Value::as_str),
            Some(ACCOUNT),
            "case {case:?}: expected the principal's own account, got {iam}"
        );
    }
}

/// Lambda, IAM and the token service on ONE engine, reached the way the production router
/// reaches them. Request authentication is off, so the `Authorization` header carries only the
/// credential scope — which is where a service reads the caller's access key id from.
fn router_with_identity_services(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// Create the function every row reaches, running the echoing handler every function-URL suite
/// of this target runs, and wait until Lambda reports it invocable.
async fn given_running_function(router: &MultiServiceRouter, name: &str) {
    given_execution_role(router).await;
    let created = control(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 20,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&echo_handler())),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction {name:?} must succeed, got {}",
        created.summary()
    );
    poll_until_active(router, name).await;
}

/// Look at `name`'s configuration until it reports the `Active` state the provisioning window
/// owes it, or fail once [`ACTIVE_DEADLINE`] has passed.
///
/// Waits for the CONDITION rather than for a span, so a loaded or a fast host only changes how
/// often it looks.
async fn poll_until_active(router: &MultiServiceRouter, name: &str) {
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let read = control(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        if read.json().get("State").and_then(Value::as_str) == Some("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: {name:?} never became invocable within {ACTIVE_DEADLINE:?}, it reports {}",
            read.summary()
        );
        tokio::time::sleep(POLL).await;
    }
}

/// One `awsQuery` call, which is how IAM and the token service are called, signed with the
/// account's own key.
async fn query(router: &MultiServiceRouter, signing_name: &str, action: &str, body: String) -> String {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let credential = format!(
        "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    );
    let answered = send(
        router,
        "POST",
        &host,
        "/",
        body.as_bytes(),
        &[
            ("authorization", credential.as_str()),
            ("content-type", "application/x-www-form-urlencoded"),
        ],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup {action:?}: the call must succeed, got {}",
        answered.summary()
    );
    answered.text()
}

/// An IAM user holding its own long-term access key, as the row that presents one.
async fn given_user(router: &MultiServiceRouter, user_name: &str) -> Presented {
    let created = query(
        router,
        "iam",
        "CreateUser",
        format!("Action=CreateUser&Version={IAM_API_VERSION}&UserName={user_name}"),
    )
    .await;
    let minted = query(
        router,
        "iam",
        "CreateAccessKey",
        format!("Action=CreateAccessKey&Version={IAM_API_VERSION}&UserName={user_name}"),
    )
    .await;
    Presented {
        case: "an IAM user's own long-term access key",
        access_key_id: element(&minted, "AccessKeyId"),
        user_arn: element(&created, "Arn"),
        user_id: element(&created, "UserId"),
    }
}

/// The EXECUTION role [`ROLE`] names, provisioned through IAM's own `CreateRole` under the
/// path and the name that ARN writes, with a trust policy that lets this service assume it:
/// `CreateFunction` resolves the execution role against this account's IAM records before it
/// stores anything, so a function this suite creates needs the role to be there.
async fn given_execution_role(router: &MultiServiceRouter) {
    let created = query(
        router,
        "iam",
        "CreateRole",
        format!(
            "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={ROLE_NAME}\
             &Path={ROLE_PATH}&AssumeRolePolicyDocument={}",
            lambda_trust_policy()
        ),
    )
    .await;
    let arn = element(&created, "Arn");
    assert_eq!(
        arn, ROLE,
        "setup: IAM must hold the execution role at {ROLE}, got {arn:?} from {created}"
    );
}

/// A role trust policy admitting this service to assume the role, written without the
/// characters that are significant in an `application/x-www-form-urlencoded` body (`&`, `=`,
/// `+`, `%`, space), so it needs no encoding.
fn lambda_trust_policy() -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{LAMBDA_PRINCIPAL}\"}},\
         \"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// An IAM role the account's own principals may assume, answering its ARN.
async fn given_role(router: &MultiServiceRouter, role_name: &str) -> String {
    let created = query(
        router,
        "iam",
        "CreateRole",
        format!(
            "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={role_name}\
             &AssumeRolePolicyDocument={}",
            account_trust_policy()
        ),
    )
    .await;
    element(&created, "Arn")
}

/// `sts:AssumeRole` of `role_arn` under the session name `session_name`, as the row that
/// presents the session it minted: the principal is the one the ANSWER names, which is what
/// the token service recorded for that credential.
async fn given_session(
    router: &MultiServiceRouter,
    case: &'static str,
    role_arn: &str,
    session_name: &str,
) -> Presented {
    let assumed = query(
        router,
        "sts",
        "AssumeRole",
        format!(
            "Action=AssumeRole&Version={STS_API_VERSION}&RoleArn={role_arn}\
             &RoleSessionName={session_name}"
        ),
    )
    .await;
    // Each value is read INSIDE the structure the answer carries it in, so two structures that
    // both carry an `Arn` cannot be confused.
    let credentials = element(&assumed, "Credentials");
    let session_user = element(&assumed, "AssumedRoleUser");
    Presented {
        case,
        access_key_id: element(&credentials, "AccessKeyId"),
        user_arn: element(&session_user, "Arn"),
        user_id: element(&session_user, "AssumedRoleId"),
    }
}

/// A role trust policy admitting the account's own principals to assume the role, which is
/// what the `sts:AssumeRole` above needs.
///
/// Written without the characters that are significant in an
/// `application/x-www-form-urlencoded` body (`&`, `=`, `+`, `%`, space), so it needs no
/// encoding.
fn account_trust_policy() -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":\"arn:aws:iam::{ACCOUNT}:root\"}},\
         \"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// The CONTENTS of the first `<tag>` element of an XML answer, which every value this suite
/// reads back out of a setup call is carried in.
///
/// An element of an `awsQuery` answer may carry attributes (the namespace the token service
/// states on a nested structure), so the opening tag is matched up to its own `>` rather than
/// as bare text.
fn element(body: &str, tag: &str) -> String {
    let opened = body
        .find(&format!("<{tag}>"))
        .or_else(|| body.find(&format!("<{tag} ")))
        .and_then(|at| body[at..].find('>').map(|end| at + end + 1));
    let text = opened.and_then(|start| {
        body[start..]
            .find(&format!("</{tag}>"))
            .map(|end| body[start..start + end].to_string())
    });
    text.unwrap_or_else(|| panic!("setup: the answer must carry a {tag} element, got {body}"))
}
