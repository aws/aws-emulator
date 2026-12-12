// SPDX-License-Identifier: CC0-1.0

//! The constraints a model declares on a map's KEY SHAPE, over the wire, driven exactly as
//! an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a map KEY is a constrained value like any other — the `@length` and
//! the `@pattern` its key shape declares are requirements of the request — and a key outside
//! them is ONE validation error naming the MAP member, quoting the map the request carried
//! and listing that key shape's WHOLE declared set.** The validating walk in front of every
//! operation treats a map's key as a path step rather than as a constrained leaf, so these
//! are the constraints a handler applies.
//!
//! Two map members of this model declare constraints on their keys:
//!
//! * a user pool's TAGS, whose key is a `TagKeysType`, `@length` 1..128
//!   (`smithy_query(query="shape",shape="UserPoolTagsType")`), carried by the tagging
//!   operation as `Tags` and by the two pool writes as `UserPoolTags`;
//! * a terms document's LINKS, whose key is a `LanguageIdType` admitting the languages
//!   managed login localizes and nothing else
//!   (`smithy_query(query="shape",shape="LinksType")`).
//!
//! The rows span what the rule generalises over: which member carries the map, which
//! operation carries that member, which end of the `@length` a key misses, and both sides of
//! each bound — the longest key admitted and one character past it, a key inside the language
//! set and one outside it.
//!
//! The pools and app clients are all real: they come from `CreateUserPool` and
//! `CreateUserPoolClient`, and every write this suite makes is read back through
//! `ListTagsForResource` or `DescribeTerms`, the readers this API has for them.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes an administrative call to this service.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The longest a tag key may be: `TagKeysType`'s `@length` maximum.
const TAG_KEY_MAX: usize = 128;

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

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool under `name`, and its minted id.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string()
}

/// The ARN of the user pool `user_pool_id`, as this service's own read of the pool reports
/// it — so the tagging rows address the pool by the value the service itself published.
async fn pool_arn(router: &MultiServiceRouter, user_pool_id: &str) -> String {
    let read = ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    read["UserPool"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the pool reports its own ARN: {read}"))
        .to_string()
}

/// The whole message a map-KEY refusal states: the envelope, the member, the map it quotes
/// and the key shape's whole declared set.
fn key_clause(member: &str, quoted_map: &str, requirements: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted_map}' at '{member}' failed to satisfy \
         constraint: Map keys must satisfy constraint: [{requirements}]"
    )
}

/// The two `@length` bounds a tag key's shape declares, in the order a clause lists them.
fn tag_key_requirements() -> String {
    format!(
        "Member must have length less than or equal to {TAG_KEY_MAX}, Member must have \
         length greater than or equal to 1"
    )
}

#[tokio::test]
async fn a_tag_key_outside_its_length_is_one_validation_error_at_its_map() {
    let router = router();
    let user_pool_id = pool(&router, "tag-key-bound-pool").await;
    let arn = pool_arn(&router, &user_pool_id).await;
    let over_long = "k".repeat(TAG_KEY_MAX + 1);

    // The rows span the member the map arrives at and the operation carrying it: the tagging
    // write, the pool create and the pool update. Each carries one key past the maximum, and
    // each is refused once, at the map.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a key one character past the maximum on the tagging write",
            "TagResource",
            json!({ "ResourceArn": arn, "Tags": { over_long.clone(): "west" } }),
            "tags",
        ),
        (
            "a key one character past the maximum on a pool create",
            "CreateUserPool",
            json!({
                "PoolName": "tag-key-bound-create",
                "UserPoolTags": { over_long.clone(): "west" },
            }),
            "userPoolTags",
        ),
        (
            "a key one character past the maximum on a pool update",
            "UpdateUserPool",
            json!({
                "UserPoolId": user_pool_id,
                "UserPoolTags": { over_long.clone(): "west" },
            }),
            "userPoolTags",
        ),
    ];

    let requirements = tag_key_requirements();
    for (case, operation, body, member) in rows {
        let (status, payload) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
        );
        let expected = key_clause(
            member,
            &format!("{{{over_long}=west}}"),
            &requirements,
        );
        let message = error_message(&payload);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The boundary in the other direction: a key EXACTLY at the maximum is assigned, and the
    // pool's own tag read reports it — so the bound refuses what is past it and nothing else.
    let at_maximum = "k".repeat(TAG_KEY_MAX);
    ok(
        &router,
        "TagResource",
        &json!({ "ResourceArn": arn, "Tags": { at_maximum.clone(): "west" } }),
    )
    .await;
    let read = ok(
        &router,
        "ListTagsForResource",
        &json!({ "ResourceArn": arn }),
    )
    .await;
    assert_eq!(
        read["Tags"][at_maximum.as_str()],
        json!("west"),
        "a key at the maximum is stored and read back, got {read}"
    );

    // And the floor: a key with no characters at all is under it, and is refused at the map
    // with the same set.
    let (status, payload) = call(
        &router,
        "TagResource",
        &json!({ "ResourceArn": arn, "Tags": { "": "west" } }),
    )
    .await;
    let expected = key_clause("tags", "{=west}", &requirements);
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, INVALID_PARAMETER, expected.as_str()),
        "an empty tag key is under the floor its shape declares, got {status} with {payload}"
    );
}

#[tokio::test]
async fn a_links_key_outside_its_language_set_is_one_validation_error_at_its_map() {
    let router = router();
    let user_pool_id = pool(&router, "links-key-pool").await;
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "links-key-client" }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string();
    let url = "https://terms.example.com";

    // The expression a clause about a `Links` key quotes: the languages managed login
    // localizes, in the order this endpoint publishes them.
    let language_expression = concat!(
        r"^cognito:(default|english|french|spanish|german|bahasa-indonesia|italian|",
        r"japanese|korean|portuguese-brazil|chinese-(simplified|traditional)|dutch)$"
    );
    let requirements = format!(
        "Member must satisfy regular expression pattern: {language_expression}"
    );

    // The rows span the ways a key misses the set: a language the set does not name, a
    // language name with no `cognito:` prefix, one of the named languages in another case,
    // and a key with no text at all.
    for (case, key) in [
        ("a language the set does not name", "cognito:flemish"),
        ("a language with no prefix", "english"),
        ("a named language in upper case", "COGNITO:ENGLISH"),
        ("a key with no text at all", ""),
    ] {
        let (status, payload) = call(
            &router,
            "CreateTerms",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "TermsName": "terms-of-use",
                "TermsSource": "LINK",
                "Enforcement": "NONE",
                "Links": { key: url },
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
        );
        let expected = key_clause("links", &format!("{{{key}={url}}}"), &requirements);
        let message = error_message(&payload);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The boundary: a key the set DOES name is stored, and the document's own read reports
    // the link under it. `cognito:chinese-traditional` is a language the issue's own example
    // never names, and the expression's nested alternation is what admits it.
    let stored = ok(
        &router,
        "CreateTerms",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "TermsName": "terms-of-use",
            "TermsSource": "LINK",
            "Enforcement": "NONE",
            "Links": {
                "cognito:default": url,
                "cognito:chinese-traditional": url,
            },
        }),
    )
    .await;
    let terms_id = stored["Terms"]["TermsId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted terms id: {stored}"))
        .to_string();
    let read = ok(
        &router,
        "DescribeTerms",
        &json!({ "UserPoolId": user_pool_id, "TermsId": terms_id }),
    )
    .await;
    assert_eq!(
        read["Terms"]["Links"]["cognito:chinese-traditional"],
        json!(url),
        "a key the language set names is stored and read back, got {read}"
    );
}
