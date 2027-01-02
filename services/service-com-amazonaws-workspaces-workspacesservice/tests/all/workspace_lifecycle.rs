// SPDX-License-Identifier: CC0-1.0

//! The WorkSpace lifecycle, end to end over the awsJson1_1 wire.
//!
//! Every case drives a real `MultiServiceRouter` with this service mounted on one shared
//! engine, so each assertion is about what a client would see: the request is serialized,
//! routed, validated, handled and serialized back.
//!
//! The rules under test, all of them about WorkSpaces this emulator persisted rather than
//! about any one recorded request:
//!
//! * `CreateWorkspaces` mints a `WorkspaceId` matching the model's
//!   `^ws-[0-9a-z]{8,63}$` and persists every member the request supplied.
//! * `DescribeWorkspaces` reports stored WorkSpaces, filtered by the single filter the
//!   request names, paginated over a stable creation order.
//! * `StartWorkspaces` / `StopWorkspaces` / `TerminateWorkspaces` move the persisted
//!   state, and report anything they cannot change per item in `FailedRequests` under a
//!   200, never as a top-level error.
//! * `ModifyWorkspaceIamProperties` associates an IAM role with the resource its
//!   `ResourceId` names and removes it again: a WorkSpace's own role, which
//!   `DescribeWorkspaces` reports and which a create can ask for, or the default role of
//!   a directory, which is the directory's and leaves every WorkSpace's own role alone.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_workspaces_workspacesservice::ops::types::{
    WorkspaceRequest, WORKSPACE_CATEGORY_VALUES,
};
use service_com_amazonaws_workspaces_workspacesservice::state::{
    service_state, DEFAULT_RECYCLE_MODE, DEFAULT_RUNNING_MODE, DELETABLE_IAM_PROPERTY_ROLE_ARN,
    ERROR_CODE_WORKSPACE_INVALID_STATE, ERROR_CODE_WORKSPACE_NOT_FOUND, MAX_STORED_WORKSPACES,
    MESSAGE_DIRECTORY_NOT_FOUND, MESSAGE_WORKSPACE_NOT_FOUND, TRANSITION_DELAY,
    WORKSPACE_CATEGORY_PERSONAL,
};
use service_com_amazonaws_workspaces_workspacesservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::account_links::error_code;

/// A router with only this service mounted, together with the engine it shares, so a
/// case that needs a pre-populated store can reach the same state the handlers see.
///
/// `pub(crate)` because `tests/all.rs` compiles every suite into ONE test crate, so the
/// suites beside this one share this harness rather than copying it.
pub(crate) fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite asserts handler behaviour, not signing, so no authenticator runs.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}


/// Register `directory_id` through the wire, the way a client would, so a create
/// request naming it can resolve it.
///
/// `CreateWorkspaces` refuses an element whose `DirectoryId` is not registered with
/// WorkSpaces, so every case below that creates a WorkSpace registers its directory
/// first. The subnet ids match the model's `SubnetId` pattern
/// `^(subnet-([0-9a-f]{8}|[0-9a-f]{17}))$`.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) async fn register_directory(router: &MultiServiceRouter, directory_id: &str) {
    let request = json!({
        "DirectoryId": directory_id,
        "SubnetIds": ["subnet-11111111", "subnet-22222222"],
    });
    let (status, body) = call(router, "RegisterWorkspaceDirectory", &request).await;
    assert_eq!(
        status, 200,
        "case {directory_id}: RegisterWorkspaceDirectory must answer 200, body {body:?}"
    );
    assert_eq!(
        body["DirectoryId"].as_str(),
        Some(directory_id),
        "case {directory_id}: the registration reports the directory it registered, body {body:?}"
    );
}

/// The access key id every call below signs with unless a case names another: the emulator's
/// own published credential, which no IAM policy bounds.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) const DEFAULT_ACCESS_KEY_ID: &str = "AKIAEMULATOREXAMPLE";

/// Call one operation on `router` and return `(status, body)`.
///
/// The `Authorization` credential scope is what routes the request: it names the signing
/// name (`workspaces`), which is the signal `resolve_route_key` reads first and the only
/// one that agrees with this service's identity.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let (status, _headers, parsed) = call_reported(router, operation, body).await;
    (status, parsed)
}

/// [`call`] signed with the credential `access_key_id` names, which is what the serving side
/// resolves the calling principal — and so the IAM policies in force on it — from.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let response = router
        .dispatch(signed_request(access_key_id, operation, body))
        .await;
    (response.status().as_u16(), parsed_body(&response))
}

/// [`call`], reporting the response HEADERS beside the status and the body.
///
/// The id a response names its request by is a header (`x-amzn-RequestId`) and no member of
/// any output shape, so a suite that joins a response to the record of that very call in event
/// history needs it. One request builder serves both readings.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) async fn call_reported(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, ::http::HeaderMap, Value) {
    let response = router
        .dispatch(signed_request(DEFAULT_ACCESS_KEY_ID, operation, body))
        .await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    (status, headers, parsed_body(&response))
}

/// The wire request ONE call is made as: this service's awsJson1_1 envelope, signed under
/// `access_key_id` in the credential scope that routes it.
fn signed_request(
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> smithy_server_runtime::http::Request<bytes::Bytes> {
    smithy_server_runtime::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "workspaces.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("WorkspacesService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/us-east-1/workspaces/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request")
}

/// The body of one answer as a document, `Value::Null` for an answer that carries none.
fn parsed_body(response: &smithy_server_runtime::http::Response<bytes::Bytes>) -> Value {
    if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    }
}

// --- the calling principal of an authorization case -------------------------------------
//
// The role, its inline policy and the session live in the IAM and STS stores of the SAME
// shared engine — the stores those services' own handlers write — so the documents a case
// puts in force are the ones `iam:PutRolePolicy` stores and the principal a refusal blames is
// the one `sts:GetCallerIdentity` answers for the key the request signed with. The suites
// beside this one share this harness rather than copying it ([`emulator_with_engine`]).

/// The access key id an authorization case signs with, the role its session was assumed from
/// and the session's own name.
pub(crate) const SESSION_KEY_ID: &str = "ASIAEXAMPLEWORKSPACES";
const ROLE: &str = "workspaces-operator";
const SESSION: &str = "operator-session";

/// The name of the inline policy the role carries.
const POLICY_NAME: &str = "inline";

/// How long a seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The principal ARN the seeded session speaks for — what a refusal of its calls must name.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::engine::emulator_account_id()
    )
}

/// The ARN the account holds the role under — the identity whose policies a call of the
/// seeded session is judged on.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/{ROLE}",
        ::engine::emulator_account_id()
    )
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them. NO policy is attached: a case puts one
/// in force with [`given_role_policy`].
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
    use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;

    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLEWORKSPACES".to_string(),
            arn: role_arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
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
                account: ::engine::emulator_account_id().to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let sts_store = sts::service_state(&**engine).expect("the STS store");
    sts_store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, std::time::SystemTime::now()))
        .expect("the session is recorded");
}

/// Put `document` in force on the role the seeded session is of, replacing whatever it
/// carried — as `iam:PutRolePolicy` does.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: &Value) {
    use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.role_inline_policies.insert(
        iam::name_key(ROLE),
        std::collections::BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: document.to_string(),
            },
        )]),
    );
}

