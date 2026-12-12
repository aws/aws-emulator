// SPDX-License-Identifier: CC0-1.0

//! The fallback localization a terms document has to carry, over the wire,
//! driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: "Amazon Cognito directs users to the terms documents for
//! their current language, with fallback to default if no document exists for the
//! language" (`CreateTerms` in this service's model), and `cognito:default` is
//! the entry that fallback reads — so a `Links` map every modelled constraint
//! accepts but that carries NO `cognito:default` entry is refused 400
//! `InvalidParameterException` with `'cognito:default' entry is required`, and
//! nothing is stored: the pool's terms listing is unchanged by the refusal. The
//! same holds for a `Links` map an update submits, because a submitted map
//! REPLACES the stored one; an update that submits no map at all keeps what was
//! stored and is served.
//!
//! The rows differ along the count, the languages and the ordering of the
//! entries, and along which document type the request names.

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The key managed login reads for every language a map does not list, the first
/// language `LinksType`'s key pattern admits
/// (`smithy_query(query="shape",shape="LinksType")`).
const DEFAULT_LANGUAGE: &str = "cognito:default";

/// The sentence a `Links` map that stores no fallback localization is refused
/// with: fixed text in full.
const DEFAULT_REQUIRED: &str = "'cognito:default' entry is required";

/// The status this endpoint answers every refusal of the caller with, whatever
/// `@httpError` the error shape declares: the error class travels in the body's
/// `__type`.
const CLIENT_REFUSAL_STATUS: u16 = 400;

/// The two document types `TermsNameType`'s pattern admits
/// (`^(terms-of-use|privacy-policy)$`).
const TERMS_NAMES: [&str; 2] = ["terms-of-use", "privacy-policy"];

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

/// Create a pool and return its minted `UserPoolId`.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string()
}

/// Create an app client of `user_pool_id` and return its minted `ClientId`.
async fn client(router: &MultiServiceRouter, user_pool_id: &str, name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": name }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string()
}

/// The `Links` map `entries` names, as the wire carries it.
fn links(entries: &[(&str, &str)]) -> Value {
    let mut map = Map::new();
    for (language, url) in entries {
        map.insert((*language).to_string(), json!(url));
    }
    Value::Object(map)
}

/// A `CreateTerms` request for `terms_name` carrying `link_map`.
fn create_request(
    user_pool_id: &str,
    client_id: &str,
    terms_name: &str,
    link_map: Value,
) -> Value {
    json!({
        "UserPoolId": user_pool_id,
        "ClientId": client_id,
        "TermsName": terms_name,
        // The only values `TermsSourceType` and `TermsEnforcementType` admit.
        "TermsSource": "LINK",
        "Enforcement": "NONE",
        "Links": link_map,
    })
}

/// How many sets of terms documents the pool holds.
async fn stored_count(router: &MultiServiceRouter, user_pool_id: &str) -> usize {
    let listed = ok(
        router,
        "ListTerms",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 20 }),
    )
    .await;
    listed["Terms"]
        .as_array()
        .map_or(0, |documents| documents.len())
}

/// The maps that carry no fallback localization: the rows differ along the
/// count, the languages and the ordering of the entries.
fn maps_without_the_default() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one entry, under a single named language",
            links(&[("cognito:dutch", "https://privacy.example.com/nl/notice")]),
        ),
        (
            "one entry, under a language of the pattern's nested alternation",
            links(&[(
                "cognito:chinese-traditional",
                "https://privacy.example.com/zh",
            )]),
        ),
        (
            "three named languages and no default",
            links(&[
                ("cognito:spanish", "https://terms.example.com/es"),
                ("cognito:japanese", "https://terms.example.com/ja"),
                ("cognito:german", "https://terms.example.com/de"),
            ]),
        ),
        (
            "twelve named languages, the map maximum 13 but for the default",
            links(&[
                ("cognito:dutch", "https://terms.example.com/nl"),
                ("cognito:english", "https://terms.example.com/en"),
                ("cognito:french", "https://terms.example.com/fr"),
                ("cognito:spanish", "https://terms.example.com/es"),
                ("cognito:german", "https://terms.example.com/de"),
                ("cognito:bahasa-indonesia", "https://terms.example.com/id"),
                ("cognito:italian", "https://terms.example.com/it"),
                ("cognito:japanese", "https://terms.example.com/ja"),
                ("cognito:korean", "https://terms.example.com/ko"),
                ("cognito:portuguese-brazil", "https://terms.example.com/pt"),
                (
                    "cognito:chinese-simplified",
                    "https://terms.example.com/zh-cn",
                ),
                (
                    "cognito:chinese-traditional",
                    "https://terms.example.com/zh-tw",
                ),
            ]),
        ),
    ]
}

