// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a request earns when more than one is available, and which operation names
//! it at all, end to end over HTTP.
//!
//! The suite reuses `file_system_lifecycle`'s harness, so every case goes through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! The rules under test, each stated once and then exercised over a SET of inputs:
//!
//! 1. A refusal about the REQUEST's own parameters is answered before the resources the
//!    request names are resolved: a create that names no client token is refused for the
//!    token, whether or not the file system it addressed exists.
//! 2. A refusal about what the service SUPPORTS for a resource is answered after that
//!    resource is resolved: a mount session asking for a connection this service does not
//!    serve, against a file system this service does not hold, is answered for the file
//!    system.
//! 3. An operation is named by the method and URI template the model binds it to: a request
//!    that omits a `@required` member bound to the query string is refused for that member,
//!    not reported as an operation this emulator does not implement.
//! 4. Rule 1 again, over the OPERATIONS of this model rather than over one of them: whatever
//!    the operation and whatever class of parameter fault, a request carrying one is refused
//!    for the parameter, and the SAME request with that parameter corrected is then answered
//!    for the resource it names.

use serde_json::{json, Value};

use crate::file_system_lifecycle::{
    call, create_access_point, created_file_system_id, new_router, Answer,
};

/// The sentence a create that names no client token is refused with, taken from the
/// operation's own constant so the assertion is tied to the implementation's statement of it.
const CLIENT_TOKEN_REQUIRED: &str =
    service_com_amazonaws_s3files_s3files::ops::create_access_point::CLIENT_TOKEN_REQUIRED_MESSAGE;

/// The sentence an absent file system is answered with, from the service's own constant.
const FILE_SYSTEM_NOT_FOUND: &str =
    service_com_amazonaws_s3files_s3files::state::FILE_SYSTEM_NOT_FOUND_MESSAGE;

/// A well-formed subnet id `CreateMountTarget` takes: `SubnetId` is `^subnet-[0-9a-f]{8,40}$`,
/// `@length` 15..47 (`smithy_query(query="shape", shape="SubnetId")`).
const WELL_FORMED_SUBNET: &str = "subnet-0123456789ab";

/// The largest value `PosixUser$uid` admits, and the first value past it: `Uid` is `@range`
/// 0..4294967295 (`smithy_query(query="shape", shape="Uid")`).
const MAX_UID: i64 = 4_294_967_295;
const PAST_MAX_UID: i64 = MAX_UID + 1;

/// Well-formed file system ids no create ever minted, at both ends of the hex run the model's
/// `FileSystemId` pattern admits (`fs-[0-9a-f]{17,40}`), so each passes the boundary validator
/// and reaches the handler's own lookup.
const UNMINTED_FS: [&str; 2] = [
    "fs-0123456789abcdef0",
    "fs-0123456789abcdef0123456789abcdef01234567",
];

/// Assert `answer` is the modelled 400 `ValidationException` carrying exactly `expected`.
fn assert_invalid(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the modelled 400, got {} / {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.text("errorCode"),
        "ValidationException",
        "case {case:?}: errorCode is @required on ValidationException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.text("message"),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.body
    );
}

/// Assert `answer` is the modelled 404 for a file system this service does not hold.
fn assert_not_found(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected the modelled 404, got {} / {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.text("errorCode"),
        "ResourceNotFoundException",
        "case {case:?}: errorCode is @required on ResourceNotFoundException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.text("message"),
        FILE_SYSTEM_NOT_FOUND,
        "case {case:?}: expected {FILE_SYSTEM_NOT_FOUND:?}, got {:?}",
        answer.body
    );
}

/// The whole `message` an absent `@required` member is refused with, stated once here and
/// asserted by every case that omits one.
fn member_must_not_be_null(member: &str) -> String {
    format!(
        "1 validation error detected: Value null at '{member}' failed to satisfy constraint: \
         Member must not be null"
    )
}

/// `CreateAccessPoint` naming `file_system_id` and no client token at all.
async fn create_access_point_without_a_token(
    router: &smithy_server_runtime::MultiServiceRouter,
    file_system_id: &str,
    extra: serde_json::Value,
) -> Answer {
    let mut request = json!({ "fileSystemId": file_system_id });
    if let Some(members) = extra.as_object() {
        for (key, value) in members {
            request[key] = value.clone();
        }
    }
    call(router, "PUT", "/access-points", Some(request)).await
}

