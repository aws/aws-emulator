// SPDX-License-Identifier: CC0-1.0

//! The length ceiling the password chosen in a `NEW_PASSWORD_REQUIRED` response
//! is held to, over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: the chosen password travels in a `ChallengeResponses`
//! value, whose modelled length is 0..131072, while a password shape is
//! `PasswordType`, `@length` 0..256 — so a response the map's own bound accepts
//! can still carry a password the pool could never hold, and one longer than that
//! maximum is refused 400 `InvalidParameterException` with
//! `Invalid attributes given, new password is too long`. The refusal spends
//! nothing: the user stays `FORCE_CHANGE_PASSWORD` and a valid password on the
//! SAME session still completes the sign-in and leaves the user `CONFIRMED`. A
//! password AT the maximum is accepted, and one past the map value's own bound is
//! refused by the boundary validator instead.
//!
//! Both operations that answer the challenge are driven — the administrative one
//! and the app-client-facing one — because the challenge's requirements are the
//! pool's, not one API's. The rows differ along the length of the chosen
//! password.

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

/// The temporary password an administrator-created user signs in with, and which
/// leaves it owing a password change.
const TEMPORARY_PASSWORD: &str = "Temp0rary!2024";

/// The password every row completes its challenge with once the oversized one is
/// refused.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// `PasswordType` is `@length` 0..256 (`smithy_query(query="shape",shape="PasswordType")`),
/// so this is the longest password a pool can hold.
const MAX_PASSWORD_LENGTH: usize = 256;

/// `ChallengeResponsesType`'s value is `StringType` with `@length` 0..131072
/// (`smithy_query(query="shape",shape="ChallengeResponsesType")`), so this is the
/// longest value the map itself admits.
const MAX_RESPONSE_VALUE_LENGTH: usize = 131_072;

/// The sentence a chosen password longer than a password may be is refused with:
/// fixed text in full.
const PASSWORD_TOO_LONG: &str = "Invalid attributes given, new password is too long";

/// The status this endpoint answers every refusal of the caller with, whatever
/// `@httpError` the error shape declares: the error class travels in the body's
/// `__type`.
const CLIENT_REFUSAL_STATUS: u16 = 400;

/// The challenge an administrator-created user owes at its first sign-in.
const NEW_PASSWORD_REQUIRED: &str = "NEW_PASSWORD_REQUIRED";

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

/// Which API answers the challenge: the two differ in who is authorized to call
/// and in what the request names, not in what the challenge requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// `AdminInitiateAuth` + `AdminRespondToAuthChallenge`.
    Administrative,
    /// `InitiateAuth` + `RespondToAuthChallenge`.
    AppClient,
}

impl Surface {
    /// The operation that starts the sign-in on this surface.
    fn start(self) -> &'static str {
        match self {
            Self::Administrative => "AdminInitiateAuth",
            Self::AppClient => "InitiateAuth",
        }
    }

    /// The operation that answers the challenge on this surface.
    fn respond(self) -> &'static str {
        match self {
            Self::Administrative => "AdminRespondToAuthChallenge",
            Self::AppClient => "RespondToAuthChallenge",
        }
    }

    /// The `AuthFlow` the password sign-in uses on this surface.
    fn auth_flow(self) -> &'static str {
        match self {
            Self::Administrative => "ADMIN_USER_PASSWORD_AUTH",
            Self::AppClient => "USER_PASSWORD_AUTH",
        }
    }
}

/// A pool whose app client allows both password flows.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

async fn fixture(router: &MultiServiceRouter, name: &str) -> Fixture {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "AdminCreateUserConfig": { "AllowAdminCreateUserOnly": true },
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
            "ClientName": "new-password-client",
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_USER_PASSWORD_AUTH"],
        }),
    )
    .await;
    Fixture {
        client_id: client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("a minted client id: {client}"))
            .to_string(),
        user_pool_id,
    }
}

/// Create `username` with the temporary password, so it owes a password change at
/// its next sign-in.
async fn create_user(router: &MultiServiceRouter, fixture: &Fixture, username: &str) {
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "Username": username,
            "TemporaryPassword": TEMPORARY_PASSWORD,
        }),
    )
    .await;
}

