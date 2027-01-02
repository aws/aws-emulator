// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `SearchVectors` `SearchConditionExpression` may SAY about a
//! vector index's search schema.
//!
//! The rules pinned here:
//!
//! 1. an `INLINE_FILTER` search-schema element is "an attribute projected into the vector
//!    index for filtering at the storage layer during search"
//!    (`SearchSchemaElement$SearchSchemaElementType`), and the condition filters on it with
//!    the comparisons this member accepts — `=`, `<>` and `IN (…)` against any value, and
//!    the functions over what the index holds — all of them combined with `AND`, `OR`, `NOT`
//!    and parentheses. So a well-formed condition is SERVED and selects the items that
//!    satisfy it, and what is refused is an expression that is itself invalid — a `BETWEEN`
//!    whose bounds are the wrong way round, an `IN` list longer than the hundred values the
//!    operator takes — or an ORDERING of an element: `<`, `<=`, `>`, `>=` and `BETWEEN … AND
//!    …` are refused whatever the element, over the operand type the operator does not take
//!    where the element is of a type the index holds as no quantity, and as the comparator
//!    this member does not accept where it is;
//! 2. a `HASH` search-schema element "partitions the vector index for independent scaling.
//!    When specified, you must provide this attribute's value in the
//!    SearchConditionExpression" (the same member), so the condition has to name it in
//!    exactly ONE equality every result satisfies: naming it under an `OR` or a `NOT`, or
//!    with a comparator that admits more than one value, and naming it in two conditions,
//!    are each refused, and the partition the one equality fixes is the only one searched;
//! 3. a vector index's `SearchSchema` is a list the model bounds below only
//!    (`@length min 1`), and the service admits
//!    [`MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS`] inline filters in it: that many are
//!    accepted — the table settles `ACTIVE`, `DescribeTable` echoes the elements in the
//!    order they were declared, and the last of them filters a search — and one more is
//!    refused over the member's own element count.
//!
//! Every test drives the operations over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same
//! `MultiServiceRouter` the emulator's front doors use, and each rule is asserted over a
//! SET of inputs — the comparator, the value type, the boolean combination, whether the
//! item carries the filtered attribute at all, and the count of declared elements at its
//! bound and one past it.

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS;

use crate::emulator::{call, error_code, message, ok, table_when, REGION};

/// The index every search below reads, named once so a refusal and a result speak about
/// the same index.
const INDEX: &str = "filter-idx";

/// The one sentence every comparator this member does not accept earns — fixed text, naming
/// neither the attribute the condition read nor the comparator it read it with.
const INVALID_COMPARATOR: &str =
    "Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression";

/// One search-schema element.
fn element(attribute: &str, role: &str) -> Value {
    json!({"AttributeName": attribute, "SearchSchemaElementType": role})
}

/// Create one on-demand table carrying a single vector index over `emb` with the search
/// schema given, and wait until both the table and that index report `ACTIVE` — the waiter
/// loop a client runs before searching, since "the index must be in the ACTIVE state"
/// (`SearchVectors$IndexName`).
async fn table_with_schema(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    definitions: Value,
    search_schema: Value,
) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": definitions,
            "VectorIndexes": [{
                "IndexName": INDEX,
                "VectorAttribute": {"AttributeName": "emb"},
                "Dimensions": 2,
                "DistanceFunction": "EUCLIDEAN",
                "Projection": {"ProjectionType": "ALL"},
                "SearchSchema": search_schema,
            }],
        }),
    )
    .await;
    searchable(router, name).await;
}

/// Poll `DescribeTable` until the table is `ACTIVE` and its vector index is too, answering
/// the description it reported then. Bounded by the shared deadline rather than by a sleep.
async fn searchable(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> Value {
    table_when(router, name, REGION, name, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && table["VectorIndexes"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|index| {
                    index["IndexName"] == json!(INDEX) && index["IndexStatus"] == json!("ACTIVE")
                })
    })
    .await
}

/// One `SearchVectors` body over the index, with the condition and the values given.
fn search(table: &str, condition: &str, values: Value) -> Value {
    json!({
        "TableName": table,
        "IndexName": INDEX,
        "SearchVector": [{"N": "0"}, {"N": "0"}],
        "TopK": 20,
        "SearchConditionExpression": condition,
        "ExpressionAttributeValues": values,
    })
}

