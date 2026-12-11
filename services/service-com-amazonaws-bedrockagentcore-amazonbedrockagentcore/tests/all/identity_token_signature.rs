// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM of every workload access token the AgentCore identity plane
//! mints.
//!
//! The rule under test, one level above the recorded case:
//!
//! > A token this plane hands a caller back is a credential that caller presents on, and every
//! > consumer of a JWT reads `alg` and `kid` out of its JOSE header and checks the signature
//! > over the encoded header and claim set (RFC 7515 §5.2). So every mint of this plane issues
//! > a SIGNED compact JWS — three non-empty `.`-separated base64url segments, a header naming a
//! > real JOSE signing algorithm and the key of the Region the call was signed for — never the
//! > unsecured form of RFC 7515 §6, whose header names `alg` `none` and whose signature segment
//! > is empty. The signature verifies against the key set this plane publishes for its own
//! > Region's key, and the token's shape is the one the same model pins for a JWT it is handed
//! > (`UserTokenType`'s `@pattern`: three non-empty base64url runs).
//!
//! The rows span every operation that mints such a token (`GetWorkloadAccessToken`,
//! `GetWorkloadAccessTokenForUserId`, `GetWorkloadAccessTokenForJWT`) and the Region the call is
//! signed for, which is what decides the key that signs it.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the wire shape (route, status code, `restJson1` body) is exercised, not just the handler
//! function.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The route of each mint (source: smithy_query query="operation"
/// operation="GetWorkloadAccessToken,GetWorkloadAccessTokenForUserId,\
/// GetWorkloadAccessTokenForJWT": `http`).
const WORKLOAD_ROUTE: &str = "/identities/GetWorkloadAccessToken";
const USER_ID_ROUTE: &str = "/identities/GetWorkloadAccessTokenForUserId";
const JWT_ROUTE: &str = "/identities/GetWorkloadAccessTokenForJWT";

/// The emulator, with request authentication off so a test signs nothing, plus the shared engine
/// so a case can create the workload identity the control plane owns.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body. The SigV4 credential scope is
/// what routes the request to this service, and its region is the region it is signed for.
async fn post(
    router: &MultiServiceRouter,
    region: &str,
    route: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.{region}.amazonaws.com{route}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// A compact JWS a caller presents as its identity provider's token for `user`, inside its own
/// window: what `GetWorkloadAccessTokenForJWT` acts on behalf of.
fn presented_user_token(user: &str) -> String {
    let expires = std::time::SystemTime::now() + std::time::Duration::from_secs(600);
    let claims = json!({
        "sub": user,
        "exp": expires
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    });
    format!(
        "{}.{}.{}",
        service_common::jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT","kid":"k1"}"#),
        service_common::jwt::encode_base64url(claims.to_string().as_bytes()),
        service_common::jwt::encode_base64url(b"presented-signature")
    )
}

/// The characters `UserTokenType`'s `@pattern` admits in a segment of a JWT this same model is
/// handed: `[A-Za-z0-9-_=]` (source: smithy_query query="shape" shape="UserTokenType").
fn base64url_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_=".contains(character))
}

/// Which mint one row drives, and the request body it sends for `workload`.
#[derive(Debug, Clone, Copy)]
enum Mint {
    /// The mint for the workload itself, acting for no user.
    TheWorkloadItself,
    /// The mint acting for the user the request names.
    NamedUser,
    /// The mint acting for the user a presented bearer token speaks for.
    PresentedToken,
}

impl Mint {
    fn route(self) -> &'static str {
        match self {
            Self::TheWorkloadItself => WORKLOAD_ROUTE,
            Self::NamedUser => USER_ID_ROUTE,
            Self::PresentedToken => JWT_ROUTE,
        }
    }

    fn body(self, workload: &str) -> Value {
        match self {
            Self::TheWorkloadItself => json!({"workloadName": workload}),
            Self::NamedUser => json!({"workloadName": workload, "userId": "user-1"}),
            Self::PresentedToken => json!({
                "workloadName": workload,
                "userToken": presented_user_token("user-1"),
            }),
        }
    }
}

