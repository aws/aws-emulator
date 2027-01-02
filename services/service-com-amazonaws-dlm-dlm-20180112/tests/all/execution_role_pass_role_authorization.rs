// SPDX-License-Identifier: CC0-1.0

//! WHETHER the caller may hand this service the `ExecutionRoleArn` its request names,
//! end to end over HTTP through the real router with IAM and the token service mounted
//! beside Amazon Data Lifecycle Manager on one engine — so the documents a decision
//! reads are the ones `iam:PutRolePolicy` wrote, the principal a refusal blames is the
//! session ARN `sts:AssumeRole` reported, and the outcome is asserted where a client
//! sees it: in the refusal, and in what a read of the policy reports back.
//!
//! The rule under test:
//!
//! > A request naming an `ExecutionRoleArn` asks this service to act AS that role, which
//! > is the IAM action `iam:PassRole` performed on the ROLE and kept separate from the
//! > permission to make the call itself. So such a request is served only where the
//! > identity-based documents in force on the principal that SIGNED allow that action on
//! > that role, and is otherwise refused `AccessDeniedException` (HTTP 403) carrying
//! > IAM's own sentence — with NOTHING of the request applied: no policy is created, and
//! > a policy being updated keeps the execution role it already held.
//!
//! The rows span the class rather than the one recorded case. They differ along what the
//! documents in force say about the hand-over — nothing about it at all, an allow over
//! every resource, over exactly the role handed over, over this account's roles by a
//! wildcard, over another role only, an allow of every action of IAM's namespace, an
//! allow beside an explicit deny of that role, and an allow scoped by the condition key
//! AWS publishes for the action (`iam:PassedToService`) naming this service and naming
//! another — crossed with both operations that take an `ExecutionRoleArn`
//! (`CreateLifecyclePolicy`, `UpdateLifecyclePolicy`, from
//! `smithy_query(query="digest")`). Every document also allows every action of this
//! service, so the only permission a refused row can be missing is the hand-over.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "eu-west-1";

/// The error code an AWS authorization failure carries, and the status that goes with
/// it.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The IAM action a caller performs by handing a role to a service, taken from the gate
/// that asks about it so a rename there fails here rather than silently testing another
/// action.
const PASS_ROLE_ACTION: &str = service_com_amazonaws_dlm_dlm_20180112::state::PASS_ROLE_ACTION;

/// The service principal this service assumes an execution role as — the value of
/// `iam:PassedToService` for a role handed to it — taken from the same gate.
const SERVICE_PRINCIPAL: &str = service_com_amazonaws_dlm_dlm_20180112::state::SERVICE_PRINCIPAL;

/// The condition key AWS publishes for the hand-over: the service the role goes to.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// Another service's principal, which is not the one a role handed to this service goes
/// to.
const OTHER_SERVICE_PRINCIPAL: &str = "ec2.amazonaws.com";

/// An access key id the account holds no record of, so it resolves to the account's own
/// published credential: what every setup leg below is made with.
const ACCOUNT_KEY: &str = "AKIDTESTTESTTEST";

/// The account every ARN below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The ARN this account holds the IAM role `name` under — the resource `iam:PassRole` is
/// performed on.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account())
}

/// One emulator: Amazon Data Lifecycle Manager with IAM and the token service beside it
/// on ONE engine, exactly as the assembled emulator mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// What the emulator answered a dlm call with: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The error message, however the envelope spells the member.
    fn message(&self) -> &str {
        self.body["Message"]
            .as_str()
            .or_else(|| self.body["message"].as_str())
            .unwrap_or_default()
    }

    /// The `PolicyId` `CreateLifecyclePolicy` returned.
    fn policy_id(&self) -> String {
        self.body["PolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// One dlm call presenting `access_key_id`, which is what selects the principal the
/// request speaks for.
async fn dlm(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/dlm/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!("{method} {uri} answered a body that is not JSON ({error}): {bytes:?}")
        })
    };
    Answer { status, body }
}

/// Percent-encode one `application/x-www-form-urlencoded` value.
fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// One `awsQuery` setup call, signed as the ACCOUNT, which has to succeed: the legs that
/// write IAM's records and mint the session.
async fn query(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: setup {action} must answer 200, got {status} with {text}"
    );
    text
}

/// The text of the first `<tag>` of an XML body.
fn xml_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

