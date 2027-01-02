// SPDX-License-Identifier: CC0-1.0

//! The error code the `/tags/{arn}` surface names a resource it cannot resolve with, driven
//! over HTTP against one running emulator.
//!
//! The rules under test:
//!
//! * a request on that surface naming an ARN this endpoint did not mint for a network of this
//!   account is refused HTTP 404 with this API's fixed resource sentence — and the error code
//!   it names is the TAG TIER's own not-found code, which is no error shape of this service's
//!   Smithy model at all (the model declares `ResourceNotFoundError`, `@httpError(404)`, for
//!   that status: `smithy_query(query="operation",operation="ListTagsForResource")`), so a
//!   client generated from the model resolves no modelled exception from it;
//! * it is the REFUSAL that carries that code, not one operation's answers, so all three
//!   operations of the surface — the tag read, the tag write and the untag — state it
//!   identically, in both places a JSON failure names its shape: the `x-amzn-errortype` header
//!   a restJson1 client resolves the shape from, and the body's own discriminator;
//! * every OTHER answer of those operations keeps what the framework rendered: a success names
//!   no shape, and a body this API turns down ahead of its own errors keeps the code that layer
//!   states;
//! * and the restatement reaches that one refusal alone — a read of a network that has been
//!   deleted still names the shape this API's network reads state it in.
//!
//! Every case goes through the real router — route resolution, restJson1 deserialization,
//! modelled-constraint validation, the handler and response serialization — so what it asserts
//! is the wire behaviour a client sees.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{
    NETWORK_GONE_MESSAGE, TAG_RESOURCE_GONE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The status the tag surface refuses an ARN it cannot resolve with, which is the one the
/// model declares for `ResourceNotFoundError` (`@httpError(404)`).
const NOT_FOUND_STATUS: u16 = 404;

/// The status the model declares for `ForbiddenError` (`@httpError(403)`), which is what a read
/// of a DELETED NETWORK is refused with — the control showing the restatement reaches the tag
/// surface alone.
const FORBIDDEN_STATUS: u16 = 403;

/// The error code the tag surface's not-found refusal names, transcribed from the recorded
/// wire and stated here independently of the service's own constant.
const TAG_NOT_FOUND_CODE: &str = "NotFoundException";

/// The error shape this service's model declares for that status, which is the name the
/// framework's renderer would otherwise have written — and which this refusal must NOT carry.
const MODELLED_NOT_FOUND_SHAPE: &str = "ResourceNotFoundError";

/// The error shape a read of a deleted NETWORK names, from the same model.
const FORBIDDEN_SHAPE: &str = "ForbiddenError";

/// The body members a JSON failure can name its error shape in, in the order a client consults
/// them: `__type` is what this emulator's restJson1 renderer writes, and `code` / `Code` are the
/// other spellings the same parsers accept.
const DISCRIMINATOR_MEMBERS: [&str; 3] = ["__type", "code", "Code"];

/// One answer as a client sees it: the status, the `x-amzn-errortype` header restJson1 resolves
/// an error shape from, and the parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The `message` member of the body, or `""` when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The error shape the body names, or `""` when it names none.
    fn body_shape(&self) -> String {
        DISCRIMINATOR_MEMBERS
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
            .to_string()
    }
}

/// A fresh emulator holding only this service, over its own engine, so one test's networks are
/// invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; the refusal's wire form is.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service, and the region the
        // network's ARN is built in.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// `value` percent-encoded for one path segment or one query value: every byte outside the
/// unreserved set is escaped, which is what a client does for an `@httpLabel` that is not
/// greedy (the ARN's own `/` must not read as a path separator).
fn escaped(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The `/tags/{arn}` path for `arn`.
fn tags_path(arn: &str) -> String {
    format!("/tags/{}", escaped(arn))
}

/// One created network: its id and the ARN it reports for itself.
struct Created {
    network_id: String,
    network_arn: String,
}

/// Create a network named `name` and answer its id and the ARN it reports.
async fn create_network(router: &MultiServiceRouter, name: &str) -> Created {
    let answer = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "CreateNetwork {name:?}: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    let network_id = answer.body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {}", answer.body))
        .to_string();
    let read = call(router, "GET", &format!("/networks/{network_id}"), None).await;
    assert_eq!(
        read.status, 200,
        "GetNetwork after creating {name:?}: expected 200, got {} with {}",
        read.status, read.body
    );
    let network_arn = read.body["networkArn"]
        .as_str()
        .unwrap_or_else(|| panic!("GetNetwork {name:?}: no networkArn in {}", read.body))
        .to_string();
    Created {
        network_id,
        network_arn,
    }
}

