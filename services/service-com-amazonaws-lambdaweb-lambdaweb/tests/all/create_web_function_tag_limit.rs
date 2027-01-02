// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the number of tags a `CreateWebFunction` may apply: the
//! service's resource tag limit, which sits BELOW the map bound the model states.
//!
//! Every assertion goes over the wire through the same [`Emulator`] harness the
//! `web_function_lifecycle` suite uses: a request is built, dispatched through the
//! production router, and only the HTTP status, the `x-amzn-errortype` header and
//! the JSON body are inspected. A create that is refused is then probed through the
//! READERS, so a function written before the refusal — or a name left taken by it —
//! cannot pass.
//!
//! The tests are tables: the rows differ along the one axis the rule generalises
//! over, how many tags the request carries — none, one, the row below the limit, the
//! limit itself, the row past it, well past it, and the modelled map maximum the
//! limit sits below. The recorded 51-tag case is only one row.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::absent_function_message::absent_function_message;
use super::web_function_lifecycle::{
    build_config, expected_arn, percent_encoded, role_arn, Emulator, Reply,
};

/// The region every request is signed for: the Region the function, and therefore
/// its ARN, would be created in.
const REGION: &str = "us-east-1";

/// The most tags one web function may hold — the resource tag limit this service
/// enforces. Written out here rather than taken from the crate's constant, so the
/// test pins the limit.
const MAX_TAGS_PER_FUNCTION: usize = 50;

/// The widest map the MODEL admits: `Tags` is `@length(min: 0, max: 200)` (source:
/// `smithy_query(query="shape", shape="Tags")`). A request carrying this many tags
/// satisfies every modelled constraint and is still past the service's limit, which
/// is what makes the limit the handler's to apply.
const MODELLED_TAGS_MAX: usize = 200;

/// The whole sentence a create past the limit is refused with: ONE fixed text with
/// no part taken from the request — neither the count it carried nor the limit
/// itself. Written out here rather than taken from the handler's helper, so the test
/// pins the wording.
const TAG_LIMIT_MESSAGE: &str = "The number of tags exceeds the resource tag limit.";

/// `count` distinct tags, every key and value inside the modelled `TagKey` and value
/// shapes, so the COUNT is the only thing a row varies.
fn tags(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|index| (format!("key-{index:03}"), format!("value-{index:03}")))
        .collect()
}

/// A tag map as a request body carries it (`tags` is `jsonName: "Tags"` on the tag
/// operations and `tags` on the create).
fn tag_object(tags: &BTreeMap<String, String>) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in tags {
        map.insert(key.clone(), json!(value));
    }
    Value::Object(map)
}

/// `PUT /web-functions` with a valid initial revision, the supplied tags and,
/// optionally, an initial endpoint.
async fn create(
    emulator: &Emulator,
    name: &str,
    tags: &BTreeMap<String, String>,
    endpoint: Option<Value>,
) -> Reply {
    let mut body = json!({
        "functionName": name,
        "revisionConfig": {
            "buildConfig": build_config("python3.13", "demo-bucket", "app.zip", None),
            "serviceConfig": { "executionRoleArn": role_arn(name) },
        },
        "tags": tag_object(tags),
    });
    if let Some(endpoint) = endpoint {
        body["endpointConfig"] = endpoint;
    }
    emulator.send("PUT", "/web-functions", REGION, Some(body)).await
}

/// `GET /web-functions/{functionName}`.
async fn get_function(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/web-functions/{}", percent_encoded(name)),
            REGION,
            None,
        )
        .await
}

/// `GET /tags/{resource}` — the reader that reports a function's stored tag map.
async fn list_tags(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/tags/{}", percent_encoded(&expected_arn(REGION, name))),
            REGION,
            None,
        )
        .await
}

