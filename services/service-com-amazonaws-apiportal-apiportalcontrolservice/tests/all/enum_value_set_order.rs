// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal of this control plane LISTS an enumerated type's admissible values in,
//! over HTTP through the same router the emulator serves with.
//!
//! RULE: a refusal of a value outside an enumerated type names the set that type admits in the
//! order the front door's own table of those values is walked — ascending bucket, the bucket
//! being the low bits of each value's own string hash — and NOT in the order the model declares
//! the type's members in. The order belongs to the TYPE, so every member targeting one type is
//! listed alike whatever operation carries it, wherever the member is bound and however deep it
//! sits.
//!
//! Only the ORDER inside `Member must satisfy enum value set: [ … ]` is this suite's subject:
//! the status, the error code, the counted envelope, the member path, the quoted value and the
//! nesting a collection's element set earns are asserted here exactly as the suites beside this
//! one assert them, so a change to the listing that also moved one of those fails here.
//!
//! The rows span the class the rule generalises over rather than the one recorded request: six
//! enumerated types, of one, two, three and six values; types the walk leaves where the model
//! puts them beside types it moves, and a type whose listing is the declaration order reversed
//! beside one whose is not, so the listing cannot be read as "the declared order, reversed";
//! and every binding this model gives such a member — a body member, a member nested in a
//! structure, the element of a list, the enum member of a structure inside a list, and a query
//! parameter.

use serde_json::{json, Value};

use crate::product_harness::Emulator;

/// The error code this service's model declares for an invalid request
/// (`smithy_query(query="shape", shape="BadRequestException")`, `@httpError 400`).
const BAD_REQUEST: &str = "BadRequestException";

/// The opening AWS puts on a refusal carrying one broken constraint — fixed text.
const ONE_ERROR: &str = "1 validation error detected: ";

/// `DiscoverySource` as a clause lists it.
///
/// The VALUES are the model's own, which declares them `API_GATEWAY`, `ELB`, `CLOUDFRONT`
/// (`smithy_query(query="shape", shape="DiscoverySource")`); the ORDER is the one the table of
/// the admissible values is walked in, spelled out here rather than computed so this pins the
/// listing a caller reads.
const LISTED_DISCOVERY_SOURCES: &str = "CLOUDFRONT, ELB, API_GATEWAY";

/// `ApiSelectionMode` as a clause lists it — the model declares `CUSTOM`, `RULE_BASED`
/// (`smithy_query(query="shape", shape="ApiSelectionMode")`).
const LISTED_API_SELECTION_MODES: &str = "RULE_BASED, CUSTOM";

/// `ResourceOwner` as a clause lists it, which for this type is the order the model declares
/// `ALL`, `SELF`, `OTHER_ACCOUNTS` in
/// (`smithy_query(query="shape", shape="ResourceOwner")`): the listing is the values' own
/// buckets and not a re-ordering applied to every type.
const LISTED_RESOURCE_OWNERS: &str = "ALL, SELF, OTHER_ACCOUNTS";

/// `RuleFilterKey` as a clause lists it — the model declares `ACCOUNT`, `HOST`, `METHOD`,
/// `PATH`, `PORT`, `RESOURCE_ARN` (`smithy_query(query="shape", shape="RuleFilterKey")`), of
/// which `METHOD` and `PORT` share a bucket and are read from the head each was pushed onto,
/// so the later-declared `PORT` is listed first.
const LISTED_RULE_FILTER_KEYS: &str = "PORT, METHOD, PATH, HOST, RESOURCE_ARN, ACCOUNT";

/// `DesiredPublishStatus` as a clause lists it — the model declares `DISABLED`, `PUBLISHED`
/// (`smithy_query(query="shape", shape="DesiredPublishStatus")`).
const LISTED_DESIRED_PUBLISH_STATUSES: &str = "PUBLISHED, DISABLED";

/// `DiscoveryFeature` as a clause lists it: the one value the model declares
/// (`smithy_query(query="shape", shape="DiscoveryFeature")`), a set no order can move.
const LISTED_DISCOVERY_FEATURES: &str = "AI_DISCOVERY";

/// The clause a value outside an enumerated type earns when the member is of that type
/// itself: the requirement quoted straight behind the constraint marker.
fn scalar_clause(value: &str, member: &str, listed: &str) -> String {
    format!(
        "{ONE_ERROR}Value '{value}' at '{member}' failed to satisfy constraint: Member must \
         satisfy enum value set: [{listed}]"
    )
}

/// The clause a collection whose ELEMENTS are of an enumerated type earns: stated at the
/// collection member, quoting the collection, with the element's requirement nested.
fn element_clause(collection: &str, member: &str, listed: &str) -> String {
    format!(
        "{ONE_ERROR}Value '{collection}' at '{member}' failed to satisfy constraint: Member must \
         satisfy constraint: [Member must satisfy enum value set: [{listed}]]"
    )
}

/// Assert `answer` is this service's modelled refusal carrying exactly `message`.
fn assert_refusal(case: &str, answer: &crate::product_harness::Answer, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: a value outside an enumerated type must answer 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        answer.message()
    );
}