/// Start the `NEW_PASSWORD_REQUIRED` challenge for `username` on `surface` and
/// return the `Session` token it was handed.
async fn challenge_session(
    router: &MultiServiceRouter,
    surface: Surface,
    fixture: &Fixture,
    username: &str,
) -> String {
    let mut body = Map::new();
    if surface == Surface::Administrative {
        body.insert("UserPoolId".to_string(), json!(fixture.user_pool_id));
    }
    body.insert("ClientId".to_string(), json!(fixture.client_id));
    body.insert("AuthFlow".to_string(), json!(surface.auth_flow()));
    body.insert(
        "AuthParameters".to_string(),
        json!({ "USERNAME": username, "PASSWORD": TEMPORARY_PASSWORD }),
    );
    let payload = ok(router, surface.start(), &Value::Object(body)).await;
    assert_eq!(
        payload["ChallengeName"], NEW_PASSWORD_REQUIRED,
        "an administrator-created user owes a password change, got {payload}"
    );
    payload["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("a persisted challenge session: {payload}"))
        .to_string()
}

/// Answer the challenge `session` names with `new_password` on `surface`.
async fn respond(
    router: &MultiServiceRouter,
    surface: Surface,
    fixture: &Fixture,
    username: &str,
    session: &str,
    new_password: &str,
) -> (u16, Value) {
    let mut body = Map::new();
    if surface == Surface::Administrative {
        body.insert("UserPoolId".to_string(), json!(fixture.user_pool_id));
    }
    body.insert("ClientId".to_string(), json!(fixture.client_id));
    body.insert("ChallengeName".to_string(), json!(NEW_PASSWORD_REQUIRED));
    body.insert("Session".to_string(), json!(session));
    body.insert(
        "ChallengeResponses".to_string(),
        json!({ "USERNAME": username, "NEW_PASSWORD": new_password }),
    );
    call(router, surface.respond(), &Value::Object(body)).await
}

/// The `UserStatus` the pool holds for `username`.
async fn user_status(router: &MultiServiceRouter, fixture: &Fixture, username: &str) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": fixture.user_pool_id, "Username": username }),
    )
    .await;
    read["UserStatus"]
        .as_str()
        .unwrap_or_else(|| panic!("the stored user reports a status: {read}"))
        .to_string()
}

/// A password of exactly `length` characters that satisfies every requirement a
/// password policy can state: one upper-case letter, one lower-case letter, one
/// digit and one symbol, then alphanumeric filler, and no whitespace, which
/// `PasswordType`'s pattern excludes.
fn password_of_length(length: usize) -> String {
    let head = "Aa1!";
    format!("{head}{}", "x".repeat(length - head.chars().count()))
}

#[tokio::test]
async fn a_chosen_password_longer_than_a_password_may_be_is_refused_and_spends_no_session() {
    let router = router();

    // The rows differ along the length of the chosen password: one character
    // past the password maximum, a value far past it, and one at the response
    // map value's own ceiling.
    let rows = [
        ("one character past the password maximum 256", MAX_PASSWORD_LENGTH + 1),
        ("four times the password maximum", MAX_PASSWORD_LENGTH * 4),
        (
            "a value at the response map's own length maximum 131072",
            MAX_RESPONSE_VALUE_LENGTH,
        ),
    ];

    for surface in [Surface::Administrative, Surface::AppClient] {
        let fixture = fixture(&router, &format!("too-long-pool-{:?}", surface)).await;
        for (index, (case, length)) in rows.into_iter().enumerate() {
            // Completing a challenge confirms its user, so each row signs a user
            // of its own in.
            let username = format!("new-password-user-{index}");
            create_user(&router, &fixture, &username).await;
            let session = challenge_session(&router, surface, &fixture, &username).await;

            let oversized = password_of_length(length);
            let (status, payload) =
                respond(&router, surface, &fixture, &username, &session, &oversized).await;
            assert_eq!(
                (
                    status,
                    error_code(&payload),
                    error_message(&payload)
                ),
                (
                    CLIENT_REFUSAL_STATUS,
                    "InvalidParameterException",
                    PASSWORD_TOO_LONG
                ),
                "case {:?} with {case:?} ({length} characters): expected the too-long \
                 refusal, got {status} with {payload}",
                surface.respond()
            );

            // The refusal wrote nothing: the user still owes its password change.
            let status_after = user_status(&router, &fixture, &username).await;
            assert_eq!(
                status_after, "FORCE_CHANGE_PASSWORD",
                "case {:?} with {case:?}: a refused response leaves the user owing its \
                 password change, got {status_after:?}",
                surface.respond()
            );

            // And the session it answered is still outstanding: a valid password
            // on the SAME session completes the sign-in.
            let (status, payload) = respond(
                &router,
                surface,
                &fixture,
                &username,
                &session,
                GOOD_PASSWORD,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?} with {case:?}: the same session still answers its challenge, got \
                 {status} with {payload}",
                surface.respond()
            );
            assert!(
                payload["AuthenticationResult"]["AccessToken"].is_string(),
                "case {:?} with {case:?}: the completed sign-in issues tokens, got {payload}",
                surface.respond()
            );
            let status_after = user_status(&router, &fixture, &username).await;
            assert_eq!(
                status_after, "CONFIRMED",
                "case {:?} with {case:?}: the completed challenge confirms the user, got \
                 {status_after:?}",
                surface.respond()
            );
        }
    }
}

