// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateApi`.
//!
//! Three rules, each asserted over a table rather than over one request:
//!
//! * **`PATCH /v2/apis/{ApiId}` is a patch of the STORED api**: a member the request
//!   carries replaces the stored one, a member it omits leaves the stored value as it
//!   was — inside the `CorsConfiguration` structure as much as at the top level — and what
//!   the call reports is what a later `GetApi` reports. An OPTIONAL string
//!   member carried EMPTY is the one exception to "replaces": it asks for the stored
//!   member to be REMOVED, so neither the patch's answer nor any later read reports it. An
//!   `ApiId` the store does not hold — one never minted, or one a `DeleteApi` removed — is
//!   `NotFoundException` (404, `smithy_query(query="operation", operation="UpdateApi")`).
//! * **A CORS configuration that allows credentialed requests cannot answer them with
//!   the wildcard ORIGIN**, so such a document is refused with `BadRequestException` (400)
//!   and nothing is written, while the wildcard in `AllowMethods` or `AllowHeaders` beside
//!   allowed credentials is stored. The rule belongs to the configuration, so every writer of
//!   one applies it: `CreateApi` and `UpdateApi` are both driven here. A patch reaches INTO
//!   the document the same way it reaches the api's own members — a `Cors` member the request
//!   names replaces the stored one and a member it omits keeps its stored value — so what the
//!   rule is applied to is the MERGED document.
//! * **An `AllowOrigins` entry carries the scheme and host an origin names an endpoint by**,
//!   and whatever follows the authority is stored verbatim, so a front end on an explicit
//!   port or under a path prefix is allowed as written; a value stating no endpoint is
//!   refused 400 and the stored allowlist is left alone.
//! * **Quick create's members patch the resources quick create minted**: "The value
//!   provided updates the integration URI and integration type" (`UpdateApi$Target`) — the
//!   method and the payload format the new type implies move with it — while the key of the
//!   route quick create minted is not a thing this operation changes
//!   (`crate::quick_create_route_key_is_fixed`).
//!
//! The rows span what each rule generalises over: the member's type (string, boolean,
//! structure), how many members one patch names (none, one, several), the api's
//! protocol, which CORS list carries the wildcard, whether credentials are allowed, and
//! the two documented forms of a quick-create `Target` (a function ARN, a URL). The
//! recorded cases that filed the issue — widening `AllowOrigins` to `["*"]` on a
//! credentialed configuration, and an `UpdateApi` on a deleted api — are ONE row each.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

fn http_api(name: &str) -> Value {
    json!({ "name": name, "protocolType": "HTTP" })
}

fn websocket_api(name: &str) -> Value {
    json!({
        "name": name,
        "protocolType": "WEBSOCKET",
        "routeSelectionExpression": "$request.body.action"
    })
}

/// Create one api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request.clone())).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Read one api back and answer `(status, body)`.
async fn get_api(emulator: &MultiServiceRouter, api_id: &str) -> (u16, Value) {
    call(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await
}

/// Patch one api and answer `(status, body)`.
async fn update_api(
    emulator: &MultiServiceRouter,
    api_id: &str,
    patch: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}"),
        Some(patch.clone()),
    )
    .await
}

/// The record `created` becomes once `patch` is applied: every member the patch names takes
/// the patch's value, every other member keeps the stored one, and an OPTIONAL member
/// ([`CLEARED_BY_EMPTY`]) sent as the EMPTY STRING is REMOVED — an empty value describes no
/// value to store, so it asks for the stored member to be cleared rather than rewritten and
/// no reader reports it afterwards. A STRUCTURE member is patched the same way one level
/// down: `CorsConfiguration` keeps every `Cors` member the patch does not name, so widening
/// one collection leaves the rest of the policy in place. That is the patch rule itself,
/// written once, so a row only has to supply the patch.
fn patched_record(created: &Value, patch: &Value) -> Value {
    let mut expected = created.clone();
    for (member, value) in patch.as_object().expect("the patch is a JSON object") {
        if NOT_REPORTED.contains(&member.as_str()) {
            continue;
        }
        if CLEARED_BY_EMPTY.contains(&member.as_str()) && value.as_str() == Some("") {
            expected
                .as_object_mut()
                .expect("the api record is a JSON object")
                .remove(member);
        } else if member == CORS_MEMBER {
            let mut merged = expected
                .get(member)
                .cloned()
                .unwrap_or_else(|| json!({}));
            for (configured, value) in value.as_object().expect("the configuration is an object")
            {
                merged[configured] = value.clone();
            }
            expected[member] = merged;
        } else {
            expected[member] = value.clone();
        }
    }
    expected
}

