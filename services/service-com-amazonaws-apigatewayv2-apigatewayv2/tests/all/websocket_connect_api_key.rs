// SPDX-License-Identifier: CC0-1.0

//! The API KEY a WEBSOCKET api's connection request requires, over the wire: what an RFC 6455
//! opening handshake against a deployed stage is answered with when the `$connect` route that
//! serves it was created with `ApiKeyRequired` set.
//!
//! The rule these cases assert, one level above the recorded case (one WebSocket api, one
//! `$connect` route requiring a key, one usage plan over that api stage, one enabled key, and
//! handshakes carrying no key, an unknown key and a disabled key):
//!
//! > A route that requires an API key is served only to a caller whose request presents one
//! > the account's records ADMIT: the value the api's `ApiKeySelectionExpression` selects out
//! > of the request has to resolve to an ENABLED api key the records associate with the api
//! > stage the call addressed — the association being a usage plan whose `apiStages` name that
//! > pair and that meters the key. A call presenting no such value is refused with the
//! > `execute-api` endpoint's own `403` `{"message":"Forbidden"}`, before anything the route
//! > fronts is reached, so a WebSocket handshake is REFUSED rather than upgraded and the
//! > `$connect` integration never runs. The records are read per call, so disabling the key
//! > closes the route to it at once and enabling it again re-opens it.
//!
//! `Route$ApiKeyRequired` "specifies whether an API key is required for the route" and
//! `Api$ApiKeySelectionExpression` is "an API key selection expression. Supported only for
//! WebSocket APIs"
//! (`smithy_query(query="doc", shape="Api", member="ApiKeySelectionExpression")`); the key,
//! the plan and the mapping between them are the API Gateway control plane's own records
//! (`CreateApiKey`, `CreateUsagePlan` — "used to specify who can access associated API
//! stages" — and `CreateUsagePlanKey`), which is why THAT service is mounted beside this one
//! on one engine here: every key a case presents is a key that service minted and a plan it
//! associated, never a value written into a test.
//!
//! Both addresses the handshake can arrive at are driven for every row — this emulator's own
//! service endpoint and the socket the api's `ApiEndpoint` announces — because the decision is
//! the api's records' and must not depend on where the handshake was made: the socket answers
//! an admitted handshake `101`, while the service endpoint cannot switch a connection and
//! answers the address that can (`307`, `websocket_connect_backend.rs`' subject).
//!
//! The rows span what the rule generalises over: what the handshake presents for the key (the
//! planned key, that key disabled and enabled again, an enabled key no plan meters, an
//! enabled key a plan meters for ANOTHER stage of the api, a value no key carries, an empty
//! value, none at all), the spelling of the header the expression names, and — in the last
//! case — whether the `$connect` integration ran at all, which its own unmistakable reply
//! status reports.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_in_region};
use crate::http_api_backend_dispatch::given_function;
use crate::websocket_handshake_data_plane::{send, Answer, CLIENT_KEY};
use crate::websocket_transport_data_plane::dial_loopback;

/// The Region every request below is signed for: the one the Lambda harness creates its
/// functions in, so the api and the function its `$connect` route fronts live in one Region.
const REGION: &str = "us-east-1";

/// The stage the api deploys and every handshake addresses, and a second stage of the same
/// api — created but never addressed — that a plan can be associated with instead.
const STAGE: &str = "edge";
const OTHER_STAGE: &str = "other";

/// The header the api's `ApiKeySelectionExpression` names below, and the expression itself.
const API_KEY_HEADER: &str = "x-api-key";
const KEY_SELECTION_EXPRESSION: &str = "$request.header.x-api-key";

/// The refusal a call no api key admits earns at the `execute-api` endpoint, and the members
/// a WEBSOCKET api's gateway answer names the call by.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";
const GATEWAY_MEMBERS: &[&str] = &["connectionId", "message", "requestId"];