/// The `pk` of every item a search answered, sorted — the ORDER is the distance function's
/// to decide and is pinned by `vector_search`; what a filter decides is the SET.
fn selected(response: &Value) -> Vec<String> {
    let mut keys: Vec<String> = response["SearchResults"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|result| {
            result["Item"]["pk"]["S"]
                .as_str()
                .unwrap_or("<no pk>")
                .to_string()
        })
        .collect();
    keys.sort();
    keys
}

/// The table the filtering tests read: a partitioning `tenant`, a numeric inline filter
/// `tier` and a string inline filter `coat`.
async fn filtered_table(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    table_with_schema(
        router,
        name,
        json!([
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "tenant", "AttributeType": "S"},
            {"AttributeName": "tier", "AttributeType": "N"},
            {"AttributeName": "coat", "AttributeType": "S"},
        ]),
        json!([
            element("tenant", "HASH"),
            element("tier", "INLINE_FILTER"),
            element("coat", "INLINE_FILTER"),
        ]),
    )
    .await;
    // `k4` carries no `coat` at all — an inline filter is optional, so the index still
    // holds it — and `s1` sits in the other partition, which the one equality on `tenant`
    // keeps out of every result below.
    for (key, tenant, tier, coat) in [
        ("k1", "north", 10, Some("red")),
        ("k2", "north", 20, Some("blue")),
        ("k3", "north", 30, Some("green")),
        ("k4", "north", 40, None),
        ("s1", "south", 20, Some("red")),
    ] {
        let mut item = json!({
            "pk": {"S": key},
            "tenant": {"S": tenant},
            "tier": {"N": tier.to_string()},
            "emb": {"L": [{"N": "1"}, {"N": "0"}]},
        });
        if let Some(coat) = coat {
            item["coat"] = json!({"S": coat});
        }
        ok(router, "PutItem", json!({"TableName": name, "Item": item})).await;
    }
}

#[tokio::test]
async fn an_inline_filter_is_read_by_every_comparison_of_the_filter_language() {
    let router = crate::emulator::emulator();
    let table = "VectorInlineFilters";
    filtered_table(&router, table).await;

    // Rows differ along the comparator this member accepts (`=`, `<>` and `IN`), the TYPE of
    // the filtered attribute (a number and a string), the boolean combination the
    // comparisons are joined by (`AND`, `OR`, `NOT`, parentheses), and whether the selected
    // items carry the filtered attribute at all. Every row names the partitioning element in
    // one top-level equality, so no row may ever report `s1`.
    let cases: [(&str, Value, &[&str]); 12] = [
        (
            "tenant = :t AND tier = :a",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}}),
            &["k2"],
        ),
        (
            // A missing attribute is NOT EQUAL to a value the request carried, so `k4`,
            // which carries no `coat`, satisfies the inequality.
            "tenant = :t AND coat <> :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            &["k2", "k3", "k4"],
        ),
        (
            "tenant = :t AND tier <> :a",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}}),
            &["k1", "k3", "k4"],
        ),
        (
            "tenant = :t AND tier IN (:a, :b)",
            json!({":t": {"S": "north"}, ":a": {"N": "10"}, ":b": {"N": "40"}}),
            &["k1", "k4"],
        ),
        (
            // The comparisons apply to a STRING inline filter the same way.
            "tenant = :t AND coat IN (:c, :d)",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}, ":d": {"S": "green"}}),
            &["k1", "k3"],
        ),
        (
            "tenant = :t AND NOT coat = :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            &["k2", "k3", "k4"],
        ),
        (
            "tenant = :t AND (coat = :c OR tier = :a)",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}, ":a": {"N": "30"}}),
            &["k1", "k3"],
        ),
        (
            "tenant = :t AND NOT (coat = :c OR tier = :a)",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}, ":a": {"N": "30"}}),
            &["k2", "k4"],
        ),
        (
            "tenant = :t AND tier IN (:a, :b) AND coat <> :c",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}, ":b": {"N": "30"}, ":c": {"S": "blue"}}),
            &["k3"],
        ),
        // The functions the filter language carries read an inline filter too, and what
        // they answer is what the index HOLDS for each item: `k4` carries no `coat`.
        (
            "tenant = :t AND attribute_not_exists(coat)",
            json!({":t": {"S": "north"}}),
            &["k4"],
        ),
        (
            "tenant = :t AND attribute_exists(coat)",
            json!({":t": {"S": "north"}}),
            &["k1", "k2", "k3"],
        ),
        (
            "tenant = :t AND begins_with(coat, :c)",
            json!({":t": {"S": "north"}, ":c": {"S": "bl"}}),
            &["k2"],
        ),
    ];

    for (condition, values, expected) in cases {
        let (status, body) = call(&router, "SearchVectors", search(table, condition, values)).await;
        assert_eq!(
            status,
            200,
            "case {condition:?}: a well-formed condition is served, got {status} with \
             {}: {}",
            error_code(&body),
            message(&body)
        );
        let keys = selected(&body);
        assert_eq!(
            keys,
            expected.iter().map(|key| (*key).to_string()).collect::<Vec<String>>(),
            "case {condition:?}: expected {expected:?}, got {keys:?} from {body}"
        );
    }
}