/// Rule 1: the token is judged before the file system is resolved, over a SET of file systems
/// — one this service holds and two it does not — and whatever else the request carries.
#[tokio::test]
async fn a_create_that_names_no_client_token_is_refused_for_the_token() {
    let router = new_router();
    let held = created_file_system_id(
        &router,
        "arn:aws:s3:::s3files-token-precedence",
        Some("token-precedence"),
    )
    .await;

    // (case, the file system the create addresses)
    let addressed = [
        ("a file system this service holds", held.clone()),
        (
            "a well-formed id no create minted, shortest hex",
            UNMINTED_FS[0].to_string(),
        ),
        (
            "a well-formed id no create minted, longest hex",
            UNMINTED_FS[1].to_string(),
        ),
    ];
    // The rows differ along what else the request states, so the refusal is about the token
    // and not about the rest of the body.
    let bodies = [
        ("nothing else", json!({})),
        (
            "a posixUser inside its range",
            json!({ "posixUser": { "uid": 1000, "gid": 1000 } }),
        ),
        (
            "a root directory and tags",
            json!({
                "rootDirectory": { "path": "/" },
                "tags": [{ "key": "Name", "value": "precedence" }],
            }),
        ),
    ];

    for (addressed_case, file_system_id) in &addressed {
        for (body_case, body) in &bodies {
            let case = format!("{addressed_case} with {body_case}");
            let refused =
                create_access_point_without_a_token(&router, file_system_id, body.clone()).await;
            assert_invalid(&case, &refused, CLIENT_TOKEN_REQUIRED);
        }
    }

    // The control, on both sides of the rule: a create that NAMES a token is served for the
    // file system it addressed — created under one this service holds, not found under one it
    // does not.
    let created = create_access_point(
        &router,
        &held,
        json!({ "clientToken": "token-precedence-control" }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"a stated token under a held file system\": expected 200, got {} / {:?}",
        created.status, created.body
    );
    let absent = create_access_point(
        &router,
        UNMINTED_FS[0],
        json!({ "clientToken": "token-precedence-absent" }),
    )
    .await;
    assert_not_found("a stated token under an absent file system", &absent);
}

/// Rule 2: what this service supports for a file system is asked after the file system is
/// resolved, over every origin a request can name.
#[tokio::test]
async fn a_session_against_an_absent_file_system_is_answered_for_the_file_system() {
    let router = new_router();

    // The rows differ along the origin the request names: the one the model documents as
    // unsupported, the one this service serves, and no origin at all.
    let origins = [
        ("the unsupported origin", json!({ "networkOrigin": "EXTERNAL_NETWORK" })),
        ("the served origin", json!({ "networkOrigin": "AWS_NETWORK" })),
        ("no origin at all", json!({})),
    ];

    for file_system_id in UNMINTED_FS {
        for (case, body) in &origins {
            let refused = call(
                &router,
                "POST",
                &format!("/file-systems/{file_system_id}/mount-sessions"),
                Some(body.clone()),
            )
            .await;
            assert_not_found(&format!("{case} on {file_system_id}"), &refused);
        }
    }
}

/// Rule 3: a request that omits a `@required` query member is refused for that member — over
/// every operation of this model whose input binds one — and the same route carrying the
/// member is served.
#[tokio::test]
async fn a_request_omitting_a_required_query_member_is_refused_for_that_member() {
    let router = new_router();
    let held = created_file_system_id(
        &router,
        "arn:aws:s3:::s3files-required-query",
        Some("required-query"),
    )
    .await;

    // (case, method, the path with the member omitted, the member, the path carrying it, the
    // status the served call answers)
    let rows: Vec<(&str, &str, String, &str, String, u16)> = vec![
        (
            "UntagResource with no tagKeys",
            "DELETE",
            format!("/resource-tags/{held}"),
            "tagKeys",
            format!("/resource-tags/{held}?tagKeys=Name"),
            200,
        ),
        (
            "UntagResource with no tagKeys on an absent file system",
            "DELETE",
            format!("/resource-tags/{}", UNMINTED_FS[0]),
            "tagKeys",
            format!("/resource-tags/{}?tagKeys=Name", UNMINTED_FS[0]),
            404,
        ),
        (
            "ListAccessPoints with no fileSystemId",
            "GET",
            "/access-points".to_string(),
            "fileSystemId",
            format!("/access-points?fileSystemId={held}"),
            200,
        ),
    ];

    for (case, method, omitted, member, carried, served_status) in rows {
        let refused = call(&router, method, &omitted, None).await;
        assert_invalid(case, &refused, &member_must_not_be_null(member));

        let served = call(&router, method, &carried, None).await;
        assert_eq!(
            served.status, served_status,
            "case {case:?}: the same route carrying {member} is served by the operation, got \
             {} / {:?}",
            served.status, served.body
        );
    }
}

/// One case of rule 4: the same call twice — once carrying a fault in its own parameters, once
/// with that one parameter corrected and nothing else changed.
struct Precedence {
    case: &'static str,
    method: &'static str,
    /// The path and body of the request that carries the fault.
    faulted: (String, Option<Value>),
    /// The whole `message` the parameter earns.
    refusal: String,
    /// The path and body of the same request with that parameter corrected.
    corrected: (String, Option<Value>),
}

/// Rule 4: a fault in the request's OWN parameters outranks the resources the request names,
/// whichever operation of this model carries it and whichever class of parameter the fault is
/// in — and the same request with that one parameter corrected is then answered for the
/// resource it names.
///
/// The rows differ along the operation (five of them, reached by four methods, two of which
/// name their resource in the path and three in the body), along the class of the fault (an
/// absent `@required` member of the body, an absent `@required` member bound to the query
/// string, a value past a `@range` maximum, a value outside an enumerated type, and a member
/// no constraint of the model declares at all but the recorded behaviour requires), and along
/// where the member sits (at the top of the input, or inside a nested structure).
#[tokio::test]
async fn a_fault_in_the_requests_own_parameters_outranks_the_resources_it_names() {
    let router = new_router();

    for addressed in UNMINTED_FS {
        let rows = vec![
            Precedence {
                case: "CreateAccessPoint with no client token",
                method: "PUT",
                faulted: (
                    "/access-points".to_string(),
                    Some(json!({ "fileSystemId": addressed })),
                ),
                refusal: CLIENT_TOKEN_REQUIRED.to_string(),
                corrected: (
                    "/access-points".to_string(),
                    Some(json!({
                        "fileSystemId": addressed,
                        "clientToken": "precedence-access-point",
                    })),
                ),
            },
            Precedence {
                case: "CreateAccessPoint with a uid past the range its type declares",
                method: "PUT",
                faulted: (
                    "/access-points".to_string(),
                    Some(json!({
                        "fileSystemId": addressed,
                        "clientToken": "precedence-uid",
                        "posixUser": { "uid": PAST_MAX_UID, "gid": 0 },
                    })),
                ),
                refusal: format!(
                    "1 validation error detected: Value '{PAST_MAX_UID}' at 'posixUser.uid' \
                     failed to satisfy constraint: Member must have value less than or equal \
                     to {MAX_UID}"
                ),
                corrected: (
                    "/access-points".to_string(),
                    Some(json!({
                        "fileSystemId": addressed,
                        "clientToken": "precedence-uid-corrected",
                        "posixUser": { "uid": MAX_UID, "gid": 0 },
                    })),
                ),
            },
            Precedence {
                case: "UntagResource with no tag keys",
                method: "DELETE",
                faulted: (format!("/resource-tags/{addressed}"), None),
                refusal: member_must_not_be_null("tagKeys"),
                corrected: (format!("/resource-tags/{addressed}?tagKeys=Name"), None),
            },
            Precedence {
                case: "TagResource with no tags",
                method: "POST",
                faulted: (format!("/resource-tags/{addressed}"), Some(json!({}))),
                refusal: member_must_not_be_null("tags"),
                corrected: (
                    format!("/resource-tags/{addressed}"),
                    Some(json!({ "tags": [{ "key": "Name", "value": "precedence" }] })),
                ),
            },
            Precedence {
                case: "CreateMountTarget with no subnet",
                method: "PUT",
                faulted: (
                    "/mount-targets".to_string(),
                    Some(json!({ "fileSystemId": addressed })),
                ),
                refusal: member_must_not_be_null("subnetId"),
                corrected: (
                    "/mount-targets".to_string(),
                    Some(json!({
                        "fileSystemId": addressed,
                        "subnetId": WELL_FORMED_SUBNET,
                    })),
                ),
            },
            Precedence {
                case: "CreateMountSession naming an origin the type does not declare",
                method: "POST",
                faulted: (
                    format!("/file-systems/{addressed}/mount-sessions"),
                    Some(json!({ "networkOrigin": "PRIVATE_NETWORK" })),
                ),
                refusal: "1 validation error detected: Value 'PRIVATE_NETWORK' at \
                          'networkOrigin' failed to satisfy constraint: Member must be a valid \
                          enum value"
                    .to_string(),
                corrected: (
                    format!("/file-systems/{addressed}/mount-sessions"),
                    Some(json!({ "networkOrigin": "AWS_NETWORK" })),
                ),
            },
        ];

        for row in rows {
            let case = format!("{} on {addressed}", row.case);
            let (path, body) = row.faulted;
            let refused = call(&router, row.method, &path, body).await;
            assert_invalid(&case, &refused, &row.refusal);

            let (path, body) = row.corrected;
            let answered = call(&router, row.method, &path, body).await;
            assert_not_found(&format!("{case}, parameter corrected"), &answered);
        }
    }
}
