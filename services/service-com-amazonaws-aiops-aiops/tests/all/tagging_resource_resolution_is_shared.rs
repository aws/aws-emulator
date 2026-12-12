// SPDX-License-Identifier: CC0-1.0

//! The step every TAGGING operation shares: resolving `resourceArn` against the store
//! and, when it names no resource, answering the tagging frontend's own not-found
//! payload.
//!
//! What this suite adds to `tests/all/tagging_frontend_errors.rs` — which pins the
//! status, code and message the tagging surface reports an absent resource with — is
//! that all three operations take that step through ONE home in `crate::state`
//! (`state::ComAmazonawsAiopsAiopsState::tagged_resource` for the reporting operation,
//! `tagged_resource_mut` for the two writes) rather than each deciding it: every case
//! asks the resolver pair itself what it answers for the `resourceArn` the call carried,
//! requires its two halves to agree, and then requires each operation's wire answer to
//! be exactly that. A handler keeping its own copy of the decision would disagree with
//! the resolver the moment either the shape or the wording moved.
//!
//! Cases drive the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization (the `@httpLabel` `resourceArn` and the `@httpQuery` `tagKeys` list),
//! the modelled-constraint walk and the handlers — and differ along the operation, along
//! the FORM of the `resourceArn` (the label forms the modelled
//! `InvestigationGroupIdentifier` admits, and each single ARN field changed in turn), and
//! along whether the ARN resolves, so both sides of the shared step are exercised.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_aiops_aiops::state;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the one the group is created in.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// A role ARN that satisfies the modelled `RoleArn` (len 20..2048, `^arn:.*$`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AIOpsAssistantRole";

/// The error code the tagging frontend reports an absent resource with.
const TAGGING_NOT_FOUND: &str = "NotFoundException";

/// Everything but RFC 3986's unreserved characters, which is what an SDK leaves literal
/// in one `@httpLabel` path segment.
const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Percent-encode a value for use as one `@httpLabel` path segment, which is what an SDK
/// does: a non-greedy label may not carry a raw `/`.
fn label(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, SEGMENT).to_string()
}

/// One emulator with an empty store, mounted exactly as the router mounts it, plus the
/// engine it was mounted on — so a case can ask the store's own resolver pair what it
/// answers for the `resourceArn` the call carried.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_aiops_aiops::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// A request signed for `aiops` in [`REGION`], the signal the router routes on.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aiops.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDAIOPSTEST/20260101/{REGION}/aiops/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status, error code (empty on a success), message and parsed body of one call. An
/// empty body reads as `Value::Null`.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, String, String, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        // The header may carry a namespace (`com.amazonaws.aiops#Foo`) or a trailing
        // locator (`Foo:http://…`); neither is part of the code.
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    let message = parsed
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, code, message, parsed)
}

/// Create a group that must succeed, and answer its ARN.
async fn create_ok(router: &MultiServiceRouter, name: &str) -> String {
    let (status, code, _, created) = call(
        router,
        "POST",
        "/investigationGroups",
        Some(&json!({ "name": name, "roleArn": ROLE_ARN, "tags": { "Team": "ops" } })),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating {name:?}: expected 201, got {status} / {code} / {created:?}"
    );
    created
        .get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the create response carried no arn, got {created:?}"))
        .to_string()
}

/// What the store's own shared step answers for `resource_arn` in [`REGION`]: the
/// message of the not-found payload it hands back, or `None` when it resolved the group.
///
/// Asked of BOTH halves of the resolver pair — the reporting one the read takes and the
/// mutating one the two writes take — because a tagging operation's answer is whichever
/// of them it calls, and the two must not be able to disagree.
fn shared_step(engine: &engine::InMemoryEngine, resource_arn: &str) -> Option<String> {
    let state = state::service_state(engine).expect("the aiops store is mounted on this engine");
    let reporting = {
        let store = state.lock();
        store
            .tagged_resource(resource_arn, REGION)
            .err()
            .map(|absent| absent.message)
    };
    let mutating = {
        let mut store = state.lock();
        store
            .tagged_resource_mut(resource_arn, REGION)
            .err()
            .map(|absent| absent.message)
    };
    assert_eq!(
        reporting, mutating,
        "the reporting and the mutating resolver must answer {resource_arn:?} identically, \
         got {reporting:?} and {mutating:?}"
    );
    reporting
}

