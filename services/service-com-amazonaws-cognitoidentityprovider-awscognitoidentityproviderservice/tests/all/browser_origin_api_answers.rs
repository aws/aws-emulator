// SPDX-License-Identifier: CC0-1.0

//! What a call of this endpoint's JSON API is answered with when a BROWSER sent it, over the
//! wire (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>` and the `Origin`
//! of the page that asked).
//!
//! RULE: the user-pool API is addressable from a web page — several of its operations carry
//! `@optionalAuth` with no auth scheme (`smithy_query(query="digest")`), so a browser calls
//! them unsigned — and every answer to such a call states the terms the API is shared under:
//! `Access-Control-Allow-Origin: *`, the same origins this endpoint's preflight names, together
//! with `Access-Control-Expose-Headers: x-amzn-RequestId,x-amzn-ErrorType,x-amzn-ErrorMessage,Date`,
//! the response headers a page may read off the answer. The SUCCESS and the REFUSAL carry them
//! alike, whichever layer of this service answered: a browser hands a cross-origin response to
//! the page only when the response itself states the permission, so a refusal without it
//! reaches a single-page app as a generic network failure instead of the reason it was refused.
//! A call that states no `Origin` is no browser's and is answered with neither term.
//!
//! The rows span what the rule generalises over, so no row is the rule: the LAYER that answers
//! (this service's front door, its routing failure, an operation's own success, and a modelled
//! error an operation raised), which half of the API is called (the signed administrative half
//! and the unsigned self-service half), the OUTCOME (served, refused for the presentation,
//! refused for the state it named, refused for naming no operation at all), and whether the
//! request states an origin at all. The control is the same calls from a client that is not a
//! browser, which carry neither term.
//!
//! Every assertion names its case and reports the value it saw.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The response headers the terms travel in, and the two values this endpoint states them with.
const ALLOW_ORIGIN: &str = "access-control-allow-origin";
const EXPOSE_HEADERS: &str = "access-control-expose-headers";

/// The origins this API is shared with.
const EVERY_ORIGIN: &str = "*";

/// The response headers a page may read off an answer of this endpoint.
const EXPOSED: &str = "x-amzn-RequestId,x-amzn-ErrorType,x-amzn-ErrorMessage,Date";

/// The header an AWS client resolves a refusal's error shape from, which is one of the four
/// above and so readable by the page.
const ERRORTYPE: &str = "x-amzn-errortype";

/// The address of the page that makes the calls below.
const PAGE_ORIGIN: &str = "https://app.example.com";

/// The endpoint host a client addresses this service at.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A pool id nothing created, in the form `UserPoolIdType`'s pattern demands
/// (`^[\w-]+_[0-9a-zA-Z]+$`, from `smithy_query(query="operation",operation="DescribeUserPool")`).
const UNMINTED_POOL: &str = "us-east-1_notapool1";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// How the request presents itself to the endpoint's front door.
#[derive(Clone, Copy, Debug)]
enum Sender {
    /// A page at another address: it states its `Origin` and nothing else.
    BrowserPage,
    /// A page served by this very endpoint: it states its `Origin` and the browser's own
    /// classification of the request beside it, which is what lets the call through to the
    /// operation.
    SameOriginPage,
    /// An SDK or a CLI, which states no `Origin` at all.
    NotABrowser,
}

/// What one call answered: its status, every response header, and its JSON body.
struct Answered {
    status: u16,
    headers: http::HeaderMap,
    payload: Value,
}

impl Answered {
    /// The one value `name` carries, or `None` when the answer states no such header.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// The error class the body names, or `None` for a body that names none.
    fn class(&self) -> Option<&str> {
        self.payload
            .get("__type")
            .and_then(Value::as_str)
            .map(|named| named.rsplit('#').next().unwrap_or(named))
    }
}

/// Call `operation` with `body`, as `sender` presents it.
async fn call(
    router: &MultiServiceRouter,
    sender: Sender,
    operation: &str,
    body: &Value,
) -> Answered {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        );
    match sender {
        Sender::BrowserPage => request = request.header("origin", PAGE_ORIGIN),
        Sender::SameOriginPage => {
            request = request
                .header("origin", format!("https://{ENDPOINT_HOST}"))
                .header("sec-fetch-site", "same-origin");
        }
        Sender::NotABrowser => {}
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "case {operation:?}: expected a JSON answer ({error}), got {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    Answered {
        status,
        headers,
        payload,
    }
}

/// One row: the case, the operation a page calls, the request it sends, how it presents
/// itself, and the error class it is refused with where this service's own rules decide that
/// class.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    sender: Sender,
    refused_with: Option<&'static str>,
}