/// Every enumerated type of this model is listed in the order the table of its admissible
/// values is walked, whichever operation, binding and depth carries the member.
#[tokio::test]
async fn a_refused_value_lists_its_type_in_the_order_the_table_is_walked() {
    let emulator = Emulator::new();

    // (case, method, uri, body, the whole message the refusal carries)
    let rows: Vec<(&str, &str, String, Value, String)> = vec![
        (
            "an unknown source, the element of a list bound to the body",
            "PUT",
            "/discovery-configuration".to_string(),
            json!({"discoverySources": ["NOT_A_SOURCE"]}),
            element_clause(
                "[NOT_A_SOURCE]",
                "discoverySources",
                LISTED_DISCOVERY_SOURCES,
            ),
        ),
        (
            "two unknown sources, which is still one validation error",
            "PUT",
            "/discovery-configuration".to_string(),
            json!({"discoverySources": ["NOT_A_SOURCE", "WAF"]}),
            element_clause(
                "[NOT_A_SOURCE, WAF]",
                "discoverySources",
                LISTED_DISCOVERY_SOURCES,
            ),
        ),
        (
            "the same type bound to a query parameter as a scalar",
            "GET",
            "/discovery/statuses?discoverySource=NOT_A_SOURCE".to_string(),
            Value::Null,
            scalar_clause(
                "NOT_A_SOURCE",
                "discoverySource",
                LISTED_DISCOVERY_SOURCES,
            ),
        ),
        (
            "an unknown discovery feature, a one-value set",
            "PUT",
            "/discovery-configuration".to_string(),
            json!({"discoverySources": ["API_GATEWAY"], "features": ["NOPE"]}),
            element_clause("[NOPE]", "features", LISTED_DISCOVERY_FEATURES),
        ),
        (
            "an unknown selection mode, nested in a structure member",
            "POST",
            "/products".to_string(),
            json!({
                "displayName": "Listed value sets",
                "apiSelectionConfiguration": {"apiSelectionMode": "EVERYTHING"},
            }),
            scalar_clause(
                "EVERYTHING",
                "apiSelectionConfiguration.apiSelectionMode",
                LISTED_API_SELECTION_MODES,
            ),
        ),
        (
            "an unknown rule-filter key, a structure's enum member inside a list",
            "POST",
            "/products".to_string(),
            json!({
                "displayName": "Listed value sets",
                "apiSelectionConfiguration": {
                    "apiSelectionMode": "RULE_BASED",
                    "ruleFilters": [{"key": "REGION", "values": ["api.example.com"]}],
                },
            }),
            scalar_clause(
                "REGION",
                "apiSelectionConfiguration.ruleFilters.1.member.key",
                LISTED_RULE_FILTER_KEYS,
            ),
        ),
        (
            "an unknown publish status, a required body member",
            "POST",
            "/portals/aaaaaaaaaa/publish".to_string(),
            json!({"status": "HIDDEN"}),
            scalar_clause("HIDDEN", "status", LISTED_DESIRED_PUBLISH_STATUSES),
        ),
        (
            "an unknown resource owner, bound to a query parameter",
            "GET",
            "/products?resourceOwner=SOMEONE_ELSE".to_string(),
            Value::Null,
            scalar_clause("SOMEONE_ELSE", "resourceOwner", LISTED_RESOURCE_OWNERS),
        ),
    ];

    for (case, method, uri, body, message) in &rows {
        let answer = emulator.call(method, uri, body).await;
        assert_refusal(case, &answer, message);
    }
}

/// The other side of the same rule: a value INSIDE the enumerated type earns no such clause,
/// so what the rows above assert is the model's own membership check and not the shape of the
/// request — and the refused put left no configuration behind.
#[tokio::test]
async fn a_value_inside_the_type_earns_no_clause_and_a_refused_put_stores_nothing() {
    let emulator = Emulator::new();

    // Every value `DiscoverySource` admits, one put each, each of which must be served.
    for source in ["API_GATEWAY", "ELB", "CLOUDFRONT"] {
        let answer = emulator
            .call(
                "PUT",
                "/discovery-configuration",
                &json!({"discoverySources": [source]}),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {source:?}: a value the type admits must be served, got {} with {:?}",
            answer.status, answer.body
        );
    }

    // A refusal is stated ahead of the handler, so the configuration the admitted puts left is
    // the one a read still reports.
    let refused = emulator
        .call(
            "PUT",
            "/discovery-configuration",
            &json!({"discoverySources": ["NOT_A_SOURCE"]}),
        )
        .await;
    assert_refusal(
        "a put refused after the admitted ones",
        &refused,
        &element_clause(
            "[NOT_A_SOURCE]",
            "discoverySources",
            LISTED_DISCOVERY_SOURCES,
        ),
    );

    let read = emulator
        .call("GET", "/discovery-configuration", &Value::Null)
        .await;
    assert_eq!(
        read.status, 200,
        "expected the configuration the last admitted put left, got {} with {:?}",
        read.status, read.body
    );
    let sources: Vec<&str> = read.body["discoveryConfiguration"]["discoverySources"]
        .as_array()
        .map(|values| values.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        sources,
        ["CLOUDFRONT"],
        "expected the refused put to have stored nothing, got {sources:?}"
    );
}