/// A policy allowing `actions` on `resource` and nothing else, as a role's inline policy
/// holds one.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn allow(actions: Value, resource: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }],
    })
}

/// The error code and message one refused answer carries, as this service's awsJson1_1
/// envelope states them: the shape in `__type` and the sentence in `message`.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn refusal_of(body: &Value) -> (String, String) {
    let code = body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let message = body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string();
    (code, message)
}

/// Materialise the lifecycle transitions the clock owes, by naming the instant to
/// settle against rather than sleeping until it arrives.
///
/// Asking the store about a future instant is deterministic, so the suite asserts the
/// rule instead of racing a wall clock on a loaded runner. The handlers themselves
/// always settle against the real clock.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn settle(engine: &Arc<engine::InMemoryEngine>) {
    let state = service_state(&**engine).expect("the WorkSpaces state store");
    state
        .lock()
        .settle_at(Instant::now() + TRANSITION_DELAY + Duration::from_millis(1));
}

/// The EFFECTIVE `WorkspaceProperties` a submitted property object is reported as,
/// wherever this service reports the properties a request asked for: every member the
/// request submitted, unchanged, plus the value the service resolves for a switch-like
/// property the request left out (`RunningMode`, `RecycleMode`).
///
/// `pub(crate)` because every suite that submits a create asserts against the same
/// resolution: see [`emulator_with_engine`].
pub(crate) fn effective_properties(submitted: Option<&Value>) -> Value {
    let mut properties = submitted.cloned().unwrap_or_else(|| json!({}));
    if properties.get("RunningMode").is_none() {
        properties["RunningMode"] = json!(DEFAULT_RUNNING_MODE);
    }
    if properties.get("RecycleMode").is_none() {
        properties["RecycleMode"] = json!(DEFAULT_RECYCLE_MODE);
    }
    properties
}

/// Create one WorkSpace and return its id, asserting the call was accepted.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) async fn create_one(router: &MultiServiceRouter, request: &Value) -> String {
    let (status, body) = call(router, "CreateWorkspaces", &json!({ "Workspaces": [request] })).await;
    assert_eq!(
        status, 200,
        "case {request:?}: CreateWorkspaces must answer 200, body {body:?}"
    );
    assert_eq!(
        body["FailedRequests"].as_array().map(Vec::len),
        Some(0),
        "case {request:?}: CreateWorkspaces must report no failures, body {body:?}"
    );
    let pending = body["PendingRequests"]
        .as_array()
        .unwrap_or_else(|| panic!("case {request:?}: PendingRequests must be a list, got {body:?}"));
    assert_eq!(
        pending.len(),
        1,
        "case {request:?}: expected one pending request, got {pending:?}"
    );
    pending[0]["WorkspaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {request:?}: a minted WorkspaceId, got {pending:?}"))
        .to_string()
}

/// Describe with `filters` and return the `WorkspaceId`s in the order reported.
async fn describe_ids(router: &MultiServiceRouter, filters: &Value) -> Vec<String> {
    let (status, body) = call(router, "DescribeWorkspaces", filters).await;
    assert_eq!(
        status, 200,
        "case {filters:?}: DescribeWorkspaces must answer 200, body {body:?}"
    );
    reported_ids(filters, &body)
}

fn reported_ids(case: &Value, body: &Value) -> Vec<String> {
    body["Workspaces"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: Workspaces must be a list, got {body:?}"))
        .iter()
        .map(|workspace| {
            workspace["WorkspaceId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: every Workspace carries an id, got {body:?}"))
                .to_string()
        })
        .collect()
}

/// The one described WorkSpace matching `workspace_id`.
///
/// `pub(crate)`: see [`emulator_with_engine`] — the suites beside this one read a
/// WorkSpace back through this rather than copying the call.
pub(crate) async fn describe_one(router: &MultiServiceRouter, workspace_id: &str) -> Value {
    let filters = json!({ "WorkspaceIds": [workspace_id] });
    let (status, body) = call(router, "DescribeWorkspaces", &filters).await;
    assert_eq!(
        status, 200,
        "case {workspace_id}: DescribeWorkspaces must answer 200, body {body:?}"
    );
    let workspaces = body["Workspaces"]
        .as_array()
        .unwrap_or_else(|| panic!("case {workspace_id}: Workspaces must be a list, got {body:?}"));
    assert_eq!(
        workspaces.len(),
        1,
        "case {workspace_id}: expected exactly that WorkSpace, got {workspaces:?}"
    );
    workspaces[0].clone()
}

/// `WorkspaceId` pattern from the model: `Workspace$WorkspaceId` is
/// `^ws-[0-9a-z]{8,63}$`. Checked by hand so the suite pulls in no regex engine.
fn is_modelled_workspace_id(candidate: &str) -> bool {
    let Some(suffix) = candidate.strip_prefix("ws-") else {
        return false;
    };
    (8..=63).contains(&suffix.len())
        && suffix
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
}

