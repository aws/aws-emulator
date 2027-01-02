// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the members that ask an api for a CAPABILITY the APIs of its
//! protocol do not have.
//!
//! The rule, one level above the recorded cases (one HTTP api asked to skip schema validation
//! and one asked to change the expression it selects api keys by):
//!
//! > A member whose documentation reads "Supported only for WebSocket APIs" and which asks the
//! > api itself to DO something — validate the models a deployment freezes
//! > (`DisableSchemaValidation`), select an API key out of a call
//! > (`ApiKeySelectionExpression`) — is refused `400 BadRequestException` on an api of the
//! > other protocol, with the sentence that states those APIs do not support that capability.
//! > The refusal is answered before anything is written, so a refused create leaves no api
//! > behind and a refused patch applies none of its other members; a request that asks for
//! > nothing — the flag carried `false`, which is what such an api does anyway, or the member
//! > left out — is accepted, and so is every value on an api of the protocol that HAS the
//! > capability.
//!
//! The two members differ in WHEN the capability is asked for, which is what the rows span:
//! `DisableSchemaValidation` asks for it on a create as much as on a patch, while an api
//! REPORTS an `ApiKeySelectionExpression` whatever its protocol — the modelled `Api` carries
//! the member and an HTTP api is answered the default — so only the patch, which CHANGES what
//! the api selects by, asks for the capability.
//!
//! Which expressions a WebSocket api may be left selecting by is
//! `api_key_selection_expression_catalog`'s rule; this suite holds only that the member is
//! refused where the api selects no key at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The modelled error every refusal below carries, and its status.
const BAD_REQUEST: &str = "BadRequestException";
const REFUSED: u16 = 400;

/// The statuses this service answers a create and a patch of an api with.
const CREATED: u16 = 201;
const PATCHED: u16 = 201;

/// The route selection expression a WebSocket api is created with ("This property is required
/// for WebSocket APIs", `CreateApi$RouteSelectionExpression`).
const SOCKET_ROUTE_SELECTION: &str = "$request.body.action";

/// The sentence an HTTP api asked to skip validating its models is refused with.
const NO_SCHEMA_VALIDATION: &str = "HTTP APIs currently do not support schema validation";

/// The sentence an HTTP api asked to change the expression it selects api keys by is refused
/// with.
const NO_KEY_SELECTION: &str = "HTTP APIs currently do not support an ApiKeySelectionExpression";

/// One of the two expressions a WebSocket api may select an api key by, used wherever a row
/// configures the member on an api that HAS the capability.
const ADMITTED_KEY_SELECTION: &str = "$context.authorizer.usageIdentifierKey";

/// Create one api and answer `(status, body)`.
async fn create(emulator: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(emulator, "POST", "/v2/apis", Some(body)).await
}

/// Patch `api_id` and answer `(status, body)`.
async fn patch(emulator: &MultiServiceRouter, api_id: &str, body: Value) -> (u16, Value) {
    call(emulator, "PATCH", &format!("/v2/apis/{api_id}"), Some(body)).await
}

/// Read one api back through `GetApi` and answer its record.
async fn stored(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Value {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi must answer 200, got {status} {body}"
    );
    body
}

/// How many apis the store holds, through `GetApis` — what a refused create must not change.
async fn stored_api_count(emulator: &MultiServiceRouter) -> usize {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    assert_eq!(status, 200, "GetApis must answer 200, got {status} {body}");
    body["items"].as_array().map(Vec::len).unwrap_or_default()
}

/// Assert `answered` is the refusal `sentence` names.
fn assert_refused(case: &str, status: u16, answered: &Value, sentence: &str) {
    assert_eq!(
        status, REFUSED,
        "case {case:?}: expected {REFUSED}, got {status} {answered}"
    );
    assert_eq!(
        error_code(answered),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {answered}"
    );
    assert_eq!(
        answered.get("message").and_then(Value::as_str),
        Some(sentence),
        "case {case:?}: expected the sentence {sentence:?}, got {answered}"
    );
}

/// One create row: the api the request describes, and the sentence it is refused with (`None`
/// for a request the service accepts).
struct CreateRow {
    case: &'static str,
    request: Value,
    refused_with: Option<&'static str>,
}

