// SPDX-License-Identifier: CC0-1.0

//! The ORDER a JWT authorizer of an HTTP api decides its clauses in, driven with tokens a user
//! pool of this same emulator really minted and a function that really ran.
//!
//! The rule these rows assert, one level above any single deployment:
//!
//! > At a route whose `AuthorizationType` is `JWT`, the SIGNATURE clause is decided before any
//! > claim of the presented token is read: a token whose signature does not verify against the
//! > key the identity provider its `JWTConfiguration$Issuer` names publishes for it is refused
//! > `401` `{"message":"Unauthorized"}` whatever it claims — a token whose claims and scopes
//! > would otherwise satisfy the route included — while a token that provider DID sign, which
//! > meets the recorded `Issuer` and `Audience` and claims none of the route's
//! > `AuthorizationScopes`, is refused `403` `{"message":"Forbidden"}` ("otherwise, the
//! > invocation is not authorized", `Route$AuthorizationScopes`). Neither refusal reaches the
//! > route's integration.
//!
//! Why the order is the rule and not an implementation detail: the two refusals say different
//! things to a client. `403` says "you are who you say you are and may not have this route",
//! which a client answers by asking for a token with more scopes; `401` says "this is not a
//! token of that provider", which no scope can repair. A gate that read the scopes first would
//! answer `403` to a forged token — telling its sender the token was accepted — and a gate that
//! read the claims of an unverified token at all would admit whatever its sender wrote.
//!
//! The rows span what the rule generalises over: WHICH of the pool's published keys signed the
//! presented token (the id-token key of a user sign-in, the access-token key of the
//! machine-to-machine grant), what was rewritten after the pool signed it (nothing, the
//! signature's bytes inverted, those bytes truncated, the JOSE header's `kid` pointed at the
//! OTHER key the very same published set holds — a real key of the issuer that signed none of
//! these bytes), whether the route requires a scope at all, and whether the token claims it.
//!
//! `http_api_jwt_signature_verification` owns the signature clause over one token kind and
//! `http_api_jwt_scope_gate` the scope intersection; this suite owns the PRECEDENCE between
//! them, which neither can state alone.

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
    AUDIT, READ, RESOURCE_SERVER,
};
use crate::http_api_jwt_signature_verification::{
    inverted, key_id_of, signature_of, truncated, with_key_id, with_signature,
};
use crate::websocket_handshake_data_plane::{message, send};

/// The identity source the authorizer extracts the token from, the one
/// `Authorizer$IdentitySource` names in its own example.
const IDENTITY_SOURCE: &str = "$request.header.Authorization";

/// The two routes the api carries: one requiring no scope at all, one requiring a scope of the
/// pool's resource server.
const OPEN_ROUTE: &str = "/open";
const SCOPED_ROUTE: &str = "/read-scope";

/// The marker the route's function answers with: a row that reached the integration is observed
/// by the FUNCTION's own answer, so a refused row is one in which this appears nowhere.
const INTEGRATION_MARKER: &str = "the-integration-ran";

/// The statuses and sentences this suite reads.
const SERVED: u16 = 200;
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The permanent password the fixture user signs in with: a value written for this test and
/// used nowhere else, meeting a pool's default password policy. The pool it is set in lives
/// only in this test's own in-memory engine.
const GOOD_PASSWORD: &str = "Str0ng-Passw0rd!";

/// The handler both routes front: it answers the marker and the path it was invoked at.
const REPORTS_THE_ROUTE: &str = "import json\n\
     def lambda_handler(event, context):\n\
     \x20   return {'statusCode': 200, 'headers': {'content-type': 'application/json'},\n\
     \x20            'body': json.dumps({'marker': 'the-integration-ran',\n\
     \x20                                'path': event['rawPath']})}\n";

/// One app client of `pool_id` a user signs in at, and the IDENTITY token that sign-in minted.
struct SignedIn {
    client_id: String,
    id_token: String,
}