/// The `ErrorCode`/`ErrorMessage`/`WorkspaceId` triples of a batch response.
///
/// `pub(crate)`: see [`emulator_with_engine`].
pub(crate) fn failed_requests(case: &str, body: &Value) -> Vec<(String, String, String)> {
    body["FailedRequests"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: FailedRequests must be a list, got {body:?}"))
        .iter()
        .map(|failure| {
            (
                failure["WorkspaceId"].as_str().unwrap_or("").to_string(),
                failure["ErrorCode"].as_str().unwrap_or("").to_string(),
                failure["ErrorMessage"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

/// Every create request a row of the round-trip table sends. The rows differ along the
/// optional-member space `WorkspaceRequest` declares: nothing optional, the encryption
/// members, `WorkspaceProperties`, tags, an IPv6 address, and the user-decoupled form
/// (`UserName` = the reserved `[UNDEFINED]`, which the model says requires
/// `WorkspaceName`).
fn create_request_table() -> Vec<Value> {
    vec![
        json!({
            "DirectoryId": "d-1234567890",
            "UserName": "alice",
            "BundleId": "wsb-amznstandard",
        }),
        json!({
            "DirectoryId": "d-1234567890",
            "UserName": "bob",
            "BundleId": "wsb-amznvalue",
            "VolumeEncryptionKey": "arn:aws:kms:us-east-1:123456789012:key/11111111-2222-3333-4444-555555555555",
            "UserVolumeEncryptionEnabled": true,
            "RootVolumeEncryptionEnabled": false,
        }),
        json!({
            // RunningMode / ComputeTypeName / Protocols values come from the model's
            // RunningMode, Compute and Protocol enums.
            "DirectoryId": "d-00000000ab",
            "UserName": "carol",
            "BundleId": "wsb-amznperformance",
            "WorkspaceProperties": {
                "RunningMode": "AUTO_STOP",
                "RunningModeAutoStopTimeoutInMinutes": 60,
                "RootVolumeSizeGib": 80,
                "UserVolumeSizeGib": 50,
                "ComputeTypeName": "PERFORMANCE",
                "Protocols": ["PCOIP"],
            },
        }),
        json!({
            "DirectoryId": "wsd-abcdef0123",
            "UserName": "DAVE",
            "BundleId": "wsb-amznstandard",
            "Tags": [{ "Key": "team", "Value": "research" }, { "Key": "cost-center" }],
            "Ipv6Address": "2001:db8::1",
        }),
        json!({
            "DirectoryId": "d-1234567890",
            "UserName": "[UNDEFINED]",
            "BundleId": "wsb-amznstandard",
            "WorkspaceName": "shared_station_1",
        }),
    ]
}

#[tokio::test]
async fn created_workspaces_are_persisted_and_described_back() {
    let (router, engine) = emulator_with_engine();
    for directory_id in ["d-1234567890", "d-00000000ab", "wsd-abcdef0123"] {
        register_directory(&router, directory_id).await;
    }
    let mut created: Vec<(Value, String)> = Vec::new();

    for request in create_request_table() {
        let (status, body) =
            call(&router, "CreateWorkspaces", &json!({ "Workspaces": [request] })).await;
        assert_eq!(
            status, 200,
            "case {request:?}: CreateWorkspaces must answer 200, body {body:?}"
        );
        let pending = body["PendingRequests"]
            .as_array()
            .unwrap_or_else(|| panic!("case {request:?}: PendingRequests list, got {body:?}"));
        assert_eq!(
            pending.len(),
            1,
            "case {request:?}: expected one pending request, got {pending:?}"
        );
        let workspace_id = pending[0]["WorkspaceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {request:?}: a minted WorkspaceId, got {pending:?}"))
            .to_string();
        assert!(
            is_modelled_workspace_id(&workspace_id),
            "case {request:?}: minted id must match ^ws-[0-9a-z]{{8,63}}$, got {workspace_id:?}"
        );
        assert_eq!(
            pending[0]["State"].as_str(),
            Some("PENDING"),
            "case {request:?}: a WorkSpace being created is PENDING, got {pending:?}"
        );
        created.push((request, workspace_id));
    }

    let minted: std::collections::BTreeSet<&String> =
        created.iter().map(|(_, id)| id).collect();
    assert_eq!(
        minted.len(),
        created.len(),
        "every minted WorkspaceId must be distinct, got {created:?}"
    );

    settle(&engine);

    for (request, workspace_id) in &created {
        let described = describe_one(&router, workspace_id).await;
        // `Workspace` carries a member of the same name for every `WorkspaceRequest`
        // member except `Tags` (the WorkSpace shape has none; tags are read through
        // DescribeTags, which is its own gap issue), so every supplied value must come
        // back unchanged.
        for (member, supplied) in request.as_object().expect("a request object") {
            if member == "Tags" {
                continue;
            }
            // `WorkspaceProperties` is the one member reported as the EFFECTIVE set
            // rather than exactly as supplied: see [`effective_properties`].
            let expected = if member == "WorkspaceProperties" {
                effective_properties(Some(supplied))
            } else {
                supplied.clone()
            };
            assert_eq!(
                &described[member], &expected,
                "case {workspace_id}: {member} must be reported as supplied, got {described:?}"
            );
        }
        assert_eq!(
            described["State"].as_str(),
            Some("AVAILABLE"),
            "case {workspace_id}: a created WorkSpace settles to AVAILABLE, got {described:?}"
        );
    }

    // No filter: every stored WorkSpace, in creation order.
    let all = describe_ids(&router, &json!({})).await;
    let expected: Vec<String> = created.iter().map(|(_, id)| id.clone()).collect();
    assert_eq!(
        all, expected,
        "DescribeWorkspaces with no filter reports every stored WorkSpace in creation order"
    );
}

#[tokio::test]
async fn lifecycle_transitions_are_persisted_through_describe() {
    let (router, engine) = emulator_with_engine();
    register_directory(&router, "d-1234567890").await;
    let workspace_id = create_one(
        &router,
        &json!({
            "DirectoryId": "d-1234567890",
            "UserName": "alice",
            "BundleId": "wsb-amznstandard",
        }),
    )
    .await;

    // (operation, request member, the transient state the call returns in, the state the
    // clock owes). Create is already under way from the call above.
    let transitions: Vec<(&str, &str, &str, &str)> = vec![
        ("", "", "PENDING", "AVAILABLE"),
        ("StopWorkspaces", "StopWorkspaceRequests", "STOPPING", "STOPPED"),
        ("StartWorkspaces", "StartWorkspaceRequests", "STARTING", "AVAILABLE"),
    ];

    for (operation, member, transient, settled) in transitions {
        if !operation.is_empty() {
            let (status, body) = call(
                &router,
                operation,
                &json!({ member: [{ "WorkspaceId": workspace_id }] }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {operation}: must answer 200, body {body:?}"
            );
            assert_eq!(
                failed_requests(operation, &body),
                Vec::new(),
                "case {operation}: a stored WorkSpace in the right state must not fail"
            );
        }

        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            described["State"].as_str(),
            Some(transient),
            "case {operation}: the call returns while the WorkSpace is still {transient}, got {described:?}"
        );

        settle(&engine);
        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            described["State"].as_str(),
            Some(settled),
            "case {operation}: the WorkSpace settles to {settled}, got {described:?}"
        );
    }

    // Terminate: TERMINATING while it runs, then gone from the store.
    let (status, body) = call(
        &router,
        "TerminateWorkspaces",
        &json!({ "TerminateWorkspaceRequests": [{ "WorkspaceId": workspace_id }] }),
    )
    .await;
    assert_eq!(status, 200, "TerminateWorkspaces must answer 200, body {body:?}");
    assert_eq!(
        failed_requests("TerminateWorkspaces", &body),
        Vec::new(),
        "terminating a stored WorkSpace must not fail"
    );
    let described = describe_one(&router, &workspace_id).await;
    assert_eq!(
        described["State"].as_str(),
        Some("TERMINATING"),
        "TerminateWorkspaces returns while the WorkSpace is still TERMINATING, got {described:?}"
    );

    settle(&engine);
    assert_eq!(
        describe_ids(&router, &json!({})).await,
        Vec::<String>::new(),
        "a terminated WorkSpace is no longer reported"
    );
}

#[tokio::test]
async fn unknown_and_wrong_state_ids_are_reported_per_item() {
    let (router, engine) = emulator_with_engine();
    register_directory(&router, "d-1234567890").await;
    let available = create_one(
        &router,
        &json!({
            "DirectoryId": "d-1234567890",
            "UserName": "alice",
            "BundleId": "wsb-amznstandard",
        }),
    )
    .await;
    let pending = create_one(
        &router,
        &json!({
            "DirectoryId": "d-1234567890",
            "UserName": "bob",
            "BundleId": "wsb-amznstandard",
        }),
    )
    .await;
    settle(&engine);
    // `bob` is AVAILABLE now; put it back into a transient state so a wrong-state row
    // has something to aim at.
    let (_, _) = call(
        &router,
        "StopWorkspaces",
        &json!({ "StopWorkspaceRequests": [{ "WorkspaceId": pending }] }),
    )
    .await;

    // (operation, request member, the id to send, the expected per-item ErrorCode,
    // the expected ErrorMessage where the service fixes it — `None` means the message
    // is built from the request and must name the WorkSpace).
    let not_found_message = Some(MESSAGE_WORKSPACE_NOT_FOUND);
    let cases: Vec<(&str, &str, &str, &str, Option<&str>)> = vec![
        // An id no WorkSpace carries is a per-item failure, not a top-level error.
        (
            "StopWorkspaces",
            "StopWorkspaceRequests",
            "ws-00000000",
            ERROR_CODE_WORKSPACE_NOT_FOUND,
            not_found_message,
        ),
        (
            "StartWorkspaces",
            "StartWorkspaceRequests",
            "ws-00000000",
            ERROR_CODE_WORKSPACE_NOT_FOUND,
            not_found_message,
        ),
        (
            "TerminateWorkspaces",
            "TerminateWorkspaceRequests",
            "ws-00000000",
            ERROR_CODE_WORKSPACE_NOT_FOUND,
            not_found_message,
        ),
        // A state that forbids the change is a per-item failure too: an AVAILABLE
        // WorkSpace cannot be started, and a STOPPING one cannot be stopped... it is
        // already stopping, so aim the wrong-state row at starting it instead.
        (
            "StartWorkspaces",
            "StartWorkspaceRequests",
            &available,
            ERROR_CODE_WORKSPACE_INVALID_STATE,
            None,
        ),
        (
            "StartWorkspaces",
            "StartWorkspaceRequests",
            &pending,
            ERROR_CODE_WORKSPACE_INVALID_STATE,
            None,
        ),
    ];

    for (operation, member, workspace_id, expected_code, expected_message) in cases {
        let case = format!("{operation}({workspace_id})");
        let (status, body) = call(
            &router,
            operation,
            &json!({ member: [{ "WorkspaceId": workspace_id }] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a per-item failure is still HTTP 200, body {body:?}"
        );
        let failures = failed_requests(&case, &body);
        assert_eq!(
            failures.len(),
            1,
            "case {case}: expected exactly one FailedRequests entry, got {failures:?}"
        );
        let (reported_id, code, message) = &failures[0];
        assert_eq!(
            reported_id, workspace_id,
            "case {case}: the failure names the WorkSpace it was asked about, got {failures:?}"
        );
        assert_eq!(
            code, expected_code,
            "case {case}: expected ErrorCode {expected_code}, got {failures:?}"
        );
        match expected_message {
            Some(expected) => assert_eq!(
                message, expected,
                "case {case}: expected the fixed ErrorMessage {expected:?}, got {message:?}"
            ),
            None => assert!(
                message.contains(workspace_id),
                "case {case}: the message names the WorkSpace, got {message:?}"
            ),
        }
    }
}

#[tokio::test]
async fn create_reports_per_item_failures_without_a_top_level_error() {
    let (router, engine) = emulator_with_engine();
    register_directory(&router, "d-1234567890").await;
    let taken = json!({
        "DirectoryId": "d-1234567890",
        "UserName": "Alice",
        "BundleId": "wsb-amznstandard",
    });
    let first = create_one(&router, &taken).await;
    settle(&engine);

    // (the request, the expected ErrorCode). A directory user holds at most one
    // WorkSpace, and the model's `UserName` doc states the user name is not
    // case-sensitive, so a differently-cased name is the same user. A user-decoupled
    // request (`UserName` = `[UNDEFINED]`) must carry `WorkspaceName`. The codes are
    // the per-item `ErrorType` vocabulary, not exception shape names.
    let cases: Vec<(Value, &str)> = vec![
        (taken.clone(), "ResourceExists.WorkspaceUser"),
        (
            json!({
                "DirectoryId": "d-1234567890",
                "UserName": "alice",
                "BundleId": "wsb-amznvalue",
            }),
            "ResourceExists.WorkspaceUser",
        ),
        (
            json!({
                "DirectoryId": "d-1234567890",
                "UserName": "[UNDEFINED]",
                "BundleId": "wsb-amznstandard",
            }),
            "InvalidParameterValues",
        ),
    ];

    for (request, expected_code) in cases {
        // The echo carries the submitted request, with `Tags` reported as a list even
        // for a request that sent none and `WorkspaceProperties` reported as the
        // effective property set (see `create_workspaces_effective_properties`); none of
        // these cases submits any property, so the effective set is what the service
        // resolves on its own.
        let mut echoed = request.clone();
        echoed["Tags"] = json!([]);
        echoed["WorkspaceProperties"] = effective_properties(None);
        let (status, body) =
            call(&router, "CreateWorkspaces", &json!({ "Workspaces": [request] })).await;
        assert_eq!(
            status, 200,
            "case {request:?}: a per-item create failure is still HTTP 200, body {body:?}"
        );
        assert_eq!(
            body["PendingRequests"].as_array().map(Vec::len),
            Some(0),
            "case {request:?}: nothing may be created, got {body:?}"
        );
        let failures = body["FailedRequests"]
            .as_array()
            .unwrap_or_else(|| panic!("case {request:?}: FailedRequests list, got {body:?}"));
        assert_eq!(
            failures.len(),
            1,
            "case {request:?}: expected one FailedRequests entry, got {failures:?}"
        );
        assert_eq!(
            failures[0]["ErrorCode"].as_str(),
            Some(expected_code),
            "case {request:?}: expected ErrorCode {expected_code}, got {failures:?}"
        );
        assert_eq!(
            &failures[0]["WorkspaceRequest"], &echoed,
            "case {request:?}: the failure echoes the request it refused, got {failures:?}"
        );
    }

    // Nothing was created beyond the first WorkSpace.
    assert_eq!(
        describe_ids(&router, &json!({})).await,
        vec![first],
        "a refused create must not persist a WorkSpace"
    );
}

#[tokio::test]
async fn describe_filters_select_only_matching_workspaces() {
    let (router, engine) = emulator_with_engine();
    for directory_id in ["d-1234567890", "wsd-abcdef0123"] {
        register_directory(&router, directory_id).await;
    }
    let alice = create_one(
        &router,
        &json!({
            "DirectoryId": "d-1234567890",
            "UserName": "alice",
            "BundleId": "wsb-amznstandard",
            "WorkspaceName": "alice_station",
        }),
    )
    .await;
    let bob = create_one(
        &router,
        &json!({
            "DirectoryId": "d-1234567890",
            "UserName": "bob",
            "BundleId": "wsb-amznvalue",
        }),
    )
    .await;
    let carol = create_one(
        &router,
        &json!({
            "DirectoryId": "wsd-abcdef0123",
            "UserName": "carol",
            "BundleId": "wsb-amznstandard",
        }),
    )
    .await;
    settle(&engine);

    // (filter, the ids it must report, in creation order).
    let cases: Vec<(Value, Vec<String>)> = vec![
        (json!({}), vec![alice.clone(), bob.clone(), carol.clone()]),
        (
            json!({ "WorkspaceIds": [alice.clone(), carol.clone()] }),
            vec![alice.clone(), carol.clone()],
        ),
        // An id that names nothing filters to nothing; it is not an error.
        (json!({ "WorkspaceIds": ["ws-00000000"] }), vec![]),
        (
            json!({ "WorkspaceIds": [bob.clone(), "ws-00000000"] }),
            vec![bob.clone()],
        ),
        (
            json!({ "DirectoryId": "d-1234567890" }),
            vec![alice.clone(), bob.clone()],
        ),
        (
            json!({ "DirectoryId": "wsd-abcdef0123" }),
            vec![carol.clone()],
        ),
        (json!({ "DirectoryId": "d-9999999999" }), vec![]),
        // UserName narrows a DirectoryId filter, and is not case-sensitive.
        (
            json!({ "DirectoryId": "d-1234567890", "UserName": "bob" }),
            vec![bob.clone()],
        ),
        (
            json!({ "DirectoryId": "d-1234567890", "UserName": "BOB" }),
            vec![bob.clone()],
        ),
        (
            json!({ "BundleId": "wsb-amznstandard" }),
            vec![alice.clone(), carol.clone()],
        ),
        (json!({ "BundleId": "wsb-00000000" }), vec![]),
        (
            json!({ "WorkspaceName": "alice_station" }),
            vec![alice.clone()],
        ),
        (json!({ "WorkspaceName": "nobodys_station" }), vec![]),
    ];

    for (filters, expected) in cases {
        let reported = describe_ids(&router, &filters).await;
        assert_eq!(
            reported, expected,
            "case {filters:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn describe_paginates_over_a_stable_creation_order() {
    let (router, engine) = emulator_with_engine();
    register_directory(&router, "d-1234567890").await;
    let mut expected = Vec::new();
    for user in ["u1", "u2", "u3", "u4", "u5"] {
        expected.push(
            create_one(
                &router,
                &json!({
                    "DirectoryId": "d-1234567890",
                    "UserName": user,
                    "BundleId": "wsb-amznstandard",
                }),
            )
            .await,
        );
    }
    settle(&engine);

    // Every page size the model allows at or below the stored count, plus the bound
    // itself (`Limit` is `range 1..25`) and a size that divides the count exactly.
    for limit in [1usize, 2, 3, 5, 25] {
        let mut walked: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut filters = json!({ "Limit": limit });
            if let Some(token) = &next_token {
                filters["NextToken"] = json!(token);
            }
            let (status, body) = call(&router, "DescribeWorkspaces", &filters).await;
            assert_eq!(
                status, 200,
                "case limit={limit}: DescribeWorkspaces must answer 200, body {body:?}"
            );
            let page = reported_ids(&filters, &body);
            assert!(
                page.len() <= limit,
                "case limit={limit}: a page may not exceed Limit, got {page:?}"
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= expected.len() + 1,
                "case limit={limit}: pagination must terminate, walked {walked:?}"
            );
            match body["NextToken"].as_str() {
                Some(token) => next_token = Some(token.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, expected,
            "case limit={limit}: paging must walk every WorkSpace once, in creation order"
        );
    }

    // The documented shape of the first page: Limit items plus a NextToken, and the
    // follow-up call resumes exactly where it ended.
    let (_, first) = call(&router, "DescribeWorkspaces", &json!({ "Limit": 2 })).await;
    assert_eq!(
        reported_ids(&json!({ "Limit": 2 }), &first),
        expected[..2].to_vec(),
        "the first page of two is the first two WorkSpaces, got {first:?}"
    );
    let token = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a first page of two out of five carries a NextToken, got {first:?}"));
    let resumed = json!({ "Limit": 3, "NextToken": token });
    let (_, second) = call(&router, "DescribeWorkspaces", &resumed).await;
    assert_eq!(
        reported_ids(&resumed, &second),
        expected[2..].to_vec(),
        "the follow-up page resumes where the previous one ended, got {second:?}"
    );
    assert!(
        second["NextToken"].is_null(),
        "the last page carries no NextToken, got {second:?}"
    );
}

#[tokio::test]
async fn the_workspace_store_refuses_to_grow_past_its_bound() {
    let (router, engine) = emulator_with_engine();
    register_directory(&router, "d-1234567890").await;
    // Fill the store to its bound through the same state API the handler uses, so the
    // case costs one wire call rather than MAX_STORED_WORKSPACES of them.
    {
        let state = service_state(&*engine).expect("the WorkSpaces state store");
        let mut state = state.lock();
        for index in 0..MAX_STORED_WORKSPACES {
            let request = WorkspaceRequest {
                directory_id: "d-1234567890".to_string(),
                user_name: format!("user{index}"),
                bundle_id: "wsb-amznstandard".to_string(),
                ..WorkspaceRequest::default()
            };
            state
                .create_workspace(&request)
                .unwrap_or_else(|failure| panic!("case {index}: filling must succeed, got {failure:?}"));
        }
        assert_eq!(
            state.workspace_count(),
            MAX_STORED_WORKSPACES,
            "the store must hold exactly its bound before the refused create"
        );
    }

    let request = json!({
        "DirectoryId": "d-1234567890",
        "UserName": "one-too-many",
        "BundleId": "wsb-amznstandard",
    });
    let (status, body) =
        call(&router, "CreateWorkspaces", &json!({ "Workspaces": [request] })).await;
    assert_eq!(
        status, 200,
        "a create refused for a limit is still a per-item failure under 200, body {body:?}"
    );
    assert_eq!(
        body["PendingRequests"].as_array().map(Vec::len),
        Some(0),
        "nothing may be created past the bound, got {body:?}"
    );
    let failures = body["FailedRequests"]
        .as_array()
        .unwrap_or_else(|| panic!("FailedRequests must be a list, got {body:?}"));
    assert_eq!(
        failures.len(),
        1,
        "expected one FailedRequests entry, got {failures:?}"
    );
    assert_eq!(
        failures[0]["ErrorCode"].as_str(),
        Some("ResourceLimitExceeded"),
        "an exceeded limit is reported as the per-item ResourceLimitExceeded code, got {failures:?}"
    );

    let state = service_state(&*engine).expect("the WorkSpaces state store");
    assert_eq!(
        state.lock().workspace_count(),
        MAX_STORED_WORKSPACES,
        "a refused create must not grow the store"
    );
}

#[tokio::test]
async fn describe_refuses_filter_combinations_the_service_forbids() {
    let (router, engine) = emulator_with_engine();
    register_directory(&router, "d-1234567890").await;
    create_one(
        &router,
        &json!({
            "DirectoryId": "d-1234567890",
            "UserName": "alice",
            "BundleId": "wsb-amznstandard",
            "WorkspaceName": "alice_station",
        }),
    )
    .await;
    settle(&engine);

    // Each row names a combination the model's own docs forbid: WorkspaceIds,
    // DirectoryId, BundleId and WorkspaceName each say "You cannot combine this
    // parameter with any other filter", UserName says "You must specify this parameter
    // with DirectoryId", and a NextToken this service never minted names no page.
    let cases: Vec<Value> = vec![
        json!({ "WorkspaceIds": ["ws-00000000"], "DirectoryId": "d-1234567890" }),
        json!({ "WorkspaceIds": ["ws-00000000"], "BundleId": "wsb-amznstandard" }),
        json!({ "DirectoryId": "d-1234567890", "BundleId": "wsb-amznstandard" }),
        json!({ "BundleId": "wsb-amznstandard", "WorkspaceName": "alice_station" }),
        json!({ "DirectoryId": "d-1234567890", "WorkspaceName": "alice_station" }),
        json!({ "UserName": "alice" }),
        json!({ "NextToken": "not-a-token" }),
    ];

    for filters in cases {
        let (status, body) = call(&router, "DescribeWorkspaces", &filters).await;
        assert_eq!(
            status, 400,
            "case {filters:?}: the request must be refused, body {body:?}"
        );
        let kind = body["__type"].as_str().unwrap_or_default();
        assert!(
            kind.ends_with("InvalidParameterValuesException"),
            "case {filters:?}: expected InvalidParameterValuesException, got {body:?}"
        );
    }
}

#[tokio::test]
async fn paging_resumes_after_the_last_reported_workspace_when_the_store_changes() {
    // The invariant: a page resumes after the WorkSpace the token names, so a
    // WorkSpace removed from an EARLIER position between two pages shifts nothing
    // and no later WorkSpace is skipped. Each row removes a different number of
    // earlier WorkSpaces at a different page size.
    let cases: [(usize, usize); 4] = [
        // (page size, how many of the already-reported WorkSpaces to terminate)
        (2, 1),
        (2, 2),
        (1, 1),
        (3, 3),
    ];

    for (limit, terminated) in cases {
        let (router, engine) = emulator_with_engine();
        register_directory(&router, "d-1234567890").await;
        let mut created = Vec::new();
        for index in 0..6 {
            created.push(
                create_one(
                    &router,
                    &json!({
                        "DirectoryId": "d-1234567890",
                        "UserName": format!("user{index}"),
                        "BundleId": "wsb-amznstandard",
                    }),
                )
                .await,
            );
        }
        settle(&engine);

        let first_filters = json!({ "Limit": limit });
        let (_, first) = call(&router, "DescribeWorkspaces", &first_filters).await;
        let first_page = reported_ids(&first_filters, &first);
        assert_eq!(
            first_page,
            created[..limit].to_vec(),
            "case limit={limit} terminated={terminated}: the first page is the oldest {limit}, got {first:?}"
        );
        let token = first["NextToken"].as_str().unwrap_or_else(|| {
            panic!("case limit={limit} terminated={terminated}: a first page of {limit} out of 6 carries a NextToken, got {first:?}")
        });

        // Terminate WorkSpaces the first page already reported, and let the clock
        // complete the termination so they leave the store entirely.
        let requests: Vec<Value> = created[..terminated]
            .iter()
            .map(|workspace_id| json!({ "WorkspaceId": workspace_id }))
            .collect();
        let (status, body) = call(
            &router,
            "TerminateWorkspaces",
            &json!({ "TerminateWorkspaceRequests": requests }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case limit={limit} terminated={terminated}: TerminateWorkspaces must answer 200, body {body:?}"
        );
        settle(&engine);

        // Resuming must report the WorkSpaces after the first page, unaffected by
        // the removals behind it.
        let resumed = json!({ "Limit": limit, "NextToken": token });
        let walked = {
            let mut walked: Vec<String> = Vec::new();
            let mut filters = resumed.clone();
            loop {
                let (status, body) = call(&router, "DescribeWorkspaces", &filters).await;
                assert_eq!(
                    status, 200,
                    "case limit={limit} terminated={terminated}: DescribeWorkspaces must answer 200, body {body:?}"
                );
                walked.extend(reported_ids(&filters, &body));
                match body["NextToken"].as_str() {
                    Some(next) => filters["NextToken"] = json!(next),
                    None => break walked,
                }
            }
        };
        assert_eq!(
            walked,
            created[limit..].to_vec(),
            "case limit={limit} terminated={terminated}: resuming must report every later WorkSpace once, got {walked:?}"
        );
    }
}

/// RULE: every `Workspace` this service reports carries the CATEGORY of the
/// WorkSpace it describes, reported from the stored record and therefore the same
/// value on the create that minted it and on every later read, whatever the
/// WorkSpace's lifecycle state.
///
/// `Workspace$WorkspaceCategory` is "the category of the WorkSpace: `PERSONAL` or
/// `AGENTIC`", and a WorkSpace is `AGENTIC` only when it was created WITH an agentic
/// persona configuration (`WorkspaceRequest$AgenticPersonaConfigurationId`: "A
/// WorkSpace that you create with a persona configuration has the `AGENTIC`
/// category."). This service holds no persona configurations, so an element naming
/// one creates nothing at all — asserted in `create_workspaces_validation` — and
/// every WorkSpace that does exist here is of the other category.
///
/// The rows are the whole create table, so the reported value is pinned over the
/// optional-member space a create can vary (nothing optional, the encryption
/// members, a full property set, tags and an IPv6 address, the user-decoupled form),
/// and each one is read back in two lifecycle states.
#[tokio::test]
async fn every_reported_workspace_carries_the_category_it_was_created_with() {
    let (router, engine) = emulator_with_engine();
    for directory_id in ["d-1234567890", "d-00000000ab", "wsd-abcdef0123"] {
        register_directory(&router, directory_id).await;
    }

    // The category is one of the model's own enum values, read off the generated
    // value set rather than restated here.
    assert!(
        WORKSPACE_CATEGORY_VALUES.contains(&WORKSPACE_CATEGORY_PERSONAL),
        "case \"the reported category is modelled\": {WORKSPACE_CATEGORY_PERSONAL:?} must be \
         one of {WORKSPACE_CATEGORY_VALUES:?}"
    );

    let mut created: Vec<(Value, String)> = Vec::new();
    for request in create_request_table() {
        let (status, body) =
            call(&router, "CreateWorkspaces", &json!({ "Workspaces": [&request] })).await;
        assert_eq!(
            status, 200,
            "case {request:?}: CreateWorkspaces must answer 200, body {body:?}"
        );
        let pending = body["PendingRequests"]
            .as_array()
            .unwrap_or_else(|| panic!("case {request:?}: PendingRequests list, got {body:?}"));
        assert_eq!(
            pending[0]["WorkspaceCategory"].as_str(),
            Some(WORKSPACE_CATEGORY_PERSONAL),
            "case {request:?}: the created WorkSpace reports its category, got {pending:?}"
        );
        let workspace_id = pending[0]["WorkspaceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {request:?}: a minted WorkspaceId, got {pending:?}"))
            .to_string();
        // Still PENDING here: the same value must come back before and after the
        // transition the clock owes.
        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            described["WorkspaceCategory"].as_str(),
            Some(WORKSPACE_CATEGORY_PERSONAL),
            "case {request:?}: a PENDING WorkSpace reports the same category, got {described:?}"
        );
        created.push((request, workspace_id));
    }

    settle(&engine);

    for (request, workspace_id) in &created {
        let described = describe_one(&router, workspace_id).await;
        assert_eq!(
            described["State"].as_str(),
            Some("AVAILABLE"),
            "case {request:?}: the WorkSpace has settled, got {described:?}"
        );
        assert_eq!(
            described["WorkspaceCategory"].as_str(),
            Some(WORKSPACE_CATEGORY_PERSONAL),
            "case {request:?}: a settled WorkSpace reports the same category, got {described:?}"
        );
    }
}

// --- the IAM role a WorkSpace and a directory carry --------------------------------

/// The IAM role ARNs the cases below associate, each with the way it varies.
///
/// Every one is a value the model's `ARN` admits — from
/// `smithy_query(query="shape", shape="ARN")`, whose pattern ends in a resource part of
/// `[A-Za-z0-9][A-Za-z0-9:_/+=,@.\-]{0,1023}` — and they differ along partition, IAM
/// path, name and the punctuation a role name may carry, so no assertion here depends on
/// one spelling of a role.
fn iam_role_arn_table() -> Vec<(&'static str, String)> {
    let account = engine::emulator_account_id();
    vec![
        (
            "a role at the root of the IAM path",
            format!("arn:aws:iam::{account}:role/WorkSpacesSessionRole"),
        ),
        (
            "a role reached through an IAM path",
            format!("arn:aws:iam::{account}:role/workspaces/team-a/SessionRole"),
        ),
        (
            "a role in another partition",
            format!("arn:aws-us-gov:iam::{account}:role/GovWorkSpacesRole"),
        ),
        (
            "a role whose name spans the punctuation the pattern admits",
            format!("arn:aws:iam::{account}:role/role_name.with+parts=1,2@3-4"),
        ),
    ]
}

/// Associate `role_arn` with the resource `resource_id` names, or remove the role it
/// holds when `role_arn` is `None`, asserting the call was accepted.
///
/// The two requests are the two the operation documents: `WorkspaceIamRoleArn` names
/// "the ARN of the IAM role to associate", and `WORKSPACE_IAM_ROLE_ARN` in
/// `PropertiesToDelete` is how a role is removed instead of replaced.
async fn modify_iam_role(
    router: &MultiServiceRouter,
    resource_id: &str,
    role_arn: Option<&str>,
) -> Value {
    let request = match role_arn {
        Some(arn) => json!({ "ResourceId": resource_id, "WorkspaceIamRoleArn": arn }),
        None => json!({
            "ResourceId": resource_id,
            "PropertiesToDelete": [DELETABLE_IAM_PROPERTY_ROLE_ARN],
        }),
    };
    let (status, body) = call(router, "ModifyWorkspaceIamProperties", &request).await;
    assert_eq!(
        status, 200,
        "case {request:?}: ModifyWorkspaceIamProperties must answer 200, body {body:?}"
    );
    assert!(
        body == Value::Null || body.as_object().is_some_and(|members| members.is_empty()),
        "case {request:?}: ModifyWorkspaceIamPropertiesResult models no members, body {body:?}"
    );
    request
}

/// The role `DescribeWorkspaces` reports for `workspace_id`, if the WorkSpace has one of
/// its own.
///
/// `None` means the `IamProperties` member is ABSENT, which is what the model documents
/// for a WorkSpace with no role of its own, as opposed to a member reported empty.
async fn described_iam_role(router: &MultiServiceRouter, workspace_id: &str) -> Option<String> {
    let workspace = describe_one(router, workspace_id).await;
    match workspace.get("IamProperties") {
        None | Some(Value::Null) => None,
        Some(properties) => Some(
            properties["WorkspaceIamRoleArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {workspace_id}: IamProperties carries the role ARN, got {properties:?}")
                })
                .to_string(),
        ),
    }
}

/// The DEFAULT role stored for the directory `directory_id` names.
///
/// Read from the store the handlers share rather than over the wire, because the one
/// operation that reports it (`DescribeWorkspaceDirectories`, through
/// `WorkspaceDirectory$IamProperties`) is still a scaffold stub.
fn stored_directory_role(
    engine: &Arc<engine::InMemoryEngine>,
    directory_id: &str,
) -> Option<String> {
    let state = service_state(&**engine).expect("the WorkSpaces state store");
    let guard = state.lock();
    guard
        .directory(directory_id)
        .unwrap_or_else(|| panic!("case {directory_id}: the directory is registered"))
        .iam_role_arn
        .clone()
}

/// A create request for one WorkSpace of the IAM cases, carrying `role_arn` as the role
/// the WorkSpace is to have of its own when one is named.
fn iam_create_request(directory_id: &str, user_name: &str, role_arn: Option<&str>) -> Value {
    let mut request = json!({
        "DirectoryId": directory_id,
        "UserName": user_name,
        "BundleId": "wsb-amznstandard",
    });
    if let Some(arn) = role_arn {
        request["IamProperties"] = json!({ "WorkspaceIamRoleArn": arn });
    }
    request
}

/// A WorkSpace's OWN role, over the set of roles a request can name: asked for at create,
/// replaced, removed, and set again on a WorkSpace that holds none — each read back
/// through `DescribeWorkspaces`.
#[tokio::test]
async fn a_workspaces_own_iam_role_is_set_replaced_removed_and_reported() {
    let (router, _engine) = emulator_with_engine();
    let directory_id = "d-1234567890";
    register_directory(&router, directory_id).await;

    let roles = iam_role_arn_table();
    for (index, (how, role_arn)) in roles.iter().enumerate() {
        // Created WITH a role of its own: "the IAM role to associate with the
        // WorkSpace", so the WorkSpace holds it from the create onwards.
        let workspace_id = create_one(
            &router,
            &iam_create_request(
                directory_id,
                &format!("iam-user-{index}"),
                Some(role_arn.as_str()),
            ),
        )
        .await;
        let reported = described_iam_role(&router, &workspace_id).await;
        assert_eq!(
            reported.as_deref(),
            Some(role_arn.as_str()),
            "case {how:?}: the created WorkSpace reports the role the create asked for, \
             got {reported:?}"
        );

        // Replaced: a role named for a resource that already holds one takes its place,
        // and only one role is ever reported.
        let replacement = &roles[(index + 1) % roles.len()].1;
        modify_iam_role(&router, &workspace_id, Some(replacement.as_str())).await;
        let reported = described_iam_role(&router, &workspace_id).await;
        assert_eq!(
            reported.as_deref(),
            Some(replacement.as_str()),
            "case {how:?}: a role associated over an existing one replaces it, got {reported:?}"
        );

        // Removed: the member goes ABSENT rather than reporting an empty role, and a
        // second removal is accepted and leaves the WorkSpace without one.
        for round in ["removed", "removed again"] {
            modify_iam_role(&router, &workspace_id, None).await;
            let reported = described_iam_role(&router, &workspace_id).await;
            assert_eq!(
                reported, None,
                "case {how:?} ({round}): a WorkSpace with no role of its own reports no \
                 IamProperties, got {reported:?}"
            );
        }

        // ... and a role can be associated again with a WorkSpace that holds none.
        modify_iam_role(&router, &workspace_id, Some(role_arn.as_str())).await;
        let reported = described_iam_role(&router, &workspace_id).await;
        assert_eq!(
            reported.as_deref(),
            Some(role_arn.as_str()),
            "case {how:?}: a role associated after a removal is reported, got {reported:?}"
        );
    }

    // A create that omits the member leaves the WorkSpace without a role of its own:
    // "omit this member to have the WorkSpace use the default role of its directory".
    let bare = create_one(
        &router,
        &iam_create_request(directory_id, "iam-user-none", None),
    )
    .await;
    let reported = described_iam_role(&router, &bare).await;
    assert_eq!(
        reported, None,
        "case \"a create naming no IamProperties\": the WorkSpace has no role of its own, \
         got {reported:?}"
    );
}

/// A DIRECTORY's default role, over both identifier forms a directory carries: it is
/// stored on the directory and changes no WorkSpace's own role.
#[tokio::test]
async fn a_directory_default_iam_role_is_stored_apart_from_a_workspaces_own_role() {
    let (router, engine) = emulator_with_engine();
    let roles = iam_role_arn_table();
    let own_role = roles[0].1.as_str();
    let default_role = roles[2].1.as_str();

    // Both forms the model's `DirectoryId` admits
    // (`^(d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$)$`), so the rule is not keyed to one.
    for (index, directory_id) in ["d-00000000cd", "wsd-abcdef0124"].iter().enumerate() {
        register_directory(&router, directory_id).await;
        let with_own = create_one(
            &router,
            &iam_create_request(directory_id, &format!("own-{index}"), Some(own_role)),
        )
        .await;
        let without_own = create_one(
            &router,
            &iam_create_request(directory_id, &format!("default-{index}"), None),
        )
        .await;

        modify_iam_role(&router, directory_id, Some(default_role)).await;

        // What the change wrote: the directory's own default role.
        let stored = stored_directory_role(&engine, directory_id);
        assert_eq!(
            stored.as_deref(),
            Some(default_role),
            "case {directory_id}: the directory holds the default role that was set, \
             got {stored:?}"
        );
        // What it did NOT write: either WorkSpace's own role. The directory's default is
        // reported by the directory, and `Workspace$IamProperties` "is absent when the
        // WorkSpace has no role of its own".
        let reported = described_iam_role(&router, &with_own).await;
        assert_eq!(
            reported.as_deref(),
            Some(own_role),
            "case {directory_id}: a WorkSpace with a role of its own keeps it, got {reported:?}"
        );
        let reported = described_iam_role(&router, &without_own).await;
        assert_eq!(
            reported, None,
            "case {directory_id}: a WorkSpace with no role of its own reports none rather \
             than the directory's default, got {reported:?}"
        );

        // Removing the directory's default takes it off the directory and, again, leaves
        // the WorkSpaces' own roles alone.
        modify_iam_role(&router, directory_id, None).await;
        let stored = stored_directory_role(&engine, directory_id);
        assert_eq!(
            stored, None,
            "case {directory_id}: the removed default role is gone, got {stored:?}"
        );
        let reported = described_iam_role(&router, &with_own).await;
        assert_eq!(
            reported.as_deref(),
            Some(own_role),
            "case {directory_id}: removing the directory default leaves a WorkSpace's own \
             role, got {reported:?}"
        );
    }
}

/// Every IAM-role change this service cannot apply: an identifier naming no resource of
/// its class, and a request that asks for no change or for two at once. None of them
/// writes anything.
#[tokio::test]
async fn an_iam_role_change_this_service_cannot_apply_is_refused() {
    let (router, engine) = emulator_with_engine();
    let directory_id = "d-1234567890";
    register_directory(&router, directory_id).await;
    let role_arn = iam_role_arn_table()[0].1.clone();

    // A WorkSpace holding a role that no case below names: every refusal is about the
    // request, and the role it holds is what proves nothing was written.
    let bystander = create_one(
        &router,
        &iam_create_request(directory_id, "iam-bystander", Some(role_arn.as_str())),
    )
    .await;

    // A WorkSpace whose termination the clock already owes is no longer a resource a
    // role can be set on.
    let doomed = create_one(
        &router,
        &iam_create_request(directory_id, "iam-doomed", None),
    )
    .await;
    let (status, body) = call(
        &router,
        "TerminateWorkspaces",
        &json!({ "TerminateWorkspaceRequests": [{ "WorkspaceId": &doomed }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"terminating a WorkSpace\": must answer 200, body {body:?}"
    );
    settle(&engine);

    // (case, request, error code, the sentence the refusal carries)
    let mut rows: Vec<(String, Value, &str, Option<&str>)> = Vec::new();
    // An identifier of each class, in the shortest and the longest form its pattern
    // admits: `WorkspaceIamResourceId` is
    // `^(d-[0-9a-f]{8,63}|wsd-[0-9a-z]{8,63}|ws-[0-9a-z]{8,63})$`.
    let classes: [(&str, &str, &str, &str); 3] = [
        ("a WorkSpace", "ws-", "z", MESSAGE_WORKSPACE_NOT_FOUND),
        ("a directory", "d-", "f", MESSAGE_DIRECTORY_NOT_FOUND),
        (
            "a WorkSpaces-identified directory",
            "wsd-",
            "z",
            MESSAGE_DIRECTORY_NOT_FOUND,
        ),
    ];
    for (class, prefix, longest, message) in classes {
        for (form, suffix) in [
            ("the shortest id its pattern admits", "00000000".to_string()),
            ("the longest id its pattern admits", longest.repeat(63)),
        ] {
            let resource_id = format!("{prefix}{suffix}");
            rows.push((
                format!("associating a role with {class}, {form}, that is not stored"),
                json!({ "ResourceId": &resource_id, "WorkspaceIamRoleArn": &role_arn }),
                "ResourceNotFoundException",
                Some(message),
            ));
            rows.push((
                format!("removing the role of {class}, {form}, that is not stored"),
                json!({
                    "ResourceId": &resource_id,
                    "PropertiesToDelete": [DELETABLE_IAM_PROPERTY_ROLE_ARN],
                }),
                "ResourceNotFoundException",
                Some(message),
            ));
        }
    }
    rows.push((
        "associating a role with a WorkSpace already terminated".to_string(),
        json!({ "ResourceId": &doomed, "WorkspaceIamRoleArn": &role_arn }),
        "ResourceNotFoundException",
        Some(MESSAGE_WORKSPACE_NOT_FOUND),
    ));
    // A modify carries the change it asks for: naming neither member asks for none, and
    // naming both asks to associate a role and remove it in one request — the member doc
    // says to "omit this member when you are removing the role with PropertiesToDelete".
    rows.push((
        "a request naming neither the role to associate nor the property to remove"
            .to_string(),
        json!({ "ResourceId": &bystander }),
        "InvalidParameterValuesException",
        None,
    ));
    rows.push((
        "a request whose PropertiesToDelete is empty".to_string(),
        json!({ "ResourceId": &bystander, "PropertiesToDelete": [] }),
        "InvalidParameterValuesException",
        None,
    ));
    rows.push((
        "a request naming a role to associate and the property to remove".to_string(),
        json!({
            "ResourceId": &bystander,
            "WorkspaceIamRoleArn": &role_arn,
            "PropertiesToDelete": [DELETABLE_IAM_PROPERTY_ROLE_ARN],
        }),
        "InvalidParameterValuesException",
        None,
    ));

    for (case, request, expected_code, expected_message) in &rows {
        let (status, body) = call(&router, "ModifyWorkspaceIamProperties", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the refusal is an HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            &error_code(&body),
            expected_code,
            "case {case:?}: expected a {expected_code}, got {body}"
        );
        let message = body["message"]
            .as_str()
            .or_else(|| body["Message"].as_str())
            .unwrap_or_default()
            .to_string();
        match expected_message {
            // A not-found refusal carries the class's own fixed sentence, and the
            // identifier the caller sent travels in the shape's `ResourceId` member.
            Some(expected) => {
                assert_eq!(
                    &message, expected,
                    "case {case:?}: expected the sentence {expected:?}, got {message:?}"
                );
                assert_eq!(
                    body["ResourceId"].as_str(),
                    request["ResourceId"].as_str(),
                    "case {case:?}: the refusal reports the ResourceId it was asked about, \
                     got {body}"
                );
            }
            // A combination refusal names the members it is about, so a client can tell
            // which one to change.
            None => {
                for member in ["WorkspaceIamRoleArn", "PropertiesToDelete"] {
                    assert!(
                        message.contains(member),
                        "case {case:?}: the refusal names {member}, got {message:?}"
                    );
                }
            }
        }
    }

    // Nothing any refused request named was written: the bystander still holds the role
    // it was created with.
    let reported = described_iam_role(&router, &bystander).await;
    assert_eq!(
        reported.as_deref(),
        Some(role_arn.as_str()),
        "case \"after every refusal\": the stored role is untouched, got {reported:?}"
    );
}