/// The create rows, spanning the protocol the api asks for, whether the capability is asked
/// for at all, and the member's own value.
fn create_rows() -> Vec<CreateRow> {
    vec![
        CreateRow {
            case: "the recorded case: an HTTP api asked to skip schema validation",
            request: json!({
                "name": "schema-validation-http",
                "protocolType": "HTTP",
                "disableSchemaValidation": true
            }),
            refused_with: Some(NO_SCHEMA_VALIDATION),
        },
        CreateRow {
            case: "the same flag turned off on an HTTP api asks for nothing",
            request: json!({
                "name": "schema-validation-http-false",
                "protocolType": "HTTP",
                "disableSchemaValidation": false
            }),
            refused_with: None,
        },
        CreateRow {
            case: "an HTTP api that names the flag not at all",
            request: json!({ "name": "schema-validation-http-absent", "protocolType": "HTTP" }),
            refused_with: None,
        },
        CreateRow {
            case: "a WEBSOCKET api asked for the capability it has",
            request: json!({
                "name": "schema-validation-socket",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION,
                "disableSchemaValidation": true
            }),
            refused_with: None,
        },
        CreateRow {
            case: "an HTTP api asked to skip validation beside members it would otherwise take",
            request: json!({
                "name": "schema-validation-http-with-more",
                "protocolType": "HTTP",
                "description": "before",
                "version": "1.0",
                "disableSchemaValidation": true
            }),
            refused_with: Some(NO_SCHEMA_VALIDATION),
        },
        CreateRow {
            // A CREATE takes the member whatever the protocol: the modelled `Api` reports one
            // for an api of either, and an HTTP api is answered the default.
            case: "an HTTP api created with an api key selection expression",
            request: json!({
                "name": "key-selection-http-create",
                "protocolType": "HTTP",
                "apiKeySelectionExpression": ADMITTED_KEY_SELECTION
            }),
            refused_with: None,
        },
        CreateRow {
            case: "a WEBSOCKET api created with the same expression",
            request: json!({
                "name": "key-selection-socket-create",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION,
                "apiKeySelectionExpression": ADMITTED_KEY_SELECTION
            }),
            refused_with: None,
        },
    ]
}

/// RULE: a create that asks an api for a capability its protocol does not have is refused with
/// that capability's own sentence and leaves no api behind; every other create is served.
#[tokio::test]
async fn a_create_asking_for_an_absent_capability_is_refused_and_mints_nothing() {
    let emulator = emulator();
    for row in create_rows() {
        let case = row.case;
        let before = stored_api_count(&emulator).await;
        let (status, answered) = create(&emulator, row.request.clone()).await;
        match row.refused_with {
            Some(sentence) => {
                assert_refused(case, status, &answered, sentence);
                assert_eq!(
                    stored_api_count(&emulator).await,
                    before,
                    "case {case:?}: a refused create must leave no api behind"
                );
            }
            None => {
                assert_eq!(
                    status, CREATED,
                    "case {case:?}: CreateApi must answer {CREATED}, got {status} {answered}"
                );
                assert_eq!(
                    stored_api_count(&emulator).await,
                    before + 1,
                    "case {case:?}: an accepted create mints the api"
                );
                // What the api reports for the member is what a later read reports, so the
                // value is the record's and not the answer's alone. `DisableSchemaValidation`
                // is reported by NEITHER — it is a member every write takes and no read
                // answers (`api_schema_validation_is_input_only`) — so the comparison holds
                // for it as two absences.
                let api_id = as_str(&answered, "apiId");
                let read = stored(&emulator, case, &api_id).await;
                for member in ["disableSchemaValidation", "apiKeySelectionExpression"] {
                    assert_eq!(
                        read.get(member),
                        answered.get(member),
                        "case {case:?}: GetApi must report the {member:?} the create answered, \
                         got {read}"
                    );
                }
            }
        }
    }
}

/// One patch row: the api the patch addresses, the patch, and the sentence it is refused with.
struct PatchRow {
    case: &'static str,
    /// The `ProtocolType` of the api the patch addresses.
    protocol_type: &'static str,
    /// The `ApiKeySelectionExpression` that api is CREATED with, where the row needs one: the
    /// member is weighed on whether the patch would MOVE it, so a row about moving it has to
    /// start from another value.
    created_expression: Option<&'static str>,
    patch: Value,
    refused_with: Option<&'static str>,
}

