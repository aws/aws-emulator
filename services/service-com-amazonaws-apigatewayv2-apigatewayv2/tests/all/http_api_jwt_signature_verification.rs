// SPDX-License-Identifier: CC0-1.0

//! What a JWT authorizer of an HTTP api does with the SIGNATURE of the token presented to it,
//! driven with tokens a user pool of this same emulator really minted.
//!
//! The rule these rows assert:
//!
//! > A route whose `AuthorizationType` is `JWT` admits a presented token only when its
//! > SIGNATURE verifies against the key set the identity provider its `JWTConfiguration$Issuer`
//! > names PUBLISHES — the RFC 7515 §5.2 check: the key the token's `kid` names in that
//! > published set, over the token's own encoded header and claim set. A token whose claims are
//! > untouched and whose signature does not check out against that key is refused `401`
//! > `{"message":"Unauthorized"}`, and the route's integration is NOT performed, because every
//! > claim of a token the issuer did not sign is a value its sender wrote.
//!
//! Why it matters: verifying the issuer's signature is the authorizer's entire purpose. A gate
//! that reads only the claims admits a token anybody can mint with any claims, so a client
//! developed against such a gate ships authorization AWS would refuse — and its tests pass
//! while forged tokens are served.
//!
//! The rows span what the rule generalises over: WHICH part of the signed token was rewritten
//! after the pool signed it — the signature's bytes (inverted, and truncated), the signature of
//! ANOTHER token of the same pool and client, the claim set re-encoded under the original
//! signature, and the JOSE header's `kid` pointed at a key the published set does not hold —
//! beside the pool's own token, untouched, which the same route serves.
//!
//! The pool is created in this same engine and the token comes from its own
//! machine-to-machine grant, so the key set the gate verifies against is the one that pool
//! publishes rather than a value written here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as user_pools;

use crate::api_lifecycle::as_str;
use crate::http_api_backend_dispatch::{
    control, emulator_with_lambda, given_function, lambda_integration,
};
use crate::http_api_jwt_scope_gate::{
    claims_of, cognito, cognito_host, granted_token, m2m_client, resource_server_scopes, scope,
    READ, RESOURCE_SERVER,
};
use crate::websocket_handshake_data_plane::{message, send};

/// The identity source the authorizer extracts the token from, the one
/// `Authorizer$IdentitySource` names in its own example.
const IDENTITY_SOURCE: &str = "$request.header.Authorization";

/// The one route the api carries, and the marker its function answers with: a row that reached
/// the integration is observed by the FUNCTION's own answer, so a refused row is one in which
/// that marker appears nowhere.
const ROUTE_PATH: &str = "/orders";
const INTEGRATION_MARKER: &str = "the-integration-ran";

/// The statuses and sentences this suite reads.
const SERVED: u16 = 200;
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The handler the route fronts: it answers the marker, so an admitted row is evidence the
/// integration was performed.
const REPORTS_THE_MARKER: &str = "import json\n\
     def lambda_handler(event, context):\n\
     \x20   return {'statusCode': 200, 'headers': {'content-type': 'application/json'},\n\
     \x20            'body': json.dumps({'marker': 'the-integration-ran'})}\n";

/// `token` with its SIGNATURE segment replaced by `signature`, its header and claim set left
/// exactly as the issuer signed them.
///
/// `pub(crate)` because the suite that pins the ORDER the gate's clauses are decided in
/// (`http_api_jwt_signature_precedes_scope`) presents the same forgeries at a route whose
/// `AuthorizationScopes` the token would otherwise meet, and a second copy of a forgery would
/// be a second statement of what "the issuer did not sign this" means.
pub(crate) fn with_signature(token: &str, signature: &str) -> String {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "a minted token must be a compact JWS of three segments, got {token:?}"
    );
    format!("{}.{}.{signature}", segments[0], segments[1])
}

/// The SIGNATURE segment of `token`.
pub(crate) fn signature_of(token: &str) -> String {
    token.split('.').nth(2).unwrap_or_default().to_string()
}

/// Every byte of `segment` inverted, re-encoded as the base64url segment a JWS carries: the
/// same number of signature bytes, none of them the issuer's.
pub(crate) fn inverted(segment: &str) -> String {
    let bytes = service_common::jwt::decode_base64url(segment)
        .unwrap_or_else(|| panic!("a minted token's signature must be base64url, got {segment:?}"));
    let flipped: Vec<u8> = bytes.iter().map(|byte| !byte).collect();
    service_common::jwt::encode_base64url(&flipped)
}