/// The one STRUCTURE member of an api a patch reaches into, member by member.
const CORS_MEMBER: &str = "corsConfiguration";

/// The members of an api a patch CLEARS by carrying them empty: its OPTIONAL string members,
/// the ones an api may simply not have and whose readers report them only while they hold a
/// value. `Name` is not one of them — every api reports one, so an empty `Name` falls outside
/// the member's own window and the patch is refused.
const CLEARED_BY_EMPTY: &[&str] = &["description", "version"];

/// The members a write TAKES and no read ANSWERS, so patching one changes nothing a reader
/// reports: `DisableSchemaValidation` is absent from every `Api` view
/// (`api_schema_validation_is_input_only`, which owns that rule).
const NOT_REPORTED: &[&str] = &["disableSchemaValidation"];

/// One patch row: the request body sent to `UpdateApi`.
struct PatchRow {
    case: &'static str,
    /// `true` for an HTTP api, `false` for a WebSocket one — `CorsConfiguration` is
    /// "Supported only for HTTP APIs".
    http: bool,
    patch: Value,
}

fn patch_rows() -> Vec<PatchRow> {
    vec![
        PatchRow {
            case: "one string member",
            http: true,
            patch: json!({ "name": "renamed-api" }),
        },
        PatchRow {
            case: "the description",
            http: true,
            patch: json!({ "description": "a rewritten description" }),
        },
        PatchRow {
            case: "the description cleared to the empty string",
            http: true,
            patch: json!({ "description": "" }),
        },
        PatchRow {
            case: "the version",
            http: true,
            patch: json!({ "version": "2026-01-01" }),
        },
        PatchRow {
            case: "the version cleared to the empty string",
            http: true,
            patch: json!({ "version": "" }),
        },
        PatchRow {
            case: "both optional string members cleared at once, beside members that are set",
            http: true,
            patch: json!({
                "description": "",
                "version": "",
                "name": "normalized-api",
                "disableExecuteApiEndpoint": false
            }),
        },
        PatchRow {
            case: "one boolean member, flipped",
            http: true,
            patch: json!({ "disableExecuteApiEndpoint": true }),
        },
        PatchRow {
            case: "the other IpAddressType the enum carries",
            http: true,
            patch: json!({ "ipAddressType": "dualstack" }),
        },
        PatchRow {
            case: "the api key selection expression",
            // The member configures an api that SELECTS an api key, which an HTTP api does
            // not do: such a patch is refused (`api_capability_protocol_refusals` holds that
            // refusal), so the row that APPLIES the member patches a WebSocket api, with one
            // of the two expressions such an api may select by.
            http: false,
            patch: json!({
                "apiKeySelectionExpression": "$context.authorizer.usageIdentifierKey"
            }),
        },
        PatchRow {
            case: "a structure member: a whole CORS configuration",
            http: true,
            patch: json!({
                "corsConfiguration": {
                    "allowOrigins": ["https://ok.example.com"],
                    "allowMethods": ["GET", "POST"],
                    "allowHeaders": ["content-type"],
                    "exposeHeaders": ["x-trace"],
                    "allowCredentials": true,
                    "maxAge": 600
                }
            }),
        },
        PatchRow {
            case: "a CORS configuration widened to every origin, credentials off — the max age \
                   it does not name stays as it was",
            http: true,
            patch: json!({
                "corsConfiguration": { "allowOrigins": ["*"], "allowCredentials": false }
            }),
        },
        PatchRow {
            case: "several members of different types at once",
            http: true,
            patch: json!({
                "name": "multi-patched",
                "description": "patched together",
                "version": "9",
                "disableExecuteApiEndpoint": true,
                "ipAddressType": "dualstack"
            }),
        },
        PatchRow {
            case: "a patch naming no member leaves the record as it is",
            http: true,
            patch: json!({}),
        },
        PatchRow {
            case: "a WebSocket api's route selection expression",
            http: false,
            patch: json!({ "routeSelectionExpression": "$request.body.kind" }),
        },
        PatchRow {
            case: "a WebSocket api's schema validation flag",
            http: false,
            patch: json!({ "disableSchemaValidation": true }),
        },
        PatchRow {
            case: "a WebSocket api's name and description together",
            http: false,
            patch: json!({ "name": "socket-renamed", "description": "patched" }),
        },
        PatchRow {
            case: "a WebSocket api's description cleared to the empty string",
            http: false,
            patch: json!({ "description": "" }),
        },
    ]
}