/// Create one app client of `pool_id`, one user with a permanent password, sign that user in
/// and answer the client and the identity token the pool minted for it.
async fn signed_in_user(
    emulator: &MultiServiceRouter,
    pool_id: &str,
    username: &str,
) -> SignedIn {
    let client = cognito(
        emulator,
        "CreateUserPoolClient",
        json!({
            "UserPoolId": pool_id,
            "ClientName": "the-sign-in-client",
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside any
            // other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"]
        }),
    )
    .await;
    let client_id = as_str(&client["UserPoolClient"], "ClientId");
    cognito(
        emulator,
        "AdminCreateUser",
        json!({ "UserPoolId": pool_id, "Username": username }),
    )
    .await;
    cognito(
        emulator,
        "AdminSetUserPassword",
        json!({
            "UserPoolId": pool_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true
        }),
    )
    .await;
    let signed_in = cognito(
        emulator,
        "AdminInitiateAuth",
        json!({
            "UserPoolId": pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD }
        }),
    )
    .await;
    let id_token = as_str(&signed_in["AuthenticationResult"], "IdToken");

    // The conditions the rows below are stated about are the POOL's, not values written here:
    // an identity token names its app client in `aud`, and it claims no scope at all, which is
    // why the scope clause is the one a route requiring a scope refuses it by.
    let claims = claims_of(&id_token);
    assert_eq!(
        claims.get("aud").and_then(Value::as_str),
        Some(client_id.as_str()),
        "the identity token must name its app client in aud, got {claims}"
    );
    assert!(
        claims.get("scope").is_none() && claims.get("scp").is_none(),
        "an identity token claims no scope, so a scoped route refuses it by the scope \
         clause, got {claims}"
    );

    SignedIn {
        client_id,
        id_token,
    }
}

/// Mount this service, AWS Lambda and Amazon Cognito user pools on one engine.
fn emulator_with_lambda_and_user_pools() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut emulator, engine) = emulator_with_lambda();
    emulator.register_service(user_pools::EmulatedService::new(Arc::clone(&engine)));
    (emulator, engine)
}

/// The api this suite deploys: one JWT authorizer of the pool naming both app clients in its
/// `Audience`, a Lambda proxy integration on the reporting handler, the two routes above and
/// the stage that serves the api's root. Answers the host its `ApiEndpoint` names.
async fn deploy(
    emulator: &MultiServiceRouter,
    issuer: &str,
    audiences: &[String],
    function_arn: &str,
) -> String {
    let (status, api) = control(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "jwt-clause-order-api", "protocolType": "HTTP" })),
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
            "jwtConfiguration": { "issuer": issuer, "audience": audiences }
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

    for (path, scopes) in [
        (OPEN_ROUTE, Vec::new()),
        (SCOPED_ROUTE, vec![scope(READ)]),
    ] {
        let mut request = json!({
            "routeKey": format!("GET {path}"),
            "target": format!("integrations/{integration_id}"),
            "authorizationType": "JWT",
            "authorizerId": authorizer_id
        });
        if !scopes.is_empty() {
            request["authorizationScopes"] = json!(scopes);
        }
        let (status, route) = control(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(request),
        )
        .await;
        assert_eq!(
            status, 201,
            "setup: CreateRoute(GET {path}) must answer 201, got {status} {route}"
        );
    }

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

/// What the gate owes one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The route was served: its integration ran and answered.
    Served,
    /// The token was accepted and the route requires a scope it does not claim.
    Forbidden,
    /// The token's signature did not verify, so no claim of it was read.
    Unauthorized,
}

/// One request to the deployed stage: the path within the stage, the token presented, and what
/// the gate owes it.
struct Row {
    case: String,
    path: &'static str,
    presented: String,
    expected: Expected,
}

