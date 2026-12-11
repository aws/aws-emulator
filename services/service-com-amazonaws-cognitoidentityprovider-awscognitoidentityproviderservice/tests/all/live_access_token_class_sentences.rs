// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence a self-service operation refuses a LIVE access token with, over the two
//! classes of live access token this service issues.
//!
//! RULE: a self-service operation is authorized "with a signed-in user's access token. It
//! must include the scope aws.cognito.signin.user.admin" (`GetUser` in this service's
//! model), and a live `token_use=access` token that does not authorize it is refused
//! `NotAuthorizedException` worded by WHOM that token was issued to: a token a
//! client-credentials grant issued to an app client names no user and carries a resource
//! server's scopes, so the refusal reports the scopes the call requires (`Access Token does
//! not have required scopes`), while a token a user's sign-in issued that does not carry
//! the required scope authorizes the call with nothing and is refused as a token this
//! service cannot use for it (`Invalid Access Token`). Both sentences are fixed text —
//! neither names the token, the scope it lacks or the scopes it holds — and both classes
//! here are live access tokens of the SAME pool, so the class of the token is the whole of
//! what chooses between them: neither sentence may be served for the other class.
//!
//! The rows span what the rule generalises over — the CLASS of the live access token and,
//! inside the client-credentials class, how its scope claim came to be and how many scopes
//! it holds: the scopes its app client configures (the grant asking for none), one scope
//! asked for explicitly, and two scopes defined by two different resource servers. Each row
//! reads the claims of the token it presents first, so no row asserts a refusal without
//! first showing that what it presents is a live access token of the class the rule names,
//! and each is presented to every self-service call the sibling scope suite presents one to
//! — reads and writes alike — since the classification is the token's and not the
//! operation's.
//!
//! The served control is the same user's sign-in token taken before the trigger suppressed
//! its scope, which these operations answer before and after every refusal. The refused
//! writes reach no state: the stored user still holds the email the refused update asked to
//! replace, read back administratively, the password the refused change PROPOSED signs
//! nobody in, and the one it asked to replace still signs the user in.
//!
//! The harness, the pool fixture, the Lambda-backed trigger and the user fixture are the
//! ones `tests/all/pre_token_generation_overrides.rs` owns and the sibling token suites
//! share.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::pre_token_generation_overrides::{
    assert_claims, asking_through_the_user, claims, cognito, grouped_user, ok, pool_with_client,
    router, trigger_function, Expect, GRANTED_SCOPE,
};
// The self-service calls a refused token is presented to, the error-body readers and the
// sign-in, as the sibling suite that owns the scope refusal already writes them: one spelling
// of each, so the two suites cannot disagree about what they present or how they read it.
use crate::self_service_scope_refusal::{
    error_code, error_message, self_service_calls, signed_in_access_token, REFUSED_PASSWORD,
};

/// The error class every refusal of the presented token carries, and the status this service
/// answers it with.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";
const REFUSAL_STATUS: u16 = 400;

/// The two sentences the rule chooses between.
const INVALID_ACCESS_TOKEN: &str = "Invalid Access Token";
const SCOPES_NOT_GRANTED: &str = "Access Token does not have required scopes";

/// The claim an access token states its granted scopes in ("a list of space-delimited,
/// case-sensitive strings", RFC 6749 §3.3).
const SCOPE_CLAIM: &str = "scope";

/// A `ClientSecretType`-shaped secret (pattern `^[\w+]+$`, length 24..64) for the
/// machine-to-machine app client this suite grants its tokens off.
const CLIENT_SECRET: &str = "liveclasssecret0000000001";

/// The two resource servers the machine-to-machine app client is authorized for, and the
/// scopes they define: `GetClientToken.Scopes` is asked for "in the format
/// resource-server-identifier/scope-name" and "each scope must belong to a resource server
/// in your user pool" (this service's model), so a grant can hold scopes of more than one.
const API_SERVER: &str = "https://api.example.test";
const API_SCOPES: [&str; 2] = ["read", "write"];
const JOBS_SERVER: &str = "https://jobs.example.test";
const JOBS_SCOPE: &str = "dispatch";

/// The user the fixtures sign in.
const USERNAME: &str = "ada";

/// The scopes `token` states in its own `scope` claim, as every verifier of a Cognito access
/// token reads them. A claim with nothing in it holds no scope at all.
fn scopes_of(case: &str, token: &str) -> Vec<String> {
    let claims = claims(case, "access", token);
    claims
        .get(SCOPE_CLAIM)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split(' ')
        .filter(|scope| !scope.is_empty())
        .map(str::to_string)
        .collect()
}

/// `scopes`, ordered, so a row states WHICH scopes a token carries without stating the order
/// the grant authorized them in — which the rule under test says nothing about.
fn ordered(scopes: &[String]) -> Vec<String> {
    let mut ordered = scopes.to_vec();
    ordered.sort();
    ordered
}

