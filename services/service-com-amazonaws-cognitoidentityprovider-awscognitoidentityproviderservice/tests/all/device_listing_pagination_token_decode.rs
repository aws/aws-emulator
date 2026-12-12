// SPDX-License-Identifier: CC0-1.0

//! How the device listings word a `PaginationToken` they cannot DECODE, over the
//! wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: a pagination token is an opaque value the listing itself
//! encoded, so a token that satisfies the member's modelled bounds
//! (`SearchPaginationTokenType`: `@length` min 1, `@pattern` `^[\S]+$`) and still
//! does not decode is refused 400 `InvalidParameterException` with the failure
//! named per operation — `Pagination token exception in operation '<op>':
//! decoding error; possible tampering detected`, where the quoted operation is
//! the LISTING the token indexes into, which for the administrative wrapper is
//! the device listing it wraps. A token outside the modelled bounds is refused by
//! the boundary validator instead, and the listing of a user with no device still
//! answers an empty `Devices` list carrying no token at all.
//!
//! The rows differ along the form of the undecodable token — one character, text
//! that is not base64 at all, base64 of text this service never minted, a device
//! key, a long token — and along which listing is asked, the administrative one
//! and the self-service one.

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes an administrative call to
/// this service. The signature is never checked here: the suite turns request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user whose devices every listing below asks for.
const USERNAME: &str = "paging-user";

/// The status this endpoint answers every refusal of the caller with, whatever
/// `@httpError` the error shape declares: the error class travels in the body's
/// `__type`.
const CLIENT_REFUSAL_STATUS: u16 = 400;

/// The sentence both device listings word an undecodable token with. The quoted
/// operation is the listing the token belongs to — `ListDevices` for the
/// self-service listing and for the administrative wrapper over it.
const DECODE_FAILURE: &str =
    "Pagination token exception in operation 'ListDevices': decoding error; possible tampering \
     detected";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body, under either casing the protocol admits.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A device-tracking pool with one app client, one confirmed user, and that
/// user's access token.
struct Fixture {
    user_pool_id: String,
    access_token: String,
}

/// Create the fixture: "when you provide a value for any property of
/// `DeviceConfiguration`, you activate the device remembering for the user pool"
/// (this service's model), and a pool that activated none has no device surface
/// to serve at all.
async fn fixture(router: &MultiServiceRouter, name: &str) -> Fixture {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "DeviceConfiguration": { "DeviceOnlyRememberedOnUserPrompt": true },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "paging-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {client}"))
        .to_string();
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    Fixture {
        access_token: signed_in["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("the sign-in issues tokens: {signed_in}"))
            .to_string(),
        user_pool_id,
    }
}

/// The request `operation` carries for this fixture, asking for a page of
/// `limit` entries after the token `pagination_token` names.
fn listing_request(
    operation: &str,
    fixture: &Fixture,
    limit: Option<i32>,
    pagination_token: Option<&str>,
) -> Value {
    let mut body = Map::new();
    if operation == "AdminListDevices" {
        body.insert("UserPoolId".to_string(), json!(fixture.user_pool_id));
        body.insert("Username".to_string(), json!(USERNAME));
    } else {
        body.insert("AccessToken".to_string(), json!(fixture.access_token));
    }
    if let Some(limit) = limit {
        body.insert("Limit".to_string(), json!(limit));
    }
    if let Some(token) = pagination_token {
        body.insert("PaginationToken".to_string(), json!(token));
    }
    Value::Object(body)
}

/// Both listings of a user's devices: the administrative one, addressed by the
/// pool and the username, and the self-service one, addressed by an access
/// token.
const LISTINGS: [&str; 2] = ["AdminListDevices", "ListDevices"];

#[tokio::test]
async fn a_pagination_token_a_device_listing_cannot_decode_names_the_operation_it_belonged_to() {
    let router = router();
    let fixture = fixture(&router, "token-decode-pool").await;

    // Every row satisfies `SearchPaginationTokenType` (length 1.., pattern
    // `^[\S]+$`), so each passes the boundary validator and is then decoded.
    let long_token = "A".repeat(2048);
    let rows = [
        ("one non-whitespace character, the modelled length minimum", "x"),
        ("text no listing of this service minted", "not-a-token"),
        (
            "base64 of text this service never encoded",
            // "pagination-token" in base64: it decodes as base64 and still
            // names no page of any listing.
            "cGFnaW5hdGlvbi10b2tlbg==",
        ),
        (
            "a device key rather than a cursor",
            "us-east-1_c1d2e3f4-0000-0000-0000-000000000000",
        ),
        ("a long token of base64 characters", long_token.as_str()),
    ];

    for operation in LISTINGS {
        for (case, token) in rows {
            let (status, payload) = call(
                &router,
                operation,
                &listing_request(operation, &fixture, Some(5), Some(token)),
            )
            .await;
            assert_eq!(
                (
                    status,
                    error_code(&payload),
                    error_message(&payload)
                ),
                (
                    CLIENT_REFUSAL_STATUS,
                    "InvalidParameterException",
                    DECODE_FAILURE
                ),
                "case {operation} with {case:?}: expected the decode failure named per \
                 operation, got {status} with {payload}"
            );
        }
    }
}

#[tokio::test]
async fn a_pagination_token_outside_its_modelled_bounds_is_refused_before_it_is_decoded() {
    let router = router();
    let fixture = fixture(&router, "token-bound-pool").await;

    // One value outside each published bound of the member
    // (`SearchPaginationTokenType`: length 1.., pattern `^[\S]+$`): the
    // boundary validator answers those, so the decode wording is not what they
    // are reported with.
    for operation in LISTINGS {
        for (case, token) in [
            ("an empty token, below the length minimum 1", ""),
            ("a token holding a space, which the pattern excludes", "two words"),
            ("a token that is only whitespace", " "),
        ] {
            let (status, payload) = call(
                &router,
                operation,
                &listing_request(operation, &fixture, Some(5), Some(token)),
            )
            .await;
            let message = error_message(&payload);
            assert_eq!(
                status, CLIENT_REFUSAL_STATUS,
                "case {operation} with {case:?}: a value outside a modelled bound is a \
                 {CLIENT_REFUSAL_STATUS}, got {status} with {payload}"
            );
            assert!(
                message.contains("paginationToken"),
                "case {operation} with {case:?}: the refusal names the member the value \
                 arrived in, got {message:?}"
            );
            assert_ne!(
                message, DECODE_FAILURE,
                "case {operation} with {case:?}: a value the validator refuses never reaches \
                 the decoder, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_listing_that_served_every_device_carries_no_pagination_token() {
    let router = router();
    let fixture = fixture(&router, "token-final-page-pool").await;

    for operation in LISTINGS {
        let payload = ok(
            &router,
            operation,
            &listing_request(operation, &fixture, Some(5), None),
        )
        .await;
        assert!(
            payload["Devices"].is_array(),
            "case {operation}: a listing's result member is present, got {payload}"
        );
        assert!(
            payload.get("PaginationToken").is_none(),
            "case {operation}: a listing that served everything carries no PaginationToken, \
             got {payload}"
        );
    }
}