#[tokio::test]
async fn a_comparison_whose_own_operands_are_invalid_is_refused() {
    let router = crate::emulator::emulator();
    let table = "VectorInlineFilterOperands";
    filtered_table(&router, table).await;

    // One hundred values is what `IN` takes, so a list OF a hundred is served and a list of
    // one more is refused: the rows are the bound and one past it, over tokens the request
    // defines and the expression reads.
    for count in [100usize, 101] {
        let mut values = json!({":t": {"S": "north"}});
        let tokens: Vec<String> = (0..count).map(|ordinal| format!(":v{ordinal}")).collect();
        for (ordinal, token) in tokens.iter().enumerate() {
            // One listed value is a tier the table holds and every other is not, so a
            // served list selects exactly the item that value belongs to.
            let listed = if ordinal == 0 { 10 } else { ordinal * 100 + 7 };
            values[token] = json!({"N": listed.to_string()});
        }
        let condition = format!("tenant = :t AND tier IN ({})", tokens.join(", "));
        let (status, body) = call(&router, "SearchVectors", search(table, &condition, values)).await;
        if count <= 100 {
            assert_eq!(
                status, 200,
                "case \"an IN list of {count} values\": the operator takes a hundred, got \
                 {status} with {body}"
            );
            // The one tier among the listed values is the one item selected.
            assert_eq!(
                selected(&body),
                vec!["k1".to_string()],
                "case \"an IN list of {count} values\": the listed value selects its item, got \
                 {body}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (
                400,
                "ValidationException".to_string(),
                format!(
                    "Invalid SearchConditionExpression: The IN operator is provided with too \
                     many operands; number of operands: {count}"
                )
            ),
            "case \"an IN list of {count} values\": expected the operand-count refusal, got \
             {status} with {body}"
        );
    }

    // A BETWEEN draws a range between its bounds, so bounds the wrong way round draw none
    // and are refused with both of them echoed as the operands they are — the expression's
    // OWN fault, read before the schema the condition speaks about, so it is the sentence a
    // reversed range earns even though this member accepts no range at all. Rows differ along
    // whether the bounds are in order and along the TYPE they are stated in, since the rule
    // is about the two operands the expression carries and not about what it filters.
    let ranges: [(&str, &str, Value, Value, bool); 3] = [
        ("tier", "N", json!({"N": "10"}), json!({"N": "30"}), true),
        ("tier", "N", json!({"N": "30"}), json!({"N": "10"}), false),
        ("coat", "S", json!({"S": "red"}), json!({"S": "blue"}), false),
    ];
    for (attribute, kind, low, high, ordered) in ranges {
        let case = format!("a {kind} BETWEEN {low} AND {high}");
        let (status, body) = call(
            &router,
            "SearchVectors",
            search(
                table,
                &format!("tenant = :t AND {attribute} BETWEEN :low AND :high"),
                json!({":t": {"S": "north"}, ":low": low.clone(), ":high": high.clone()}),
            ),
        )
        .await;
        if ordered {
            // A range whose bounds ARE in order carries no operand fault, so what it earns
            // is the refusal of the comparator itself.
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (
                    400,
                    "ValidationException".to_string(),
                    INVALID_COMPARATOR.to_string()
                ),
                "case {case:?}: a range with no operand fault earns the invalid-comparator \
                 refusal, got {status} with {body}"
            );
            continue;
        }
        let rendered = |value: &Value| -> String {
            let (kind, text) = value
                .as_object()
                .and_then(|value| value.iter().next())
                .map(|(kind, text)| (kind.clone(), text.as_str().unwrap_or_default().to_string()))
                .unwrap_or_default();
            format!("AttributeValue: {{{kind}:{text}}}")
        };
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (
                400,
                "ValidationException".to_string(),
                format!(
                    "Invalid SearchConditionExpression: The BETWEEN operator requires upper \
                     bound to be greater than or equal to lower bound; lower bound operand: {}, \
                     upper bound operand: {}",
                    rendered(&low),
                    rendered(&high)
                )
            ),
            "case {case:?}: expected the reversed-bound refusal naming both operands, got \
             {status} with {body}"
        );
    }
}