#[tokio::test]
async fn update_api_replaces_the_members_it_names_and_keeps_the_rest() {
    let emulator = emulator();

    for (index, row) in patch_rows().into_iter().enumerate() {
        // One api per row, each created with every optional member the slice stores, so
        // a patch of any one member is seen against a fully populated record.
        let mut request = if row.http {
            http_api(&format!("api-patch-http-{index}"))
        } else {
            websocket_api(&format!("api-patch-socket-{index}"))
        };
        request["description"] = json!("the api as created");
        request["version"] = json!("2024-01-01");
        request["tags"] = json!({ "team": "platform" });
        if row.http {
            request["corsConfiguration"] = json!({
                "allowOrigins": ["https://created.example.com"],
                "allowCredentials": true,
                "maxAge": 60
            });
        }
        let api_id = create_api(&emulator, row.case, &request).await;
        let (status, created) = get_api(&emulator, &api_id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetApi on the fresh api, got {status} {created}",
            row.case
        );

        let (status, updated) = update_api(&emulator, &api_id, &row.patch).await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from UpdateApi, got {status} {updated}",
            row.case
        );
        let expected = patched_record(&created, &row.patch);
        assert_eq!(
            updated, expected,
            "case {:?}: UpdateApi must report the patched record; expected {expected}, got {updated}",
            row.case
        );

        // The write is what a later caller sees, not just what this call answered.
        let (status, fetched) = get_api(&emulator, &api_id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetApi after the patch, got {status} {fetched}",
            row.case
        );
        assert_eq!(
            fetched, expected,
            "case {:?}: GetApi must report what UpdateApi stored; expected {expected}, got {fetched}",
            row.case
        );
        assert_eq!(
            as_str(&fetched, "apiId"),
            api_id,
            "case {:?}: the patch must not change the ApiId, got {fetched}",
            row.case
        );
    }
}

#[tokio::test]
async fn update_api_on_an_api_the_store_does_not_hold_is_not_found() {
    let emulator = emulator();

    // One live api, so the store is not empty and the refusal is about the id named.
    let live = create_api(&emulator, "the api that exists", &http_api("patch-live")).await;

    // And one that is deleted again, so its id USED to name an api.
    let gone = create_api(&emulator, "the api that gets deleted", &http_api("patch-gone")).await;
    let (status, body) = call(&emulator, "DELETE", &format!("/v2/apis/{gone}"), None).await;
    assert_eq!(status, 204, "expected 204 from DeleteApi, got {status} {body}");

    let unknown = [
        ("a deleted api's id", gone),
        ("an id no api was ever minted with", "zzzzzzzzzz".to_string()),
        ("an id of another shape entirely", "NOT-AN-API-ID".to_string()),
        ("a one-character id", "a".to_string()),
    ];
    for (case, api_id) in unknown {
        let (status, body) = update_api(
            &emulator,
            &api_id,
            &json!({ "description": "patching the absent" }),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 from UpdateApi, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "NotFoundException",
            "case {case:?}: expected NotFoundException, got {body}"
        );
    }

    // And the api that does exist is still patchable and untouched by the refusals.
    let (status, updated) = update_api(&emulator, &live, &json!({ "description": "still here" })).await;
    assert_eq!(
        status, 201,
        "expected 201 patching the live api, got {status} {updated}"
    );
    assert_eq!(
        as_str(&updated, "description"),
        "still here",
        "the live api must carry the patched description, got {updated}"
    );
}