/// `segment` with its last four signature bytes taken off.
pub(crate) fn truncated(segment: &str) -> String {
    let mut bytes = service_common::jwt::decode_base64url(segment)
        .unwrap_or_else(|| panic!("a minted token's signature must be base64url, got {segment:?}"));
    bytes.truncate(bytes.len().saturating_sub(4));
    service_common::jwt::encode_base64url(&bytes)
}

/// `token` with one member added to its CLAIM SET and the issuer's signature kept: the form a
/// sender takes when it rewrites what a token claims.
fn with_rewritten_claims(token: &str) -> String {
    let segments: Vec<&str> = token.split('.').collect();
    let mut claims = claims_of(token);
    if let Some(object) = claims.as_object_mut() {
        object.insert("rewritten_by".to_string(), json!("the sender"));
    }
    let encoded = service_common::jwt::encode_base64url(
        &serde_json::to_vec(&claims).expect("the claim set serializes"),
    );
    format!("{}.{encoded}.{}", segments[0], segments[2])
}

/// `token` with its JOSE header's `kid` pointed at a key the published set does not hold, its
/// claim set and signature untouched.
fn with_unknown_key_id(token: &str) -> String {
    with_key_id(token, "a-key-the-pool-never-published")
}

/// `token` with its JOSE header's `kid` pointed at `key_id`, its claim set and signature
/// untouched — the forgery that keeps every signed byte and changes only WHICH key a verifier
/// is told to check them against.
pub(crate) fn with_key_id(token: &str, key_id: &str) -> String {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "a minted token must be a compact JWS of three segments, got {token:?}"
    );
    let decoded = service_common::jwt::decode_base64url(segments[0])
        .unwrap_or_else(|| panic!("a minted token's header must be base64url, got {token:?}"));
    let mut header: Value = serde_json::from_slice(&decoded).expect("the header is JSON");
    if let Some(object) = header.as_object_mut() {
        object.insert("kid".to_string(), json!(key_id));
    }
    let encoded = service_common::jwt::encode_base64url(
        &serde_json::to_vec(&header).expect("the header serializes"),
    );
    format!("{encoded}.{}.{}", segments[1], segments[2])
}

/// The key id a minted token's JOSE header names (RFC 7515 §4.1.4): WHICH key of the issuer's
/// published set signed it.
pub(crate) fn key_id_of(token: &str) -> String {
    let segment = token.split('.').next().unwrap_or_default();
    let decoded = service_common::jwt::decode_base64url(segment)
        .unwrap_or_else(|| panic!("a minted token's header must be base64url, got {token:?}"));
    let header: Value = serde_json::from_slice(&decoded).expect("the header is JSON");
    header
        .get("kid")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a minted token's header must name its key, got {header}"))
        .to_string()
}

/// Mount this service, AWS Lambda and Amazon Cognito user pools on one engine.
fn emulator_with_lambda_and_user_pools() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut emulator, engine) = emulator_with_lambda();
    emulator.register_service(user_pools::EmulatedService::new(Arc::clone(&engine)));
    (emulator, engine)
}

