// SPDX-License-Identifier: CC0-1.0

//! The export side effect an accepted `CreateWorkflowDefinition` performs, and the refusal of a
//! caller that may not perform it.
//!
//! THE RULE UNDER TEST: a definition created with an `exportConfig` names a place Nova Act
//! exports its workflow data to — "the IAM role used to access Nova Act must also have write
//! permissions to this bucket" (`WorkflowExportConfig$s3BucketName`) — so the create STORES that
//! export under the configured prefix of the named bucket, which a listing of the bucket then
//! reports, and the write is decided for the CALLER: a caller whose own identity documents
//! withhold `s3:PutObject` under that prefix is refused HTTP 403 `AccessDeniedException` naming
//! the bucket, and nothing is written and nothing stored. A destination whose OWN bucket policy
//! closes it is the other failure — this service could not validate that bucket at all — and is
//! refused HTTP 400 `ValidationException` in the sentence a bucket the account does not hold
//! earns (`export_destination_permissions`).
//!
//! The rows span what the rule generalises over: the shape of the configured prefix (one
//! component, a deep path, none at all), which document the permission comes from (the caller's
//! own identity-based policies scoped to the prefix, to the whole bucket or to the service's
//! actions alone, and the destination's own bucket policy), which document withholds it (an
//! identity that allows the write nowhere, one that allows it under another prefix, an explicit
//! deny, a bucket policy that denies the prefix) and a caller whose permissions this emulator
//! holds nothing about at all (the account's own published credential).
//!
//! Amazon S3, IAM and STS are mounted beside this service on ONE engine, exactly as the
//! assembled router mounts them: every bucket is created through S3's own front door and the
//! exported object is read back through it, so what the assertions see is what a client sees.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the Region every bucket is created in.
const REGION: &str = "us-east-1";

/// The access key id of the account's own published credential: a key neither STS nor IAM holds
/// a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The access key id of the assumed-role session a row that names a caller signs with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION01";

/// The role that session is assumed from, the session's own name, and the name of the inline
/// policy the role carries.
const ROLE: &str = "nova-act-exporter";
const SESSION: &str = "export-session";
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The Amazon S3 action an export write is decided for.
const EXPORT_WRITE_ACTION: &str = "s3:PutObject";

/// One answer off the wire: the status, the parsed body and the error class the protocol put in
/// `x-amzn-errortype`.
struct Reply {
    status: u16,
    body: Value,
    error_type: Option<String>,
}

/// This service, Amazon S3, IAM and STS on one shared engine, reached through the production
/// router.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what these cases are about; the credential scope below is still
        // read for the routing key and for which identity the write is decided for.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// `CreateWorkflowDefinition` with `body`, signed as `access_key_id`.
    async fn create(&self, access_key_id: &str, body: Value) -> Reply {
        self.call(access_key_id, "PUT", "/workflow-definitions", Some(body))
            .await
    }

    /// `GetWorkflowDefinition` for `name`, signed as the account's own credential so a read
    /// never depends on the row's own permissions.
    async fn get(&self, name: &str) -> Reply {
        self.call(
            ACCOUNT_KEY_ID,
            "GET",
            &format!("/workflow-definitions/{name}"),
            None,
        )
        .await
    }

    /// One request to this service's front door.
    async fn call(
        &self,
        access_key_id: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Reply {
        let payload = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serializable body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={access_key_id}/20240101/{REGION}/nova-act/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("valid request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply {
            status,
            body,
            error_type,
        }
    }

    /// One request to Amazon S3's front door, path-style at `REGION`'s endpoint. Answers the
    /// status and the body as text.
    async fn s3(&self, method: &str, path: &str, body: &str) -> (u16, String) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com/{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("content-type", "application/xml")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20240101/{REGION}/s3/\
                     aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        (status, text)
    }

    /// `CreateBucket` through Amazon S3 itself.
    async fn create_bucket(&self, bucket: &str) {
        let (status, body) = self.s3("PUT", bucket, "").await;
        assert_eq!(
            status, 200,
            "bucket {bucket}: expected CreateBucket to answer 200, got {status} {body}"
        );
    }

    /// `PutBucketPolicy` through Amazon S3 itself.
    async fn put_bucket_policy(&self, bucket: &str, document: &Value) {
        let (status, body) = self
            .s3("PUT", &format!("{bucket}?policy"), &document.to_string())
            .await;
        assert_eq!(
            status, 204,
            "bucket {bucket}: expected PutBucketPolicy to answer 204, got {status} {body}"
        );
    }

    /// Every key `ListObjectsV2` reports for `bucket`, as a client reads them.
    async fn keys(&self, bucket: &str) -> Vec<String> {
        let (status, body) = self.s3("GET", &format!("{bucket}?list-type=2"), "").await;
        assert_eq!(
            status, 200,
            "bucket {bucket}: expected ListObjectsV2 to answer 200, got {status} {body}"
        );
        body.split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split_once("</Key>"))
            .map(|(key, _)| key.to_string())
            .collect()
    }
}

