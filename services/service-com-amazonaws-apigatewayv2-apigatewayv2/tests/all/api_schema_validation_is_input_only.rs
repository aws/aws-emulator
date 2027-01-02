// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `Api$DisableSchemaValidation` on the WIRE: a member every write
//! TAKES and no read ANSWERS.
//!
//! The rule, one level above the recorded case (one WEBSOCKET api created with the flag set,
//! whose `CreateApi` answer and whose following `GetApi` both echoed it):
//!
//! > `DisableSchemaValidation` — "Avoid validating models when creating a deployment.
//! > Supported only for WebSocket APIs" (`CreateApi$DisableSchemaValidation`) — is an INPUT of
//! > the api writes and a member of no `Api` view this service serialises: no operation that
//! > reports an api carries a `disableSchemaValidation` key at all, whatever the api's
//! > `ProtocolType` and whatever value its record holds, so an SDK reads the member as unset
//! > and a caller that round-trips an api description writes back no member the service never
//! > sent. The api's RECORD keeps the flag, which is what the writes weigh a request against.
//!
//! The rows span what the rule generalises over: the protocol of the api (the one whose APIs
//! support the capability and the one whose do not), the value the create carried (set,
//! cleared, and the member left out), whether a later patch moved it, and which operation
//! reports the api — `CreateApi`, `GetApi`, `GetApis`, `UpdateApi`, `ImportApi` and
//! `ReimportApi`, which is every operation of this service that answers an `Api`. The refusal
//! half of the member's contract — an HTTP api asked to skip validation — is
//! `api_capability_protocol_refusals`'s rule; this suite only reads what a SERVED call
//! reports.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::api_lifecycle::{as_str, call, emulator_with_engine};

/// The member no `Api` view carries, spelled as the wire names it
/// (`@jsonName("disableSchemaValidation")`).
const MEMBER: &str = "disableSchemaValidation";

/// The statuses this service answers a create, a patch and a read of an api with.
const CREATED: u16 = 201;
const PATCHED: u16 = 201;
const READ: u16 = 200;

/// The route selection expression a WEBSOCKET api is required to carry
/// (`CreateApi$RouteSelectionExpression`, "required for WebSocket APIs").
const SOCKET_ROUTE_SELECTION: &str = "$request.body.action";

/// One row: the api a create describes, the patch that follows it, and the flag the record
/// holds once both have been served.
struct Row {
    case: &'static str,
    request: Value,
    /// A patch this api ACCEPTS, so what the answer reports is a served `UpdateApi`'s.
    patch: Value,
    /// What `Api::disable_schema_validation` holds after the patch — the state the wire keeps
    /// out of every view.
    stored: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a WEBSOCKET api created asking to skip schema validation",
            request: json!({
                "name": "schema-validation-socket-set",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION,
                MEMBER: true
            }),
            patch: json!({ "description": "after" }),
            stored: true,
        },
        Row {
            case: "a WEBSOCKET api created with the flag off and patched to set it",
            request: json!({
                "name": "schema-validation-socket-cleared",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION,
                MEMBER: false
            }),
            patch: json!({ MEMBER: true, "description": "after" }),
            stored: true,
        },
        Row {
            case: "a WEBSOCKET api that names the flag not at all, patched to clear it",
            request: json!({
                "name": "schema-validation-socket-absent",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION
            }),
            patch: json!({ MEMBER: false }),
            stored: false,
        },
        Row {
            case: "an HTTP api created with the flag off",
            request: json!({
                "name": "schema-validation-http-cleared",
                "protocolType": "HTTP",
                MEMBER: false
            }),
            patch: json!({ "description": "after" }),
            stored: false,
        },
        Row {
            case: "an HTTP api that names the flag not at all, patched with it off",
            request: json!({ "name": "schema-validation-http-absent", "protocolType": "HTTP" }),
            patch: json!({ MEMBER: false }),
            stored: false,
        },
    ]
}

/// Assert `answered` reports no [`MEMBER`] — and that it reports the api at all, so the
/// absence is a member left out of a record rather than an empty answer.
fn assert_unreported(case: &str, reporter: &str, answered: &Value) {
    assert_eq!(
        answered.get(MEMBER),
        None,
        "case {case:?}: {reporter} must report no {MEMBER:?}, got {answered}"
    );
    assert!(
        answered.get("apiId").and_then(Value::as_str).is_some()
            && answered.get("protocolType").and_then(Value::as_str).is_some(),
        "case {case:?}: {reporter} must report the api itself, got {answered}"
    );
}