/// One row of the CORS table: a configuration, whether an api may be CREATED carrying it, and
/// what the api carries once the same document reaches it as a PATCH of [`credentialed_base`]
/// — `None` for a patch the merged document is refused for.
struct CorsRow {
    case: &'static str,
    cors: Value,
    accepted: bool,
    patched: Option<fn() -> Value>,
}

/// The configuration the api every patch row is driven on is CREATED with: one named origin,
/// credentials allowed. A patch that does not name a member of it keeps that member
/// (`crate::state::patched_cors_configuration`), which is what several rows below turn on.
fn credentialed_base() -> Value {
    json!({
        "allowOrigins": ["https://ok.example.com"],
        "allowCredentials": true
    })
}

fn cors_rows() -> Vec<CorsRow> {
    vec![
        CorsRow {
            case: "the wildcard origin with credentials allowed",
            cors: json!({ "allowOrigins": ["*"], "allowCredentials": true }),
            accepted: false,
            patched: None,
        },
        CorsRow {
            case: "the wildcard origin among named ones, with credentials allowed",
            cors: json!({
                "allowOrigins": ["https://ok.example.com", "*"],
                "allowCredentials": true
            }),
            accepted: false,
            patched: None,
        },
        CorsRow {
            case: "the wildcard method with credentials allowed",
            cors: json!({
                "allowOrigins": ["https://ok.example.com"],
                "allowMethods": ["*"],
                "allowCredentials": true
            }),
            accepted: true,
            patched: Some(|| {
                json!({
                    "allowOrigins": ["https://ok.example.com"],
                    "allowMethods": ["*"],
                    "allowCredentials": true
                })
            }),
        },
        CorsRow {
            case: "the wildcard header with credentials allowed",
            cors: json!({
                "allowOrigins": ["https://ok.example.com"],
                "allowHeaders": ["*"],
                "allowCredentials": true
            }),
            accepted: true,
            patched: Some(|| {
                json!({
                    "allowOrigins": ["https://ok.example.com"],
                    "allowHeaders": ["*"],
                    "allowCredentials": true
                })
            }),
        },
        CorsRow {
            case: "the wildcard origin with credentials not allowed",
            cors: json!({ "allowOrigins": ["*"], "allowCredentials": false }),
            accepted: true,
            patched: Some(|| json!({ "allowOrigins": ["*"], "allowCredentials": false })),
        },
        CorsRow {
            // As a CREATE this document allows no credentialed request, so the wildcard
            // origin stands. As a PATCH of an api that already allows them it is the
            // recorded "widen the allowed origins" case: the member it does not name keeps
            // its stored value, so the MERGED document is the pair the service refuses.
            case: "the wildcard origin with credentials left unsaid",
            cors: json!({ "allowOrigins": ["*"] }),
            accepted: true,
            patched: None,
        },
        CorsRow {
            case: "named origins with credentials allowed",
            cors: json!({
                "allowOrigins": ["https://ok.example.com", "https://other.example.com"],
                "allowMethods": ["GET", "POST"],
                "allowHeaders": ["content-type"],
                "allowCredentials": true,
                "maxAge": 600
            }),
            accepted: true,
            patched: Some(|| {
                json!({
                    "allowOrigins": ["https://ok.example.com", "https://other.example.com"],
                    "allowMethods": ["GET", "POST"],
                    "allowHeaders": ["content-type"],
                    "allowCredentials": true,
                    "maxAge": 600
                })
            }),
        },
        CorsRow {
            case: "an origin that merely contains the wildcard character",
            cors: json!({ "allowOrigins": ["https://*.example.com"], "allowCredentials": true }),
            accepted: true,
            patched: Some(|| {
                json!({ "allowOrigins": ["https://*.example.com"], "allowCredentials": true })
            }),
        },
        CorsRow {
            // A patch naming no origin at all keeps the one the api was created with, which
            // is what makes the merge observable: the answer carries a member the request
            // never sent.
            case: "no origins at all, credentials allowed",
            cors: json!({ "allowCredentials": true, "maxAge": 0 }),
            accepted: true,
            patched: Some(|| {
                json!({
                    "allowOrigins": ["https://ok.example.com"],
                    "allowCredentials": true,
                    "maxAge": 0
                })
            }),
        },
    ]
}