/// The principal ARN the seeded session speaks for.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        engine::emulator_account_id()
    )
}

/// The ARN the account holds the role under, which is the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", engine::emulator_account_id())
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let now = SystemTime::now();
    let account = engine::emulator_account_id();
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLENOVAACT00002".to_string(),
            arn: role_arn.clone(),
            create_date: aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: account.to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, now))
        .expect("the session is recorded");
}

/// Attach `document` to the role as its inline policy, replacing whatever it carried — what
/// `iam:PutRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: &Value) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    store.lock().role_inline_policies.insert(
        iam::name_key(ROLE),
        BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: document.to_string(),
            },
        )]),
    );
}

/// Record an IAM user holding the long-term access key `access_key_id`, with `document` as its
/// inline policy — what `iam:CreateUser`, `iam:CreateAccessKey` and `iam:PutUserPolicy` record.
fn given_user(
    engine: &Arc<engine::InMemoryEngine>,
    user_name: &str,
    access_key_id: &str,
    document: &Value,
) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    let arn = format!(
        "arn:aws:iam::{}:user/{user_name}",
        engine::emulator_account_id()
    );
    store.users.insert(
        iam::name_key(user_name),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: user_name.to_string(),
            user_id: format!("AIDAEXAMPLENOVAACT{user_name}"),
            arn: arn.clone(),
            create_date: aws_smithy_types::DateTime::from_secs(0),
            password_last_used: None,
            permissions_boundary: None,
            tags: None,
        },
    );
    store.access_keys.insert(
        access_key_id.to_string(),
        iam::AccessKeyRecord {
            user_key: iam::name_key(user_name),
            status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
            create_date: aws_smithy_types::DateTime::from_secs(0),
        },
    );
    store.user_inline_policies.insert(
        iam::name_key(user_name),
        BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: document.to_string(),
            },
        )]),
    );
}

/// An identity-based document allowing every action of this service, plus `statements`.
fn identity_policy(statements: Vec<Value>) -> Value {
    let mut all = vec![json!({
        "Effect": "Allow",
        "Action": "nova-act:*",
        "Resource": "*",
    })];
    all.extend(statements);
    json!({ "Version": "2012-10-17", "Statement": all })
}

/// A one-statement bucket policy document.
fn bucket_policy(effect: &str, principal: Value, action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": principal,
            "Action": action,
            "Resource": resource,
        }],
    })
}

/// The refusal text a create whose export destination withholds the caller the write answers
/// with, which names the bucket and the account the call was made for.
fn export_write_denied_message(bucket: &str) -> String {
    format!(
        "Failed to validate export bucket '{bucket}'. Ensure the bucket is writable by the \
         caller and is owned by the calling account ({}).",
        engine::emulator_account_id()
    )
}

/// The refusal text a create whose export destination this service could not validate — one
/// whose own policy closes it — answers with.
fn export_bucket_message(bucket: &str) -> String {
    format!(
        "Failed to validate export bucket '{bucket}'. Ensure the bucket exists, is \
         accessible, and is owned by the calling account ({}).",
        engine::emulator_account_id()
    )
}

