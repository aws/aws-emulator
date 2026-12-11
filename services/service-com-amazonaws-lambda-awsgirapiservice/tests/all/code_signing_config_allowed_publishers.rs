// SPDX-License-Identifier: CC0-1.0

//! What a code signing configuration's `AllowedPublishers` HOLDS once it is stored, over HTTP.
//!
//! The RULE pinned here: **`AllowedPublishers$SigningProfileVersionArns` is "The Amazon
//! Resource Name (ARN) for each of the signing profiles. A signing profile defines a trusted
//! user who can sign a code package" (`smithy_query(query="shape",
//! shape="AllowedPublishers")`, `@required`, `@length(min: 1, max: 20)`) — a SET of
//! publishers, so a signing profile version named more than once names one trusted publisher.
//! A write therefore stores the DISTINCT publishers it was given, each at the position it was
//! first named, and every read of the configuration serves that set; the create's own answer
//! ECHOES the publishers its request stated, exactly as it echoes the `Description` a request
//! stated.**
//!
//! Why it matters to a client: a client that enumerates the allowed publishers of a
//! configuration is told how many trusted users it has, and a client that appends another
//! publisher has twenty positions to work with — so repeats stored as publishers both
//! overcount the trusted users and spend a ceiling the service never reached.
//!
//! The rows span what the rule generalises over: how many publishers the request names, how
//! many of them repeat and where the repeats sit, and the member's own published ceiling of
//! twenty entries filled with one publisher and with twenty distinct ones. Every row reads the
//! configuration back through `GetCodeSigningConfig`, so a set that was answered but never
//! stored fails here, and the second test does the same through `UpdateCodeSigningConfig`.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Where `CreateCodeSigningConfig` (`POST /2020-04-22/code-signing-configs`),
/// `GetCodeSigningConfig` and `UpdateCodeSigningConfig`
/// (`GET`/`PUT /2020-04-22/code-signing-configs/{CodeSigningConfigArn}`) are bound.
const CODE_SIGNING_CONFIGS_URI: &str = "/2020-04-22/code-signing-configs";

/// A SigV4 credential scope naming this service's signing name (`lambda`), which is what
/// routes a request here. Nothing in it is verified: the harness turns request authentication
/// off, exactly as the emulator runs unless started with it on.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The region the scope above names, which every minted ARN carries.
const REGION: &str = "us-east-1";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The published ceiling of `AllowedPublishers$SigningProfileVersionArns`
/// (`@length(min: 1, max: 20)`).
const PUBLISHERS_MAX: usize = 20;

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one JSON request and answer its status and body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let answered = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, answered)
}

/// `CreateCodeSigningConfig`.
async fn create_config(router: &MultiServiceRouter, publishers: &[String]) -> (u16, Value) {
    let body = json!({
        "AllowedPublishers": { "SigningProfileVersionArns": publishers },
        "Description": "the publishers under test",
    });
    call(router, "POST", CODE_SIGNING_CONFIGS_URI, &body).await
}

/// `GetCodeSigningConfig` on the configuration `arn` names. The ARN's `:` separators are legal
/// in a path segment, so it goes into the path as given.
async fn get_config(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{CODE_SIGNING_CONFIGS_URI}/{arn}"),
        &Value::Null,
    )
    .await
}

/// `UpdateCodeSigningConfig` on the configuration `arn` names, restating its publishers.
async fn update_config(
    router: &MultiServiceRouter,
    arn: &str,
    publishers: &[String],
) -> (u16, Value) {
    call(
        router,
        "PUT",
        &format!("{CODE_SIGNING_CONFIGS_URI}/{arn}"),
        &json!({ "AllowedPublishers": { "SigningProfileVersionArns": publishers } }),
    )
    .await
}

/// A signing profile version ARN in the form AWS Signer vends one, built per profile and
/// version so two entries name one publisher only when the row asks them to.
fn publisher(profile: &str, version: u32) -> String {
    format!("arn:aws:signer:{REGION}:{ACCOUNT}:/signing-profiles/{profile}/{version:010}")
}

/// The publishers the answered configuration reports.
fn reported_publishers(body: &Value) -> Value {
    body.pointer("/CodeSigningConfig/AllowedPublishers/SigningProfileVersionArns")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The ARN the answered configuration carries.
fn reported_arn(body: &Value) -> String {
    body.pointer("/CodeSigningConfig/CodeSigningConfigArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the answer must carry a CodeSigningConfigArn: {body}"))
        .to_string()
}