#[tokio::test]
async fn a_created_terms_document_without_the_default_language_is_refused_and_stores_nothing() {
    let router = router();
    let user_pool_id = pool(&router, "default-link-pool").await;
    let client_id = client(&router, &user_pool_id, "default-link-client").await;

    for (index, (case, link_map)) in maps_without_the_default().into_iter().enumerate() {
        let terms_name = TERMS_NAMES[index % TERMS_NAMES.len()];
        let (status, payload) = call(
            &router,
            "CreateTerms",
            &create_request(&user_pool_id, &client_id, terms_name, link_map),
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
                DEFAULT_REQUIRED
            ),
            "case {case:?}: expected the refusal of a map carrying no fallback \
             localization, got {status} with {payload}"
        );
        assert_eq!(
            stored_count(&router, &user_pool_id).await,
            0,
            "case {case:?}: a refused create stores nothing, got the pool holding documents"
        );
    }
}

#[tokio::test]
async fn a_map_that_carries_the_default_language_is_stored_and_read_back() {
    let router = router();
    let user_pool_id = pool(&router, "default-link-served-pool").await;

    // The rows differ along the count and ordering of the entries beside the
    // default one, including a map that carries the default alone.
    for (index, (case, link_map)) in [
        (
            "the default entry alone, the map minimum 1",
            links(&[(DEFAULT_LANGUAGE, "https://terms.example.com")]),
        ),
        (
            "the default entry submitted after a named language",
            links(&[
                ("cognito:dutch", "https://terms.example.com/nl"),
                (DEFAULT_LANGUAGE, "https://terms.example.com"),
            ]),
        ),
        (
            "the default entry among several named languages",
            links(&[
                ("cognito:korean", "https://terms.example.com/ko"),
                (DEFAULT_LANGUAGE, "https://terms.example.com"),
                ("cognito:italian", "https://terms.example.com/it"),
            ]),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // A terms document's name is unique to its app client, so each row gets
        // its own app client of the same pool.
        let client_id = client(&router, &user_pool_id, &format!("served-{index}")).await;
        let created = ok(
            &router,
            "CreateTerms",
            &create_request(&user_pool_id, &client_id, TERMS_NAMES[0], link_map.clone()),
        )
        .await;
        let terms_id = created["Terms"]["TermsId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted TermsId: {created}"))
            .to_string();
        let read = ok(
            &router,
            "DescribeTerms",
            &json!({ "UserPoolId": user_pool_id, "TermsId": terms_id }),
        )
        .await;
        assert_eq!(
            read["Terms"]["Links"], link_map,
            "case {case:?}: the stored map is what a later read sees, got {read}"
        );
    }
}

#[tokio::test]
async fn an_update_that_replaces_the_map_keeps_the_default_language_requirement() {
    let router = router();
    let user_pool_id = pool(&router, "default-link-update-pool").await;
    let client_id = client(&router, &user_pool_id, "default-link-update-client").await;
    let created = ok(
        &router,
        "CreateTerms",
        &create_request(
            &user_pool_id,
            &client_id,
            TERMS_NAMES[0],
            links(&[(DEFAULT_LANGUAGE, "https://terms.example.com")]),
        ),
    )
    .await;
    let terms_id = created["Terms"]["TermsId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted TermsId: {created}"))
        .to_string();
    let stored = created["Terms"].clone();

    for (case, link_map) in maps_without_the_default() {
        let (status, payload) = call(
            &router,
            "UpdateTerms",
            &json!({
                "UserPoolId": user_pool_id,
                "TermsId": terms_id,
                "Links": link_map,
            }),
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
                DEFAULT_REQUIRED
            ),
            "case {case:?}: an update whose replacement carries no fallback localization is \
             refused, got {status} with {payload}"
        );
    }

    // None of the refused updates touched the stored documents, and an update
    // that submits no map at all keeps the stored one.
    let read = ok(
        &router,
        "DescribeTerms",
        &json!({ "UserPoolId": user_pool_id, "TermsId": terms_id }),
    )
    .await;
    assert_eq!(
        read["Terms"]["Links"], stored["Links"],
        "a refused update leaves the stored link map exactly as it was, got {read}"
    );
    let updated = ok(
        &router,
        "UpdateTerms",
        &json!({
            "UserPoolId": user_pool_id,
            "TermsId": terms_id,
            "TermsName": TERMS_NAMES[1],
        }),
    )
    .await;
    assert_eq!(
        updated["Terms"]["Links"], stored["Links"],
        "an update that submits no map keeps the stored one, got {updated}"
    );
}
