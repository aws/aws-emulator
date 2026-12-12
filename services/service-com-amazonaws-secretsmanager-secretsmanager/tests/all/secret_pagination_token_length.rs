// SPDX-License-Identifier: CC0-1.0

//! What a paginated read answers for a continuation token at every length such a token can
//! be sent at.
//!
//! The rule: a continuation token is held to the length its shape declares (`NextTokenType`,
//! `@length` 1..4096, this service's Smithy model) like every other member AT THE OPERATIONS whose
//! refusal states that bound — a value outside that length, at either end, earns the constraint
//! refusal (HTTP 400, `ValidationException`) stating the member, the value as submitted and the
//! bound it broke — while a token the length ADMITS that a read cannot resume from is refused as
//! that: HTTP 400 under the invalid-token class every paginated operation of this model declares
//! (`InvalidNextTokenException`), carrying the one fixed sentence that class states. The BATCHED
//! READ answers that same invalid-token refusal for a token PAST the declared maximum too: a
//! pagination token is opaque to its holder, so for that read an over-long one is one more cursor
//! it cannot resume from rather than a bound it reports. A refusal changes nothing a later caller
//! sees, so the same read still serves the same secrets afterwards.
//!
//! The rows differ along what the rule generalises over: the operation that pages (all four
//! this model declares a token on, so the batched read is read beside the three listings), the
//! length of the token relative to each published bound
//! (inside it, at each bound, one past the maximum, far past it, and the empty value below the
//! minimum), and the characters the token is built from — including a multi-byte one, where the
//! bound counts characters while the clause's echo is held to a character boundary. The last
//! table is the other half of the rule: a token this service DID mint still resumes the page it
//! names.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::INVALID_NEXT_TOKEN_MESSAGE;
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 header naming `secretsmanager` in `us-west-2`; the router routes on the
/// credential scope and this harness registers no authenticator, so the signature is not
/// verified.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-west-2/secretsmanager/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=deadbeef";

/// The modelled code a pagination token the bound admits but this service cannot resume from
/// is refused under (`InvalidNextTokenException`, this service's Smithy model).
const INVALID_TOKEN: &str = "InvalidNextTokenException";

/// The code a value outside a rule the model declares is refused under.
const CONSTRAINT: &str = "ValidationException";

/// The published bounds of `NextTokenType` (`@length` 1..4096, this service's Smithy
/// model): the length every member carrying a continuation token is declared with.
const NEXT_TOKEN_MIN: usize = 1;
const NEXT_TOKEN_MAX: usize = 4096;

/// A fresh emulator holding only this service, over its own engine.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one `awsJson1_1` request and return its status and JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header("authorization", AUTHORIZATION)
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body is serializable"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request that must succeed, and return its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation}, got {status} with body {parsed}"
    );
    parsed
}

/// A `ClientRequestToken` of the minimum modelled length (`@length` 32..64, this
/// service's Smithy model), unique per `seed`: a write that stores a value stakes a
/// version under the id the caller names.
fn request_token(seed: &str) -> String {
    let mut id = format!("t-{seed}-");
    while id.len() < 32 {
        id.push('z');
    }
    id.chars().take(32).collect()
}

/// Create a secret holding one value.
async fn create(router: &MultiServiceRouter, name: &str, case: &str) {
    ok(
        router,
        "CreateSecret",
        json!({
            "Name": name,
            "SecretString": "batch payload",
            "ClientRequestToken": request_token(name),
        }),
        case,
    )
    .await;
}

/// The read whose refusal for a token PAST the declared maximum is the invalid-token one rather
/// than the constraint clause: that read states nothing about a cursor's length.
const OPAQUE_TOKEN_READ: &str = "BatchGetSecretValue";

/// The refusal a `NextToken` carrying `sent` earns at `operation`: the constraint clause stating
/// the bound it broke for a value outside the declared length, and the modelled invalid-token
/// refusal for a token that read cannot resume from — which for the batched read includes one past
/// the declared maximum.
fn expected_refusal(operation: &str, sent: &str) -> (&'static str, String) {
    // `@length` on a string counts CHARACTERS, which is what the shape declares a bound on.
    let length = sent.chars().count();
    if length < NEXT_TOKEN_MIN {
        return (
            CONSTRAINT,
            format!(
                "1 validation error detected: Value '{sent}' at 'nextToken' failed to satisfy \
                 constraint: Member must have length greater than or equal to {NEXT_TOKEN_MIN}"
            ),
        );
    }
    if length > NEXT_TOKEN_MAX && operation != OPAQUE_TOKEN_READ {
        return (
            CONSTRAINT,
            format!(
                "1 validation error detected: Value '{}' at 'nextToken' failed to satisfy \
                 constraint: Member must have length less than or equal to {NEXT_TOKEN_MAX}",
                crate::secret_refusal_classes_and_sentences::echoed_value(sent)
            ),
        );
    }
    (INVALID_TOKEN, INVALID_NEXT_TOKEN_MESSAGE.to_string())
}