/// The status a completed handshake carries (RFC 6455 §4.1), and the one this emulator's own
/// service endpoint answers an ADMITTED handshake with: it serves one buffered request per
/// call and so switches no connection, naming the api's own socket instead.
const SWITCHING_PROTOCOLS: u16 = 101;
const SWITCH_ADDRESS: u16 = 307;

/// The status the gateway answers while it has no reply from the connection request's
/// function at all — which a loaded host produces transiently while that function's runtime is
/// starting, so a row expecting another answer offers the handshake again until the decision
/// arrives.
const INTERNAL_SERVER_ERROR: u16 = 500;

/// How long such a row keeps offering the handshake, and how often it looks: generous, and
/// bounding no behaviour any row asserts on.
const DECISION_WAIT: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// This service, the API Gateway control plane that owns api keys and usage plans, and AWS
/// Lambda, on ONE engine, with request authentication off.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// One request against either API Gateway control plane — the path is what names the surface,
/// and both are signed for [`REGION`].
async fn control(
    emulator: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    call_in_region(emulator, REGION, method, uri, body).await
}

/// Create one resource and answer the created body, asserting the create was accepted.
async fn created(
    emulator: &MultiServiceRouter,
    case: &str,
    uri: &str,
    body: Value,
    what: &str,
) -> Value {
    let (status, created) = control(emulator, "POST", uri, Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: {what} must answer 201, got {status} {created}"
    );
    created
}

/// A `$connect` handler answering one proxy reply, whatever event it is handed: the reply the
/// gateway reads the connection request's decision out of.
fn answering_handler(status: u16, body: &str) -> String {
    format!("def lambda_handler(event, context):\n    return {{'statusCode': {status}, 'body': '{body}'}}\n")
}

/// An api whose `$connect` route REQUIRES an api key, deployed to one stage, with the two
/// addresses a handshake reaches it at.
struct Gated {
    api_id: String,
    /// The api's own `execute-api` host, which this emulator's front door claims.
    endpoint_host: String,
    /// The `host:port` of the socket the api's `ApiEndpoint` announces.
    authority: String,
}

/// Create a WEBSOCKET api whose `$connect` route fronts a function answering
/// `(status, body)` and requires an api key, and release a deployment to [`STAGE`].
///
/// Every record the data plane then reads is read back through its own `Get…` first — the
/// route's `ApiKeyRequired` echo included, which is the control-plane half the issue's own
/// checks already pass — so what a handshake is answered from is the stored configuration and
/// not an echo of the request.
async fn deploy_gated(
    emulator: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    function_name: &str,
    connect_reply: (u16, &str),
) -> Gated {
    let api = created(
        emulator,
        case,
        "/v2/apis",
        json!({
            "name": "key-gated-socket",
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": "$request.body.action",
            "apiKeySelectionExpression": KEY_SELECTION_EXPRESSION,
        }),
        "CreateApi",
    )
    .await;
    let api_id = as_str(&api, "apiId");
    let announced = as_str(&api, "apiEndpoint");
    let authority = announced
        .strip_prefix("wss://")
        .unwrap_or_else(|| {
            panic!("case {case:?}: a WEBSOCKET api must announce a wss:// socket, got {announced:?}")
        })
        .to_string();

    let (status, stored_api) = control(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi must answer 200, got {status} {stored_api}"
    );
    assert_eq!(
        as_str(&stored_api, "apiKeySelectionExpression"),
        KEY_SELECTION_EXPRESSION,
        "case {case:?}: the stored api must report the key selection expression it was \
         created with, got {stored_api}"
    );

    let (reply_status, reply_body) = connect_reply;
    let function = given_function(
        emulator,
        engine,
        case,
        function_name,
        &answering_handler(reply_status, reply_body),
    )
    .await;
    let integration = created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/integrations"),
        json!({ "integrationType": "AWS_PROXY", "integrationUri": function }),
        "CreateIntegration",
    )
    .await;
    let integration_id = as_str(&integration, "integrationId");
    let route = created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/routes"),
        json!({
            "routeKey": "$connect",
            "apiKeyRequired": true,
            "target": format!("integrations/{integration_id}"),
        }),
        "CreateRoute",
    )
    .await;
    assert_eq!(
        route.get("apiKeyRequired"),
        Some(&json!(true)),
        "case {case:?}: CreateRoute must echo the ApiKeyRequired it stored, got {route}"
    );
    let route_id = as_str(&route, "routeId");
    let (status, stored_route) = control(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/routes/{route_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRoute must answer 200, got {status} {stored_route}"
    );
    assert_eq!(
        stored_route.get("apiKeyRequired"),
        Some(&json!(true)),
        "case {case:?}: the stored route must report that it requires an api key, got \
         {stored_route}"
    );

    for stage in [STAGE, OTHER_STAGE] {
        created(
            emulator,
            case,
            &format!("/v2/apis/{api_id}/stages"),
            json!({ "stageName": stage }),
            "CreateStage",
        )
        .await;
    }
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/deployments"),
        json!({ "stageName": STAGE }),
        "CreateDeployment",
    )
    .await;
    let (status, stage) = control(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages/{STAGE}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetStage must answer 200, got {status} {stage}"
    );
    assert!(
        !as_str(&stage, "deploymentId").is_empty(),
        "case {case:?}: the stage must carry the released deployment, got {stage}"
    );

    Gated {
        endpoint_host: format!("{api_id}.execute-api.{REGION}.amazonaws.com"),
        authority,
        api_id,
    }
}