#[tokio::test]
async fn an_ordering_of_an_inline_filter_is_refused() {
    let router = crate::emulator::emulator();
    let table = "VectorInlineFilterOrderings";
    filtered_table(&router, table).await;

    // An ordering of a search-schema element is refused whatever that element is: one of a
    // type the index does not hold as a quantity over the operand type the operator does not
    // take — which names the operator, the attribute and its declared type — and one of the
    // NUMBER element, which the index does hold that way, as the comparator this member does
    // not accept. Rows pair each ordering comparator with each declared type the schema
    // carries — `tier` is an `N` and `coat` an `S` — and add the comparisons that ARE
    // accepted, so the difference the rule makes is visible in both directions.
    let cases: [(&str, Value, Option<Option<&str>>); 12] = [
        (
            "tenant = :t AND tier < :a",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}}),
            Some(None),
        ),
        (
            "tenant = :t AND tier <= :a",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}}),
            Some(None),
        ),
        (
            "tenant = :t AND tier > :a",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}}),
            Some(None),
        ),
        (
            "tenant = :t AND tier >= :a",
            json!({":t": {"S": "north"}, ":a": {"N": "20"}}),
            Some(None),
        ),
        (
            "tenant = :t AND tier BETWEEN :a AND :b",
            json!({":t": {"S": "north"}, ":a": {"N": "10"}, ":b": {"N": "20"}}),
            Some(None),
        ),
        (
            "tenant = :t AND coat < :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            Some(Some("<")),
        ),
        (
            "tenant = :t AND coat <= :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            Some(Some("<=")),
        ),
        (
            "tenant = :t AND coat > :c",
            json!({":t": {"S": "north"}, ":c": {"S": "blue"}}),
            Some(Some(">")),
        ),
        (
            "tenant = :t AND coat >= :c",
            json!({":t": {"S": "north"}, ":c": {"S": "blue"}}),
            Some(Some(">=")),
        ),
        (
            "tenant = :t AND coat BETWEEN :c AND :d",
            json!({":t": {"S": "north"}, ":c": {"S": "blue"}, ":d": {"S": "red"}}),
            Some(Some("BETWEEN")),
        ),
        // The comparisons that test VALUES rather than order hold of a string filter.
        (
            "tenant = :t AND coat = :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            None,
        ),
        (
            "tenant = :t AND coat <> :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            None,
        ),
    ];

    for (condition, values, refused) in cases {
        let (status, body) = call(&router, "SearchVectors", search(table, condition, values)).await;
        let Some(operand_type) = refused else {
            assert_eq!(
                status,
                200,
                "case {condition:?}: the comparison reads the filter's declared type, got \
                 {status} with {}: {}",
                error_code(&body),
                message(&body)
            );
            continue;
        };
        let expected = match operand_type {
            Some(operator) => format!(
                "SearchConditionExpression allows this operator only on Number (N) attributes; \
                 operator: {operator}, attribute: coat, attribute type: S"
            ),
            None => INVALID_COMPARATOR.to_string(),
        };
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (400, "ValidationException".to_string(), expected.clone()),
            "case {condition:?}: expected {expected:?}, got {status} with {body}"
        );
    }
}