/// Delete one network and wait the deletion out the way a client does: by asking for the
/// network until the read is refused.
///
/// The deadline only bounds the loop and is not what the test measures; the assertion after it
/// is the check.
async fn delete_network(router: &MultiServiceRouter, network_id: &str) {
    let answer = call(router, "DELETE", &format!("/networks/{network_id}"), None).await;
    assert!(
        (200..300).contains(&answer.status),
        "DeleteNetwork: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let mut answer = call(router, "GET", &format!("/networks/{network_id}"), None).await;
    while answer.status < 400 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
        answer = call(router, "GET", &format!("/networks/{network_id}"), None).await;
    }
    assert_eq!(
        answer.status, FORBIDDEN_STATUS,
        "DeleteNetwork: expected the network read to end up refused {FORBIDDEN_STATUS}, got {} \
         with {}",
        answer.status, answer.body
    );
}

/// The three requests of the tag surface for `arn`: the operation's name, its method, the query
/// it takes and the body it carries.
fn surface_requests(arn: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        ("ListTagsForResource", "GET", tags_path(arn), None),
        (
            "TagResource",
            "POST",
            tags_path(arn),
            Some(json!({ "tags": { "env": "prod" } })),
        ),
        (
            "UntagResource",
            "DELETE",
            format!("{}?tagKeys=env", tags_path(arn)),
            None,
        ),
    ]
}

/// RULE: the refusal the tag surface states for an ARN naming no network of this account names
/// the tag tier's own not-found code, in the header and in the body alike, at the not-found
/// status and with the surface's fixed sentence.
///
/// The rows span how an ARN can fail to name a network here while still being a
/// `NetworkResourceArn`: an id no create minted, the ARN of a network that was deleted, another
/// region, another account and another partition. Every row is asked of all three operations of
/// the surface, so no one of them can word or type the refusal differently.
#[tokio::test]
async fn the_tag_surface_refuses_an_unresolvable_arn_with_the_tag_tiers_not_found_code() {
    let router = emulator();
    let live = create_network(&router, "live-code-net").await;
    let doomed = create_network(&router, "gone-code-net").await;
    delete_network(&router, &doomed.network_id).await;

    // Each row is the live network's own ARN with exactly one segment changed, so what a row
    // varies is that segment and nothing else.
    let segments: Vec<&str> = live.network_arn.split(':').collect();
    assert_eq!(
        segments.len(),
        6,
        "a network ARN has six colon-separated segments, got {:?}",
        live.network_arn
    );
    let rearranged = |partition: &str, region: &str, account: &str, resource: &str| {
        format!(
            "arn:{partition}:{}:{region}:{account}:{resource}",
            segments[2]
        )
    };
    let rows: Vec<(&str, String)> = vec![
        (
            "an id no create minted",
            rearranged(segments[1], segments[3], segments[4], "network/99999999"),
        ),
        ("a network that was deleted", doomed.network_arn.clone()),
        (
            "another region",
            rearranged(segments[1], "eu-west-2", segments[4], segments[5]),
        ),
        (
            "another account",
            rearranged(segments[1], segments[3], "111122223333", segments[5]),
        ),
        (
            "another partition",
            rearranged("aws-us-gov", segments[3], segments[4], segments[5]),
        ),
    ];

    for (row, arn) in rows {
        for (operation, method, uri, body) in surface_requests(&arn) {
            let case = format!("{row:?} via {operation}");
            let answer = call(&router, method, &uri, body).await;
            assert_eq!(
                answer.status, NOT_FOUND_STATUS,
                "case {case}: expected status {NOT_FOUND_STATUS}, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.message(),
                TAG_RESOURCE_GONE_MESSAGE,
                "case {case}: expected the fixed sentence {TAG_RESOURCE_GONE_MESSAGE:?}, got {}",
                answer.body
            );
            assert_eq!(
                answer.error_type, TAG_NOT_FOUND_CODE,
                "case {case}: expected x-amzn-errortype {TAG_NOT_FOUND_CODE:?}, got {:?}",
                answer.error_type
            );
            assert_eq!(
                answer.body_shape(),
                TAG_NOT_FOUND_CODE,
                "case {case}: expected the body to name {TAG_NOT_FOUND_CODE:?}, got {}",
                answer.body
            );
            assert_ne!(
                answer.error_type, MODELLED_NOT_FOUND_SHAPE,
                "case {case}: the refusal must not name the modelled shape, got {:?}",
                answer.error_type
            );
            let rendered = answer.body.to_string();
            assert!(
                !rendered.contains(&arn),
                "case {case}: the refusal must not disclose the ARN it was asked about, got {}",
                answer.body
            );
        }
    }
}