/// What the api `api_id`'s RECORD holds for the flag, read out of the shared engine's own
/// store — the state no view reports.
fn stored_flag(engine: &Arc<engine::InMemoryEngine>, case: &str, api_id: &str) -> bool {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries this service's store");
    let store = state.lock();
    store
        .apis
        .get(api_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the api {api_id}"))
        .disable_schema_validation
}

/// RULE: no operation that reports an api carries `disableSchemaValidation`, whatever the
/// api's protocol and whatever its record holds — while the record goes on holding it.
#[tokio::test]
async fn no_api_view_reports_disable_schema_validation() {
    let (emulator, engine) = emulator_with_engine();
    for row in rows() {
        let case = row.case;
        let (status, created) = call(&emulator, "POST", "/v2/apis", Some(row.request.clone())).await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateApi must answer {CREATED}, got {status} {created}"
        );
        assert_unreported(case, "CreateApi", &created);
        let api_id = as_str(&created, "apiId");

        let (status, fetched) =
            call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, READ,
            "case {case:?}: GetApi must answer {READ}, got {status} {fetched}"
        );
        assert_unreported(case, "GetApi", &fetched);

        let (status, listed) = call(&emulator, "GET", "/v2/apis", None).await;
        assert_eq!(
            status, READ,
            "case {case:?}: GetApis must answer {READ}, got {status} {listed}"
        );
        let entry = listed["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("apiId").and_then(Value::as_str) == Some(&api_id))
            })
            .unwrap_or_else(|| panic!("case {case:?}: GetApis must list the api, got {listed}"));
        assert_unreported(case, "GetApis", entry);

        let (status, updated) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(row.patch.clone()),
        )
        .await;
        assert_eq!(
            status, PATCHED,
            "case {case:?}: UpdateApi must answer {PATCHED}, got {status} {updated}"
        );
        assert_unreported(case, "UpdateApi", &updated);

        let (status, reread) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, READ,
            "case {case:?}: GetApi must answer {READ} after the patch, got {status} {reread}"
        );
        assert_unreported(case, "GetApi after the patch", &reread);

        // The flag is kept where the writes read it, so leaving it off the wire loses no state.
        let held = stored_flag(&engine, case, &api_id);
        assert_eq!(
            held, row.stored,
            "case {case:?}: the record must hold {}, got {held}",
            row.stored
        );
    }
}

/// The OpenAPI definition the import rows carry: one api with one route, which is all an
/// import has to produce for its answer to be an `Api` view.
fn definition(name: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": name, "version": "1.0" },
        "paths": {
            "/items": {
                "get": {
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "GET",
                        "uri": "https://upstream.example.com/items",
                        "payloadFormatVersion": "1.0"
                    }
                }
            }
        }
    })
    .to_string()
}

/// RULE (the same one, through the operations that mint an api from a DEFINITION):
/// `ImportApi` and `ReimportApi` report an api as every other view does, so neither carries
/// `disableSchemaValidation` either.
#[tokio::test]
async fn an_imported_api_reports_no_disable_schema_validation() {
    let (emulator, engine) = emulator_with_engine();
    let case = "an api minted from an OpenAPI definition";

    let (status, imported) = call(
        &emulator,
        "PUT",
        "/v2/apis",
        Some(json!({ "body": definition("imported-schema-validation") })),
    )
    .await;
    assert_eq!(
        status, READ,
        "case {case:?}: ImportApi must answer {READ}, got {status} {imported}"
    );
    assert_unreported(case, "ImportApi", &imported);
    let api_id = as_str(&imported, "apiId");

    let (status, reimported) = call(
        &emulator,
        "PUT",
        &format!("/v2/apis/{api_id}"),
        Some(json!({ "body": definition("reimported-schema-validation") })),
    )
    .await;
    assert_eq!(
        status, READ,
        "case {case:?}: ReimportApi must answer {READ}, got {status} {reimported}"
    );
    assert_unreported(case, "ReimportApi", &reimported);

    let (status, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, READ,
        "case {case:?}: GetApi must answer {READ}, got {status} {fetched}"
    );
    assert_unreported(case, "GetApi", &fetched);

    // An imported api is an HTTP one, whose APIs do not support the capability at all, so the
    // record the import wrote holds the flag cleared.
    let held = stored_flag(&engine, case, &api_id);
    assert!(
        !held,
        "case {case:?}: an imported api's record must hold the flag cleared, got {held}"
    );
}