#[tokio::test]
async fn a_jwt_route_decides_the_signature_clause_before_the_scope_clause() {
    let (emulator, engine) = emulator_with_lambda_and_user_pools();

    // 1. One pool of this emulator, with the two token kinds it mints: the identity token of a
    //    user sign-in, and the access tokens of its machine-to-machine grant. Both tokens and
    //    the key set the gate verifies them against come from that pool.
    let pool = cognito(
        &emulator,
        "CreateUserPool",
        json!({ "PoolName": "jwt-clause-order-pool" }),
    )
    .await;
    let pool_id = as_str(&pool["UserPool"], "Id");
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
    let signed_in = signed_in_user(&emulator, &pool_id, "the-signing-in-user").await;
    let m2m_client_id = m2m_client(&emulator, &pool_id, "the-apis-client").await;
    let read_token = granted_token(&emulator, &m2m_client_id, &[scope(READ)]).await;
    let audit_token = granted_token(&emulator, &m2m_client_id, &[scope(AUDIT)]).await;

    // The two keys of ONE published set: a pool signs its identity tokens and its access tokens
    // with keys of its own, so each token names a different `kid` in the set the gate reads.
    // That is what makes the "another key of the same issuer" rows a forgery a verifier CAN
    // find a key for and still has to refuse.
    let id_key = key_id_of(&signed_in.id_token);
    let access_key = key_id_of(&read_token);
    assert_ne!(
        id_key, access_key,
        "a pool publishes a key per token kind, so the two tokens must name different keys"
    );

    // The issuer a JWT authorizer records for such a pool: "an Amazon Cognito user pool has the
    // following format: https://cognito-idp.{region}.amazonaws.com/{userPoolId}"
    // (`JWTConfiguration$Issuer`).
    let issuer = format!("https://{}/{pool_id}", cognito_host());
    for token in [&signed_in.id_token, &read_token] {
        let claims = claims_of(token);
        assert_eq!(
            claims.get("iss").and_then(Value::as_str),
            Some(issuer.as_str()),
            "the pool's tokens must name the documented issuer, got {claims}"
        );
    }

    // 2. The api: one authorizer of that pool, a route requiring no scope and a route requiring
    //    one the pool's resource server defines.
    let function = given_function(
        &emulator,
        &engine,
        "the clause-order routes",
        "jwt-clause-order",
        REPORTS_THE_ROUTE,
    )
    .await;
    let host = deploy(
        &emulator,
        &issuer,
        &[signed_in.client_id.clone(), m2m_client_id.clone()],
        &function,
    )
    .await;

    // 3. The table. Every forged row leaves the CLAIMS the gate reads untouched — the same
    //    issuer, audience, scopes and validity window its served or forbidden counterpart
    //    carries — so what each one varies is only whether the pool signed what was presented.
    let id_signature = signature_of(&signed_in.id_token);
    let read_signature = signature_of(&read_token);
    let audit_signature = signature_of(&audit_token);
    let rows = vec![
        Row {
            case: "the pool's identity token at a route requiring no scope".to_string(),
            path: OPEN_ROUTE,
            presented: signed_in.id_token.clone(),
            expected: Expected::Served,
        },
        Row {
            case: "that identity token at a route requiring a scope it does not claim"
                .to_string(),
            path: SCOPED_ROUTE,
            presented: signed_in.id_token.clone(),
            expected: Expected::Forbidden,
        },
        Row {
            case: "the identity token with every byte of its signature inverted".to_string(),
            path: OPEN_ROUTE,
            presented: with_signature(&signed_in.id_token, &inverted(&id_signature)),
            expected: Expected::Unauthorized,
        },
        Row {
            case: "that same forgery at the route requiring a scope, where the scope clause \
                   would answer 403"
                .to_string(),
            path: SCOPED_ROUTE,
            presented: with_signature(&signed_in.id_token, &inverted(&id_signature)),
            expected: Expected::Unauthorized,
        },
        Row {
            case: "the identity token's signature with its last bytes taken off".to_string(),
            path: SCOPED_ROUTE,
            presented: with_signature(&signed_in.id_token, &truncated(&id_signature)),
            expected: Expected::Unauthorized,
        },
        Row {
            case: "the identity token pointed at the pool's OTHER published key".to_string(),
            path: OPEN_ROUTE,
            presented: with_key_id(&signed_in.id_token, &access_key),
            expected: Expected::Unauthorized,
        },
        Row {
            case: "an access token claiming the route's own scope".to_string(),
            path: SCOPED_ROUTE,
            presented: read_token.clone(),
            expected: Expected::Served,
        },
        Row {
            case: "that access token with its signature inverted, its scopes still the \
                   route's own"
                .to_string(),
            path: SCOPED_ROUTE,
            presented: with_signature(&read_token, &inverted(&read_signature)),
            expected: Expected::Unauthorized,
        },
        Row {
            case: "that access token pointed at the pool's identity-token key".to_string(),
            path: SCOPED_ROUTE,
            presented: with_key_id(&read_token, &id_key),
            expected: Expected::Unauthorized,
        },
        Row {
            case: "an access token claiming another scope of the same resource server"
                .to_string(),
            path: SCOPED_ROUTE,
            presented: audit_token.clone(),
            expected: Expected::Forbidden,
        },
        Row {
            case: "that access token's signature inverted, its scopes still the wrong ones"
                .to_string(),
            path: SCOPED_ROUTE,
            presented: with_signature(&audit_token, &inverted(&audit_signature)),
            expected: Expected::Unauthorized,
        },
        Row {
            // The last two rows are the first two again: a refused request leaves nothing
            // behind, so the pool's own tokens earn the same answers after every forgery above.
            case: "the pool's identity token again, after every forgery above".to_string(),
            path: OPEN_ROUTE,
            presented: signed_in.id_token.clone(),
            expected: Expected::Served,
        },
        Row {
            case: "the scope-claiming access token again, after every forgery above".to_string(),
            path: SCOPED_ROUTE,
            presented: read_token.clone(),
            expected: Expected::Served,
        },
    ];

    for row in &rows {
        let case = &row.case;
        let bearer = format!("Bearer {}", row.presented);
        let answer = send(
            &emulator,
            &host,
            "GET",
            row.path,
            &[("authorization", bearer.as_str())],
        )
        .await;
        match row.expected {
            Expected::Served => {
                assert_eq!(
                    answer.status,
                    SERVED,
                    "case {case:?} at {}: the route must be served by its integration, got {}",
                    row.path,
                    answer.summary()
                );
                let reported: Value = serde_json::from_str(&answer.text).unwrap_or(Value::Null);
                assert_eq!(
                    reported.get("path").and_then(Value::as_str),
                    Some(row.path),
                    "case {case:?}: the function must have been invoked for {}, got {}",
                    row.path,
                    answer.text
                );
                assert_eq!(
                    reported.get("marker").and_then(Value::as_str),
                    Some(INTEGRATION_MARKER),
                    "case {case:?}: expected the integration's own answer, got {}",
                    answer.text
                );
            }
            Expected::Forbidden => {
                assert_eq!(
                    (answer.status, message(&answer).as_str()),
                    (FORBIDDEN, FORBIDDEN_MESSAGE),
                    "case {case:?} at {}: a token the authorizer accepted that claims none of \
                     the route's scopes must be refused ({FORBIDDEN}, {FORBIDDEN_MESSAGE:?}), \
                     got {}",
                    row.path,
                    answer.summary()
                );
                assert!(
                    !answer.text.contains(INTEGRATION_MARKER),
                    "case {case:?}: the route's integration must not be performed for a \
                     refused token, got {}",
                    answer.summary()
                );
            }
            Expected::Unauthorized => {
                assert_eq!(
                    (answer.status, message(&answer).as_str()),
                    (UNAUTHORIZED, UNAUTHORIZED_MESSAGE),
                    "case {case:?} at {}: a token whose signature does not verify against the \
                     issuer's published key must be refused ({UNAUTHORIZED}, \
                     {UNAUTHORIZED_MESSAGE:?}) before any claim of it is read, got {}",
                    row.path,
                    answer.summary()
                );
                assert!(
                    !answer.text.contains(INTEGRATION_MARKER),
                    "case {case:?}: the route's integration must not be performed for a \
                     refused token, got {}",
                    answer.summary()
                );
            }
        }
    }
}