/// One api key the account holds: the record's own id and the value a client presents.
struct Key {
    id: String,
    value: String,
}

/// Create one ENABLED api key through the service that owns api keys, and answer the id and
/// the value IT minted — never a value written here.
async fn api_key(emulator: &MultiServiceRouter, case: &str, name: &str) -> Key {
    let created = created(
        emulator,
        case,
        "/apikeys",
        json!({ "name": name, "enabled": true }),
        "CreateApiKey",
    )
    .await;
    let value = as_str(&created, "value");
    assert!(
        !value.is_empty(),
        "case {case:?}: CreateApiKey must answer the key value it minted, got {created}"
    );
    Key {
        id: as_str(&created, "id"),
        value,
    }
}

/// Meter `key` through a usage plan over `(api_id, stage)` — the association that admits the
/// key at that api stage: a plan whose `apiStages` name the pair, plus the `UsagePlanKey` that
/// maps the key into it.
async fn metered(
    emulator: &MultiServiceRouter,
    case: &str,
    plan_name: &str,
    key: &Key,
    api_id: &str,
    stage: &str,
) {
    let plan = created(
        emulator,
        case,
        "/usageplans",
        json!({
            "name": plan_name,
            "apiStages": [{ "apiId": api_id, "stage": stage }],
        }),
        "CreateUsagePlan",
    )
    .await;
    let plan_id = as_str(&plan, "id");
    created(
        emulator,
        case,
        &format!("/usageplans/{plan_id}/keys"),
        json!({ "keyId": key.id, "keyType": "API_KEY" }),
        "CreateUsagePlanKey",
    )
    .await;
}