/// One row: the destination a create names, who makes it, and what the permissions in force
/// admit.
struct ExportCase {
    case: &'static str,
    /// The definition's name, so each row reads its own record back.
    name: &'static str,
    /// The bucket the `exportConfig` names; one per row, so no row sees another's policy.
    bucket: &'static str,
    /// The `s3KeyPrefix` beside it, or `None` for a configuration that carries none. Its
    /// `@pattern` admits no trailing separator, so each value is written as a client sends it.
    prefix: Option<&'static str>,
    /// Whether the caller is the seeded assumed-role session; `false` signs with the account's
    /// own published credential, whose permissions this emulator holds nothing about.
    as_session: bool,
    /// The statements the caller's own identity-based document carries beside the grant of this
    /// service's actions, as `(effect, action, resource)`.
    identity: Vec<(&'static str, &'static str, String)>,
    /// The policy the destination's bucket carries, or `None` for a bucket carrying none.
    bucket_policy: Option<Value>,
    /// The key the export must stand at after the call, or `None` when nothing is written.
    exported: Option<String>,
    /// Whether the create must be refused for the permissions in force.
    refused: bool,
    /// Whether that refusal is the destination's OWN policy closing it — an export bucket this
    /// service could not validate, refused 400 — rather than the caller's own documents
    /// withholding the write, which is refused 403.
    bucket_closed: bool,
}