/// RULE: every mint of this plane answers a SIGNED compact JWS — three non-empty base64url
/// segments, a header naming the signing algorithm and the key of the Region the call was signed
/// for — that the reading which REFUSES an unsecured token accepts and whose signature verifies
/// against the key set this plane publishes.
#[tokio::test]
async fn every_mint_answers_a_signed_token_that_verifies_against_the_published_key_set() {
    let (router, engine) = emulator();

    let cases: Vec<(&str, Mint, &str, &str)> = vec![
        (
            "the mint for the workload itself",
            Mint::TheWorkloadItself,
            "us-east-1",
            "signing.agent",
        ),
        (
            "the mint for a user the request names",
            Mint::NamedUser,
            "us-east-1",
            "signing.agent",
        ),
        (
            "the mint for the user a presented token speaks for",
            Mint::PresentedToken,
            "us-east-1",
            "signing.agent",
        ),
        (
            "another Region signs with its own key",
            Mint::TheWorkloadItself,
            "eu-west-2",
            "other-agent",
        ),
        (
            "another Region, acting for a user",
            Mint::NamedUser,
            "ap-southeast-2",
            "payments.agent",
        ),
    ];

    let mut minted: BTreeSet<String> = BTreeSet::new();
    for (case, mint, region, workload) in cases {
        // The identity a token is obtained for is created through the CONTROL plane, which owns
        // workload identities.
        super::harness::create_workload_identity(&engine, region, workload);
        let (status, body) = post(&router, region, mint.route(), mint.body(workload)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the mint, got {status} with {body:?}"
        );
        let token = body
            .get("workloadAccessToken")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            minted.insert(token.clone()),
            "case {case:?}: expected a token no earlier call minted, got one that repeats"
        );

        // The form the model pins for a JWT of this same API: three non-empty base64url runs.
        let segments: Vec<&str> = token.split('.').collect();
        assert_eq!(
            segments.len(),
            3,
            "case {case:?}: expected three '.'-separated segments, got {token:?}"
        );
        assert!(
            segments.iter().copied().all(base64url_segment),
            "case {case:?}: expected three non-empty base64url segments, got {token:?}"
        );

        // The reading every consumer of a JWT makes, which refuses an unsecured token.
        let read = service_common::jwt::read(&token).unwrap_or_else(|defect| {
            panic!("case {case:?}: expected a signed compact JWS, got {token:?} ({defect})")
        });
        assert_eq!(
            read.algorithm,
            agentcore::state::IDENTITY_TOKEN_SIGNING_ALGORITHM,
            "case {case:?}: expected the algorithm this plane signs under, got {:?}",
            read.header
        );
        assert_ne!(
            read.algorithm, "none",
            "case {case:?}: an unsecured token is one no issuer signed, got {:?}",
            read.header
        );
        let kid = read.header.get("kid").and_then(Value::as_str);
        assert!(
            kid.is_some_and(|kid| kid
                .starts_with(&agentcore::state::identity_token_kid_prefix(region))),
            "case {case:?}: expected a kid naming the key of {region}, got {:?}",
            read.header
        );

        // RFC 7515 §5.2: the signature checks out against the key the header names in the set
        // this plane publishes.
        let verified =
            service_common::jwt::verify(&token, &agentcore::state::identity_token_key_set())
                .unwrap_or_else(|defect| {
                    panic!("case {case:?}: the token does not verify: {defect}")
                });
        assert_eq!(
            verified.claims.get("workloadName").and_then(Value::as_str),
            Some(workload),
            "case {case:?}: expected the signed claims of the workload the call named, got {:?}",
            verified.claims
        );

        // A token this plane minted is still the credential its own first-party calls resolve:
        // the issuance it recorded is keyed by the token exactly as it was handed out.
        let state = agentcore::state::service_state(&*engine).expect("the service state");
        let resolved = state
            .lock()
            .workload_access_tokens
            .issued(&token, std::time::SystemTime::now())
            .map(|held| held.workload_name.clone());
        assert_eq!(
            resolved.as_deref(),
            Some(workload),
            "case {case:?}: expected the signed token to resolve to its own issuance, got \
             {resolved:?}"
        );
    }

    // The published set carries the PUBLIC half alone: a verifier can check a token, and nobody
    // can sign one.
    let published = agentcore::state::identity_token_key_set();
    let keys = published["keys"]
        .as_array()
        .unwrap_or_else(|| panic!("case \"the key set\": expected keys, got {published}"));
    assert!(
        !keys.is_empty(),
        "case \"the key set\": a plane that signs publishes its keys, got {published}"
    );
    for key in keys {
        for parameter in ["d", "p", "q", "dp", "dq", "qi", "oth"] {
            assert!(
                key.get(parameter).is_none(),
                "case {parameter:?}: a published entry carries no private parameter, got \
                 {published}"
            );
        }
    }
}