/// Patch one api key's `enabled` flag, the way a client revokes and restores a key, and read
/// the stored record back.
async fn set_enabled(emulator: &MultiServiceRouter, case: &str, key: &Key, enabled: bool) {
    let (status, patched) = control(
        emulator,
        "PATCH",
        &format!("/apikeys/{}", key.id),
        Some(json!({
            "patchOperations": [
                { "op": "replace", "path": "/enabled", "value": enabled.to_string() }
            ]
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateApiKey must answer 200, got {status} {patched}"
    );
    assert_eq!(
        patched.get("enabled"),
        Some(&json!(enabled)),
        "case {case:?}: the patched key must report enabled={enabled}, got {patched}"
    );
}

/// The RFC 6455 fields of §4.1, plus whatever `fields` a row presents.
fn handshake_fields<'f>(fields: &[(&'f str, &'f str)]) -> Vec<(&'f str, &'f str)> {
    let mut sent: Vec<(&str, &str)> = vec![
        ("connection", "Upgrade"),
        ("upgrade", "websocket"),
        ("sec-websocket-key", CLIENT_KEY),
        ("sec-websocket-version", "13"),
    ];
    sent.extend_from_slice(fields);
    sent
}

/// Offer the handshake at this emulator's own SERVICE endpoint, at the api's `execute-api`
/// host.
async fn endpoint_handshake(
    emulator: &MultiServiceRouter,
    gated: &Gated,
    fields: &[(&str, &str)],
) -> Answer {
    send(
        emulator,
        &gated.endpoint_host,
        "GET",
        &format!("/{STAGE}"),
        &handshake_fields(fields),
    )
    .await
}

/// What a handshake offered at the api's own announced socket came to: the status, and the
/// document a refusal carried.
struct SocketAnswer {
    status: u16,
    body: Value,
}

/// Offer the handshake at the socket the api's `ApiEndpoint` announces, carrying `fields`
/// beside the RFC 6455 ones.
///
/// A completed handshake is read as the `101` the client library verified and the socket is
/// then dropped, which closes the connection; a refused one is read as the status and the
/// body the endpoint answered.
async fn socket_handshake(case: &str, gated: &Gated, fields: &[(&str, &str)]) -> SocketAnswer {
    let stream = dial_loopback(case, &gated.authority)
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the announced socket {:?} must accept a connection, got {error}",
                gated.authority
            )
        });
    let mut builder = http::Request::builder()
        .uri(format!("ws://{}/{STAGE}", gated.authority))
        .header("host", &gated.authority);
    for (name, value) in handshake_fields(fields) {
        builder = builder.header(name, value);
    }
    let request = builder.body(()).expect("the handshake request builds");
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((socket, response)) => {
            drop(socket);
            SocketAnswer {
                status: response.status().as_u16(),
                body: Value::Null,
            }
        }
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            let status = response.status().as_u16();
            let body = response
                .body()
                .as_ref()
                .and_then(|bytes| serde_json::from_slice(bytes).ok())
                .unwrap_or(Value::Null);
            SocketAnswer { status, body }
        }
        Err(error) => panic!("case {case:?}: the handshake failed before any answer: {error}"),
    }
}

/// Assert the handshake was REFUSED as the `execute-api` endpoint refuses a call no api key
/// admits: `403`, the fixed sentence, and the members a WEBSOCKET api's gateway answer names
/// the call by — with nothing upgraded.
fn assert_forbidden(case: &str, seam: &str, status: u16, body: &Value) {
    assert_eq!(
        status, FORBIDDEN,
        "case {case:?} ({seam}): expected the endpoint's refusal of a call no api key \
         admits, got {status} {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(FORBIDDEN_MESSAGE),
        "case {case:?} ({seam}): expected the fixed sentence {FORBIDDEN_MESSAGE:?}, got {body}"
    );
    let mut members: Vec<&str> = body
        .as_object()
        .map(|document| document.keys().map(String::as_str).collect())
        .unwrap_or_default();
    members.sort_unstable();
    assert_eq!(
        members, GATEWAY_MEMBERS,
        "case {case:?} ({seam}): expected the gateway answer's own member set, got {body}"
    );
}