/// Create the two resource servers of `user_pool_id` and the machine-to-machine app client
/// authorized for `allowed`, and answer the client id minted for it.
async fn machine_to_machine_client(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    allowed: &[String],
) -> String {
    for (identifier, name, scopes) in [
        (API_SERVER, "the api resource server", API_SCOPES.to_vec()),
        (JOBS_SERVER, "the jobs resource server", vec![JOBS_SCOPE]),
    ] {
        ok(
            router,
            "CreateResourceServer",
            &json!({
                "UserPoolId": user_pool_id,
                "Identifier": identifier,
                "Name": name,
                "Scopes": scopes
                    .iter()
                    .map(|scope| json!({
                        "ScopeName": scope,
                        "ScopeDescription": format!("the {scope} scope"),
                    }))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
    }
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "live-class-m2m",
            "ClientSecret": CLIENT_SECRET,
            "ExplicitAuthFlows": ["ALLOW_CLIENT_TOKEN_AUTH"],
            "AllowedOAuthFlows": ["client_credentials"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "AllowedOAuthScopes": allowed,
        }),
    )
    .await;
    client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string()
}

/// Run one client-credentials grant off `client_id`, asking for `requested` where the row
/// asks for scopes at all, and answer the access token it issued.
async fn granted_token(
    router: &MultiServiceRouter,
    case: &str,
    client_id: &str,
    requested: Option<&[String]>,
) -> String {
    let mut body = json!({ "ClientId": client_id, "Secret": CLIENT_SECRET });
    if let Some(requested) = requested {
        body["Scopes"] = json!(requested);
    }
    let answered = ok(router, "GetClientToken", &body).await;
    answered["ClientAuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the grant must issue an access token, got {answered}")
        })
        .to_string()
}

