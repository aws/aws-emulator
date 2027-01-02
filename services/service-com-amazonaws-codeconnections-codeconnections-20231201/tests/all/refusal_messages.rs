// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal, over the wire.
//!
//! THE RULE: a CodeConnections refusal carries the FIXED template of the case it
//! refuses, interpolated only from the request and from the resource the service already
//! holds — never a sentence this emulator authored, and never a value AWS leaves out. The
//! refusals of the Git-sync surface (repository links and sync configurations) carry one
//! thing more: the service framework appends
//! ` (Service: CodeConnections; Status Code: <status>; Error Code: <exception>; Request ID: <id>; Proxy: null)`
//! to the message, whose request id is the only per-run field; the connection surface's
//! refusals are the bare sentence.
//!
//! Each test asserts the rule over a TABLE spanning what its template generalises over —
//! which ARN form resolved to nothing, which id, which owner/repository, which resource
//! name, which region the caller signed for. The case each recorded unit cited is one row
//! of its table.
//!
//! Every request goes through the real `MultiServiceRouter` dispatch, reusing the
//! `connection_lifecycle` suite's helpers, so these tests exercise the same path a signed
//! SDK request takes.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codeconnections_codeconnections_20231201::state::MAX_TAGS_PER_RESOURCE;

use super::connection_lifecycle::{REGION, call, call_signed_for, create, router};
use super::git_sync::{SYNC_TYPE, error_code, role_arn};
use super::host_association::{create_plain_host, host_not_found_message};

/// The per-resource cap the tagging surface holds a resource to: the published AWS
/// restriction of 50 user tags per resource, which the refusal below names.
const USER_TAG_CAP: usize = 50;

/// The sentence the tagging surface answers for a request that would leave a resource
/// past the tag cap, written out as the LITERAL the recorded service returns rather than
/// read off the implementation's own constant, so rewording that constant fails this
/// suite.
const TAG_CAP_MESSAGE: &str = "The resultant tag set must not have more than 50 user tags.";

/// The sentence the sync-blocker surface answers for a blocker id that resolves to no
/// blocker of the addressed resource. A literal, for the reason above — including the
/// SPACE the fixed text ends with, which is why this is written as a concatenation the
/// formatter cannot trim.
fn sync_blocker_does_not_exist_message(blocker_id: &str) -> String {
    format!("Sync blocker with id {blocker_id} does not exist") + " "
}

/// The sentence CodeConnections answers for an ARN that resolves to no CONNECTION,
/// written out as the LITERAL the recorded service returns rather than read off the
/// implementation's own constant, so rewording that constant fails this suite. It is all fixed
/// text: the `ConnectionArn` the request supplied reaches no part of it.
fn connection_not_found_message(_connection_arn: &str) -> String {
    "No connection exists with the ARN".to_string()
}

/// The sentence the ARN-addressed tagging surface answers for an ARN of neither kind — a
/// repository-link ARN naming no link, say.
fn resource_not_found_message(resource_arn: &str) -> String {
    format!("Resource not found. Verify the resource ARN and try again: {resource_arn}")
}

/// The expression the modelled `ConnectionArn` holds every connection-ARN member to
/// (`smithy_query(query="operation", operation="GetConnection")`), with the `^` / `$` pair
/// a clause drops. Written out as a LITERAL rather than read off the implementation's own
/// constant, so rewording that constant fails this suite.
const CONNECTION_ARN_EXPRESSION: &str = r"arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+";

/// The message a connection-ARN member that is not a connection ARN is refused with at the
/// BOUNDARY: the validation dialect's one clause, naming the member path the framework
/// spells and the expression above. `validation_message_rules.rs` owns that dialect; this
/// is the one clause the rows below need.
fn not_a_connection_arn_message() -> String {
    format!(
        "1 validation error detected: Value at 'connectionArn' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {CONNECTION_ARN_EXPRESSION}"
    )
}

/// The published maximum length of the modeled `ResourceName` (`length 1..100`, from
/// `smithy_query(query="shape", shape="ResourceName")`).
const RESOURCE_NAME_MAX_LEN: usize = 100;

/// The published bounds of the modeled `OwnerId` (1..255) and `RepositoryName` (1..128),
/// from `smithy_query(query="operation", operation="CreateRepositoryLink")`.
const OWNER_ID_MAX_LEN: usize = 255;
const REPOSITORY_NAME_MAX_LEN: usize = 128;

/// The fields of the service-framework tail, in the order the framework writes them.
const TAIL_FIELDS: &[&str] = &["Service", "Status Code", "Error Code", "Request ID", "Proxy"];

/// The HTTP status every modelled client error of this service arrives with: the
/// client-error status of the RPC protocol it speaks, which is NOT the `@httpError` the
/// error shape records and NOT the status the framework tail STATES inside the message.
/// `modeled_error_wire_status.rs` asserts that rule on its own; here it is the status
/// each refusal below is read at.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The emulator's canonical account id — the account every refusal of this service
/// reports the lookup as having been made in.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// The message a refused response carries.
fn refusal_message(case: &str, body: &serde_json::Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carries no message, got {body}"))
        .to_string()
}

/// What one framework tail states, split out of the message it was appended to.
struct FrameworkTail {
    /// The message BEFORE the tail: the template body.
    body: String,
    /// The `Status Code` field, as written.
    status_code: String,
    /// The `Error Code` field: the exception the framework names.
    error_code: String,
    /// The `Request ID` field: the one per-run value in the message.
    request_id: String,
}

/// Assert `id` is the 8-4-4-4-12 lowercase-hex version-4 UUID a request id is.
fn assert_request_id_shaped(case: &str, id: &str) {
    let groups: Vec<&str> = id.split('-').collect();
    assert_eq!(
        groups.iter().map(|group| group.len()).collect::<Vec<_>>(),
        vec![8, 4, 4, 4, 12],
        "case {case:?}: expected an 8-4-4-4-12 request id, got {id:?}"
    );
    assert!(
        groups.iter().all(|group| group
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (byte.is_ascii_lowercase() && byte.is_ascii_hexdigit()))),
        "case {case:?}: expected lowercase hex in every group, got {id:?}"
    );
    assert!(
        groups[2].starts_with('4'),
        "case {case:?}: expected a version-4 request id, got {id:?}"
    );
}