/// Offer the handshake at BOTH addresses until each is answered something other than the
/// gateway's own `500`, and assert what the row expects of it.
///
/// `admitted` says the key the row presents admits the call: the socket then completes the
/// handshake (`101`) and the service endpoint sends the client to that socket (`307`), while a
/// row no key admits is refused at both. The wait is for the connection request's own
/// DECISION — a condition — and nothing asserts on the clock: a function whose runtime is
/// still starting leaves the gateway with no reply to read, which is the one transient answer
/// looked past.
async fn assert_handshakes(
    emulator: &MultiServiceRouter,
    gated: &Gated,
    case: &str,
    fields: &[(&str, &str)],
    admitted: bool,
) {
    let deadline = std::time::Instant::now() + DECISION_WAIT;
    loop {
        let answer = endpoint_handshake(emulator, gated, fields).await;
        if answer.status == INTERNAL_SERVER_ERROR && std::time::Instant::now() < deadline {
            tokio::time::sleep(LOOK_INTERVAL).await;
            continue;
        }
        assert_ne!(
            answer.status, SWITCHING_PROTOCOLS,
            "case {case:?} (the service endpoint): a 101 would promise a socket this seam \
             cannot carry, got {}",
            answer.summary()
        );
        if admitted {
            assert_eq!(
                answer.status, SWITCH_ADDRESS,
                "case {case:?} (the service endpoint): the key this handshake presents admits \
                 the call, so it must be sent to the api's own socket, got {}",
                answer.summary()
            );
        } else {
            assert_forbidden(case, "the service endpoint", answer.status, &answer.body);
        }
        break;
    }
    loop {
        let answer = socket_handshake(case, gated, fields).await;
        if answer.status == INTERNAL_SERVER_ERROR && std::time::Instant::now() < deadline {
            tokio::time::sleep(LOOK_INTERVAL).await;
            continue;
        }
        if admitted {
            assert_eq!(
                answer.status, SWITCHING_PROTOCOLS,
                "case {case:?} (the api's own socket): the key this handshake presents admits \
                 the call, so the handshake must be completed, got {} {}",
                answer.status, answer.body
            );
        } else {
            assert_forbidden(case, "the api's own socket", answer.status, &answer.body);
        }
        break;
    }
}

