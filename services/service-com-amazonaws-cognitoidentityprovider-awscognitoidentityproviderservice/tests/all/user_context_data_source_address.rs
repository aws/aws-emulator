// SPDX-License-Identifier: CC0-1.0

//! The source address a sign-in carries in `UserContextData`, over the wire,
//! driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UserContextData.IpAddress` is the threat-protection
//! context a request carries about the user's device — "the source IP address of
//! your user's device" (`UserContextDataType` in this service's model) — so a
//! sign-in whose address lies inside the member's modelled bound (`StringType`,
//! `@length` 0..131072) is SERVED, and the access token it hands back resolves
//! the signing user through `GetUser`. Only a value past that maximum is refused,
//! as the validation error naming the member and its limit; the refused value
//! itself is not echoed, because `UserContextDataType` is `@sensitive`.
//!
//! The rows differ along the length and form of the address: the empty string
//! (the modelled minimum), an ordinary IPv4 address, an IPv6 address, a value at
//! the modelled maximum, and one character past it.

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

/// The user every sign-in below is attempted for.
const USERNAME: &str = "context-data-user";

/// `UserContextDataType.IpAddress` targets `StringType` with `@length` 0..131072
/// (`smithy_query(query="shape",shape="UserContextDataType")`).
const IP_ADDRESS_MAX_LENGTH: usize = 131_072;

/// The status this endpoint answers every refusal of the caller with, whatever
/// `@httpError` the error shape declares: the error class travels in the body's
/// `__type`.
const CLIENT_REFUSAL_STATUS: u16 = 400;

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

/// A pool with one app client allowing the password sign-in, and one confirmed
/// user holding [`GOOD_PASSWORD`].
struct Fixture {
    client_id: String,
}

async fn fixture(router: &MultiServiceRouter, name: &str) -> Fixture {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "context-data-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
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
    Fixture {
        client_id: client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("a minted client id: {client}"))
            .to_string(),
    }
}

/// An `InitiateAuth` password sign-in of [`USERNAME`], carrying `address` in
/// `UserContextData` when one is given.
fn sign_in_request(client_id: &str, address: Option<&str>) -> Value {
    let mut body = Map::new();
    body.insert("ClientId".to_string(), json!(client_id));
    body.insert("AuthFlow".to_string(), json!("USER_PASSWORD_AUTH"));
    body.insert(
        "AuthParameters".to_string(),
        json!({ "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD }),
    );
    if let Some(address) = address {
        body.insert(
            "UserContextData".to_string(),
            json!({ "IpAddress": address }),
        );
    }
    Value::Object(body)
}

#[tokio::test]
async fn a_sign_in_carrying_a_source_address_inside_its_bound_issues_tokens() {
    let router = router();
    let fixture = fixture(&router, "context-data-pool").await;
    let at_maximum = "7".repeat(IP_ADDRESS_MAX_LENGTH);

    for (case, address) in [
        ("no user context data at all", None),
        (
            "the empty string, the modelled length minimum",
            Some(""),
        ),
        ("an ordinary IPv4 address", Some("192.0.2.44")),
        ("an IPv6 address", Some("2001:db8::1")),
        (
            "a value at the modelled length maximum 131072",
            Some(at_maximum.as_str()),
        ),
    ] {
        let (status, payload) =
            call(&router, "InitiateAuth", &sign_in_request(&fixture.client_id, address)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a sign-in carrying a source address inside its bound is served, \
             got {status} with {payload}"
        );
        let access_token = payload["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the served sign-in issues tokens: {payload}"));

        // The token the sign-in handed back resolves the user it signed in.
        let read = ok(
            &router,
            "GetUser",
            &json!({ "AccessToken": access_token }),
        )
        .await;
        assert_eq!(
            read["Username"],
            json!(USERNAME),
            "case {case:?}: the access token resolves the signing user, got {read}"
        );
    }
}

#[tokio::test]
async fn a_source_address_past_its_maximum_is_refused_as_the_members_length_error() {
    let router = router();
    let fixture = fixture(&router, "context-data-bound-pool").await;
    // One character past the modelled maximum: the only `IpAddress` a sign-in is
    // refused for.
    let past_maximum = "7".repeat(IP_ADDRESS_MAX_LENGTH + 1);

    let (status, payload) = call(
        &router,
        "InitiateAuth",
        &sign_in_request(&fixture.client_id, Some(past_maximum.as_str())),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (CLIENT_REFUSAL_STATUS, "InvalidParameterException"),
        "case \"one character past the modelled maximum\": expected the member's length \
         error, got {status} with {payload}"
    );
    let message = error_message(&payload);
    assert!(
        message.contains("userContextData.ipAddress")
            && message.contains(&IP_ADDRESS_MAX_LENGTH.to_string()),
        "case \"one character past the modelled maximum\": the refusal names the member and \
         its limit, got {message:?}"
    );
    assert!(
        !message.contains(past_maximum.as_str()),
        "case \"one character past the modelled maximum\": the refusal echoes no sensitive \
         value, got a message of {} characters",
        message.chars().count()
    );
}