/// Split a refusal message into its template body and the framework tail's fields,
/// asserting the tail has exactly the shape the framework writes it in.
fn split_framework_tail(case: &str, message: &str) -> FrameworkTail {
    let at = message.find(" (Service: ").unwrap_or_else(|| {
        panic!("case {case:?}: expected a framework tail, got {message:?}")
    });
    let (body, tail) = message.split_at(at);
    let inner = tail
        .strip_prefix(" (")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_else(|| panic!("case {case:?}: the tail is not parenthesised: {message:?}"));
    let fields: Vec<&str> = inner.split("; ").collect();
    assert_eq!(
        fields.len(),
        TAIL_FIELDS.len(),
        "case {case:?}: expected {} tail fields, got {fields:?}",
        TAIL_FIELDS.len()
    );
    let values: Vec<String> = fields
        .iter()
        .zip(TAIL_FIELDS)
        .map(|(field, name)| {
            field
                .strip_prefix(&format!("{name}: "))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the tail field {name:?}, got {field:?}")
                })
                .to_string()
        })
        .collect();
    assert_eq!(
        values[0], "CodeConnections",
        "case {case:?}: the tail must name this service, got {message:?}"
    );
    assert_eq!(
        values[4], "null",
        "case {case:?}: the tail's Proxy field is null, got {message:?}"
    );
    assert_request_id_shaped(case, &values[3]);
    FrameworkTail {
        body: body.to_string(),
        status_code: values[1].clone(),
        error_code: values[2].clone(),
        request_id: values[3].clone(),
    }
}

/// Assert one refusal of the Git-sync surface: the HTTP status, the wire error code, the
/// template body, and the tail's own status and exception name. Returns the tail's
/// request id, so a caller can assert two refusals name two different requests.
///
/// `expect_tail_status` is the status the MESSAGE's tail states — a field of the recorded
/// text, which is the `@httpError` of the error shape — while the response itself carries
/// [`CLIENT_ERROR_STATUS`]. The two are deliberately different values.
fn assert_tailed_refusal(
    case: &str,
    status: u16,
    body: &serde_json::Value,
    expect_tail_status: u16,
    expect_wire_code: &str,
    expect_body: &str,
    expect_tail_code: &str,
) -> String {
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        expect_wire_code,
        "case {case:?}: expected {expect_wire_code}, got {body}"
    );
    let message = refusal_message(case, body);
    let tail = split_framework_tail(case, &message);
    assert_eq!(
        tail.body, expect_body,
        "case {case:?}: expected the message body {expect_body:?}, got {:?}",
        tail.body
    );
    assert_eq!(
        tail.status_code,
        expect_tail_status.to_string(),
        "case {case:?}: the tail must state {expect_tail_status}, got {message:?}"
    );
    assert_eq!(
        tail.error_code, expect_tail_code,
        "case {case:?}: expected the tail exception {expect_tail_code:?}, got {message:?}"
    );
    tail.request_id
}

/// Assert one refusal of the connection surface: the status, the wire code, and the exact
/// sentence — with no framework tail, and with nothing of the request in the text but
/// `must_echo`, the identifier the sentence's template names, where it names one at all; a
/// sentence that is ALL fixed text passes `None` and is held to naming nothing of the request.
fn assert_bare_refusal(
    case: &str,
    status: u16,
    body: &serde_json::Value,
    expect_status: u16,
    expect_wire_code: &str,
    expect_message: &str,
    must_echo: Option<&str>,
) {
    assert_eq!(
        status, expect_status,
        "case {case:?}: expected HTTP {expect_status}, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        expect_wire_code,
        "case {case:?}: expected {expect_wire_code}, got {body}"
    );
    let message = refusal_message(case, body);
    assert_eq!(
        message, expect_message,
        "case {case:?}: expected the message {expect_message:?}, got {message:?}"
    );
    match must_echo {
        Some(echoed) => assert!(
            message.contains(echoed),
            "case {case:?}: the refusal must name {echoed:?}, got {message:?}"
        ),
        None => assert!(
            !message.contains("arn:"),
            "case {case:?}: this refusal is all fixed text and names no ARN, got {message:?}"
        ),
    }
    assert!(
        !message.contains("(Service:"),
        "case {case:?}: this refusal carries no framework tail, got {message:?}"
    );
}

/// Assert the refusal a connection-ARN member that is NOT a connection ARN draws: the
/// modelled `ConnectionArn` `@pattern` is the connection-scoped expression, so a
/// well-formed ARN of another resource kind is refused at the boundary — in the validation
/// dialect, without reaching the handler and so without reporting a connection either way.
fn assert_not_a_connection_arn(case: &str, status: u16, body: &serde_json::Value) {
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body}"
    );
    let message = refusal_message(case, body);
    let expected = not_a_connection_arn_message();
    assert_eq!(
        message, expected,
        "case {case:?}: expected the clause {expected:?}, got {message:?}"
    );
    assert!(
        body["Connection"].is_null(),
        "case {case:?}: a refused request reports no connection, got {body}"
    );
}

/// Create a connection and a repository link on it, returning the link's
/// `(RepositoryLinkId, RepositoryLinkArn)`.
///
/// `git_sync::create_link` hands back the CONNECTION's ARN; the templates asserted here
/// name the LINK's, so this helper reports that instead.
async fn create_link(
    router: &MultiServiceRouter,
    index: usize,
    owner_id: &str,
    repository_name: &str,
) -> (String, String) {
    let connection_arn = create(router, &format!("link-conn-{index}"), "GitHub").await;
    let (status, body) = call(
        router,
        "CreateRepositoryLink",
        serde_json::json!({
            "ConnectionArn": connection_arn,
            "OwnerId": owner_id,
            "RepositoryName": repository_name,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {owner_id:?}/{repository_name:?}: expected 200 from CreateRepositoryLink, \
         got {status} {body}"
    );
    let info = &body["RepositoryLinkInfo"];
    let id = info["RepositoryLinkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateRepositoryLink returned no RepositoryLinkId: {body}"))
        .to_string();
    let arn = info["RepositoryLinkArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateRepositoryLink returned no RepositoryLinkArn: {body}"))
        .to_string();
    (id, arn)
}