/// The calls a page makes, each answered by a different layer of this service.
fn browser_calls() -> Vec<Row> {
    vec![
        Row {
            // The front door: an administrative operation the model requires a signature for,
            // called by a page that cannot sign.
            case: "an unsigned administrative create",
            operation: "AdminCreateUser",
            body: json!({ "UserPoolId": UNMINTED_POOL, "Username": "alice" }),
            sender: Sender::BrowserPage,
            // An operation the model requires a signature for, called with no SigV4
            // presentation at all, is the missing-credential class
            // (`unsigned_admin_request_refusal.rs` holds that rule).
            refused_with: Some("MissingAuthenticationTokenException"),
        },
        Row {
            // The unsigned half of the API, which a page is meant to call.
            case: "an unsigned sign-up",
            operation: "SignUp",
            body: json!({
                "ClientId": "notanappclient1234567890ab",
                "Username": "alice",
                "Password": "Passw0rd!2024",
            }),
            sender: Sender::BrowserPage,
            // WHICH class an unsigned call of the self-service half earns is decided by the
            // front door rather than by this rule, so this row pins the terms alone.
            refused_with: None,
        },
        Row {
            // An operation that SERVES the call: its own success.
            case: "a pool create that is served",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "browser-origin-pool" }),
            sender: Sender::SameOriginPage,
            refused_with: None,
        },
        Row {
            // An operation's own modelled error.
            case: "a read of a pool nothing created",
            operation: "DescribeUserPool",
            body: json!({ "UserPoolId": UNMINTED_POOL }),
            sender: Sender::SameOriginPage,
            refused_with: Some("ResourceNotFoundException"),
        },
        Row {
            // A request refused before the handler, for a member the model requires.
            case: "a sign-up missing a member the model requires",
            operation: "SignUp",
            body: json!({ "Username": "alice" }),
            sender: Sender::SameOriginPage,
            refused_with: Some("InvalidParameterException"),
        },
        Row {
            // The routing failure: a target naming no operation of this model.
            case: "a target naming no operation of this model",
            operation: "NoSuchOperationOfThisModel",
            body: json!({}),
            sender: Sender::SameOriginPage,
            refused_with: None,
        },
    ]
}

/// RULE: every answer to a call a browser made states the terms this API is shared under,
/// whichever layer answered it and whether it served the call or refused it.
#[tokio::test]
async fn every_answer_to_a_browsers_call_states_the_terms_the_api_is_shared_under() {
    let router = router();
    for row in browser_calls() {
        let case = row.case;
        let answered = call(&router, row.sender, row.operation, &row.body).await;
        assert_eq!(
            answered.header(ALLOW_ORIGIN),
            Some(EVERY_ORIGIN),
            "case {case:?}: expected the API to be shared with every origin on the {} answer, \
             got {:?} with {}",
            answered.status,
            answered.header(ALLOW_ORIGIN),
            answered.payload
        );
        assert_eq!(
            answered.header(EXPOSE_HEADERS),
            Some(EXPOSED),
            "case {case:?}: expected the readable response headers to be named on the {} \
             answer, got {:?} with {}",
            answered.status,
            answered.header(EXPOSE_HEADERS),
            answered.payload
        );
    }
}

/// RULE, the other half: a client that is not a browser states no `Origin`, so the same calls
/// carry neither term — the permission is stated for the page that asked for it and for nobody
/// else.
#[tokio::test]
async fn the_same_calls_from_a_client_that_is_no_browser_carry_neither_term() {
    let router = router();
    for row in browser_calls() {
        let case = row.case;
        let answered = call(&router, Sender::NotABrowser, row.operation, &row.body).await;
        for header in [ALLOW_ORIGIN, EXPOSE_HEADERS] {
            assert_eq!(
                answered.header(header),
                None,
                "case {case:?}: expected no {header} for a client that is no browser, got {:?} \
                 with {}",
                answered.header(header),
                answered.payload
            );
        }
    }
}

/// RULE: the refusal a page is handed is READABLE — it names its error class in
/// `x-amzn-errortype`, one of the headers the answer exposes, as the shape's simple name
/// followed by a colon, and that class is the one the body names. A page that cannot read the
/// class cannot tell a request that was not signed (`MissingAuthenticationTokenException`)
/// from one whose attributes the pool refused (`InvalidParameterException`), which is the
/// branch every front end without the hosted UI depends on.
///
/// The rows are the refusals of [`browser_calls`]: the front door's, an operation's own
/// modelled error, and a refusal raised ahead of the handler. A served call names no class at
/// all.
#[tokio::test]
async fn a_refusal_a_page_reads_names_its_class_in_the_header_it_is_exposed_under() {
    let router = router();
    for row in browser_calls() {
        let case = row.case;
        let answered = call(&router, row.sender, row.operation, &row.body).await;
        let Some(class) = answered.class() else {
            // A served call names no error shape: nothing to resolve.
            assert_eq!(
                answered.header(ERRORTYPE),
                None,
                "case {case:?}: a served call names no error shape, got {:?}",
                answered.header(ERRORTYPE)
            );
            continue;
        };
        if let Some(expected) = row.refused_with {
            assert_eq!(
                class, expected,
                "case {case:?}: expected the page to be told {expected:?}, got {} with {}",
                answered.status, answered.payload
            );
        }
        assert_eq!(
            answered.header(ERRORTYPE),
            Some(format!("{class}:").as_str()),
            "case {case:?}: expected the refusal to name {class:?} in {ERRORTYPE}, got {:?} \
             with {}",
            answered.header(ERRORTYPE),
            answered.payload
        );
    }
}