/// Assert one whole refusal of a paginated read: the status, the error shape, and the
/// sentence — stated in the member the refusing shape declares it in, which is `Message` for
/// an error shape of this model and the lowercase `message` for the constraint report, whose
/// shape this model does not declare.
fn refused_as(case: &str, status: u16, parsed: &Value, code: &str, message: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {parsed}"
    );
    let raw = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no __type in error body {parsed}"));
    let actual = raw.rsplit(['#', '/']).next().unwrap_or(raw);
    assert_eq!(
        actual, code,
        "case {case:?}: expected {code}, got {actual} in {parsed}"
    );
    let (stated, withheld) = if code == CONSTRAINT {
        ("message", "Message")
    } else {
        ("Message", "message")
    };
    assert_eq!(
        parsed.get(stated).and_then(Value::as_str),
        Some(message),
        "case {case:?}: expected the sentence under {stated} to be {message:?}, got {parsed}"
    );
    assert!(
        parsed.get(withheld).is_none(),
        "case {case:?}: expected the sentence under {stated} alone, got {parsed}"
    );
}

/// The name of every secret the tables below read.
const SECRET: &str = "paged-secret";

/// Every operation of this model that carries a continuation token, with the members it
/// needs beside one.
fn paginated_reads() -> Vec<(&'static str, Value)> {
    vec![
        (
            "BatchGetSecretValue",
            json!({"Filters": [{"Key": "name", "Values": [SECRET]}]}),
        ),
        ("ListSecrets", json!({})),
        ("ListSecretVersionIds", json!({"SecretId": SECRET})),
        ("ListResourcePolicies", json!({"SecretId": SECRET})),
    ]
}

/// The names the filtered batch read answers with, which the table below reads before and
/// after every refusal to show the refusals changed nothing.
async fn batch_read_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let answer = ok(
        router,
        "BatchGetSecretValue",
        json!({"Filters": [{"Key": "name", "Values": [SECRET]}]}),
        case,
    )
    .await;
    answer
        .get("SecretValues")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no SecretValues in {answer}"))
        .iter()
        .map(|entry| {
            entry
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no Name in {entry}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_token_no_read_can_resume_from_is_refused_as_an_invalid_cursor() {
    let router = emulator();
    create(&router, SECRET, "setup").await;
    let served = batch_read_names(&router, "before any refusal").await;
    assert_eq!(
        served,
        vec![SECRET.to_string()],
        "case \"before any refusal\": expected the filtered read to serve the secret"
    );

    // The lengths a fabricated token is sent at, relative to each published bound of
    // `NextTokenType`: below the minimum, at it, between the bounds, at the maximum, one
    // past it, and far past it.
    let lengths: Vec<usize> = vec![
        NEXT_TOKEN_MIN - 1,
        NEXT_TOKEN_MIN,
        NEXT_TOKEN_MAX / 2,
        NEXT_TOKEN_MAX,
        NEXT_TOKEN_MAX + 1,
        NEXT_TOKEN_MAX * 2,
    ];
    // The characters a fabricated token is built from: one outside this service's own
    // token encoding, one inside it (hexadecimal, which decodes to bytes that name
    // nothing), and a multi-byte character, so neither the length rule nor the refusal
    // depends on the alphabet.
    let units = ["Q", "f", "é"];
    for (operation, members) in paginated_reads() {
        for unit in units {
            for length in &lengths {
                let case = format!("{operation} with a {length}-character {unit:?} token");
                let sent = unit.repeat(*length);
                let mut body = members.clone();
                body.as_object_mut()
                    .expect("a request body is an object")
                    .insert("NextToken".to_string(), json!(sent.clone()));
                let (status, parsed) = call(&router, operation, &body).await;
                let (code, message) = expected_refusal(operation, &sent);
                refused_as(&case, status, &parsed, code, &message);
            }
        }
    }

    // Every refusal above refused the REQUEST, so the same filtered read still serves the
    // same secret unchanged.
    let served = batch_read_names(&router, "after every refusal").await;
    assert_eq!(
        served,
        vec![SECRET.to_string()],
        "case \"after every refusal\": expected the filtered read to serve the secret \
         unchanged"
    );
}

#[tokio::test]
async fn a_token_this_service_minted_still_resumes_its_page() {
    // The other half of the rule: holding a token to its declared length must not make a
    // token the service ISSUED unreadable. Both reads that page over a selection are walked
    // one entry at a time, so every page but the last hands back a token that has to resume.
    let router = emulator();
    let expected: Vec<String> = (0..3).map(|index| format!("paged-{index:02}")).collect();
    for name in &expected {
        create(&router, name, "setup").await;
    }
    for (operation, items) in [
        ("BatchGetSecretValue", "SecretValues"),
        ("ListSecrets", "SecretList"),
    ] {
        let case = format!("{operation} walked one entry at a time");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({
                "Filters": [{"Key": "name", "Values": ["paged-"]}],
                "MaxResults": 1,
            });
            if let Some(token) = &token {
                body.as_object_mut()
                    .expect("a request body is an object")
                    .insert("NextToken".to_string(), json!(token));
            }
            let page = ok(&router, operation, body, &case).await;
            let names: Vec<String> = page
                .get(items)
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: no {items} in {page}"))
                .iter()
                .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
                .map(str::to_string)
                .collect();
            seen.extend(names);
            assert!(
                seen.len() <= expected.len(),
                "case {case:?}: paging answered {} entries for {} secrets",
                seen.len(),
                expected.len()
            );
            token = page
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        // Sorted, because which order a read answers its selection in is that read's own
        // rule: what this table is about is that every entry appears exactly once.
        seen.sort();
        assert_eq!(
            seen, expected,
            "case {case:?}: expected paging to walk the selection exactly once, got {seen:?}"
        );
    }
}