/// The value the stored user holds for `name`, read administratively — the reader a refused
/// self-service write is checked against, since it names no app client and no access token.
async fn stored_email(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> Value {
    let stored = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    stored["UserAttributes"]
        .as_array()
        .and_then(|attributes| {
            attributes
                .iter()
                .find(|attribute| attribute["Name"].as_str() == Some("email"))
        })
        .map(|attribute| attribute["Value"].clone())
        .unwrap_or(Value::Null)
}

/// One row: a live access token of the pool, the claims that place it in its class, and the
/// sentence that class earns.
struct ClassRow {
    case: &'static str,
    token: String,
    /// The scopes the token's own claim must state, in no particular order.
    scopes: Vec<String>,
    /// Whether the token names a USER: a sign-in's token carries the `username` claim, and
    /// one issued to an app client carries none.
    names_a_user: bool,
    expected_message: &'static str,
}

/// RULE: the class of a live access token — a user's sign-in token without the required
/// scope, or an app client's client-credentials token — decides which of the two refusal
/// sentences a self-service operation answers it with, whatever scopes it carries and
/// whichever of those operations is called; and the refusal writes nothing.
#[tokio::test]
async fn a_live_access_tokens_class_decides_the_refusal_sentence() {
    let router = router();
    let function = trigger_function(&router, "live-token-class").await;
    let (user_pool_id, client_id) = pool_with_client(
        &router,
        "live-token-class",
        json!({
            "PreTokenGenerationConfig": { "LambdaVersion": "V2_0", "LambdaArn": function },
        }),
    )
    .await;
    grouped_user(&router, &user_pool_id, USERNAME).await;

    // The control: nothing has suppressed anything yet, so the sign-in's access token
    // carries the self-service scope and these operations ANSWER it. Every refusal below is
    // read against this.
    let served_case = "the access token of the sign-in";
    let served_token = signed_in_access_token(&router, served_case, &client_id, USERNAME).await;
    assert_eq!(
        ordered(&scopes_of(served_case, &served_token)),
        vec![GRANTED_SCOPE.to_string()],
        "case {served_case:?}: the sign-in's own token must carry {GRANTED_SCOPE:?}"
    );
    let served = ok(&router, "GetUser", &json!({ "AccessToken": &served_token })).await;
    assert_eq!(
        served["Username"].as_str(),
        Some(USERNAME),
        "case {served_case:?}: the signed-in user's own token must be served, got {served}"
    );

    // The USER class: the same user's next sign-in, with the pre-token-generation trigger
    // suppressing the scope these operations require out of the access token it mints.
    asking_through_the_user(
        &router,
        &user_pool_id,
        USERNAME,
        &json!({
            "claimsAndScopeOverrideDetails": {
                "accessTokenGeneration": { "scopesToSuppress": [GRANTED_SCOPE] },
            },
        }),
    )
    .await;
    let suppressed_case = "a user's sign-in token whose required scope the trigger suppressed";
    let suppressed = signed_in_access_token(&router, suppressed_case, &client_id, USERNAME).await;

    // The CLIENT-CREDENTIALS class: one app client of the same pool, authorized for the
    // scopes of both resource servers, and three grants off it that differ in how their
    // scope claim came to be.
    let api_read = format!("{API_SERVER}/{}", API_SCOPES[0]);
    let api_write = format!("{API_SERVER}/{}", API_SCOPES[1]);
    let jobs_dispatch = format!("{JOBS_SERVER}/{JOBS_SCOPE}");
    let allowed = vec![api_read.clone(), api_write.clone(), jobs_dispatch.clone()];
    let m2m_client_id = machine_to_machine_client(&router, &user_pool_id, &allowed).await;

    let configured_case = "a client-credentials token carrying its app client's own scopes";
    let one_scope_case = "a client-credentials token carrying the one scope the grant asked for";
    let two_servers_case = "a client-credentials token carrying two resource servers' scopes";
    let configured = granted_token(&router, configured_case, &m2m_client_id, None).await;
    let one_scope = granted_token(
        &router,
        one_scope_case,
        &m2m_client_id,
        Some(std::slice::from_ref(&api_read)),
    )
    .await;
    let two_servers = granted_token(
        &router,
        two_servers_case,
        &m2m_client_id,
        Some(&[api_read.clone(), jobs_dispatch.clone()]),
    )
    .await;

    let rows = [
        ClassRow {
            case: suppressed_case,
            token: suppressed,
            scopes: vec![],
            names_a_user: true,
            expected_message: INVALID_ACCESS_TOKEN,
        },
        ClassRow {
            case: configured_case,
            token: configured,
            scopes: allowed.clone(),
            names_a_user: false,
            expected_message: SCOPES_NOT_GRANTED,
        },
        ClassRow {
            case: one_scope_case,
            token: one_scope,
            scopes: vec![api_read.clone()],
            names_a_user: false,
            expected_message: SCOPES_NOT_GRANTED,
        },
        ClassRow {
            case: two_servers_case,
            token: two_servers,
            scopes: vec![api_read.clone(), jobs_dispatch.clone()],
            names_a_user: false,
            expected_message: SCOPES_NOT_GRANTED,
        },
    ];

    for row in &rows {
        let case = row.case;
        // What the token IS, read off the token itself: a live access token, of the class
        // the row names, whose scopes do not include the one these operations require.
        assert_claims(
            case,
            "access",
            &claims(case, "access", &row.token),
            &[
                ("token_use", Expect::Is(json!("access"))),
                (
                    "username",
                    if row.names_a_user {
                        Expect::Is(json!(USERNAME))
                    } else {
                        Expect::Absent
                    },
                ),
            ],
        );
        let carried = scopes_of(case, &row.token);
        assert_eq!(
            ordered(&carried),
            ordered(&row.scopes),
            "case {case:?}: expected the token to carry the scopes {:?}, got {carried:?}",
            ordered(&row.scopes)
        );
        assert!(
            !carried.iter().any(|scope| scope == GRANTED_SCOPE),
            "case {case:?}: the row's token must not carry {GRANTED_SCOPE:?}, got {carried:?}"
        );

        for (operation, body) in self_service_calls(&row.token) {
            let (status, payload) = cognito(&router, operation, &body).await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSAL_STATUS, NOT_AUTHORIZED, row.expected_message),
                "case {case:?}: {operation} must refuse this live access token with \
                 ({REFUSAL_STATUS}, {NOT_AUTHORIZED:?}, {:?}), got ({status}, {:?}, {:?}) with \
                 {payload}",
                row.expected_message,
                error_code(&payload),
                error_message(&payload)
            );
        }

        // The refused writes reached no stored state: the user still holds the email the
        // refused update asked to replace.
        let email = stored_email(&router, &user_pool_id, USERNAME).await;
        assert_eq!(
            email,
            json!(format!("{USERNAME}@example.test")),
            "case {case:?}: a refused update must leave the stored email, got {email}"
        );
    }

    // Nor did the refused password changes land: the password they PROPOSED signs nobody in,
    // and the one they asked to replace still does.
    let proposed = json!({
        "ClientId": &client_id,
        "AuthFlow": "USER_PASSWORD_AUTH",
        "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": REFUSED_PASSWORD },
    });
    let (status, payload) = cognito(&router, "InitiateAuth", &proposed).await;
    assert_eq!(
        (status, error_code(&payload)),
        (REFUSAL_STATUS, NOT_AUTHORIZED),
        "the password a refused ChangePassword proposed must sign nobody in, got ({status}, \
         {:?}) with {payload}",
        error_code(&payload)
    );
    signed_in_access_token(
        &router,
        "the password a refused change asked to replace",
        &client_id,
        USERNAME,
    )
    .await;

    // And the token that DOES authorize these operations still does, so no refusal above
    // turned the surface off for everyone.
    let served_again = ok(&router, "GetUser", &json!({ "AccessToken": &served_token })).await;
    assert_eq!(
        served_again["Username"].as_str(),
        Some(USERNAME),
        "the token carrying {GRANTED_SCOPE:?} must still be served, got {served_again}"
    );
}