/// RULE: the restatement reaches that ONE refusal and nothing else — a success of the same
/// surface names no shape at all, a body this API turns down ahead of its own errors keeps that
/// layer's code, and a network read of a deleted network keeps the shape this API's network
/// reads state it in.
#[tokio::test]
async fn every_other_answer_keeps_what_its_renderer_named() {
    let router = emulator();
    let live = create_network(&router, "other-code-net").await;
    let doomed = create_network(&router, "other-gone-net").await;
    delete_network(&router, &doomed.network_id).await;

    // A success of the surface: a tag write, then the read that reports what it wrote. Neither
    // names an error shape in either place.
    for (case, method, uri, body) in [
        (
            "a tag write of a live network",
            "POST",
            tags_path(&live.network_arn),
            Some(json!({ "tags": { "env": "prod" } })),
        ),
        (
            "a tag read of a live network",
            "GET",
            tags_path(&live.network_arn),
            None,
        ),
    ] {
        let answer = call(&router, method, &uri, body).await;
        assert!(
            (200..300).contains(&answer.status),
            "case {case:?}: expected a success, got {} with {}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.error_type, "",
            "case {case:?}: a success names no error shape, got {:?}",
            answer.error_type
        );
        assert_eq!(
            answer.body_shape(),
            "",
            "case {case:?}: a success names no error shape in the body either, got {}",
            answer.body
        );
    }

    // A tag write whose BODY the model does not accept — a tag value longer than the 256
    // characters `TagValue` allows (`smithy_query(query="shape",shape="NetworkTags")`) — is
    // turned down by the layer in front of this service's own errors, which states its own code.
    let over_long_value = "v".repeat(257);
    let answer = call(
        &router,
        "POST",
        &tags_path(&live.network_arn),
        Some(json!({ "tags": { "env": over_long_value } })),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "case \"a body the model does not accept\": expected 400, got {} with {}",
        answer.status, answer.body
    );
    assert_ne!(
        answer.error_type, TAG_NOT_FOUND_CODE,
        "case \"a body the model does not accept\": expected a code of its own, got {:?}",
        answer.error_type
    );

    // The network read's own refusal of a network that is gone keeps the modelled shape, in
    // both places, so the tag surface's restatement cannot have reached it.
    let answer = call(
        &router,
        "GET",
        &format!("/networks/{}", doomed.network_id),
        None,
    )
    .await;
    assert_eq!(
        answer.status, FORBIDDEN_STATUS,
        "case \"a read of a deleted network\": expected {FORBIDDEN_STATUS}, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.message(),
        NETWORK_GONE_MESSAGE,
        "case \"a read of a deleted network\": expected the gone-network sentence, got {}",
        answer.body
    );
    assert_eq!(
        answer.error_type, FORBIDDEN_SHAPE,
        "case \"a read of a deleted network\": expected x-amzn-errortype {FORBIDDEN_SHAPE:?}, got \
         {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.body_shape(),
        FORBIDDEN_SHAPE,
        "case \"a read of a deleted network\": expected the body to name {FORBIDDEN_SHAPE:?}, got \
         {}",
        answer.body
    );
}