/// The patch rows, spanning the api's protocol, the member asked for, whether the request asks
/// for the capability at all, and whether the value it carries is the one the api already
/// holds.
fn patch_rows() -> Vec<PatchRow> {
    vec![
        PatchRow {
            case: "the recorded case: an HTTP api asked to change its key selection expression",
            protocol_type: "HTTP",
            created_expression: Some(ADMITTED_KEY_SELECTION),
            patch: json!({
                "apiKeySelectionExpression": "$request.header.x-api-key",
                "description": "after"
            }),
            refused_with: Some(NO_KEY_SELECTION),
        },
        PatchRow {
            // A whole desired state, the way an infrastructure tool sends one: the member
            // repeats the value the api already holds, so it asks for no change at all.
            case: "an HTTP api asked for the expression it already holds",
            protocol_type: "HTTP",
            created_expression: Some(ADMITTED_KEY_SELECTION),
            patch: json!({
                "apiKeySelectionExpression": ADMITTED_KEY_SELECTION,
                "description": "after"
            }),
            refused_with: None,
        },
        PatchRow {
            case: "an HTTP api asked to skip schema validation",
            protocol_type: "HTTP",
            created_expression: None,
            patch: json!({ "disableSchemaValidation": true, "description": "after" }),
            refused_with: Some(NO_SCHEMA_VALIDATION),
        },
        PatchRow {
            case: "the flag turned off on an HTTP api asks for nothing",
            protocol_type: "HTTP",
            created_expression: None,
            patch: json!({ "disableSchemaValidation": false, "description": "after" }),
            refused_with: None,
        },
        PatchRow {
            case: "a WEBSOCKET api asked for both capabilities it has",
            protocol_type: "WEBSOCKET",
            created_expression: None,
            patch: json!({
                "apiKeySelectionExpression": ADMITTED_KEY_SELECTION,
                "disableSchemaValidation": true,
                "description": "after"
            }),
            refused_with: None,
        },
        PatchRow {
            case: "an HTTP api patched in nothing but members of its own",
            protocol_type: "HTTP",
            created_expression: None,
            patch: json!({ "description": "after" }),
            refused_with: None,
        },
    ]
}

/// RULE: a patch that asks an api for a capability its protocol does not have is refused with
/// that capability's own sentence and applies NONE of its members — the api is left exactly as
/// it was, the description included.
#[tokio::test]
async fn a_patch_asking_for_an_absent_capability_applies_nothing() {
    let emulator = emulator();
    for row in patch_rows() {
        let case = row.case;
        let mut request = json!({
            "name": "capability-patch",
            "protocolType": row.protocol_type,
            "description": "before"
        });
        if row.protocol_type == "WEBSOCKET" {
            request["routeSelectionExpression"] = json!(SOCKET_ROUTE_SELECTION);
        }
        if let Some(expression) = row.created_expression {
            request["apiKeySelectionExpression"] = json!(expression);
        }
        let (status, created) = create(&emulator, request).await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateApi must answer {CREATED}, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");
        let before = stored(&emulator, case, &api_id).await;

        let (status, answered) = patch(&emulator, &api_id, row.patch.clone()).await;
        match row.refused_with {
            Some(sentence) => {
                assert_refused(case, status, &answered, sentence);
                let after = stored(&emulator, case, &api_id).await;
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused patch must leave the api exactly as it was"
                );
            }
            None => {
                assert_eq!(
                    status, PATCHED,
                    "case {case:?}: UpdateApi must answer {PATCHED}, got {status} {answered}"
                );
                let after = stored(&emulator, case, &api_id).await;
                for (member, value) in row.patch.as_object().expect("the patch is an object") {
                    // A member no read answers is asserted by the suite that owns that rule
                    // (`api_schema_validation_is_input_only`); here it is simply absent.
                    if member == "disableSchemaValidation" {
                        assert_eq!(
                            after.get(member),
                            None,
                            "case {case:?}: no read reports {member:?}, got {after}"
                        );
                        continue;
                    }
                    assert_eq!(
                        after.get(member),
                        Some(value),
                        "case {case:?}: an accepted patch applies {member:?}, got {after}"
                    );
                }
            }
        }
    }
}