#[tokio::test]
async fn a_cors_configuration_allowing_credentials_cannot_allow_the_wildcard_origin() {
    let emulator = emulator();

    for (index, row) in cors_rows().into_iter().enumerate() {
        // (1) CreateApi: the configuration arrives with the api.
        let mut request = http_api(&format!("cors-create-{index}"));
        request["corsConfiguration"] = row.cors.clone();
        let (status, created) = call(&emulator, "POST", "/v2/apis", Some(request)).await;
        if row.accepted {
            assert_eq!(
                status, 201,
                "case {:?}: expected 201 from CreateApi, got {status} {created}",
                row.case
            );
            assert_eq!(
                created.get("corsConfiguration"),
                Some(&row.cors),
                "case {:?}: the stored configuration must be the one the api carries, got \
                 {created}",
                row.case
            );
        } else {
            assert_eq!(
                status, 400,
                "case {:?}: expected 400 from CreateApi, got {status} {created}",
                row.case
            );
            assert_eq!(
                error_code(&created),
                "BadRequestException",
                "case {:?}: expected BadRequestException, got {created}",
                row.case
            );
            // A refused create stores no api: the name it asked for is on none.
            let (_, listed) = call(&emulator, "GET", "/v2/apis", None).await;
            let names: Vec<String> = listed["items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|api| as_str(api, "name"))
                .collect();
            assert!(
                !names.contains(&format!("cors-create-{index}")),
                "case {:?}: a refused CreateApi must store no api, got {names:?}",
                row.case
            );
        }

        // (2) UpdateApi: the same configuration reached as a patch of an api that
        // already allows credentials for one named origin — the recorded "widen the
        // allowed origins" case. The patch reaches into the document, so what the api is
        // left carrying is the row's members MERGED onto the ones the create stored.
        let mut request = http_api(&format!("cors-patch-{index}"));
        request["corsConfiguration"] = credentialed_base();
        let api_id = create_api(&emulator, row.case, &request).await;
        let (_, before) = get_api(&emulator, &api_id).await;

        let (status, updated) =
            update_api(&emulator, &api_id, &json!({ "corsConfiguration": row.cors })).await;
        if let Some(patched) = row.patched {
            let patched = patched();
            assert_eq!(
                status, 201,
                "case {:?}: expected 201 from UpdateApi, got {status} {updated}",
                row.case
            );
            assert_eq!(
                updated.get("corsConfiguration"),
                Some(&patched),
                "case {:?}: the patched configuration must be {patched}, got {updated}",
                row.case
            );
            // And what the patch reported is what a later read reports.
            let (_, after) = get_api(&emulator, &api_id).await;
            assert_eq!(
                after.get("corsConfiguration"),
                Some(&patched),
                "case {:?}: GetApi must report the patched configuration, got {after}",
                row.case
            );
        } else {
            assert_eq!(
                status, 400,
                "case {:?}: expected 400 from UpdateApi, got {status} {updated}",
                row.case
            );
            assert_eq!(
                error_code(&updated),
                "BadRequestException",
                "case {:?}: expected BadRequestException, got {updated}",
                row.case
            );
            let (_, after) = get_api(&emulator, &api_id).await;
            assert_eq!(
                after, before,
                "case {:?}: a refused UpdateApi must leave the api as it was",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_cors_configuration_is_refused_on_an_api_of_the_other_protocol() {
    let emulator = emulator();

    // "A CORS configuration. Supported only for HTTP APIs" (`UpdateApi$CorsConfiguration`).
    let api_id = create_api(&emulator, "a websocket api", &websocket_api("cors-socket")).await;
    let (_, before) = get_api(&emulator, &api_id).await;

    // Quick create's own members are NOT here: they configure the resources quick create
    // minted, which a WebSocket api has none of, so such a patch is ignored rather than
    // refused — the rule `quick_create_patch_scope` holds.
    for (case, patch) in [(
        "a CorsConfiguration",
        json!({ "corsConfiguration": { "allowOrigins": ["https://ok.example.com"] } }),
    )] {
        let (status, body) = update_api(&emulator, &api_id, &patch).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from UpdateApi, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        let (_, after) = get_api(&emulator, &api_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused UpdateApi must leave the api as it was"
        );
    }
}

#[tokio::test]
async fn a_quick_create_target_patch_moves_the_managed_integration() {
    let emulator = emulator();

    // "For HTTP integrations, specify a fully qualified URL. For Lambda integrations,
    // specify a function ARN. The type of the integration will be HTTP_PROXY or
    // AWS_PROXY, respectively" (`UpdateApi$Target`) — both forms, in both directions. The
    // method and the payload format move WITH the type: a Lambda proxy is invoked through
    // Lambda's own Invoke action, which is served for `POST` alone, and carries the later of
    // the two payload formats, while an HTTP upstream is reached through the catch-all route
    // and so forwards every method (`crate::quick_create_integration_shape`).
    let rows = [
        (
            "a URL replacing a function ARN",
            "arn:aws:lambda:eu-west-1:000000000000:function:handler",
            "https://example.com/upstream",
            "HTTP_PROXY",
            "ANY",
            "1.0",
        ),
        (
            "a function ARN replacing a URL",
            "https://example.com/upstream",
            "arn:aws:lambda:eu-west-1:000000000000:function:handler",
            "AWS_PROXY",
            "POST",
            "2.0",
        ),
    ];

    for (
        index,
        (case, created_target, patched_target, expect_type, expect_method, expect_payload),
    ) in rows.into_iter().enumerate()
    {
        let mut request = http_api(&format!("quick-create-patch-{index}"));
        request["target"] = json!(created_target);
        let api_id = create_api(&emulator, case, &request).await;

        let (status, updated) = update_api(
            &emulator,
            &api_id,
            &json!({
                "target": patched_target,
                "credentialsArn": "arn:aws:iam::000000000000:role/apigw"
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from UpdateApi, got {status} {updated}"
        );

        // The integration quick create minted now carries the new target, and the type
        // the new target's form implies.
        let (status, listed) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetIntegrations, got {status} {listed}"
        );
        let integrations = listed["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            integrations.len(),
            1,
            "case {case:?}: quick create mints exactly one integration, got {listed}"
        );
        assert_eq!(
            as_str(&integrations[0], "integrationUri"),
            patched_target,
            "case {case:?}: the managed integration must carry the patched Target, got {listed}"
        );
        assert_eq!(
            (
                as_str(&integrations[0], "integrationType"),
                as_str(&integrations[0], "integrationMethod"),
                as_str(&integrations[0], "payloadFormatVersion")
            ),
            (
                expect_type.to_string(),
                expect_method.to_string(),
                expect_payload.to_string()
            ),
            "case {case:?}: the managed integration's type, method and payload format must \
             follow the Target's form, got {listed}"
        );
        assert_eq!(
            as_str(&integrations[0], "credentialsArn"),
            "arn:aws:iam::000000000000:role/apigw",
            "case {case:?}: the patched CredentialsArn must reach the managed integration, got {listed}"
        );

        // And the quick-create route is left exactly as quick create minted it: the key of a
        // route API Gateway manages is not a thing `UpdateApi` changes
        // (`crate::quick_create_route_key_is_fixed`).
        let (status, routes) = call(&emulator, "GET", &format!("/v2/apis/{api_id}/routes"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRoutes, got {status} {routes}"
        );
        let items = routes["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: quick create mints exactly one route, got {routes}"
        );
        assert_eq!(
            as_str(&items[0], "routeKey"),
            "$default",
            "case {case:?}: the managed route must keep the key quick create minted it \
             under, got {routes}"
        );
    }
}

#[tokio::test]
async fn a_quick_create_member_is_refused_on_an_api_that_has_no_quick_create_resources() {
    let emulator = emulator();

    // An api created WITHOUT quick create carries no API-Gateway-managed integration or
    // route, so there is nothing for these members to replace.
    let api_id = create_api(&emulator, "no quick create", &http_api("no-quick-create")).await;
    let (_, before) = get_api(&emulator, &api_id).await;

    for (case, patch) in [
        ("a Target", json!({ "target": "https://example.com/upstream" })),
        (
            "a CredentialsArn",
            json!({ "credentialsArn": "arn:aws:iam::000000000000:role/apigw" }),
        ),
        ("a RouteKey", json!({ "routeKey": "GET /items" })),
    ] {
        let (status, body) = update_api(&emulator, &api_id, &patch).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from UpdateApi, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        let (_, after) = get_api(&emulator, &api_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused UpdateApi must leave the api as it was"
        );
    }
}

/// One member of the clear table: the member's wire name, the value the api is created
/// with, and a second value the member is patched to after being cleared.
struct ClearRow {
    member: &'static str,
    created: &'static str,
    restored: &'static str,
}

/// The api's own OPTIONAL string members — the ones `UpdateApi` takes that an api may
/// simply not have (`UpdateApi$Description`, `UpdateApi$Version`) — each with a value of
/// its own kind: prose with spaces, and a short version token.
fn clear_rows() -> Vec<ClearRow> {
    vec![
        ClearRow {
            member: "description",
            created: "the api as created",
            restored: "re-described after the clear",
        },
        ClearRow {
            member: "version",
            created: "2024-01-01",
            restored: "v2",
        },
    ]
}

#[tokio::test]
async fn an_optional_member_carried_empty_is_removed_from_the_api() {
    let emulator = emulator();

    for (index, row) in clear_rows().into_iter().enumerate() {
        let member = row.member;
        // (1) The api carries the member, so there is a stored value to clear.
        let mut request = http_api(&format!("clear-{index}"));
        request[member] = json!(row.created);
        let api_id = create_api(&emulator, member, &request).await;
        let (_, created) = get_api(&emulator, &api_id).await;
        assert_eq!(
            created.get(member).and_then(Value::as_str),
            Some(row.created),
            "case {member:?}: the created api must carry the member, got {created}"
        );

        // (2) The empty string clears it: the patch's own answer reports no such member.
        let (status, cleared) = update_api(&emulator, &api_id, &json!({ member: "" })).await;
        assert_eq!(
            status, 201,
            "case {member:?}: expected 201 from UpdateApi clearing the member, got {status} {cleared}"
        );
        assert_eq!(
            cleared.get(member),
            None,
            "case {member:?}: expected the cleared member to be absent, got {cleared}"
        );

        // (3) And the write is what a later reader sees — not an empty value, and not the
        // value it had.
        let (status, fetched) = get_api(&emulator, &api_id).await;
        assert_eq!(
            status, 200,
            "case {member:?}: expected 200 from GetApi, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get(member),
            None,
            "case {member:?}: expected GetApi to report no such member, got {fetched}"
        );

        // (4) Clearing again changes nothing, so the rule is idempotent.
        let (status, again) = update_api(&emulator, &api_id, &json!({ member: "" })).await;
        assert_eq!(
            status, 201,
            "case {member:?}: expected 201 clearing an already cleared member, got {status} {again}"
        );
        assert_eq!(
            again, fetched,
            "case {member:?}: expected a second clear to leave the api as it was; expected {fetched}, got {again}"
        );

        // (5) A value sent afterwards is stored as written, so clearing removes the value
        // and not the member's ability to carry one.
        let (status, restored) =
            update_api(&emulator, &api_id, &json!({ member: row.restored })).await;
        assert_eq!(
            status, 201,
            "case {member:?}: expected 201 re-setting the member, got {status} {restored}"
        );
        assert_eq!(
            restored.get(member).and_then(Value::as_str),
            Some(row.restored),
            "case {member:?}: expected the member to carry the patched value, got {restored}"
        );
        let (_, read_back) = get_api(&emulator, &api_id).await;
        assert_eq!(
            read_back.get(member).and_then(Value::as_str),
            Some(row.restored),
            "case {member:?}: expected GetApi to report the patched value, got {read_back}"
        );
    }
}

#[tokio::test]
async fn a_required_member_carried_empty_is_refused_rather_than_cleared() {
    let emulator = emulator();

    // `Name` is a member every api reports (`Api$Name`), so the empty string is no clear
    // there: it falls outside the member's documented window
    // (`StringWithLengthBetween1And128`) and the patch is refused with nothing written.
    let api_id = create_api(&emulator, "the named api", &http_api("named-api")).await;
    let (_, before) = get_api(&emulator, &api_id).await;

    let (status, refused) = update_api(&emulator, &api_id, &json!({ "name": "" })).await;
    assert_eq!(
        status, 400,
        "expected 400 from UpdateApi with an empty Name, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "BadRequestException",
        "expected BadRequestException, got {refused}"
    );
    let (_, after) = get_api(&emulator, &api_id).await;
    assert_eq!(
        after, before,
        "a refused UpdateApi must leave the api as it was; expected {before}, got {after}"
    );
}

/// RULE: a `Cors$AllowOrigins` entry has to carry the scheme and host an origin names an
/// endpoint by; whatever the caller writes after the authority is part of the value it asked
/// to allow, so the patch stores it VERBATIM and every later reader reports it. A value
/// stating no endpoint is refused 400 `BadRequestException` naming it, and the api keeps the
/// allowlist it had.
///
/// The rows span what the rule generalises over: the parts an origin carries after the host
/// (nothing, a port, a path, a port AND a path, a query, a fragment), the wildcard, how many
/// entries the list holds, and the two ways a value states no endpoint (no scheme at all, no
/// host). The recorded patch that filed the issue carried an origin with an explicit port and
/// a path, and the recorded refusal beside it carried one with no scheme; each is ONE row.
#[tokio::test]
async fn an_allowed_origin_is_stored_as_written_after_the_host() {
    let emulator = emulator();

    // The allowlist every row starts from, so a refused patch is seen to leave the api's
    // previous origin in place rather than clearing it.
    let seeded = json!(["https://app.example.com"]);
    let rows: &[(&str, Value, bool)] = &[
        ("an origin with nothing after the host", json!(["https://app.example.com"]), true),
        ("an origin with an explicit port", json!(["https://app.example.com:8443"]), true),
        ("an origin with a path", json!(["https://app.example.com/ui"]), true),
        (
            "an origin with an explicit port and a path",
            json!(["https://app.example.com:8443/ui"]),
            true,
        ),
        (
            "a deeper path on a loopback front end",
            json!(["http://localhost:3000/app/admin"]),
            true,
        ),
        ("an origin with a query", json!(["https://app.example.com/ui?v=1"]), true),
        ("an origin with a fragment", json!(["https://app.example.com/ui#top"]), true),
        ("the wildcard", json!(["*"]), true),
        (
            "several entries, each written differently",
            json!([
                "https://app.example.com",
                "https://admin.example.com:8443/ui",
                "http://localhost:3000/app"
            ]),
            true,
        ),
        ("an origin with no scheme", json!(["app.example.com:8443/ui"]), false),
        ("a scheme with no host", json!(["https://"]), false),
    ];

    for (index, (case, origins, accepted)) in rows.iter().enumerate() {
        let mut request = http_api(&format!("cors-origin-patch-{index}"));
        request["corsConfiguration"] = json!({ "allowOrigins": seeded.clone() });
        let api_id = create_api(&emulator, case, &request).await;

        let (status, answered) = update_api(
            &emulator,
            &api_id,
            &json!({ "corsConfiguration": { "allowOrigins": origins } }),
        )
        .await;
        if *accepted {
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from UpdateApi, got {status} {answered}"
            );
            assert_eq!(
                answered
                    .get("corsConfiguration")
                    .and_then(|cors| cors.get("allowOrigins")),
                Some(origins),
                "case {case:?}: expected the patch to answer the origins it was given, got \
                 {answered}"
            );
            // The round trip: the stored allowlist is the one the patch asked for, not the
            // one the api carried before it.
            let (status, fetched) = get_api(&emulator, &api_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
            );
            assert_eq!(
                fetched
                    .get("corsConfiguration")
                    .and_then(|cors| cors.get("allowOrigins")),
                Some(origins),
                "case {case:?}: expected GetApi to report the origins the patch stored, got \
                 {fetched}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from UpdateApi, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {answered}"
        );
        let offending = origins[0].as_str().expect("the row's origin is a string");
        assert_eq!(
            as_str(&answered, "message"),
            format!("Invalid format for origin {offending}"),
            "case {case:?}: expected the malformed-origin sentence naming the value sent, got \
             {answered}"
        );
        let (_, fetched) = get_api(&emulator, &api_id).await;
        assert_eq!(
            fetched
                .get("corsConfiguration")
                .and_then(|cors| cors.get("allowOrigins")),
            Some(&seeded),
            "case {case:?}: a refused patch must leave the stored allowlist alone, got {fetched}"
        );
    }
}