/// The tag map an answer reported under `field`, as an ordered map so two answers
/// compare regardless of the order the protocol rendered them in. An absent member
/// is the EMPTY map: the create omits `tags` for a function carrying none, while
/// `ListTags` names its map `Tags`.
fn reported_tags(case: &str, reply: &Reply, field: &str) -> BTreeMap<String, String> {
    let Some(value) = reply.field(field) else {
        return BTreeMap::new();
    };
    value
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {field} map, got {:?}", reply.body))
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                value.as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The `message` an answer carries.
fn message(reply: &Reply) -> String {
    reply.string("message").unwrap_or_default()
}

/// An initial endpoint a create may carry: the simplest configuration the service
/// accepts, a `HomeRegion` endpoint serving the initial revision.
fn an_endpoint() -> Value {
    json!({
        "endpointName": "prod",
        "endpointType": "HomeRegion",
        "authType": "IamAuth",
    })
}

#[tokio::test]
async fn create_web_function_refuses_a_tag_map_past_the_resource_tag_limit() {
    // RULE: a web function holds at most the service's resource tag limit, which is
    // lower than the map bound the model states, so a create carrying more tags than
    // that limit is refused with the modelled ValidationException (HTTP 400) and
    // stores nothing, while a create at or below it is applied in full.
    let emulator = Emulator::new();

    // (case, how many tags the create carries, whether the service applies it)
    let rows: &[(&str, usize, bool)] = &[
        ("no tags at all", 0, true),
        ("a single tag", 1, true),
        ("one tag below the limit", MAX_TAGS_PER_FUNCTION - 1, true),
        ("exactly the limit", MAX_TAGS_PER_FUNCTION, true),
        ("one tag past the limit", MAX_TAGS_PER_FUNCTION + 1, false),
        ("well past the limit", MAX_TAGS_PER_FUNCTION + 14, false),
        (
            "the modelled map maximum, which every modelled constraint admits",
            MODELLED_TAGS_MAX,
            false,
        ),
    ];

    for (case, count, applied) in rows {
        let name = format!("tag-limit-{count:03}");
        let carried = tags(*count);
        let reply = create(&emulator, &name, &carried, None).await;

        if *applied {
            assert_eq!(
                reply.status, 202,
                "case {case:?} ({count} tags): expected 202, got {} with {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reported_tags(case, &reply, "tags"),
                carried,
                "case {case:?} ({count} tags): the create reports the tags it applied"
            );
            // The round trip: the stored map is what the function's own reader
            // reports, not the create's echo.
            let listed = list_tags(&emulator, &name).await;
            assert_eq!(
                listed.status, 200,
                "case {case:?} ({count} tags): ListTags expected 200, got {} with {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                reported_tags(case, &listed, "Tags"),
                carried,
                "case {case:?} ({count} tags): ListTags reports the stored map"
            );
            continue;
        }

        assert_eq!(
            reply.status, 400,
            "case {case:?} ({count} tags): expected HTTP 400, got {} with {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error(),
            "ValidationException",
            "case {case:?} ({count} tags): expected ValidationException, got {:?}",
            reply.body
        );
        assert_eq!(
            message(&reply),
            TAG_LIMIT_MESSAGE,
            "case {case:?} ({count} tags): expected {TAG_LIMIT_MESSAGE:?}, got {:?}",
            reply.body
        );

        // Nothing was written: the function's reader reports it absent, in the
        // sentence this service states for a function it does not hold.
        let fetched = get_function(&emulator, &name).await;
        assert_eq!(
            fetched.status, 404,
            "case {case:?} ({count} tags): GetWebFunction expected 404, got {} with {:?}",
            fetched.status, fetched.body
        );
        assert_eq!(
            fetched.error(),
            "ResourceNotFoundException",
            "case {case:?} ({count} tags): expected ResourceNotFoundException, got {:?}",
            fetched.body
        );
        assert_eq!(
            message(&fetched),
            absent_function_message(REGION, &name),
            "case {case:?} ({count} tags): expected the absent-function sentence, got {:?}",
            fetched.body
        );
        let listed = list_tags(&emulator, &name).await;
        assert_eq!(
            listed.status, 404,
            "case {case:?} ({count} tags): ListTags expected 404, got {} with {:?}",
            listed.status, listed.body
        );
    }
}

#[tokio::test]
async fn a_create_refused_for_its_tag_count_leaves_no_function_endpoint_or_name() {
    // RULE: the tag count is judged before anything is stored, so a refused create
    // leaves no function, no revision and no endpoint — and does not take the name:
    // the same create inside the limit is then applied in full.
    let emulator = Emulator::new();
    let name = "over-tagged";

    let refused = create(
        &emulator,
        name,
        &tags(MAX_TAGS_PER_FUNCTION + 1),
        Some(an_endpoint()),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case a create carrying an endpoint too: expected HTTP 400, got {} with {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        message(&refused),
        TAG_LIMIT_MESSAGE,
        "case a create carrying an endpoint too: expected {TAG_LIMIT_MESSAGE:?}, got {:?}",
        refused.body
    );

    // The endpoint the refused create asked for is not there either: the reader
    // resolves the FUNCTION first and reports it absent.
    let endpoint = emulator
        .send(
            "GET",
            &format!("/web-functions/{}/endpoints/prod", percent_encoded(name)),
            REGION,
            None,
        )
        .await;
    assert_eq!(
        endpoint.status, 404,
        "case the endpoint of the refused create: expected 404, got {} with {:?}",
        endpoint.status, endpoint.body
    );
    assert_eq!(
        message(&endpoint),
        absent_function_message(REGION, name),
        "case the endpoint of the refused create: expected the absent-function sentence, got {:?}",
        endpoint.body
    );

    // And the store holds nothing at all, so the listing is empty.
    let listed = emulator.send("POST", "/web-functions", REGION, Some(json!({}))).await;
    assert_eq!(
        listed.status, 200,
        "case the listing after the refusal: expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.field("functions").and_then(Value::as_array),
        Some(&vec![]),
        "case the listing after the refusal: expected no function, got {:?}",
        listed.body
    );

    // The name is free: the same create, inside the limit, is applied in full.
    let inside = tags(MAX_TAGS_PER_FUNCTION);
    let accepted = create(&emulator, name, &inside, Some(an_endpoint())).await;
    assert_eq!(
        accepted.status, 202,
        "case the same name inside the limit: expected 202, got {} with {:?}",
        accepted.status, accepted.body
    );
    assert_eq!(
        reported_tags(
            "the same name inside the limit",
            &list_tags(&emulator, name).await,
            "Tags",
        ),
        inside,
        "case the same name inside the limit: ListTags reports the stored map"
    );
    let fetched = get_function(&emulator, name).await;
    assert_eq!(
        fetched.status, 200,
        "case the same name inside the limit: GetWebFunction expected 200, got {} with {:?}",
        fetched.status, fetched.body
    );
    assert_eq!(
        fetched.string("functionArn"),
        Some(expected_arn(REGION, name)),
        "case the same name inside the limit: expected the function's ARN, got {:?}",
        fetched.body
    );
}