fn export_cases() -> Vec<ExportCase> {
    vec![
        ExportCase {
            case: "the caller holds the write under exactly the configured prefix",
            name: "export-prefix-granted",
            bucket: "nova-act-prefix-granted",
            prefix: Some("exports/workflow-data"),
            as_session: true,
            identity: vec![(
                "Allow",
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-prefix-granted/exports/workflow-data/*".to_string(),
            )],
            bucket_policy: None,
            exported: Some("exports/workflow-data/".to_string()),
            refused: false,
            bucket_closed: false,
        },
        ExportCase {
            case: "the caller holds the write on every object of the bucket, one-component prefix",
            name: "export-bucket-granted",
            bucket: "nova-act-bucket-granted",
            prefix: Some("runs"),
            as_session: true,
            identity: vec![(
                "Allow",
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-bucket-granted/*".to_string(),
            )],
            bucket_policy: None,
            exported: Some("runs/".to_string()),
            refused: false,
            bucket_closed: false,
        },
        ExportCase {
            case: "the destination's own policy grants the write the caller's documents omit",
            name: "export-bucket-policy-granted",
            bucket: "nova-act-policy-granted",
            prefix: Some("logs/exported"),
            as_session: true,
            identity: Vec::new(),
            bucket_policy: Some(bucket_policy(
                "Allow",
                json!({ "AWS": session_arn() }),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-policy-granted/logs/exported/*",
            )),
            exported: Some("logs/exported/".to_string()),
            refused: false,
            bucket_closed: false,
        },
        ExportCase {
            case: "a caller whose permissions this emulator holds nothing about",
            name: "export-account-credential",
            bucket: "nova-act-account-credential",
            prefix: Some("runs"),
            as_session: false,
            identity: Vec::new(),
            bucket_policy: None,
            exported: Some("runs/".to_string()),
            refused: false,
            bucket_closed: false,
        },
        ExportCase {
            case: "no prefix configured, so the place is the bucket's own root",
            name: "export-no-prefix",
            bucket: "nova-act-no-prefix",
            prefix: None,
            as_session: true,
            identity: vec![(
                "Allow",
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-no-prefix/*".to_string(),
            )],
            bucket_policy: None,
            exported: None,
            refused: false,
            bucket_closed: false,
        },
        ExportCase {
            case: "the caller holds no Amazon S3 permission at all",
            name: "export-no-write",
            bucket: "nova-act-no-write",
            prefix: Some("exports/workflow-data"),
            as_session: true,
            identity: Vec::new(),
            bucket_policy: None,
            exported: None,
            refused: true,
            bucket_closed: false,
        },
        ExportCase {
            case: "the caller holds the write under another prefix only",
            name: "export-other-prefix",
            bucket: "nova-act-other-prefix-write",
            prefix: Some("exports/workflow-data"),
            as_session: true,
            identity: vec![(
                "Allow",
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-other-prefix-write/exports/elsewhere/*".to_string(),
            )],
            bucket_policy: None,
            exported: None,
            refused: true,
            bucket_closed: false,
        },
        ExportCase {
            case: "the caller holds another Amazon S3 action under the configured prefix",
            name: "export-other-action",
            bucket: "nova-act-other-action-write",
            prefix: Some("runs"),
            as_session: true,
            identity: vec![(
                "Allow",
                "s3:GetObject",
                "arn:aws:s3:::nova-act-other-action-write/runs/*".to_string(),
            )],
            bucket_policy: None,
            exported: None,
            refused: true,
            bucket_closed: false,
        },
        ExportCase {
            case: "the caller's own documents explicitly deny the write",
            name: "export-identity-denied",
            bucket: "nova-act-identity-denied",
            prefix: Some("runs"),
            as_session: true,
            identity: vec![
                (
                    "Allow",
                    EXPORT_WRITE_ACTION,
                    "arn:aws:s3:::nova-act-identity-denied/*".to_string(),
                ),
                (
                    "Deny",
                    EXPORT_WRITE_ACTION,
                    "arn:aws:s3:::nova-act-identity-denied/runs/*".to_string(),
                ),
            ],
            bucket_policy: None,
            exported: None,
            refused: true,
            bucket_closed: false,
        },
        ExportCase {
            case: "the destination's own policy denies the write the caller's documents allow",
            name: "export-bucket-denied",
            bucket: "nova-act-bucket-policy-denied",
            prefix: Some("runs"),
            as_session: true,
            identity: vec![(
                "Allow",
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-bucket-policy-denied/*".to_string(),
            )],
            bucket_policy: Some(bucket_policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-bucket-policy-denied/runs/*",
            )),
            exported: None,
            refused: true,
            bucket_closed: true,
        },
    ]
}

/// RULE: an accepted create stores the definition's export at the place its `exportConfig`
/// names, which the destination's own listing then reports; a caller whose own identity
/// documents withhold `s3:PutObject` under that place is refused 403 `AccessDeniedException`
/// naming the bucket, a destination whose own policy closes it is refused 400
/// `ValidationException` as an export bucket this service could not validate, and either way
/// nothing is written and nothing stored.
#[tokio::test]
async fn an_accepted_export_is_written_and_a_caller_without_the_write_is_refused() {
    for case in export_cases() {
        let harness = Harness::new();
        given_session(&harness.engine);
        given_role_policy(
            &harness.engine,
            &identity_policy(
                case.identity
                    .iter()
                    .map(|(effect, action, resource)| {
                        json!({ "Effect": effect, "Action": action, "Resource": resource })
                    })
                    .collect(),
            ),
        );
        harness.create_bucket(case.bucket).await;
        if let Some(document) = &case.bucket_policy {
            harness.put_bucket_policy(case.bucket, document).await;
        }

        let mut export = json!({ "s3BucketName": case.bucket });
        if let Some(prefix) = case.prefix {
            export["s3KeyPrefix"] = json!(prefix);
        }
        let key_id = if case.as_session {
            SESSION_KEY_ID
        } else {
            ACCOUNT_KEY_ID
        };
        let reply = harness
            .create(
                key_id,
                json!({
                    "name": case.name,
                    "description": "exporting",
                    "exportConfig": export.clone(),
                }),
            )
            .await;

        let keys = harness.keys(case.bucket).await;
        if case.refused {
            let (status, error, message) = if case.bucket_closed {
                (
                    400,
                    "ValidationException",
                    export_bucket_message(case.bucket),
                )
            } else {
                (
                    403,
                    "AccessDeniedException",
                    export_write_denied_message(case.bucket),
                )
            };
            assert_eq!(
                reply.status, status,
                "case {:?}: expected HTTP {status}, got {} {}",
                case.case, reply.status, reply.body
            );
            assert_eq!(
                reply.body["__type"], error,
                "case {:?}: expected {error}, got {}",
                case.case, reply.body
            );
            let error_type = reply.error_type.clone().unwrap_or_default();
            assert!(
                error_type.starts_with(error),
                "case {:?}: expected the x-amzn-errortype header to name \
                 {error}, got {error_type:?}",
                case.case
            );
            assert_eq!(
                reply.body["message"], message,
                "case {:?}: expected the refusal to name the bucket and the account, got {}",
                case.case, reply.body
            );
            assert!(
                keys.is_empty(),
                "case {:?}: a refused create must write nothing, got {keys:?}",
                case.case
            );
            let read = harness.get(case.name).await;
            assert_eq!(
                read.status, 404,
                "case {:?}: a refused create must leave no definition behind, got {} {}",
                case.case, read.status, read.body
            );
            continue;
        }

        assert_eq!(
            reply.status, 201,
            "case {:?}: expected HTTP 201, got {} {}",
            case.case, reply.status, reply.body
        );
        assert_eq!(
            reply.body["status"], "ACTIVE",
            "case {:?}: the create reports the stored status, got {}",
            case.case, reply.body
        );
        match &case.exported {
            Some(key) => assert!(
                keys.contains(key),
                "case {:?}: expected the export at {key:?}, got {keys:?}",
                case.case
            ),
            None => assert!(
                keys.is_empty(),
                "case {:?}: the bucket's root holds no key of its own, got {keys:?}",
                case.case
            ),
        }

        // Round trip: the definition the export belongs to reads back, carrying the
        // destination the create accepted.
        let read = harness.get(case.name).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the definition must resolve, got {} {}",
            case.case, read.status, read.body
        );
        assert_eq!(
            read.body["status"], "ACTIVE",
            "case {:?}: the stored definition reads back ACTIVE, got {}",
            case.case, read.body
        );
        assert_eq!(
            read.body["exportConfig"], export,
            "case {:?}: the stored export configuration is reported, got {}",
            case.case, read.body
        );
    }
}

/// RULE, continued: the export is the side effect of the call that STORES the definition, so
/// repeating an `@idempotent` create with the same `clientToken` has the effect of calling it
/// once — the destination holds the one export either way — and a create refused for the name it
/// conflicts with exports nothing of its own.
#[tokio::test]
async fn repeating_the_create_exports_once_and_a_conflicting_create_exports_nothing() {
    let harness = Harness::new();
    given_session(&harness.engine);
    given_role_policy(
        &harness.engine,
        &identity_policy(vec![json!({
            "Effect": "Allow",
            "Action": EXPORT_WRITE_ACTION,
            "Resource": "arn:aws:s3:::nova-act-repeat/*",
        })]),
    );
    harness.create_bucket("nova-act-repeat").await;

    let token = "a-client-token-long-enough-to-satisfy-the-model-33";
    let body = json!({
        "name": "export-repeated",
        "clientToken": token,
        "exportConfig": { "s3BucketName": "nova-act-repeat", "s3KeyPrefix": "runs" },
    });

    let first = harness.create(SESSION_KEY_ID, body.clone()).await;
    assert_eq!(
        first.status, 201,
        "case the first create: expected HTTP 201, got {} {}",
        first.status, first.body
    );
    let after_first = harness.keys("nova-act-repeat").await;
    assert_eq!(
        after_first,
        vec!["runs/".to_string()],
        "case the first create: expected the export at \"runs/\", got {after_first:?}"
    );

    let repeat = harness.create(SESSION_KEY_ID, body.clone()).await;
    assert_eq!(
        repeat.status, 201,
        "case the repeated token: expected the replayed HTTP 201, got {} {}",
        repeat.status, repeat.body
    );
    let after_repeat = harness.keys("nova-act-repeat").await;
    assert_eq!(
        after_repeat, after_first,
        "case the repeated token: the destination holds the one export, got {after_repeat:?}"
    );

    // A create of the same name WITHOUT that token conflicts with the definition already held,
    // and exports nothing: the destination is left exactly as the accepted create left it.
    let untokened = json!({
        "name": "export-repeated",
        "exportConfig": { "s3BucketName": "nova-act-repeat", "s3KeyPrefix": "conflicting" },
    });
    let conflict = harness.create(SESSION_KEY_ID, untokened).await;
    assert_eq!(
        conflict.status, 409,
        "case the conflicting create: expected HTTP 409, got {} {}",
        conflict.status, conflict.body
    );
    let after_conflict = harness.keys("nova-act-repeat").await;
    assert_eq!(
        after_conflict, after_first,
        "case the conflicting create: a refused create exports nothing, got {after_conflict:?}"
    );
}

/// One row of the long-term-key table: the user a request speaks for, the write its own
/// document grants, and what the create then answers.
struct UserCase {
    case: &'static str,
    /// The IAM user's name, and the access key id it signs with.
    user: &'static str,
    key_id: &'static str,
    /// The resource its own document grants `s3:PutObject` on, or `None` for a user holding no
    /// Amazon S3 permission of its own.
    granted: Option<&'static str>,
    /// The status the create must answer, and the key the export must stand at (`None` when
    /// nothing is written).
    status: u16,
    exported: Option<&'static str>,
}

/// RULE, continued: the write is decided for WHOEVER the request speaks for, whatever kind of
/// principal that is — an IAM user signing with its own long-term access key is judged on that
/// user's own documents, exactly as an assumed-role session is judged on its role's.
#[tokio::test]
async fn the_write_is_decided_for_the_user_a_long_term_access_key_speaks_for() {
    let rows: &[UserCase] = &[
        UserCase {
            case: "a user holding the write under the configured prefix",
            user: "exporter-permitted",
            key_id: "AKIAEXAMPLEPERMITTED",
            granted: Some("arn:aws:s3:::nova-act-user-export/runs/*"),
            status: 201,
            exported: Some("runs/"),
        },
        UserCase {
            case: "a user holding no Amazon S3 permission of its own",
            user: "exporter-unpermitted",
            key_id: "AKIAEXAMPLEUNPERMITTED",
            granted: None,
            status: 403,
            exported: None,
        },
    ];
    for row in rows {
        let UserCase {
            case,
            user,
            key_id,
            granted,
            status,
            exported,
        } = row;
        let harness = Harness::new();
        let bucket = "nova-act-user-export";
        harness.create_bucket(bucket).await;
        given_user(
            &harness.engine,
            user,
            key_id,
            &identity_policy(
                granted
                    .iter()
                    .map(|resource| {
                        json!({
                            "Effect": "Allow",
                            "Action": EXPORT_WRITE_ACTION,
                            "Resource": resource,
                        })
                    })
                    .collect(),
            ),
        );

        let reply = harness
            .create(
                key_id,
                json!({
                    "name": "export-by-user",
                    "exportConfig": { "s3BucketName": bucket, "s3KeyPrefix": "runs" },
                }),
            )
            .await;
        assert_eq!(
            reply.status, *status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            reply.status, reply.body
        );
        let keys = harness.keys(bucket).await;
        match exported {
            Some(key) => assert!(
                keys.contains(&(*key).to_string()),
                "case {case:?}: expected the export at {key:?}, got {keys:?}"
            ),
            None => {
                assert!(
                    keys.is_empty(),
                    "case {case:?}: a refused create must write nothing, got {keys:?}"
                );
                assert_eq!(
                    reply.body["message"],
                    export_write_denied_message(bucket),
                    "case {case:?}: expected the refusal to name the bucket, got {}",
                    reply.body
                );
            }
        }
    }
}