/// One row of the presented-key table: the row's name, the field the handshake carries for
/// the key the route requires (none at all for a handshake presenting nothing), and whether
/// the records ADMIT what it presents.
type PresentedRow<'r> = (&'r str, Option<(&'r str, &'r str)>, bool);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_an_enabled_key_metered_for_this_api_stage_opens_a_key_required_connect_route() {
    let case = "a $connect route requiring an api key";
    let (emulator, engine) = emulator();
    let gated = deploy_gated(&emulator, &engine, case, "connect-admitting", (200, "ok")).await;

    // Every key below is one the service that OWNS api keys minted, and every association is
    // one it stored: the planned key metered for the stage the handshake addresses, an
    // enabled key no plan meters at all, and an enabled key metered for ANOTHER stage of the
    // same api.
    let planned = api_key(&emulator, case, "planned").await;
    metered(
        &emulator,
        case,
        "plan-for-the-stage",
        &planned,
        &gated.api_id,
        STAGE,
    )
    .await;
    let unmetered = api_key(&emulator, case, "unmetered").await;
    let elsewhere = api_key(&emulator, case, "elsewhere").await;
    metered(
        &emulator,
        case,
        "plan-for-another-stage",
        &elsewhere,
        &gated.api_id,
        OTHER_STAGE,
    )
    .await;

    // The rows differ along what the handshake presents for the key the route requires, and
    // along the spelling of the header the api's expression names.
    let rows: &[PresentedRow<'_>] = &[
        (
            "the key a usage plan meters for this api stage",
            Some((API_KEY_HEADER, planned.value.as_str())),
            true,
        ),
        (
            "that same key under the header name spelled in upper case",
            Some(("X-API-KEY", planned.value.as_str())),
            true,
        ),
        ("no api key at all", None, false),
        (
            "a value no api key of the account carries",
            Some((API_KEY_HEADER, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
            false,
        ),
        (
            "the header present but empty",
            Some((API_KEY_HEADER, "")),
            false,
        ),
        (
            "an enabled key no usage plan meters",
            Some((API_KEY_HEADER, unmetered.value.as_str())),
            false,
        ),
        (
            "an enabled key metered for another stage of this api",
            Some((API_KEY_HEADER, elsewhere.value.as_str())),
            false,
        ),
    ];
    for (row, presented, admitted) in rows {
        let fields: Vec<(&str, &str)> = presented.map(|field| vec![field]).unwrap_or_default();
        assert_handshakes(&emulator, &gated, row, &fields, *admitted).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disabling_the_metered_api_key_closes_the_route_until_it_is_enabled_again() {
    let case = "the metered key disabled and enabled again";
    let (emulator, engine) = emulator();
    let gated = deploy_gated(&emulator, &engine, case, "connect-revocable", (200, "ok")).await;
    let planned = api_key(&emulator, case, "revocable").await;
    metered(
        &emulator,
        case,
        "plan-for-the-stage",
        &planned,
        &gated.api_id,
        STAGE,
    )
    .await;
    let fields = [(API_KEY_HEADER, planned.value.as_str())];

    // The records are read per handshake, so the SEQUENCE is the rule: the same key value
    // opens the route, is refused while the record is disabled, and opens it again once the
    // record is enabled — with nothing redeployed in between.
    let steps: &[(&str, Option<bool>, bool)] = &[
        ("the key as created, enabled", None, true),
        ("the key disabled", Some(false), false),
        ("the key enabled again", Some(true), true),
    ];
    for (step, set, admitted) in steps {
        if let Some(enabled) = set {
            set_enabled(&emulator, step, &planned, *enabled).await;
        }
        assert_handshakes(&emulator, &gated, step, &fields, *admitted).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_handshake_no_api_key_admits_never_reaches_the_connect_integration() {
    let case = "the connection request's own reply";
    let (emulator, engine) = emulator();
    // A `$connect` function whose reply is a status NOTHING else in this path produces, so the
    // answer says which decided the handshake: the gate in front of the route, or the route's
    // own integration.
    const TEAPOT: u16 = 418;
    const TEAPOT_BODY: &str = "the connect integration ran";
    let gated = deploy_gated(
        &emulator,
        &engine,
        case,
        "connect-teapot",
        (TEAPOT, TEAPOT_BODY),
    )
    .await;
    let planned = api_key(&emulator, case, "planned").await;
    metered(
        &emulator,
        case,
        "plan-for-the-stage",
        &planned,
        &gated.api_id,
        STAGE,
    )
    .await;

    // Presenting the metered key, the integration RUNS and its own reply is what refuses the
    // handshake — which is how this row proves the negative one below.
    let deadline = std::time::Instant::now() + DECISION_WAIT;
    let ran = loop {
        let answer = endpoint_handshake(
            &emulator,
            &gated,
            &[(API_KEY_HEADER, planned.value.as_str())],
        )
        .await;
        if answer.status == INTERNAL_SERVER_ERROR && std::time::Instant::now() < deadline {
            tokio::time::sleep(LOOK_INTERVAL).await;
            continue;
        }
        break answer;
    };
    assert_eq!(
        ran.status, TEAPOT,
        "case {case:?}: a handshake the key admits is decided by the $connect integration, so \
         it must be answered that integration's own status, got {}",
        ran.summary()
    );
    assert_eq!(
        ran.text, TEAPOT_BODY,
        "case {case:?}: expected the body the $connect integration answered, got {:?}",
        ran.text
    );

    // Presenting nothing, the answer is the endpoint's own refusal and NOT the integration's
    // reply: the integration was never sent the connection request.
    for (seam, status, body) in [
        {
            let answer = endpoint_handshake(&emulator, &gated, &[]).await;
            ("the service endpoint", answer.status, answer.body)
        },
        {
            let answer = socket_handshake(case, &gated, &[]).await;
            ("the api's own socket", answer.status, answer.body)
        },
    ] {
        assert_ne!(
            status, TEAPOT,
            "case {case:?} ({seam}): a handshake no api key admits must not reach the \
             $connect integration, got its own reply {status} {body}"
        );
        assert_forbidden(case, seam, status, &body);
    }
}