#[tokio::test]
async fn a_chosen_password_at_the_password_maximum_completes_the_challenge() {
    let router = router();

    for surface in [Surface::Administrative, Surface::AppClient] {
        let fixture = fixture(&router, &format!("at-maximum-pool-{:?}", surface)).await;
        let username = "at-the-maximum-user";
        create_user(&router, &fixture, username).await;
        let session = challenge_session(&router, surface, &fixture, username).await;
        let at_maximum = password_of_length(MAX_PASSWORD_LENGTH);

        let (status, payload) =
            respond(&router, surface, &fixture, username, &session, &at_maximum).await;
        assert_eq!(
            status, 200,
            "case {:?}: a password at the maximum 256 answers the challenge, got {status} \
             with {payload}",
            surface.respond()
        );
        let status_after = user_status(&router, &fixture, username).await;
        assert_eq!(
            status_after, "CONFIRMED",
            "case {:?}: the completed challenge confirms the user, got {status_after:?}",
            surface.respond()
        );

        // The password it chose is the one the user signs in with from now on.
        let mut body = Map::new();
        if surface == Surface::Administrative {
            body.insert("UserPoolId".to_string(), json!(fixture.user_pool_id));
        }
        body.insert("ClientId".to_string(), json!(fixture.client_id));
        body.insert("AuthFlow".to_string(), json!(surface.auth_flow()));
        body.insert(
            "AuthParameters".to_string(),
            json!({ "USERNAME": username, "PASSWORD": at_maximum }),
        );
        let signed_in = ok(&router, surface.start(), &Value::Object(body)).await;
        assert!(
            signed_in["AuthenticationResult"]["AccessToken"].is_string(),
            "case {:?}: the chosen password is the stored one, got {signed_in}",
            surface.respond()
        );
    }
}

#[tokio::test]
async fn a_response_value_past_the_maps_own_bound_is_refused_by_the_boundary_validator() {
    let router = router();
    let fixture = fixture(&router, "past-map-bound-pool").await;
    let username = "past-map-bound-user";
    create_user(&router, &fixture, username).await;
    let session = challenge_session(&router, Surface::Administrative, &fixture, username).await;

    // One character past the map VALUE's modelled maximum, so the walk in front
    // of the operation answers it and the handler's own ceiling is not what
    // reports it.
    let past_bound = password_of_length(MAX_RESPONSE_VALUE_LENGTH + 1);
    let (status, payload) = respond(
        &router,
        Surface::Administrative,
        &fixture,
        username,
        &session,
        &past_bound,
    )
    .await;
    let message = error_message(&payload);
    assert_eq!(
        status, CLIENT_REFUSAL_STATUS,
        "case \"one character past the map value's maximum\": expected a \
         {CLIENT_REFUSAL_STATUS}, got {status} with {payload}"
    );
    assert_ne!(
        message, PASSWORD_TOO_LONG,
        "case \"one character past the map value's maximum\": a value the validator refuses \
         never reaches the password ceiling, got {message:?}"
    );
    assert!(
        message.contains(&MAX_RESPONSE_VALUE_LENGTH.to_string()),
        "case \"one character past the map value's maximum\": the refusal states the bound \
         it missed, got {message:?}"
    );
}