/// A credential a role session presents, and the ARN a refusal blames it by.
struct Session {
    access_key_id: String,
    arn: String,
}

/// An identity-based document holding `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// The statement every document below carries beside the row's own: every action of this
/// service on every resource, so the only permission a row can be missing is the
/// hand-over.
fn dlm_editor() -> Value {
    json!({ "Effect": "Allow", "Action": "dlm:*", "Resource": "*" })
}

/// One statement: `effect` of `action` over `resource`, scoped by `condition` where the
/// row states one.
fn statement(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": effect,
        "Action": action,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A clause over [`PASSED_TO_SERVICE_KEY`] naming `service`.
fn passed_to(service: &str) -> Value {
    json!({ "StringEquals": { PASSED_TO_SERVICE_KEY: service } })
}

/// Create the IAM role `role_name` carrying `statements` as its one inline document,
/// assume it through the token service, and answer the credential that session presents.
///
/// Both halves are the owning services' own records: the role and its document are
/// written through IAM's operations, and the credential is one `AssumeRole` minted — so
/// the ARN a refusal blames is the one the token service reported for it.
async fn assumed_session(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    statements: Vec<Value>,
) -> Session {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
        router,
        case,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    put_role_policy(router, case, role_name, statements).await;
    let assumed = query(
        router,
        case,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(role_name)),
            ("RoleSessionName", "pass-role-session".to_string()),
        ],
    )
    .await;
    let member = |name: &str| {
        xml_text(&assumed, name)
            .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answers no {name}: {assumed}"))
    };
    Session {
        access_key_id: member("AccessKeyId"),
        arn: member("Arn"),
    }
}

/// Make `statements` the caller role's whole inline document from now on.
async fn put_role_policy(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    statements: Vec<Value>,
) {
    query(
        router,
        case,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "write-lifecycle-policies".to_string()),
            ("PolicyDocument", document(statements)),
        ],
    )
    .await;
}

/// Which of IAM's rules withheld the hand-over, as the clause its refusal closes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// No readable identity-based document allows the action — IAM's default deny.
    NoGrant,
    /// A readable identity-based document denies it outright.
    ExplicitDeny,
}

impl Reason {
    /// The clause the refusal closes with.
    fn clause(self) -> String {
        match self {
            Self::NoGrant => {
                format!("because no identity-based policy allows the {PASS_ROLE_ACTION} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// One row: what the caller's documents say about the hand-over, and what that makes of
/// it.
struct Row {
    case: &'static str,
    /// The statements the row adds beside [`dlm_editor`].
    pass_role: Vec<Value>,
    /// `None` when the documents permit the hand-over, else why they do not.
    refusal: Option<Reason>,
}

/// The role every row hands this service, and a second role named only as another
/// statement's `Resource` — no call below hands that one over.
const HANDED_ROLE: &str = "dlm-execution-role";
const OTHER_ROLE: &str = "some-other-role";

/// Every document class the rule spans, with the answer the hand-over is owed.
fn rows() -> Vec<Row> {
    let handed = role_arn(HANDED_ROLE);
    let every_role_of_this_account = format!("arn:aws:iam::{}:role/*", account());
    vec![
        Row {
            case: "a caller holding no iam:PassRole at all",
            pass_role: Vec::new(),
            refusal: Some(Reason::NoGrant),
        },
        Row {
            case: "a caller allowed iam:PassRole on every resource",
            pass_role: vec![statement("Allow", PASS_ROLE_ACTION, "*", None)],
            refusal: None,
        },
        Row {
            case: "a caller allowed iam:PassRole on exactly the role it hands over",
            pass_role: vec![statement("Allow", PASS_ROLE_ACTION, &handed, None)],
            refusal: None,
        },
        Row {
            case: "a caller allowed iam:PassRole on this account's roles by a wildcard",
            pass_role: vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                &every_role_of_this_account,
                None,
            )],
            refusal: None,
        },
        Row {
            case: "a caller allowed every action of IAM's namespace",
            pass_role: vec![statement("Allow", "iam:*", "*", None)],
            refusal: None,
        },
        Row {
            case: "a caller allowed iam:PassRole on another role only",
            pass_role: vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                &role_arn(OTHER_ROLE),
                None,
            )],
            refusal: Some(Reason::NoGrant),
        },
        Row {
            case: "a caller allowed iam:PassRole everywhere and denied it on that role",
            pass_role: vec![
                statement("Allow", PASS_ROLE_ACTION, "*", None),
                statement("Deny", PASS_ROLE_ACTION, &handed, None),
            ],
            refusal: Some(Reason::ExplicitDeny),
        },
        Row {
            case: "a caller allowed iam:PassRole only for roles passed to this service",
            pass_role: vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                "*",
                Some(passed_to(SERVICE_PRINCIPAL)),
            )],
            refusal: None,
        },
        Row {
            case: "a caller allowed iam:PassRole only for roles passed to another service",
            pass_role: vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                "*",
                Some(passed_to(OTHER_SERVICE_PRINCIPAL)),
            )],
            refusal: Some(Reason::NoGrant),
        },
    ]
}