/// One request against the tagging surface, as `(operation, method, uri, body)`, for the
/// `resourceArn` `identifier` — one call per former copy of the shared step.
fn tagging_calls(identifier: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let segment = label(identifier);
    vec![
        (
            "ListTagsForResource",
            "GET",
            format!("/tags/{segment}"),
            None,
        ),
        (
            "TagResource",
            "POST",
            format!("/tags/{segment}"),
            Some(json!({ "tags": { "Environment": "prod" } })),
        ),
        (
            "UntagResource",
            "DELETE",
            format!("/tags/{segment}?tagKeys=Environment"),
            None,
        ),
    ]
}

/// `resourceArn` values that resolve no investigation group, every one inside the
/// modelled `InvestigationGroupIdentifier` pattern so the boundary walk admits it and
/// the handler's shared step is what answers: `(form, resourceArn)`.
///
/// The ARN rows change ONE field each, so what fails to resolve is that field alone.
fn unresolvable(arn: &str, id: &str) -> Vec<(String, String)> {
    vec![
        ("a bare name".to_string(), "no-such-group".to_string()),
        ("the group's own bare id".to_string(), id.to_string()),
        (
            "a 512-character label, the pattern's longest".to_string(),
            "z".repeat(512),
        ),
        (
            "an ARN carrying another id".to_string(),
            arn.replace(id, &"Z".repeat(16)),
        ),
        (
            "an ARN in another Region".to_string(),
            arn.replace(&format!(":{REGION}:"), ":eu-west-1:"),
        ),
        (
            "an ARN in another account".to_string(),
            arn.replace(&format!(":{ACCOUNT}:"), ":111122223333:"),
        ),
        (
            "an ARN in another partition".to_string(),
            arn.replace("arn:aws:", "arn:aws-cn:"),
        ),
    ]
}

/// Each tagging operation's answer IS the shared step's answer, on both of its sides:
/// the resolver's own not-found payload for a `resourceArn` it resolves nothing from,
/// and the addressed record itself for one it resolves.
#[tokio::test]
async fn every_tagging_operation_answers_through_the_one_shared_step() {
    let (router, engine) = emulator();
    let arn = create_ok(&router, "tagging-shared-step").await;
    let id = arn
        .rsplit('/')
        .next()
        .unwrap_or_else(|| panic!("a group ARN carries an id segment, got {arn:?}"))
        .to_string();

    for (form, identifier) in unresolvable(&arn, &id) {
        let expected = shared_step(&engine, &identifier).unwrap_or_else(|| {
            panic!("the shared step must resolve nothing from {form}: {identifier:?}")
        });
        for (operation, method, uri, body) in tagging_calls(&identifier) {
            let case = format!("{operation} addressed by {form}");
            let (status, code, message, answered) = call(&router, method, &uri, body.as_ref()).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (404, TAGGING_NOT_FOUND, expected.as_str()),
                "case {case:?}: expected the shared step's own answer \
                 (404 / {TAGGING_NOT_FOUND} / {expected:?}), got {status} / {code} / {answered:?}"
            );
        }
    }

    // The resolved side of the same step: it hands the group back, so each operation
    // serves the call and reaches the ONE stored record — the write below is visible
    // through the read, and the removal takes it away again.
    assert_eq!(
        shared_step(&engine, &arn),
        None,
        "the shared step must resolve the group's own ARN {arn:?}"
    );
    let created_tags = json!({ "Team": "ops" });
    let written_tags = json!({ "Team": "ops", "Environment": "prod" });
    for (operation, method, uri, body) in tagging_calls(&arn) {
        // What the tag set must be once this row's call has been served: the read and
        // the removal leave the create's set, the write adds its own key to it.
        let expected = if operation == "TagResource" {
            &written_tags
        } else {
            &created_tags
        };
        let (status, code, _, served) = call(&router, method, &uri, body.as_ref()).await;
        assert_eq!(
            status, 200,
            "case {operation:?} against the resolved ARN: expected 200, \
             got {status} / {code} / {served:?}"
        );
        let (status, code, _, tags) =
            call(&router, "GET", &format!("/tags/{}", label(&arn)), None).await;
        assert_eq!(
            (status, tags.get("tags")),
            (200, Some(expected)),
            "case {operation:?}: the shared step must have handed it the one stored \
             record, got {status} / {code} / {tags:?}"
        );
    }
}