#[tokio::test]
async fn the_partition_key_must_be_named_in_one_top_level_equality() {
    let router = crate::emulator::emulator();
    let table = "VectorPartitionCondition";
    filtered_table(&router, table).await;

    // Rows differ along WHERE the partitioning element is named and HOW: inside an `OR`,
    // inside a `NOT`, with a comparator that admits a range or a set, and in two conditions
    // at once. A reference the whole condition is not conjoined with, or one that fixes more
    // than one value, is read with a comparator this member does not accept and earns AWS's
    // fixed two-clause sentence for that fault; two equalities earn the one that tells
    // the caller to make a call per value.
    let placement = "Invalid SearchConditionExpression: Invalid comparator used in \
                     SearchConditionExpression";
    let only_one = "SearchConditionExpression must contain only one condition on the HASH \
                    attribute; to search more than one HASH value, make one SearchVectors call \
                    for each value";
    let cases: [(&str, Value, &str); 7] = [
        (
            "tenant = :t OR coat = :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            placement,
        ),
        (
            "coat = :c OR tenant = :t",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
            placement,
        ),
        (
            "NOT tenant = :t",
            json!({":t": {"S": "south"}}),
            placement,
        ),
        (
            "tenant IN (:t, :u)",
            json!({":t": {"S": "north"}, ":u": {"S": "south"}}),
            placement,
        ),
        (
            "tenant > :t",
            json!({":t": {"S": "a"}}),
            placement,
        ),
        (
            "tenant = :t AND tenant = :u",
            json!({":t": {"S": "north"}, ":u": {"S": "south"}}),
            only_one,
        ),
        (
            "tenant = :t AND (tenant = :u AND tier = :a)",
            json!({":t": {"S": "north"}, ":u": {"S": "north"}, ":a": {"N": "20"}}),
            only_one,
        ),
    ];

    for (condition, values, expected) in cases {
        let (status, body) = call(&router, "SearchVectors", search(table, condition, values)).await;
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (400, "ValidationException".to_string(), expected.to_string()),
            "case {condition:?}: expected the refusal for a misplaced HASH condition, got \
             {status} with {body}"
        );
    }

    // ...and the equality that IS accepted restricts the search to its own partition: the
    // other partition's item carries the colour the condition filters on and is still not
    // reported.
    let served = ok(
        &router,
        "SearchVectors",
        search(
            table,
            "tenant = :t AND coat = :c",
            json!({":t": {"S": "north"}, ":c": {"S": "red"}}),
        ),
    )
    .await;
    assert_eq!(
        selected(&served),
        vec!["k1".to_string()],
        "the search reads the partition the condition fixed and no other, got {served}"
    );
}