impl Row {
    /// The document this row's caller holds: this service's own actions, plus whatever
    /// the row says about the hand-over.
    fn statements(&self) -> Vec<Value> {
        let mut statements = vec![dlm_editor()];
        statements.extend(self.pass_role.iter().cloned());
        statements
    }
}

/// A `CreateLifecyclePolicy` body naming `role`, otherwise a custom EBS snapshot policy
/// this service accepts.
fn create_request(role: &str, description: &str) -> Value {
    json!({
        "ExecutionRoleArn": role,
        "Description": description,
        "State": "ENABLED",
        "PolicyDetails": {
            "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
            "ResourceTypes": ["VOLUME"],
            "TargetTags": [{"Key": "backup", "Value": "daily"}],
            "Schedules": [{
                "Name": "daily",
                "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
                "RetainRule": {"Count": 1},
            }],
        },
    })
}

/// Every policy id the store holds, read with the ACCOUNT's own credential so what a
/// refused session did or did not store is observed independently of its permissions.
async fn stored_ids(router: &MultiServiceRouter) -> Vec<String> {
    let answer = dlm(router, ACCOUNT_KEY, "GET", "/policies", None).await;
    answer.body["Policies"]
        .as_array()
        .unwrap_or_else(|| panic!("GetLifecyclePolicies must return a list: {:?}", answer.body))
        .iter()
        .map(|summary| summary["PolicyId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `ExecutionRoleArn` the policy `id` holds, read with the account's own credential.
async fn stored_role(router: &MultiServiceRouter, id: &str) -> String {
    let answer = dlm(router, ACCOUNT_KEY, "GET", &format!("/policies/{id}"), None).await;
    answer.body["Policy"]["ExecutionRoleArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The sentence IAM refuses the hand-over of `role` to `principal` with.
fn refusal_message(principal: &str, role: &str, reason: Reason) -> String {
    format!(
        "User: {principal} is not authorized to perform: {PASS_ROLE_ACTION} on resource: {role} {}",
        reason.clause()
    )
}

/// The answer a refused hand-over owes: the AWS-common authorization failure, carrying
/// IAM's own sentence about this principal, this action and this role.
fn assert_denied(case: &str, principal: &str, role: &str, reason: Reason, answer: &Answer) {
    assert_eq!(
        answer.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        ACCESS_DENIED,
        "case {case:?}: expected error code {ACCESS_DENIED}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.message(),
        refusal_message(principal, role, reason),
        "case {case:?}: expected IAM's own sentence, got {:?}",
        answer.message()
    );
}

/// RULE: `CreateLifecyclePolicy` stores a policy naming an `ExecutionRoleArn` only where
/// the documents in force on the principal that signed allow `iam:PassRole` on that role,
/// and a refused create leaves no policy behind.
#[tokio::test]
async fn create_needs_pass_role_on_the_execution_role_it_is_given() {
    let handed = role_arn(HANDED_ROLE);

    for (index, row) in rows().into_iter().enumerate() {
        // One fresh emulator per row, so what a row's documents decide is never read
        // against another row's records.
        let router = emulator();
        let session = assumed_session(
            &router,
            row.case,
            &format!("dlm-caller-{index}"),
            row.statements(),
        )
        .await;

        let before = stored_ids(&router).await;
        let answer = dlm(
            &router,
            &session.access_key_id,
            "POST",
            "/policies",
            Some(create_request(&handed, "pass role authorization")),
        )
        .await;
        let after = stored_ids(&router).await;

        match row.refusal {
            Some(reason) => {
                assert_denied(row.case, &session.arn, &handed, reason, &answer);
                assert_eq!(
                    after, before,
                    "case {:?}: a refused create must leave no policy behind, got {after:?}",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {:?}: expected the create to be served, got {} with {:?}",
                    row.case, answer.status, answer.body
                );
                let id = answer.policy_id();
                assert!(
                    after.contains(&id),
                    "case {:?}: expected the created policy {id} in the store, got {after:?}",
                    row.case
                );
                assert_eq!(
                    stored_role(&router, &id).await,
                    handed,
                    "case {:?}: expected the stored ExecutionRoleArn to be the one handed over, \
                     got {:?}",
                    row.case,
                    stored_role(&router, &id).await
                );
            }
        }
    }
}

/// RULE: `UpdateLifecyclePolicy` re-decides the hand-over on the NEW `ExecutionRoleArn`
/// by that same rule, and a refused update leaves the stored policy holding the execution
/// role it already had.
#[tokio::test]
async fn update_needs_pass_role_on_the_new_execution_role() {
    let original = role_arn("dlm-original-execution-role");
    let handed = role_arn(HANDED_ROLE);

    for (index, row) in rows().into_iter().enumerate() {
        let router = emulator();
        let session = assumed_session(
            &router,
            row.case,
            &format!("dlm-caller-{index}"),
            row.statements(),
        )
        .await;

        // The subject policy is written by the ACCOUNT's own credential, so it exists
        // whatever the row's documents say, and it starts out holding a DIFFERENT
        // execution role from the one the update hands over.
        let created = dlm(
            &router,
            ACCOUNT_KEY,
            "POST",
            "/policies",
            Some(create_request(&original, "pass role update subject")),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the subject policy must be created, got {} with {:?}",
            row.case, created.status, created.body
        );
        let id = created.policy_id();

        let answer = dlm(
            &router,
            &session.access_key_id,
            "PATCH",
            &format!("/policies/{id}"),
            Some(json!({ "ExecutionRoleArn": handed })),
        )
        .await;

        let expected_role = match row.refusal {
            Some(reason) => {
                assert_denied(row.case, &session.arn, &handed, reason, &answer);
                original.clone()
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {:?}: expected the update to be served, got {} with {:?}",
                    row.case, answer.status, answer.body
                );
                handed.clone()
            }
        };
        assert_eq!(
            stored_role(&router, &id).await,
            expected_role,
            "case {:?}: expected the stored ExecutionRoleArn to be {expected_role}, got {:?}",
            row.case,
            stored_role(&router, &id).await
        );
    }
}

/// RULE: the decision is a fact of the DOCUMENTS and not of the request — the identical
/// call a caller holding no `iam:PassRole` is refused is served once that permission is
/// granted on exactly the role it hands over, with nothing else changed.
#[tokio::test]
async fn the_identical_request_is_served_once_pass_role_is_granted() {
    let case = "the identical request once iam:PassRole is granted";
    let router = emulator();
    let handed = role_arn(HANDED_ROLE);
    let caller_role = "dlm-least-privilege-caller";
    let session = assumed_session(&router, case, caller_role, vec![dlm_editor()]).await;
    let body = create_request(&handed, "pass role granted afterwards");

    let refused = dlm(
        &router,
        &session.access_key_id,
        "POST",
        "/policies",
        Some(body.clone()),
    )
    .await;
    assert_denied(case, &session.arn, &handed, Reason::NoGrant, &refused);
    assert!(
        stored_ids(&router).await.is_empty(),
        "case {case:?}: a refused create must leave no policy behind, got {:?}",
        stored_ids(&router).await
    );

    put_role_policy(
        &router,
        case,
        caller_role,
        vec![
            dlm_editor(),
            statement("Allow", PASS_ROLE_ACTION, &handed, None),
        ],
    )
    .await;

    let served = dlm(
        &router,
        &session.access_key_id,
        "POST",
        "/policies",
        Some(body),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: the identical call must be served once the grant is written, got {} with \
         {:?}",
        served.status, served.body
    );
    let id = served.policy_id();
    assert_eq!(
        stored_role(&router, &id).await,
        handed,
        "case {case:?}: expected the stored ExecutionRoleArn to be the one handed over, got {:?}",
        stored_role(&router, &id).await
    );
}