/// One row: the publishers a write states, and the set the stored configuration then holds.
struct Row {
    case: &'static str,
    stated: Vec<String>,
    stored: Vec<String>,
}

fn rows() -> Vec<Row> {
    let first = publisher("alpha", 1);
    let second = publisher("beta", 1);
    let other_version = publisher("alpha", 2);
    vec![
        Row {
            case: "one publisher, named once",
            stated: vec![first.clone()],
            stored: vec![first.clone()],
        },
        Row {
            case: "one publisher repeated to the member's ceiling",
            stated: std::iter::repeat_n(first.clone(), PUBLISHERS_MAX).collect(),
            stored: vec![first.clone()],
        },
        Row {
            case: "twenty distinct publishers at the member's ceiling",
            stated: (1..=PUBLISHERS_MAX)
                .map(|version| publisher("alpha", u32::try_from(version).unwrap_or(1)))
                .collect(),
            stored: (1..=PUBLISHERS_MAX)
                .map(|version| publisher("alpha", u32::try_from(version).unwrap_or(1)))
                .collect(),
        },
        Row {
            case: "three distinct publishers, kept in the order they were named",
            stated: vec![other_version.clone(), first.clone(), second.clone()],
            stored: vec![other_version.clone(), first.clone(), second.clone()],
        },
        Row {
            case: "a repeat after an intervening publisher keeps the first position",
            stated: vec![first.clone(), second.clone(), first.clone()],
            stored: vec![first.clone(), second.clone()],
        },
        Row {
            case: "two versions of one profile are two publishers, each named twice",
            stated: vec![
                first.clone(),
                other_version.clone(),
                first.clone(),
                other_version.clone(),
            ],
            stored: vec![first, other_version],
        },
    ]
}

/// RULE: a created configuration holds the distinct publishers its request named, in first
/// stated order, while the create's own answer echoes the publishers as stated.
#[tokio::test]
async fn a_created_configuration_holds_the_distinct_publishers_it_was_given() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in rows() {
        let case = row.case;
        let (status, created) = create_config(&router, &row.stated).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateCodeSigningConfig must succeed, got {status} {created}"
        );
        assert_eq!(
            reported_publishers(&created),
            json!(row.stated),
            "case {case:?}: the create must echo the publishers it was asked for, got {}",
            reported_publishers(&created)
        );

        let arn = reported_arn(&created);
        let (status, read) = get_config(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCodeSigningConfig must succeed, got {status} {read}"
        );
        assert_eq!(
            reported_publishers(&read),
            json!(row.stored),
            "case {case:?}: expected the stored publishers {:?}, got {}",
            row.stored,
            reported_publishers(&read)
        );
        // Stable across reads: the set is what is stored, not something a read computes
        // differently the second time.
        let (status, again) = get_config(&router, &arn).await;
        assert_eq!(
            (status, reported_publishers(&again)),
            (200, reported_publishers(&read)),
            "case {case:?}: a second read must report the same publishers, got {status} {again}"
        );
    }
}

/// RULE (the other write path): an update that restates the publishers stores the same set,
/// and its own answer reports the stored configuration.
#[tokio::test]
async fn an_updated_configuration_holds_the_distinct_publishers_it_was_given() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let seed = publisher("seed", 1);

    for row in rows() {
        let case = row.case;
        let (status, created) = create_config(&router, std::slice::from_ref(&seed)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the configuration under test must be created, got {status} {created}"
        );
        let arn = reported_arn(&created);

        let (status, updated) = update_config(&router, &arn, &row.stated).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateCodeSigningConfig must succeed, got {status} {updated}"
        );
        assert_eq!(
            reported_publishers(&updated),
            json!(row.stored),
            "case {case:?}: expected the update to report the stored publishers {:?}, got {}",
            row.stored,
            reported_publishers(&updated)
        );
        let (status, read) = get_config(&router, &arn).await;
        assert_eq!(
            (status, reported_publishers(&read)),
            (200, json!(row.stored)),
            "case {case:?}: expected GetCodeSigningConfig to report {:?}, got {status} {read}",
            row.stored
        );
    }
}