#[tokio::test]
async fn a_search_schema_may_declare_the_services_inline_filter_count() {
    let router = crate::emulator::emulator();

    // Rows are the published inline-filter count and one element past it: the bound is
    // `MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS`, which this crate exports, so they move
    // with it.
    for count in [
        MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS,
        MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS + 1,
    ] {
        let table = format!("VectorInlineFilterCount{count}");
        let names: Vec<String> = (0..count).map(|ordinal| format!("f{ordinal}")).collect();
        let mut definitions = vec![json!({"AttributeName": "pk", "AttributeType": "S"})];
        definitions.extend(
            names
                .iter()
                .map(|name| json!({"AttributeName": name, "AttributeType": "S"})),
        );
        let search_schema = Value::Array(
            names
                .iter()
                .map(|name| element(name, "INLINE_FILTER"))
                .collect(),
        );
        let (status, body) = call(
            &router,
            "CreateTable",
            json!({
                "TableName": table,
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": Value::Array(definitions),
                "VectorIndexes": [{
                    "IndexName": INDEX,
                    "VectorAttribute": {"AttributeName": "emb"},
                    "Dimensions": 2,
                    "DistanceFunction": "EUCLIDEAN",
                    "Projection": {"ProjectionType": "ALL"},
                    "SearchSchema": search_schema,
                }],
            }),
        )
        .await;
        if count > MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS {
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (
                    400,
                    "ValidationException".to_string(),
                    format!(
                        "One or more parameter values were invalid: Value '{count}' at \
                         'SearchSchema' failed to satisfy constraint: Member must have \
                         INLINE_FILTER count less than or equal to \
                         {MAX_VECTOR_SEARCH_SCHEMA_INLINE_FILTERS}"
                    )
                ),
                "case \"{count} inline filters\": expected the element-count refusal, got \
                 {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case \"{count} inline filters\": the service admits that many, got {status} with \
             {body}"
        );

        // The accepted declaration is what the table HOLDS: it settles ACTIVE and echoes
        // every element it was declared with, in order.
        let described = searchable(&router, &table).await;
        let echoed: Vec<String> = described["VectorIndexes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|index| index["IndexName"] == json!(INDEX))
            .and_then(|index| index["SearchSchema"].as_array())
            .into_iter()
            .flatten()
            .map(|element| {
                element["AttributeName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            echoed, names,
            "case \"{count} inline filters\": DescribeTable echoes the declared elements in \
             order, got {described}"
        );

        // ...and the LAST of them filters a search, which is what makes it an inline filter
        // of the index rather than a name the description merely repeats.
        let last = names.last().cloned().unwrap_or_default();
        for (key, value) in [("in", "yes"), ("out", "no")] {
            let mut item = json!({
                "pk": {"S": key},
                "emb": {"L": [{"N": "1"}, {"N": "0"}]},
            });
            item[&last] = json!({"S": value});
            ok(
                &router,
                "PutItem",
                json!({"TableName": table, "Item": item}),
            )
            .await;
        }
        let searched = ok(
            &router,
            "SearchVectors",
            search(
                &table,
                &format!("{last} = :v"),
                json!({":v": {"S": "yes"}}),
            ),
        )
        .await;
        assert_eq!(
            selected(&searched),
            vec!["in".to_string()],
            "case \"{count} inline filters\": the last declared element filters the search, got \
             {searched}"
        );
    }
}

/// What one row of [`an_ordering_is_refused_on_every_declared_type`] expects of the
/// search: the items a served condition selects, the refusal an ordering earns on an element
/// the index does not hold as a quantity, or the refusal of the ordering comparator itself.
enum Ordered<'a> {
    /// The keys the condition selects, sorted.
    Selects(&'a [&'a str]),
    /// The comparator, the attribute it was written on, and that attribute's declared type,
    /// which the refusal names.
    Refused(&'a str, &'a str, &'a str),
    /// The ordering was written on an element the index DOES hold as a quantity, and is
    /// refused as the comparator this member does not accept — fixed text naming neither the
    /// attribute nor the operator.
    Comparator,
}

#[tokio::test]
async fn an_ordering_is_refused_on_every_declared_type() {
    let router = crate::emulator::emulator();
    let table = "VectorOrderingOperandTypes";

    // One index over three inline filters, one of EVERY type an attribute definition may
    // declare — "S - the attribute is of type String, N - the attribute is of type Number,
    // B - the attribute is of type Binary" (`AttributeDefinition$AttributeType`, whose
    // `ScalarAttributeType` carries exactly those three) — so the rows below span the whole
    // declared-type catalogue rather than the one type the orderings are allowed on.
    table_with_schema(
        &router,
        table,
        json!([
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "size", "AttributeType": "N"},
            {"AttributeName": "label", "AttributeType": "S"},
            {"AttributeName": "seal", "AttributeType": "B"},
        ]),
        json!([
            element("size", "INLINE_FILTER"),
            element("label", "INLINE_FILTER"),
            element("seal", "INLINE_FILTER"),
        ]),
    )
    .await;
    for (key, size, label, seal) in [
        ("r1", 10, "ash", "AQ=="),
        ("r2", 20, "birch", "Ag=="),
        ("r3", 30, "cedar", "Aw=="),
    ] {
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": table,
                "Item": {
                    "pk": {"S": key},
                    "size": {"N": size.to_string()},
                    "label": {"S": label},
                    "seal": {"B": seal},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }

    // Rows differ along the comparator, along the declared type of the element it is written
    // on, and along whether the comparison reads that element as a QUANTITY at all: each of
    // the five orderings is refused on the String and the Binary element over the operand
    // type it does not take — naming the operator, the attribute and its declared type — and
    // refused on the Number element as the comparator this member does not accept at all;
    // the comparisons that test VALUES rather than order are served on every type. Every
    // ordering's bounds are stated in order, so no row can be answered the BETWEEN
    // bound-order refusal instead.
    let cases: [(&str, Value, Ordered); 24] = [
        ("size < :n", json!({":n": {"N": "20"}}), Ordered::Comparator),
        ("size <= :n", json!({":n": {"N": "20"}}), Ordered::Comparator),
        ("size > :n", json!({":n": {"N": "20"}}), Ordered::Comparator),
        ("size >= :n", json!({":n": {"N": "20"}}), Ordered::Comparator),
        (
            "size BETWEEN :lo AND :hi",
            json!({":lo": {"N": "10"}, ":hi": {"N": "20"}}),
            Ordered::Comparator,
        ),
        (
            "label < :s",
            json!({":s": {"S": "birch"}}),
            Ordered::Refused("<", "label", "S"),
        ),
        (
            "label <= :s",
            json!({":s": {"S": "birch"}}),
            Ordered::Refused("<=", "label", "S"),
        ),
        (
            "label > :s",
            json!({":s": {"S": "birch"}}),
            Ordered::Refused(">", "label", "S"),
        ),
        (
            "label >= :s",
            json!({":s": {"S": "birch"}}),
            Ordered::Refused(">=", "label", "S"),
        ),
        (
            "label BETWEEN :lo AND :hi",
            json!({":lo": {"S": "ash"}, ":hi": {"S": "cedar"}}),
            Ordered::Refused("BETWEEN", "label", "S"),
        ),
        (
            "seal < :b",
            json!({":b": {"B": "Ag=="}}),
            Ordered::Refused("<", "seal", "B"),
        ),
        (
            "seal <= :b",
            json!({":b": {"B": "Ag=="}}),
            Ordered::Refused("<=", "seal", "B"),
        ),
        (
            "seal > :b",
            json!({":b": {"B": "Ag=="}}),
            Ordered::Refused(">", "seal", "B"),
        ),
        (
            "seal >= :b",
            json!({":b": {"B": "Ag=="}}),
            Ordered::Refused(">=", "seal", "B"),
        ),
        (
            "seal BETWEEN :lo AND :hi",
            json!({":lo": {"B": "AQ=="}, ":hi": {"B": "Aw=="}}),
            Ordered::Refused("BETWEEN", "seal", "B"),
        ),
        // An ordering stated the other way round reads the same element as a quantity, and
        // an ordering anywhere in the condition is refused over the element it names.
        (
            ":s > label",
            json!({":s": {"S": "birch"}}),
            Ordered::Refused(">", "label", "S"),
        ),
        (
            "size = :n OR label < :s",
            json!({":n": {"N": "10"}, ":s": {"S": "birch"}}),
            Ordered::Refused("<", "label", "S"),
        ),
        (
            "NOT seal >= :b",
            json!({":b": {"B": "Ag=="}}),
            Ordered::Refused(">=", "seal", "B"),
        ),
        // The comparisons that test a VALUE rather than an order hold of every declared
        // type, so the rule narrows the orderings alone.
        ("label = :s", json!({":s": {"S": "birch"}}), Ordered::Selects(&["r2"])),
        (
            "label <> :s",
            json!({":s": {"S": "birch"}}),
            Ordered::Selects(&["r1", "r3"]),
        ),
        (
            "label IN (:s, :t)",
            json!({":s": {"S": "ash"}, ":t": {"S": "birch"}}),
            Ordered::Selects(&["r1", "r2"]),
        ),
        ("seal = :b", json!({":b": {"B": "Ag=="}}), Ordered::Selects(&["r2"])),
        (
            "seal <> :b",
            json!({":b": {"B": "Ag=="}}),
            Ordered::Selects(&["r1", "r3"]),
        ),
        (
            "begins_with(label, :s)",
            json!({":s": {"S": "bi"}}),
            Ordered::Selects(&["r2"]),
        ),
    ];

    for (condition, values, expected) in cases {
        let (status, body) = call(&router, "SearchVectors", search(table, condition, values)).await;
        match expected {
            Ordered::Selects(keys) => {
                assert_eq!(
                    status,
                    200,
                    "case {condition:?}: the comparison reads the element's declared type, got \
                     {status} with {}: {}",
                    error_code(&body),
                    message(&body)
                );
                let selected = selected(&body);
                assert_eq!(
                    selected,
                    keys.iter().map(|key| (*key).to_string()).collect::<Vec<String>>(),
                    "case {condition:?}: expected {keys:?}, got {selected:?} from {body}"
                );
            }
            Ordered::Refused(operator, attribute, attribute_type) => {
                assert_eq!(
                    (status, error_code(&body), message(&body)),
                    (
                        400,
                        "ValidationException".to_string(),
                        format!(
                            "SearchConditionExpression allows this operator only on Number (N) \
                             attributes; operator: {operator}, attribute: {attribute}, \
                             attribute type: {attribute_type}"
                        )
                    ),
                    "case {condition:?}: expected the Number-only refusal naming the operator, \
                     the attribute and its declared type, got {status} with {body}"
                );
            }
            Ordered::Comparator => {
                assert_eq!(
                    (status, error_code(&body), message(&body)),
                    (
                        400,
                        "ValidationException".to_string(),
                        INVALID_COMPARATOR.to_string()
                    ),
                    "case {condition:?}: expected the invalid-comparator refusal, got {status} \
                     with {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_index_that_partitions_by_nothing_admits_the_same_comparators() {
    let router = crate::emulator::emulator();
    let table = "VectorUnpartitionedFilters";

    // The same rule over an index whose search schema declares NO `HASH` element at all, so
    // the condition is the filter alone rather than a filter conjoined with the equality that
    // fixes a partition: which comparator a search-schema element may be read with is the
    // member's own rule and does not depend on what else the condition says.
    table_with_schema(
        &router,
        table,
        json!([
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "price", "AttributeType": "N"},
        ]),
        json!([element("price", "INLINE_FILTER")]),
    )
    .await;
    for (key, price) in [("p0", 0), ("p1", 10), ("p2", 20), ("p3", 30)] {
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": table,
                "Item": {
                    "pk": {"S": key},
                    "price": {"N": price.to_string()},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }

    // Rows differ along the comparator and along the items the accepted ones select: the
    // value comparisons are served and filter, and every ordering — each of the four, and the
    // range they bound together — is refused, the element being one the index holds as a
    // quantity.
    let served: [(&str, Value, &[&str]); 3] = [
        ("price = :p", json!({":p": {"N": "20"}}), &["p2"]),
        (
            "price <> :p",
            json!({":p": {"N": "20"}}),
            &["p0", "p1", "p3"],
        ),
        (
            "price IN (:p, :q)",
            json!({":p": {"N": "0"}, ":q": {"N": "30"}}),
            &["p0", "p3"],
        ),
    ];
    for (condition, values, expected) in served {
        let answered = ok(&router, "SearchVectors", search(table, condition, values)).await;
        let keys = selected(&answered);
        assert_eq!(
            keys,
            expected
                .iter()
                .map(|key| (*key).to_string())
                .collect::<Vec<String>>(),
            "case {condition:?}: expected {expected:?}, got {keys:?} from {answered}"
        );
    }
    for (condition, values) in [
        ("price > :p", json!({":p": {"N": "15"}})),
        ("price >= :p", json!({":p": {"N": "15"}})),
        ("price < :p", json!({":p": {"N": "15"}})),
        ("price <= :p", json!({":p": {"N": "15"}})),
        (
            "price BETWEEN :p AND :q",
            json!({":p": {"N": "0"}, ":q": {"N": "15"}}),
        ),
    ] {
        let (status, body) = call(&router, "SearchVectors", search(table, condition, values)).await;
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (
                400,
                "ValidationException".to_string(),
                INVALID_COMPARATOR.to_string()
            ),
            "case {condition:?}: expected the invalid-comparator refusal, got {status} with \
             {body}"
        );
    }
}