/// The api this suite deploys: a JWT authorizer of the pool, one Lambda-proxied route behind
/// it, and the stage that serves the api's root. Answers the host its `ApiEndpoint` names.
async fn deploy(
    emulator: &MultiServiceRouter,
    issuer: &str,
    audience: &str,
    function_arn: &str,
) -> String {
    let (status, api) = control(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "jwt-signature-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateApi must answer 201, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");
    let host = as_str(&api, "apiEndpoint")
        .split_once("://")
        .map(|(_scheme, rest)| rest.to_string())
        .unwrap_or_default();

    let (status, authorizer) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/authorizers"),
        Some(json!({
            "name": "pool-authorizer",
            "authorizerType": "JWT",
            "identitySource": [IDENTITY_SOURCE],
            "jwtConfiguration": { "issuer": issuer, "audience": [audience] }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateAuthorizer must answer 201, got {status} {authorizer}"
    );
    let authorizer_id = as_str(&authorizer, "authorizerId");

    let (status, integration) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(lambda_integration(function_arn, "2.0")),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateIntegration must answer 201, got {status} {integration}"
    );
    let integration_id = as_str(&integration, "integrationId");

    let (status, route) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({
            "routeKey": format!("GET {ROUTE_PATH}"),
            "target": format!("integrations/{integration_id}"),
            "authorizationType": "JWT",
            "authorizerId": authorizer_id
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateRoute must answer 201, got {status} {route}"
    );

    let (status, stage) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": "$default", "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateStage must answer 201, got {status} {stage}"
    );
    host
}

/// One row: the token presented, and whether the route serves it.
struct Row {
    case: String,
    presented: String,
    served: bool,
}

#[tokio::test]
async fn a_jwt_route_admits_only_a_token_the_issuer_signed() {
    let (emulator, engine) = emulator_with_lambda_and_user_pools();

    // 1. The pool, its resource server, one app client of it and two tokens its own
    //    machine-to-machine grant minted — so both the token AND the key set the gate verifies
    //    against come from that pool rather than from this suite.
    let pool = cognito(
        &emulator,
        "CreateUserPool",
        json!({ "PoolName": "jwt-signature-pool" }),
    )
    .await;
    let pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an Id, got {pool}"))
        .to_string();
    cognito(
        &emulator,
        "CreateResourceServer",
        json!({
            "UserPoolId": pool_id,
            "Identifier": RESOURCE_SERVER,
            "Name": "the orders api",
            "Scopes": resource_server_scopes(),
        }),
    )
    .await;
    let client_id = m2m_client(&emulator, &pool_id, "the-apis-client").await;
    let token = granted_token(&emulator, &client_id, &[scope(READ)]).await;
    let another = granted_token(&emulator, &client_id, &[scope(READ)]).await;

    // The issuer a JWT authorizer records for such a pool: "an Amazon Cognito user pool has the
    // following format: https://cognito-idp.{region}.amazonaws.com/{userPoolId}"
    // (`JWTConfiguration$Issuer`).
    let issuer = format!("https://{}/{pool_id}", cognito_host());
    let claims = claims_of(&token);
    assert_eq!(
        claims.get("iss").and_then(Value::as_str),
        Some(issuer.as_str()),
        "the pool's access token must name the documented issuer, got {claims}"
    );

    // 2. The api, and the one route its authorizer fronts.
    let function = given_function(
        &emulator,
        &engine,
        "the signature-gated route",
        "jwt-signature-marker",
        REPORTS_THE_MARKER,
    )
    .await;
    let host = deploy(&emulator, &issuer, &client_id, &function).await;

    // 3. The table. Every forged row leaves the CLAIMS the gate reads untouched — the same
    //    issuer, audience and validity window the served row carries — so what each one varies
    //    is only whether the issuer signed what was presented.
    let signature = signature_of(&token);
    let rows = vec![
        Row {
            case: "the token the pool minted, untouched".to_string(),
            presented: token.clone(),
            served: true,
        },
        Row {
            case: "every byte of the signature inverted".to_string(),
            presented: with_signature(&token, &inverted(&signature)),
            served: false,
        },
        Row {
            case: "the signature with its last bytes taken off".to_string(),
            presented: with_signature(&token, &truncated(&signature)),
            served: false,
        },
        Row {
            case: "the signature of another token of the same pool and client".to_string(),
            presented: with_signature(&token, &signature_of(&another)),
            served: false,
        },
        Row {
            case: "a claim added to the claim set under the issuer's own signature".to_string(),
            presented: with_rewritten_claims(&token),
            served: false,
        },
        Row {
            case: "the header pointed at a key the pool never published".to_string(),
            presented: with_unknown_key_id(&token),
            served: false,
        },
        Row {
            // The last row is the first one again: a refused request leaves nothing behind, so
            // the token the pool really signed is still served after every forgery above.
            case: "the pool's own token again, after every forgery above".to_string(),
            presented: token.clone(),
            served: true,
        },
    ];

    for row in &rows {
        let case = &row.case;
        let bearer = format!("Bearer {}", row.presented);
        let answer = send(
            &emulator,
            &host,
            "GET",
            ROUTE_PATH,
            &[("authorization", bearer.as_str())],
        )
        .await;
        if row.served {
            assert_eq!(
                answer.status,
                SERVED,
                "case {case:?}: the route must be served by its integration, got {}",
                answer.summary()
            );
            assert!(
                answer.text.contains(INTEGRATION_MARKER),
                "case {case:?}: expected the integration's own answer, got {}",
                answer.summary()
            );
            continue;
        }
        assert_eq!(
            (answer.status, message(&answer).as_str()),
            (UNAUTHORIZED, UNAUTHORIZED_MESSAGE),
            "case {case:?}: a token whose signature does not verify against the issuer's key \
             set must be refused ({UNAUTHORIZED}, {UNAUTHORIZED_MESSAGE:?}), got {}",
            answer.summary()
        );
        assert!(
            !answer.text.contains(INTEGRATION_MARKER),
            "case {case:?}: the route's integration must not be performed for a refused \
             token, got {}",
            answer.summary()
        );
    }
}