/// Create a sync configuration for `resource_name` against `repository_link_id`.
async fn create_sync_configuration(
    router: &MultiServiceRouter,
    repository_link_id: &str,
    resource_name: &str,
) {
    let (status, body) = call(
        router,
        "CreateSyncConfiguration",
        serde_json::json!({
            "Branch": "main",
            "ConfigFile": "stack.yaml",
            "RepositoryLinkId": repository_link_id,
            "ResourceName": resource_name,
            "RoleArn": role_arn("git-sync"),
            "SyncType": SYNC_TYPE,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {resource_name:?}: expected 200 from CreateSyncConfiguration, got {status} {body}"
    );
}

/// CAUSE 1 — every connection-addressed refusal states the service's one sentence for an ARN
/// that resolves to no connection: `No connection exists with the ARN`, which is all fixed text
/// and carries no part of the request.
///
/// The rows are the ways an ARN can fail to name a connection this service holds: an id
/// never minted, a connection that was deleted, a live connection's id in another region,
/// account or partition, the legacy `codestar-connections` namespace, and ARNs of the other
/// resource kinds this service mints. `GetConnection` and `DeleteConnection` address a
/// CONNECTION through the modelled `ConnectionArn`, whose `@pattern` is the
/// connection-scoped expression, so a row that expression ADMITS is resolved by the handler
/// and refused with that sentence, whatever the ARN it was handed, while a row it
/// does not admit (a host or repository-link ARN) never reaches the handler and is refused
/// at the boundary in the validation dialect — the fourth column of each row.
/// `ListTagsForResource` is addressed by RESOURCE ARN, which the model holds to the generic
/// `AmazonResourceName`, so it resolves a connection, a host or a repository link and
/// answers in the wording of the kind the ARN names — the third column.
#[tokio::test]
async fn an_unresolvable_connection_arn_is_refused_with_the_services_sentence() {
    let router = router();
    let live = create(&router, "live-connection", "GitHub").await;
    let doomed = create(&router, "doomed-connection", "Bitbucket").await;
    let live_host = create_plain_host(&router, "live-host", "GitHubEnterpriseServer").await;
    let (status, body) = call(
        &router,
        "DeleteConnection",
        serde_json::json!({ "ConnectionArn": doomed }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the first DeleteConnection must succeed, got {status} {body}"
    );

    let account = account();
    let absent_host = live_host.replace("host/", "host/00000000-1111-2222-3333-4444");
    let absent_link = format!(
        "arn:aws:codeconnections:{REGION}:{account}:repository-link/11111111-2222-3333-4444-555555555555"
    );
    // (case, the ARN, the message `ListTagsForResource` answers for it, whether the
    // modelled `ConnectionArn` expression admits it)
    let never_minted = format!(
        "arn:aws:codeconnections:{REGION}:{account}:connection/00000000-1111-2222-3333-444444444444"
    );
    let other_region = live.replace(REGION, "ca-central-1");
    let other_account = live.replace(account, "314159265358");
    let other_partition = live.replace("arn:aws:", "arn:aws-us-gov:");
    let legacy_namespace = live.replace("codeconnections", "codestar-connections");
    let rows: Vec<(&str, String, String, bool)> = vec![
        (
            "a connection id this store never minted",
            never_minted.clone(),
            connection_not_found_message(&never_minted),
            true,
        ),
        (
            "the ARN of a connection that was deleted",
            doomed.clone(),
            connection_not_found_message(&doomed),
            true,
        ),
        (
            "a live connection's id in another region",
            other_region.clone(),
            connection_not_found_message(&other_region),
            true,
        ),
        (
            "a live connection's id in another account",
            other_account.clone(),
            connection_not_found_message(&other_account),
            true,
        ),
        (
            "a live connection's id in the aws-us-gov partition",
            other_partition.clone(),
            connection_not_found_message(&other_partition),
            true,
        ),
        (
            "a live connection's id in the legacy codestar-connections namespace",
            legacy_namespace.clone(),
            connection_not_found_message(&legacy_namespace),
            true,
        ),
        (
            "a host ARN this store holds no host for",
            absent_host.clone(),
            host_not_found_message(&absent_host),
            false,
        ),
        (
            "a repository-link ARN this store holds no link for",
            absent_link.clone(),
            resource_not_found_message(&absent_link),
            false,
        ),
    ];

    for (label, arn, tagging_message, admitted) in &rows {
        let (status, body) = call(
            &router,
            "GetConnection",
            serde_json::json!({ "ConnectionArn": arn }),
        )
        .await;
        if *admitted {
            assert_bare_refusal(
                &format!("GetConnection: {label}"),
                status,
                &body,
                CLIENT_ERROR_STATUS,
                "ResourceNotFoundException",
                &connection_not_found_message(arn),
                None,
            );
        } else {
            assert_not_a_connection_arn(&format!("GetConnection: {label}"), status, &body);
        }

        let (status, body) = call(
            &router,
            "ListTagsForResource",
            serde_json::json!({ "ResourceArn": arn }),
        )
        .await;
        let case = format!("ListTagsForResource: {label}");
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS} for an ARN that resolves to \
             nothing, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body}"
        );
        let message = refusal_message(&case, &body);
        assert_eq!(
            &message, tagging_message,
            "case {case:?}: expected the sentence of the kind the ARN names, got {message:?}"
        );
        assert!(
            !message.contains("(Service:"),
            "case {case:?}: this refusal carries no framework tail, got {message:?}"
        );

        let (status, body) = call(
            &router,
            "DeleteConnection",
            serde_json::json!({ "ConnectionArn": arn }),
        )
        .await;
        if *admitted {
            assert_bare_refusal(
                &format!("DeleteConnection: {label}"),
                status,
                &body,
                CLIENT_ERROR_STATUS,
                "ResourceNotFoundException",
                &connection_not_found_message(arn),
                None,
            );
        } else {
            assert_not_a_connection_arn(&format!("DeleteConnection: {label}"), status, &body);
        }
    }

    // The rows above are absence, not a blanket refusal: the live connection still reads
    // back and still reports its tags, and so does the live host.
    for operation in ["GetConnection", "ListTagsForResource"] {
        let member = if operation == "GetConnection" {
            "ConnectionArn"
        } else {
            "ResourceArn"
        };
        let (status, body) = call(&router, operation, serde_json::json!({ member: live })).await;
        assert_eq!(
            status, 200,
            "case {operation:?} on the live connection: expected 200, got {status} {body}"
        );
    }
    let (status, body) = call(
        &router,
        "ListTagsForResource",
        serde_json::json!({ "ResourceArn": live_host }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTagsForResource on the live host: expected 200, got {status} {body}"
    );
}

/// CAUSE 2 — the repository-link surface words a `RepositoryLinkId` that resolves to no
/// link with the service's template AND the framework tail, under the label of the
/// absence it is: a link this account HELD and deleted is reported as that link's `uuid`,
/// an id the account has no record of as a bare `UUID`.
///
/// Rows span the id forms the modeled `RepositoryLinkId` pattern admits (lowercase and
/// uppercase hex, the all-zero id), which the account never held, plus the ids of two
/// links that were deleted — so each label is asserted over more than one id. Both
/// operations that resolve an id — `GetRepositoryLink` and `UpdateRepositoryLink` —
/// answer it the same way, and every answer names a different request.
#[tokio::test]
async fn a_repository_link_id_that_resolves_to_nothing_is_refused_with_the_framework_tail() {
    let router = router();
    let (live_id, _live_arn) = create_link(&router, 0, "acme", "service").await;
    let (deleted_id, _) = create_link(&router, 1, "acme", "retired").await;
    let (also_deleted_id, _) = create_link(&router, 2, "contoso", "infra/platform").await;
    for id in [&deleted_id, &also_deleted_id] {
        let (status, body) = call(
            &router,
            "DeleteRepositoryLink",
            serde_json::json!({ "RepositoryLinkId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "deleting an unreferenced link must succeed, got {status} {body}"
        );
    }

    // (case, the id, whether this account held a link of that id and deleted it)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a lowercase id this store never minted",
            "00000000-1111-2222-3333-444444444444".to_string(),
            false,
        ),
        (
            "an uppercase-hex id the pattern also admits",
            "AABBCCDD-EEFF-0011-2233-445566778899".to_string(),
            false,
        ),
        (
            "the all-zero id",
            "00000000-0000-0000-0000-000000000000".to_string(),
            false,
        ),
        ("the id of a link that was deleted", deleted_id.clone(), true),
        (
            "the id of a second link that was deleted",
            also_deleted_id.clone(),
            true,
        ),
    ];

    let mut request_ids: Vec<String> = Vec::new();
    for (label, id, held_before) in &rows {
        // The label is the one the service reports that absence under — written out as
        // the two literals the recorded service returns, not read off the
        // implementation's own constant.
        let absence_label = if *held_before { "uuid" } else { "UUID" };
        let expected = format!(
            "Repository not found for accountId: {} and {absence_label}: {id}",
            account()
        );
        for operation in ["GetRepositoryLink", "UpdateRepositoryLink"] {
            let (status, body) = call(
                &router,
                operation,
                serde_json::json!({ "RepositoryLinkId": id }),
            )
            .await;
            request_ids.push(assert_tailed_refusal(
                &format!("{operation}: {label}"),
                status,
                &body,
                404,
                "ResourceNotFoundException",
                &expected,
                "ResourceNotFoundException",
            ));
            assert!(
                body["RepositoryLinkInfo"].is_null(),
                "case {label:?}: a refused {operation} reports no link, got {body}"
            );
        }
    }

    // Each refusal names its OWN request: the tail's request id is the one per-run field.
    let mut distinct = request_ids.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        request_ids.len(),
        "every refusal names a fresh request id, got {request_ids:?}"
    );

    // And the live link still resolves, so the refusals above are absence.
    let (status, body) = call(
        &router,
        "GetRepositoryLink",
        serde_json::json!({ "RepositoryLinkId": live_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the live link must still resolve, got {status} {body}"
    );
}

/// CAUSE 3 — a `CreateRepositoryLink` for a triple that is already linked is refused
/// with the ARN of the link that holds it — in this surface's own ARN service namespace,
/// the legacy `codestar-connections` one — plus the 409 tail.
///
/// Rows differ in the owner and repository the link names — each published bound of
/// `OwnerId` (1..255) and `RepositoryName` (1..128), a nested name, and a provider the
/// recorded unit did not cite — because the template interpolates the EXISTING LINK's ARN
/// and nothing of the request: the same refusal whatever the triple was.
#[tokio::test]
async fn a_duplicate_repository_link_is_refused_with_the_existing_links_arn() {
    let router = router();

    let rows: Vec<(&str, String, String)> = vec![
        (
            "a plain owner and repository",
            "acme".to_string(),
            "service".to_string(),
        ),
        (
            "owner and repository at their published minimum length",
            "o".to_string(),
            "r".to_string(),
        ),
        (
            "owner and repository at their published maximum length",
            "o".repeat(OWNER_ID_MAX_LEN),
            "r".repeat(REPOSITORY_NAME_MAX_LEN),
        ),
        (
            "a nested repository name",
            "contoso".to_string(),
            "infra/platform".to_string(),
        ),
    ];

    for (index, (label, owner_id, repository_name)) in rows.iter().enumerate() {
        let connection_arn = create(&router, &format!("dup-conn-{index}"), "GitHub").await;
        let create_body = serde_json::json!({
            "ConnectionArn": connection_arn,
            "OwnerId": owner_id,
            "RepositoryName": repository_name,
        });
        let (status, first) = call(&router, "CreateRepositoryLink", create_body.clone()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from the first CreateRepositoryLink, got {status} {first}"
        );
        let existing_arn = first["RepositoryLinkInfo"]["RepositoryLinkArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no RepositoryLinkArn: {first}"))
            .to_string();
        let existing_id = first["RepositoryLinkInfo"]["RepositoryLinkId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no RepositoryLinkId: {first}"))
            .to_string();

        let (status, body) = call(&router, "CreateRepositoryLink", create_body).await;
        // The ARN the refusal states is the existing link's, in the LEGACY service
        // namespace this surface words a repository-link resource in — written out as the
        // literal the recorded service returns, not as the stored ARN (which the API
        // hands back in the current namespace).
        let expected_arn = format!(
            "arn:aws:codestar-connections:{REGION}:{}:repository-link/{existing_id}",
            account()
        );
        assert_tailed_refusal(
            label,
            status,
            &body,
            409,
            "ResourceAlreadyExistsException",
            &format!("RepoConfiguration already exists. Arn: {expected_arn}"),
            "ResourceAlreadyExistsException",
        );
        assert_ne!(
            expected_arn, existing_arn,
            "case {label:?}: the refusal's namespace is the surface's own, not the stored \
             ARN's, got {existing_arn:?}"
        );
        assert!(
            body["RepositoryLinkInfo"].is_null(),
            "case {label:?}: a refused create mints nothing, got {body}"
        );

        // The refused create left the existing link exactly as it was.
        let (status, got) = call(
            &router,
            "GetRepositoryLink",
            serde_json::json!({ "RepositoryLinkId": existing_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: the existing link must still resolve, got {status} {got}"
        );
        assert_eq!(
            got["RepositoryLinkInfo"]["RepositoryLinkArn"],
            serde_json::json!(existing_arn),
            "case {label:?}: the existing link must be unchanged, got {got}"
        );
    }
}

/// CAUSE 4 — deleting a repository link a sync configuration still references is refused
/// naming the REPOSITORY the link points at, plus the 409 tail (whose exception field is
/// the framework's `ResourceStillExistsException`, not the wire code).
///
/// Rows differ in owner, repository and the resource the configuration syncs, including
/// each published bound of `ResourceName` (1..100).
#[tokio::test]
async fn a_link_a_sync_configuration_references_is_refused_naming_its_repository() {
    let router = router();

    let rows: Vec<(&str, String, String, String)> = vec![
        (
            "a plain owner, repository and stack",
            "acme".to_string(),
            "service".to_string(),
            "OrdersStack".to_string(),
        ),
        (
            "owner, repository and resource name at their published minimum length",
            "o".to_string(),
            "r".to_string(),
            "S".to_string(),
        ),
        (
            "a nested repository name and a resource name at its published maximum length",
            "contoso".to_string(),
            "infra/platform".to_string(),
            "a".repeat(RESOURCE_NAME_MAX_LEN),
        ),
    ];

    for (index, (label, owner_id, repository_name, resource_name)) in rows.iter().enumerate() {
        let (link_id, _) = create_link(&router, index, owner_id, repository_name).await;
        create_sync_configuration(&router, &link_id, resource_name).await;

        let (status, body) = call(
            &router,
            "DeleteRepositoryLink",
            serde_json::json!({ "RepositoryLinkId": link_id }),
        )
        .await;
        assert_tailed_refusal(
            label,
            status,
            &body,
            409,
            "SyncConfigurationStillExistsException",
            &format!(
                "Cfn stack sync configurations still exist for repository \
                 {owner_id}/{repository_name}. Please delete them before retrying."
            ),
            "ResourceStillExistsException",
        );

        // The refusal guarded the link rather than removing it, and once the
        // configuration is gone the same delete succeeds.
        let (status, got) = call(
            &router,
            "GetRepositoryLink",
            serde_json::json!({ "RepositoryLinkId": link_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: the refused delete must keep the link, got {status} {got}"
        );
        let (status, removed) = call(
            &router,
            "DeleteSyncConfiguration",
            serde_json::json!({ "SyncType": SYNC_TYPE, "ResourceName": resource_name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from DeleteSyncConfiguration, got {status} {removed}"
        );
        let (status, deleted) = call(
            &router,
            "DeleteRepositoryLink",
            serde_json::json!({ "RepositoryLinkId": link_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: the unreferenced link must delete, got {status} {deleted}"
        );
    }
}

/// The message `GetSyncConfiguration` must answer for a pair holding no configuration:
/// the sync type in prose, the account, and the `configTarget` locator of the resource —
/// `cfn-stack-sync/` plus the CloudFormation stack ARN in the region the caller signed
/// for.
fn expected_missing_configuration_body(resource_name: &str, region: &str) -> String {
    let account = account();
    format!(
        "CloudFormation Stack Sync configuration not found for accountId: {account} and \
         configTarget: cfn-stack-sync/arn:aws:cloudformation:{region}:{account}:stack/{resource_name}"
    )
}

/// CAUSE 5 — `GetSyncConfiguration` for a pair with no configuration is refused with the
/// `configTarget` template and the 404 tail.
///
/// Rows span the resource-name forms the modeled `ResourceName` pattern admits and each
/// published length bound, and the region the caller signs for (the locator's ARN is
/// derived from the request, so it follows that region rather than a constant).
#[tokio::test]
async fn a_pair_with_no_sync_configuration_is_refused_with_its_config_target() {
    let rows: Vec<(&str, String)> = vec![
        ("a plain mixed-case stack name", "OrdersStack".to_string()),
        ("a name at the published minimum length", "Z".to_string()),
        (
            "a name at the published maximum length",
            "q".repeat(RESOURCE_NAME_MAX_LEN),
        ),
        (
            "a name carrying the hyphen the pattern admits",
            "orders-stack-2".to_string(),
        ),
        (
            "a name carrying the underscore the pattern admits",
            "orders_stack_3".to_string(),
        ),
        ("a name of digits and mixed case", "Stack42Beta".to_string()),
    ];

    // The region the caller signs for is part of the locator, so each row is asked in two
    // regions — the suite's own and one no other test here signs for.
    for region in [REGION, "ap-southeast-2"] {
        let router = router();
        for (label, resource_name) in &rows {
            let case = format!("{label} signed for {region}");
            let (status, body) = call_signed_for(
                &router,
                region,
                "GetSyncConfiguration",
                serde_json::json!({ "SyncType": SYNC_TYPE, "ResourceName": resource_name }),
            )
            .await;
            assert_tailed_refusal(
                &case,
                status,
                &body,
                404,
                "ResourceNotFoundException",
                &expected_missing_configuration_body(resource_name, region),
                "ResourceNotFoundException",
            );
            let message = refusal_message(&case, &body);
            assert!(
                !message.contains(SYNC_TYPE),
                "case {case:?}: the sync type is spelled out, not quoted as the wire token, \
                 got {message:?}"
            );
        }
    }
}

/// CAUSE 5, continued — the refusal is what the STORE holds, so it is the same before a
/// configuration exists and after it is deleted, and a repeated delete changes nothing:
/// only the tail's request id differs between the two reads.
#[tokio::test]
async fn deleting_a_sync_configuration_restores_the_same_missing_configuration_refusal() {
    let router = router();
    let rows = ["OrdersStack", "orders_stack_3", "Stack42Beta"];

    for (index, resource_name) in rows.iter().enumerate() {
        let expected = expected_missing_configuration_body(resource_name, REGION);

        // Before: nothing configured.
        let (status, body) = call(
            &router,
            "GetSyncConfiguration",
            serde_json::json!({ "SyncType": SYNC_TYPE, "ResourceName": resource_name }),
        )
        .await;
        let before = assert_tailed_refusal(
            &format!("before configuring {resource_name}"),
            status,
            &body,
            404,
            "ResourceNotFoundException",
            &expected,
            "ResourceNotFoundException",
        );

        // Configured: the pair reports its row.
        let (link_id, _) = create_link(&router, index, &format!("owner-{index}"), "repo").await;
        create_sync_configuration(&router, &link_id, resource_name).await;
        let (status, configured) = call(
            &router,
            "GetSyncConfiguration",
            serde_json::json!({ "SyncType": SYNC_TYPE, "ResourceName": resource_name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {resource_name:?}: the configured pair must report 200, got {status} {configured}"
        );

        // Deleted twice: the delete is idempotent and the refusal comes back unchanged.
        for attempt in 1..=2 {
            let (status, removed) = call(
                &router,
                "DeleteSyncConfiguration",
                serde_json::json!({ "SyncType": SYNC_TYPE, "ResourceName": resource_name }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {resource_name:?} delete #{attempt}: expected 200, got {status} {removed}"
            );

            let (status, body) = call(
                &router,
                "GetSyncConfiguration",
                serde_json::json!({ "SyncType": SYNC_TYPE, "ResourceName": resource_name }),
            )
            .await;
            let after = assert_tailed_refusal(
                &format!("after delete #{attempt} of {resource_name}"),
                status,
                &body,
                404,
                "ResourceNotFoundException",
                &expected,
                "ResourceNotFoundException",
            );
            assert_ne!(
                after, before,
                "case {resource_name:?} delete #{attempt}: each refusal names its own request, \
                 got {after:?} twice"
            );
        }
    }
}

/// The kinds of resource this service's tagging surface addresses by ARN.
#[derive(Debug, Clone, Copy)]
enum TaggableKind {
    Connection,
    Host,
    RepositoryLink,
}

/// Render `(key, value)` pairs as the wire `TagList`.
fn tag_list(tags: &[(String, String)]) -> serde_json::Value {
    serde_json::Value::Array(
        tags.iter()
            .map(|(key, value)| serde_json::json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// `count` distinct tags whose keys carry `prefix`.
fn tags(prefix: &str, count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| (format!("{prefix}-{index}"), format!("v{index}")))
        .collect()
}

/// Create one taggable resource of `kind` and return its ARN.
async fn create_taggable(
    router: &MultiServiceRouter,
    kind: TaggableKind,
    index: usize,
) -> String {
    match kind {
        TaggableKind::Connection => create(router, &format!("tag-cap-conn-{index}"), "GitHub").await,
        TaggableKind::Host => {
            create_plain_host(router, &format!("tag-cap-host-{index}"), "GitHubEnterpriseServer")
                .await
        }
        TaggableKind::RepositoryLink => {
            create_link(router, 900 + index, "acme", &format!("tag-cap-{index}"))
                .await
                .1
        }
    }
}

/// The tags a resource already carries, as `ListTagsForResource` reports them.
async fn reported_tags(
    router: &MultiServiceRouter,
    case: &str,
    resource_arn: &str,
) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        "ListTagsForResource",
        serde_json::json!({ "ResourceArn": resource_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListTagsForResource, got {status} {body}"
    );
    body["Tags"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One way a `TagResource` request can cross the per-resource tag cap.
struct TagCapCase {
    /// What a failing assertion names this row by.
    label: &'static str,
    /// The tags the resource carries before the refused call.
    seeded: Vec<(String, String)>,
    /// The tags the refused call carries.
    requested: Vec<(String, String)>,
}

/// A `TagResource` that would leave a resource carrying more than the per-resource tag cap
/// is refused with the surface's FIXED sentence — the whole message, with no framework
/// tail — and writes nothing.
///
/// Rows span the kinds of resource this service tags crossed with the ways a request can
/// cross the cap: one batch past it on an untagged resource, one tag past a resource
/// already at the cap, and a batch whose new keys overflow a partially tagged one. The
/// sentence is entirely fixed text, so every row must state exactly the same message.
#[tokio::test]
async fn a_tag_request_past_the_cap_is_refused_with_the_surfaces_fixed_sentence() {
    let router = router();
    assert_eq!(
        MAX_TAGS_PER_RESOURCE, USER_TAG_CAP,
        "the cap this service enforces is the cap the sentence names, got {MAX_TAGS_PER_RESOURCE}"
    );

    // The ways a request can cross the cap.
    let rows: Vec<TagCapCase> = vec![
        TagCapCase {
            label: "one batch past the cap on an untagged resource",
            seeded: Vec::new(),
            requested: tags("fresh", USER_TAG_CAP + 1),
        },
        TagCapCase {
            label: "one tag past a resource already at the cap",
            seeded: tags("seeded", USER_TAG_CAP),
            requested: tags("extra", 1),
        },
        TagCapCase {
            label: "a batch whose new keys overflow a partially tagged resource",
            seeded: tags("seeded", USER_TAG_CAP - 2),
            requested: tags("extra", 3),
        },
    ];

    for (kind_index, kind) in [
        TaggableKind::Connection,
        TaggableKind::Host,
        TaggableKind::RepositoryLink,
    ]
    .into_iter()
    .enumerate()
    {
        for (row_index, row) in rows.iter().enumerate() {
            let case = format!("{} ({kind:?})", row.label);
            let arn = create_taggable(&router, kind, kind_index * 10 + row_index).await;

            if !row.seeded.is_empty() {
                let (status, body) = call(
                    &router,
                    "TagResource",
                    serde_json::json!({ "ResourceArn": arn, "Tags": tag_list(&row.seeded) }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 seeding the resource, got {status} {body}"
                );
            }

            let (status, body) = call(
                &router,
                "TagResource",
                serde_json::json!({ "ResourceArn": arn, "Tags": tag_list(&row.requested) }),
            )
            .await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS} past the tag cap, \
                 got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "LimitExceededException",
                "case {case:?}: expected LimitExceededException, got {body}"
            );
            let message = refusal_message(&case, &body);
            assert_eq!(
                message, TAG_CAP_MESSAGE,
                "case {case:?}: expected the surface's fixed sentence, got {message:?}"
            );
            assert!(
                !message.contains("(Service:"),
                "case {case:?}: this refusal carries no framework tail, got {message:?}"
            );

            // The refusal guarded the resource rather than writing part of the batch.
            let after = reported_tags(&router, &case, &arn).await;
            assert_eq!(
                after, row.seeded,
                "case {case:?}: a refused TagResource writes nothing, got {after:?}"
            );
        }
    }
}

/// An `UpdateSyncBlocker` naming a blocker id that resolves to no blocker of the addressed
/// resource is refused with the surface's FIXED sentence — which ends with a space after
/// `does not exist` and carries no framework tail — naming the id from the request.
///
/// Rows span the id forms the modelled `Id` admits (`length 1..50`, each published bound
/// among them) crossed with the resource states that reach this refusal: the id is
/// resolved BEFORE the `(SyncType, ResourceName)` pair, so a resource with a sync
/// configuration and one with none answer alike.
#[tokio::test]
async fn an_unknown_sync_blocker_id_is_refused_with_the_surfaces_fixed_sentence() {
    let router = router();
    let (link_id, _) = create_link(&router, 70, "acme", "blocked").await;
    create_sync_configuration(&router, &link_id, "ConfiguredStack").await;

    // The published bounds of `Id` (1..50) plus id forms the recorded unit did not cite.
    let blocker_ids: Vec<String> = vec![
        "blocker-1".to_string(),
        "b".to_string(),
        "x".repeat(50),
        "BLOCKER_42".to_string(),
        "0".to_string(),
    ];

    for resource_name in ["ConfiguredStack", "UnconfiguredStack"] {
        for blocker_id in &blocker_ids {
            let case = format!("{blocker_id:?} on {resource_name}");
            let (status, body) = call(
                &router,
                "UpdateSyncBlocker",
                serde_json::json!({
                    "Id": blocker_id,
                    "SyncType": SYNC_TYPE,
                    "ResourceName": resource_name,
                    "ResolvedReason": "resolved by the test",
                }),
            )
            .await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS} for a blocker id that \
                 resolves to nothing, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "SyncBlockerDoesNotExistException",
                "case {case:?}: expected SyncBlockerDoesNotExistException, got {body}"
            );
            let message = refusal_message(&case, &body);
            assert_eq!(
                message,
                sync_blocker_does_not_exist_message(blocker_id),
                "case {case:?}: expected the surface's fixed sentence, got {message:?}"
            );
            assert!(
                message.ends_with(' '),
                "case {case:?}: the fixed text ends with a space, got {message:?}"
            );
            assert!(
                !message.contains("(Service:"),
                "case {case:?}: this refusal carries no framework tail, got {message:?}"
            );
        }
    }
}

/// Every operation that addresses a CONNECTION by ARN, and the request body that addresses
/// one with `arn`: the reader, the delete, and the three ARN-addressed tagging operations
/// whose generic `AmazonResourceName` resolves a connection ARN against the connections
/// this service holds (`smithy_query(query="digest")` — the operations whose input carries
/// a `ConnectionArn` or the generic `ResourceArn`).
fn connection_addressed_requests(arn: &str) -> Vec<(&'static str, serde_json::Value)> {
    vec![
        ("GetConnection", serde_json::json!({ "ConnectionArn": arn })),
        (
            "DeleteConnection",
            serde_json::json!({ "ConnectionArn": arn }),
        ),
        (
            "ListTagsForResource",
            serde_json::json!({ "ResourceArn": arn }),
        ),
        (
            "TagResource",
            serde_json::json!({
                "ResourceArn": arn,
                "Tags": [{ "Key": "env", "Value": "prod" }],
            }),
        ),
        (
            "UntagResource",
            serde_json::json!({ "ResourceArn": arn, "TagKeys": ["env"] }),
        ),
    ]
}

/// The fields of a connection ARN a message could echo if its template interpolated the
/// request: the whole ARN, the connection id, the account, the region and either service
/// namespace the modelled patterns admit.
fn arn_fragments<'a>(arn: &'a str, connection_id: &'a str) -> Vec<&'a str> {
    vec![
        arn,
        connection_id,
        account(),
        REGION,
        "codeconnections",
        "codestar-connections",
    ]
}

/// ONE RULE over the whole connection surface: an ARN that resolves to no connection is
/// refused with the service's single FIXED sentence, stated identically by every operation
/// that addresses a connection by ARN — so no operation words that absence its own way —
/// and carrying no part of the request, neither the ARN nor any field of it.
///
/// Rows span the ways an ARN the modelled patterns admit can resolve to no connection (an
/// id never minted, a connection that was deleted, a live connection's id in another
/// region, account or partition, the legacy `codestar-connections` namespace) crossed with
/// the id forms `connection\/[\w\-]+` admits (a UUID, a single character, an underscored
/// id). `an_unresolvable_connection_arn_is_refused_with_the_services_sentence` asserts the
/// readers' wording; this asserts that the tagging WRITERS state the same sentence and
/// that no path interpolates the request into it.
#[tokio::test]
async fn one_fixed_sentence_answers_every_connection_addressed_absence() {
    let router = router();
    let live = create(&router, "wording-live", "GitHub").await;
    let doomed = create(&router, "wording-doomed", "Bitbucket").await;
    let (status, body) = call(
        &router,
        "DeleteConnection",
        serde_json::json!({ "ConnectionArn": doomed }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the first DeleteConnection must succeed, got {status} {body}"
    );

    let account = account();
    let minted_elsewhere =
        |id: &str| format!("arn:aws:codeconnections:{REGION}:{account}:connection/{id}");
    let rows: Vec<(&str, String)> = vec![
        (
            "a connection id this store never minted",
            minted_elsewhere("7f3c1b90-2d44-4f6a-9a1e-5b8c0d2e4f61"),
        ),
        (
            "a single-character id, the shortest the pattern admits",
            minted_elsewhere("a"),
        ),
        (
            "an underscored id the pattern admits",
            minted_elsewhere("sync_stack_01"),
        ),
        (
            "the ARN of a connection that was deleted",
            doomed.clone(),
        ),
        (
            "a live connection's id in another region",
            live.replace(REGION, "ap-northeast-3"),
        ),
        (
            "a live connection's id in another account",
            live.replace(account, "314159265358"),
        ),
        (
            "a live connection's id in the aws-us-gov partition",
            live.replace("arn:aws:", "arn:aws-us-gov:"),
        ),
        (
            "a live connection's id in the legacy codestar-connections namespace",
            live.replace("codeconnections", "codestar-connections"),
        ),
    ];

    let mut stated: Vec<(String, String)> = Vec::new();
    for (label, arn) in &rows {
        let connection_id = arn
            .rsplit_once("connection/")
            .unwrap_or_else(|| panic!("case {label:?}: {arn:?} is not a connection ARN"))
            .1;
        assert!(
            !connection_id.is_empty(),
            "case {label:?}: {arn:?} names no connection id"
        );

        for (operation, request) in connection_addressed_requests(arn) {
            let case = format!("{operation}: {label}");
            let (status, body) = call(&router, operation, request).await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS} for an ARN that resolves \
                 to no connection, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {body}"
            );
            let message = refusal_message(&case, &body);
            assert_eq!(
                message,
                connection_not_found_message(arn),
                "case {case:?}: expected the service's one absence sentence, got {message:?}"
            );
            for fragment in arn_fragments(arn, connection_id) {
                assert!(
                    !message.contains(fragment),
                    "case {case:?}: the sentence is all fixed text and must not carry \
                     {fragment:?} from the request, got {message:?}"
                );
            }
            assert!(
                !message.contains("(Service:"),
                "case {case:?}: this refusal carries no framework tail, got {message:?}"
            );
            stated.push((case, message));
        }
    }

    let (first_case, first) = stated
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the table states at least one refusal"));
    for (case, message) in &stated {
        assert_eq!(
            message, &first,
            "case {case:?}: every connection-addressed absence states the one sentence \
             {first:?} that {first_case:?} stated, got {message:?}"
        );
    }

    // Absence, not a blanket refusal: the live connection still reads back and still
    // reports its tags after every row above.
    for (operation, member) in [
        ("GetConnection", "ConnectionArn"),
        ("ListTagsForResource", "ResourceArn"),
    ] {
        let (status, body) = call(&router, operation, serde_json::json!({ member: live })).await;
        assert_eq!(
            status, 200,
            "case {operation:?} on the live connection: expected 200, got {status} {body}"
        );
    }
}

/// How many `DeleteConnection` calls race for one connection, per row: a bare pair, an odd
/// few and a wider fan-out, so the rule below is asserted across contention levels rather
/// than at one arbitrary count.
const DELETE_RACER_COUNTS: &[usize] = &[2, 3, 8];

/// The same ONE sentence answers every LOSING racer of a concurrent delete: removing a
/// connection is a single atomic take of its row, so exactly one of N simultaneous
/// `DeleteConnection` calls for one ARN succeeds and every other is refused for an ARN that
/// now resolves to no connection — in the service's fixed sentence, identical to the one a
/// never-minted ARN draws, carrying no part of the request.
///
/// The row count is what this generalises over: whatever the fan-out, the winners are one
/// and the losers are worded alike. `one_fixed_sentence_answers_every_connection_addressed_absence`
/// asserts the wording over the ARN forms; this asserts it on the path where the absence is
/// produced by another caller mid-flight.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_loser_of_a_concurrent_delete_states_the_one_absence_sentence() {
    let router = router();

    for racers in DELETE_RACER_COUNTS.iter().copied() {
        let label = format!("{racers} simultaneous deletes of one connection");
        let arn = create(&router, &format!("racers-{racers:02}"), "GitHub").await;

        let shared = Arc::new(router.clone());
        let mut racing = Vec::with_capacity(racers);
        for index in 0..racers {
            let router = Arc::clone(&shared);
            let connection_arn = arn.clone();
            racing.push(tokio::spawn(async move {
                let (status, body) = call(
                    &router,
                    "DeleteConnection",
                    serde_json::json!({ "ConnectionArn": connection_arn }),
                )
                .await;
                (index, status, body)
            }));
        }

        let mut winners: Vec<usize> = Vec::new();
        let mut losers: Vec<(usize, u16, serde_json::Value)> = Vec::new();
        for racer in racing {
            let (index, status, body) = racer.await.expect("a delete racer task");
            if status == 200 {
                winners.push(index);
            } else {
                losers.push((index, status, body));
            }
        }

        assert_eq!(
            winners.len(),
            1,
            "case {label:?}: expected exactly one delete to succeed, got the winners {winners:?}"
        );
        assert_eq!(
            losers.len(),
            racers - 1,
            "case {label:?}: expected {} refused racers, got {}",
            racers - 1,
            losers.len()
        );
        for (index, status, body) in &losers {
            assert_bare_refusal(
                &format!("{label}: losing racer {index}"),
                *status,
                body,
                CLIENT_ERROR_STATUS,
                "ResourceNotFoundException",
                &connection_not_found_message(&arn),
                None,
            );
        }

        // The race removed the connection for good, and the reader states what the losers
        // stated: one absence, one sentence.
        let (status, body) = call(
            &router,
            "GetConnection",
            serde_json::json!({ "ConnectionArn": arn }),
        )
        .await;
        assert_bare_refusal(
            &format!("{label}: GetConnection afterwards"),
            status,
            &body,
            CLIENT_ERROR_STATUS,
            "ResourceNotFoundException",
            &connection_not_found_message(&arn),
            None,
        );
    }
}
