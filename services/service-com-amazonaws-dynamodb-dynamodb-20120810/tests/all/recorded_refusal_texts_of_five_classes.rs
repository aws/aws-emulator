// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence five classes of 400 `ValidationException` state, each read over a TABLE of
//! requests rather than over the one the defect was found on.
//!
//! A refusal's message is part of the wire contract — a client branches on it — so each rule
//! below is the text AWS words for a CLASS of defect, and the rows span what that class
//! generalises over:
//!
//! RULE A — a resume token that is no key of the schema being paged is refused with the
//! invalid-token verdict AND, behind it, the phrase for the defect class it fell into: the key
//! schema's own mismatch. The rows span HOW the token fails to be that key, the schema it is read
//! through and the read carrying it.
//!
//! RULE B — a per-table write-request list PAST the maximum the model declares for it is a fact of
//! the ENTRY that carried it, so the clause names the element path the request validator builds
//! down to that entry's collection and states the maximum alone, echoing nothing of the request.
//! The rows span how far past the maximum the list runs, what the writes are, how many entries
//! broke the bound and which table names they were keyed by.
//!
//! RULE C — the set a refusal of the returned-values member publishes follows the OPERATION: the
//! keyed UPDATE prints the member's declared spelling of the value that reports the updated
//! attributes, the single-item writes the service's own. The rows span the operation and the ways
//! a value sits outside the set.
//!
//! RULE D — a `SearchConditionExpression` that reads the vector index's `HASH` attribute with a
//! comparator this member does not accept is refused with the fixed two-clause
//! `Invalid SearchConditionExpression: <reason>` sentence, which names neither the attribute nor
//! the comparator. The rows span the comparators and the boolean positions that fault takes.
//!
//! RULE E — a `Query` whose key condition pins EVERY element of the key of the schema it READS —
//! the table's own key, or a secondary index's partition AND sort attributes — admits at
//! most one row, so ANY `ExclusiveStartKey` is refused for the query's own shape before the
//! token is placed against the condition's boundaries, and such a read reports no key to resume
//! from either. The rows span the schema (a table keyed on its partition key alone, a composite
//! table, a composite global index and a local one), where the
//! token falls and which generation of the key-condition member states it; a condition that
//! leaves an element of that key FREE is restartable and resumes from its own token, which is
//! the rule's boundary.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front doors
//! use, and every table is waited for by POLLING the reader for the status the clock owes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, table_when, REGION};
use crate::table_items::create_active_table;

/// The envelope AWS counts one violated member in.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// Drive one call that must be refused, answering the message it was refused with.
async fn refused(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> String {
    let (status, answered) = call(router, operation, body).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
         {answered}"
    );
    message(&answered)
}

// ===========================================================================
// RULE A. An unusable resume token states the verdict and its reason clause
// ===========================================================================

/// The table RULE A pages: `pk` (S) HASH, `sk` (N) RANGE, with a global secondary index of its
/// own key space, so a token is read through two schemas.
const PAGED: &str = "FiveClassesPaged";
const PAGED_INDEX: &str = "ByGpk";

/// AWS's whole refusal of such a token, written out here as a literal rather than read off the
/// crate under test: the verdict, whole, with nothing behind it.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// An emulator holding that table, ACTIVE, with one stored item.
async fn paged() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": PAGED,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": PAGED_INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the paged table", PAGED).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": PAGED,
               "Item": {"pk": {"S": "p"}, "sk": {"N": "1"}, "gpk": {"S": "g"}}}),
    )
    .await;
    router
}

#[tokio::test]
async fn a_token_that_is_no_key_of_the_paged_schema_states_the_verdict_and_its_reason() {
    let router = paged().await;

    // Each row: HOW the token fails to be a key of the schema being paged, and the index the read
    // pages (`None` for the base table).
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        (
            "an attribute the schema declares no key for",
            None,
            json!({"nope": {"S": "x"}}),
        ),
        (
            "a declared key element left out",
            None,
            json!({"pk": {"S": "p"}}),
        ),
        (
            "a spare attribute beside the key",
            None,
            json!({"pk": {"S": "p"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
        ),
        (
            "a key element carrying the other key's type",
            None,
            json!({"pk": {"S": "p"}, "sk": {"S": "1"}}),
        ),
        ("no attribute at all", None, json!({})),
        (
            "an index cursor short of the table's half",
            Some(PAGED_INDEX),
            json!({"gpk": {"S": "g"}}),
        ),
        (
            "an index cursor carrying an attribute neither schema declares",
            Some(PAGED_INDEX),
            json!({"gpk": {"S": "g"}, "pk": {"S": "p"}, "sk": {"N": "1"},
                   "spare": {"S": "x"}}),
        ),
    ];

    for (case, index, token) in rows {
        for operation in ["Query", "Scan"] {
            let case = format!("{case} on {operation}");
            let mut request = json!({"TableName": PAGED, "ExclusiveStartKey": token.clone()});
            if let Some(index) = index {
                request["IndexName"] = json!(index);
            }
            if operation == "Query" {
                let (attribute, value) = match index {
                    Some(_) => ("gpk", json!({"S": "g"})),
                    None => ("pk", json!({"S": "p"})),
                };
                request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                request["ExpressionAttributeValues"] = json!({":p": value});
            }
            let stated = refused(&router, &case, operation, request).await;
            assert_eq!(
                stated, START_KEY_INVALID,
                "case {case:?}: expected {START_KEY_INVALID:?}, got {stated:?}"
            );
            // The whole message is fixed text for the class: nothing of the token, the key
            // schema's attributes or the index reaches it.
            for named in ["nope", "spare", "gpk", PAGED_INDEX] {
                assert!(
                    !stated.contains(named),
                    "case {case:?}: the refusal must not name {named:?}, got {stated:?}"
                );
            }
        }
    }

    // THE CONTROL: the token the previous page reported resumes the read, so the rows above are
    // about the token's shape and not about paging.
    let page = ok(
        &router,
        "Scan",
        json!({"TableName": PAGED, "Limit": 1, "ConsistentRead": true}),
    )
    .await;
    let resumed = ok(
        &router,
        "Scan",
        json!({"TableName": PAGED, "ConsistentRead": true,
               "ExclusiveStartKey": page["LastEvaluatedKey"].clone()}),
    )
    .await;
    assert_eq!(
        resumed["Count"],
        json!(0),
        "case the reported token: it resumes strictly after the only item, got {resumed}"
    );
}

// ===========================================================================
// RULE B. A write list outside its bound names the map and quotes it
// ===========================================================================

/// The maximum the model declares for the list one table is given (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")` gives a value of `WriteRequests`,
/// `@length{min:1,max:25}`).
const MOST_WRITES: usize = 25;

/// The two tables RULE B addresses, named so one row can spread its entries over both.
const BATCHED: &str = "FiveClassesBatched";
const BATCHED_TOO: &str = "FiveClassesBatched2";

/// The clause that bound earns, over the map the request sent: the bound is declared on the
/// map's VALUE shape, so the clause names the MAP member, quotes the submitted map and states
/// the whole requirement set that shape declares.
fn outside_the_bound(request_items: &Value) -> String {
    crate::coral_value_rendering::write_request_value_bound_clause(request_items)
}

/// `count` puts of distinct items for a table keyed on `pk`.
fn puts(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"PutRequest": {"Item": {"pk": {"S": format!("p{at}")}}}}))
        .collect()
}

/// `count` deletes of distinct keys.
fn deletes(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"DeleteRequest": {"Key": {"pk": {"S": format!("d{at}")}}}}))
        .collect()
}

#[tokio::test]
async fn a_write_list_outside_its_bound_names_the_map_that_carried_it() {
    let router = emulator();
    create_active_table(&router, BATCHED, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, BATCHED_TOO, &[("pk", "HASH", "S")]).await;

    // Each row: the map the request sends. The rows span how far past the maximum a list runs,
    // whether it carries puts or deletes, and how many of the map's entries broke the bound —
    // every one earning the one clause the member is violated by.
    let rows: Vec<(&str, Value)> = vec![
        (
            "one entry one put past the maximum",
            json!({BATCHED: puts(MOST_WRITES + 1)}),
        ),
        (
            "one entry one delete past the maximum",
            json!({BATCHED: deletes(MOST_WRITES + 1)}),
        ),
        (
            "one entry twice the maximum",
            json!({BATCHED: puts(MOST_WRITES * 2)}),
        ),
        (
            "the other table's entry past the maximum, the first inside the bound",
            json!({BATCHED: puts(1), BATCHED_TOO: deletes(MOST_WRITES + 1)}),
        ),
        (
            "both entries past the maximum, counted in one envelope",
            json!({BATCHED: puts(MOST_WRITES + 1), BATCHED_TOO: puts(MOST_WRITES + 2)}),
        ),
    ];

    for (case, request_items) in rows {
        let stated = refused(
            &router,
            case,
            "BatchWriteItem",
            json!({"RequestItems": request_items.clone()}),
        )
        .await;
        let expected = format!("{ONE_VIOLATION}{}", outside_the_bound(&request_items));
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // The map the request submitted stands in the message, in the object rendering every
        // clause about that member quotes it in.
        assert!(
            stated.contains("WriteRequest(") && stated.contains("AttributeValue("),
            "case {case:?}: the clause quotes the submitted map, got {stated:?}"
        );
    }

    // THE CONTROL: a list AT the maximum is served and written whole, so the rows above are about
    // the bound and not about the batched write refusing everything.
    let served = ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {BATCHED: puts(MOST_WRITES)}}),
    )
    .await;
    assert_eq!(
        served["UnprocessedItems"],
        json!({}),
        "case a list at the maximum: every write lands, got {served}"
    );
}

// ===========================================================================
// RULE C. The returned-values set a refusal publishes follows the operation
// ===========================================================================

/// The table RULE C addresses.
const RETURNED: &str = "FiveClassesReturned";

/// The set the keyed UPDATE publishes, which spells the value that reports the updated attributes
/// the way the member's own enum declares it (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#ReturnValue")` gives `NONE ALL_OLD UPDATED_OLD ALL_NEW
/// UPDATED_NEW`).
const UPDATE_SET: &str = "Failed to satisfy constraint: Member must satisfy enum value set: \
                          [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]";

/// The set the single-item WRITES publish for the same member, which spells that value the
/// service's own way: one member, two operations, two sentences.
const WRITE_SET: &str = "Failed to satisfy constraint: Member must satisfy enum value set: \
                         [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]";

#[tokio::test]
async fn the_returned_values_set_a_refusal_publishes_follows_the_operation() {
    let router = emulator();
    create_active_table(&router, RETURNED, &[("pk", "HASH", "S")]).await;

    // The rows span HOW the value sits outside the member's enum: a value nothing like a declared
    // one, a declared value in another case, a prefix of one, and the spelling the single-item
    // writes' own sentence lists although the enum does not declare it.
    for value in ["BOGUS", "updated_new", "UPDATED", "UPDATE_NEW"] {
        for (operation, request) in [
            (
                "UpdateItem",
                json!({"TableName": RETURNED, "Key": {"pk": {"S": "r"}},
                       "ReturnValues": value}),
            ),
            (
                "PutItem",
                json!({"TableName": RETURNED, "Item": {"pk": {"S": "r"}},
                       "ReturnValues": value}),
            ),
            (
                "DeleteItem",
                json!({"TableName": RETURNED, "Key": {"pk": {"S": "r"}},
                       "ReturnValues": value}),
            ),
        ] {
            let case = format!("the value {value:?} on {operation}");
            let stated = refused(&router, &case, operation, request).await;
            let expected = match operation {
                "UpdateItem" => format!("{ONE_VIOLATION}{UPDATE_SET}"),
                _ => format!("{ONE_VIOLATION}{WRITE_SET}"),
            };
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // THE CONTROL: every spelling the member DECLARES is served by the keyed update, so the rows
    // above are about the set the sentence prints and not about the values the API takes.
    for declared in ["NONE", "ALL_OLD", "UPDATED_OLD", "ALL_NEW", "UPDATED_NEW"] {
        let answered = ok(
            &router,
            "UpdateItem",
            json!({"TableName": RETURNED, "Key": {"pk": {"S": "r"}},
                   "UpdateExpression": "SET n = :n",
                   "ExpressionAttributeValues": {":n": {"N": "1"}},
                   "ReturnValues": declared}),
        )
        .await;
        assert!(
            answered.is_object(),
            "case the declared value {declared:?}: expected it served, got {answered}"
        );
    }
}

// ===========================================================================
// RULE D. A comparator the search condition does not accept on the HASH attribute
// ===========================================================================

/// The table RULE D searches, and the vector index on it.
const SEARCHED: &str = "FiveClassesSearched";
const VECTOR_INDEX: &str = "five-classes-idx";

/// The attribute that index partitions by, which AWS's refusal never names.
const PARTITIONING: &str = "tenant";

/// AWS's whole refusal of a condition that reads that attribute with a comparator this member
/// does not accept: the member that carried the text, a colon, and the class of the fault.
const INVALID_COMPARATOR: &str =
    "Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression";

/// An emulator holding that table with its vector index ACTIVE and two items in it.
async fn searched() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": SEARCHED,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": PARTITIONING, "AttributeType": "S"},
                {"AttributeName": "tier", "AttributeType": "N"},
            ],
            "VectorIndexes": [{
                "IndexName": VECTOR_INDEX,
                "VectorAttribute": {"AttributeName": "emb"},
                "Dimensions": 2,
                "DistanceFunction": "EUCLIDEAN",
                "Projection": {"ProjectionType": "ALL"},
                "SearchSchema": [
                    {"AttributeName": PARTITIONING, "SearchSchemaElementType": "HASH"},
                    {"AttributeName": "tier", "SearchSchemaElementType": "INLINE_FILTER"},
                ],
            }],
        }),
    )
    .await;
    table_when(&router, SEARCHED, REGION, SEARCHED, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && table["VectorIndexes"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|index| {
                    index["IndexName"] == json!(VECTOR_INDEX)
                        && index["IndexStatus"] == json!("ACTIVE")
                })
    })
    .await;
    for (key, tenant) in [("v1", "north"), ("v2", "south")] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": SEARCHED, "Item": {
                "pk": {"S": key}, PARTITIONING: {"S": tenant}, "tier": {"N": "10"},
                "emb": {"L": [{"N": "1"}, {"N": "0"}]},
            }}),
        )
        .await;
    }
    router
}

/// One `SearchVectors` body over that index.
fn search(condition: &str, values: Value) -> Value {
    json!({
        "TableName": SEARCHED,
        "IndexName": VECTOR_INDEX,
        "SearchVector": [{"N": "0"}, {"N": "0"}],
        "TopK": 5,
        "SearchConditionExpression": condition,
        "ExpressionAttributeValues": values,
    })
}

#[tokio::test]
async fn a_comparator_the_search_condition_cannot_read_the_hash_attribute_with_is_refused() {
    let router = searched().await;

    // The rows span the comparators that admit a RANGE or a SET of values, the functions that
    // admit no one value at all, and the boolean positions — under an `OR`, under a `NOT` — an
    // equality fixes no partition from.
    let rows: Vec<(&str, Value)> = vec![
        ("tenant < :t", json!({":t": {"S": "north"}})),
        ("tenant >= :t", json!({":t": {"S": "north"}})),
        (
            "tenant BETWEEN :lo AND :hi",
            json!({":lo": {"S": "a"}, ":hi": {"S": "z"}}),
        ),
        (
            "tenant IN (:t, :u)",
            json!({":t": {"S": "north"}, ":u": {"S": "south"}}),
        ),
        ("begins_with(tenant, :t)", json!({":t": {"S": "n"}})),
        ("NOT tenant = :t", json!({":t": {"S": "north"}})),
        (
            "tenant = :t OR tier = :n",
            json!({":t": {"S": "north"}, ":n": {"N": "10"}}),
        ),
    ];

    for (condition, values) in rows {
        let stated = refused(
            &router,
            condition,
            "SearchVectors",
            search(condition, values),
        )
        .await;
        assert_eq!(
            stated, INVALID_COMPARATOR,
            "case {condition:?}: expected {INVALID_COMPARATOR:?}, got {stated:?}"
        );
        // The sentence states the class of the fault and nothing of the index's own schema.
        assert!(
            !stated.contains(PARTITIONING),
            "case {condition:?}: the refusal must not name the index's attribute, got {stated:?}"
        );
    }

    // THE CONTROL: the one equality the member DOES accept is served and reads the partition it
    // fixed, so the rows above are about the comparator and not about the condition member.
    let served = ok(
        &router,
        "SearchVectors",
        search("tenant = :t", json!({":t": {"S": "north"}})),
    )
    .await;
    let keys: Vec<&str> = served["SearchResults"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|result| result["Item"]["pk"]["S"].as_str())
        .collect();
    assert_eq!(
        keys,
        vec!["v1"],
        "case the accepted equality: it reads the partition it fixed, got {served}"
    );
}

// ===========================================================================
// RULE E. A query that admits one row cannot be restarted from any token
// ===========================================================================

/// The tables RULE E queries: one keyed on its partition key alone, and one composite table
/// carrying a composite global index and a local one.
const ONE_KEY: &str = "FiveClassesOneKey";
const TWO_KEYS: &str = "FiveClassesTwoKeys";
const GLOBAL_INDEX: &str = "ByGpkGsk";
const LOCAL_INDEX: &str = "ByLsk";

/// AWS's fixed sentence for a query whose condition admits at most one row.
const AT_MOST_ONE_ROW: &str = "The query can return at most one row and cannot be restarted";

/// The boundary sentences a RESTARTABLE query's token earns, read back so RULE E has not
/// swallowed them.
const OUTSIDE_BOUNDARIES: &str =
    "The provided starting key is outside query boundaries based on provided conditions";
const OUTSIDE_PREDICATE: &str = "The provided starting key does not match the range key predicate";

/// An emulator holding both tables, the composite one with two items in one partition.
async fn queried() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, ONE_KEY, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TWO_KEYS,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "N"},
                {"AttributeName": "lsk", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": GLOBAL_INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"},
                              {"AttributeName": "gsk", "KeyType": "RANGE"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "LocalSecondaryIndexes": [{
                "IndexName": LOCAL_INDEX,
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                              {"AttributeName": "lsk", "KeyType": "RANGE"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the composite table", TWO_KEYS).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": ONE_KEY, "Item": {"pk": {"S": "one"}}}),
    )
    .await;
    // Two items SHARE this table's secondary-index keys (`gpk`/`gsk` and `pk`/`lsk`), which is
    // what makes a fully pinned INDEX read a page of entries rather than one: the controls below
    // resume such a read from the token it reported.
    for (sort, gsk, lsk) in [("1", "1", "1"), ("2", "1", "1"), ("3", "3", "3")] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": TWO_KEYS, "Item": {
                "pk": {"S": "one"}, "sk": {"N": sort},
                "gpk": {"S": "g"}, "gsk": {"N": gsk}, "lsk": {"N": lsk},
            }}),
        )
        .await;
    }
    router
}

#[tokio::test]
async fn a_query_that_admits_one_row_is_refused_whatever_token_it_carries() {
    let router = queried().await;

    // Each row: the request, which pins every element of the key of the schema it READS, and the
    // sentence it earns. They span the
    // SCHEMA (a table keyed on its partition key alone, a composite table, a composite global
    // index and a local one), WHERE the token
    // falls — the key the condition selects, a key of
    // another partition, a key the sort equality excludes — and which generation of the
    // key-condition member states the condition.
    //
    // A key of the TABLE names one item, so such a query has no page for a token wherever it
    // points; a token outside the PARTITION a fully pinned condition drew earns that same
    // sentence, since that partition is no boundary a caller could move a token inside of; and
    // the comparison on a SORT element stays the predicate it is, keeping its own sentence.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a table keyed on its partition key alone, the token it selects",
            json!({"TableName": ONE_KEY,
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "one"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}}}),
            AT_MOST_ONE_ROW,
        ),
        (
            "the same table with a token in another partition",
            json!({"TableName": ONE_KEY,
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "one"}},
                   "ExclusiveStartKey": {"pk": {"S": "other"}}}),
            AT_MOST_ONE_ROW,
        ),
        (
            "a composite key pinned by two equalities, the token it selects",
            json!({"TableName": TWO_KEYS,
                   "KeyConditionExpression": "pk = :p AND sk = :s",
                   "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
            AT_MOST_ONE_ROW,
        ),
        (
            // The comparison on the sort element is a PREDICATE the resume point has to
            // satisfy, whatever else the condition pins, so a token it excludes is refused by
            // that predicate rather than for the query's shape.
            "the same condition with a token its sort equality excludes",
            json!({"TableName": TWO_KEYS,
                   "KeyConditionExpression": "pk = :p AND sk = :s",
                   "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "2"}}}),
            OUTSIDE_PREDICATE,
        ),
        (
            "the same condition through the legacy key-conditions map",
            json!({"TableName": TWO_KEYS, "KeyConditions": {
                       "pk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "one"}]},
                       "sk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"N": "1"}]},
                   },
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
            AT_MOST_ONE_ROW,
        ),
        (
            // A composite GLOBAL index pinned whole, with a token outside the index PARTITION
            // that condition drew: that partition is no boundary a token could be moved inside
            // of, so what the caller is told is about the query it sent.
            "the same index with a foreign hash in the token",
            json!({"TableName": TWO_KEYS, "IndexName": GLOBAL_INDEX,
                   "KeyConditionExpression": "gpk = :g AND gsk = :s",
                   "ExpressionAttributeValues": {":g": {"S": "g"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"gpk": {"S": "elsewhere"}, "gsk": {"N": "1"},
                                         "pk": {"S": "one"}, "sk": {"N": "1"}}}),
            AT_MOST_ONE_ROW,
        ),
    ];

    for (case, request, expected) in rows {
        let stated = refused(&router, case, "Query", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // THE OTHER SIDE of the rule: a SECONDARY INDEX key addresses as many entries as carry it —
    // an index entry is addressed by that key together with the table's — so a read of one stays
    // restartable however much of the index key the condition pins: a token those boundaries DO
    // select positions the walk and the page that follows it is answered.
    for (case, request, entries) in [
        (
            "a composite global index pinned by two equalities",
            json!({"TableName": TWO_KEYS, "IndexName": GLOBAL_INDEX,
                   "KeyConditionExpression": "gpk = :g AND gsk = :s",
                   "ExpressionAttributeValues": {":g": {"S": "g"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"gpk": {"S": "g"}, "gsk": {"N": "1"},
                                         "pk": {"S": "one"}, "sk": {"N": "1"}}}),
            1,
        ),
        (
            "a LOCAL index pinned by two equalities",
            json!({"TableName": TWO_KEYS, "IndexName": LOCAL_INDEX,
                   "KeyConditionExpression": "pk = :p AND lsk = :l",
                   "ExpressionAttributeValues": {":p": {"S": "one"}, ":l": {"N": "1"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "lsk": {"N": "1"},
                                         "sk": {"N": "1"}}}),
            1,
        ),
        (
            "the same global index with the LAST entry of its order as the token",
            json!({"TableName": TWO_KEYS, "IndexName": GLOBAL_INDEX,
                   "KeyConditionExpression": "gpk = :g AND gsk = :s",
                   "ExpressionAttributeValues": {":g": {"S": "g"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"gpk": {"S": "g"}, "gsk": {"N": "1"},
                                         "pk": {"S": "one"}, "sk": {"N": "2"}}}),
            0,
        ),
    ] {
        let page = ok(&router, "Query", request).await;
        assert_eq!(
            (page["Count"].clone(), page["ScannedCount"].clone()),
            (json!(entries), json!(entries)),
            "case {case:?}: the page after the token carries {entries} entries, got {page}"
        );
    }

    // THE CONTROLS. A condition that leaves a key element FREE is restartable, so its token is
    // placed against the condition's boundaries and earns the sentence for the half it fell
    // outside.
    for (case, request, expected) in [
        (
            "a restartable query whose token names another partition",
            json!({"TableName": TWO_KEYS,
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "one"}},
                   "ExclusiveStartKey": {"pk": {"S": "other"}, "sk": {"N": "1"}}}),
            OUTSIDE_BOUNDARIES,
        ),
        (
            "a restartable query whose token the sort comparison excludes",
            json!({"TableName": TWO_KEYS,
                   "KeyConditionExpression": "pk = :p AND sk > :s",
                   "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
            OUTSIDE_PREDICATE,
        ),
    ] {
        let stated = refused(&router, case, "Query", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // ...and a fully pinned condition with NO token is served, so the rows above are about the
    // token the request carried beside the condition.
    let one = ok(
        &router,
        "Query",
        json!({"TableName": TWO_KEYS,
               "KeyConditionExpression": "pk = :p AND sk = :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        one["Count"],
        json!(1),
        "case a fully pinned condition with no token: expected the one row, got {one}"
    );

    // ...and the BOUNDARY of the rule: a condition that leaves an element of the schema it reads
    // FREE is restartable, so such a read reports a stop key and resumes from it — on the global
    // index and on the local one alike, each keyed here by its partition attribute alone, over
    // the two stored items that carry it.
    for (case, index, condition, values) in [
        (
            "a global index read with its sort key left free",
            GLOBAL_INDEX,
            "gpk = :g",
            json!({":g": {"S": "g"}}),
        ),
        (
            "a local index read with its sort key left free",
            LOCAL_INDEX,
            "pk = :p",
            json!({":p": {"S": "one"}}),
        ),
    ] {
        let page = ok(
            &router,
            "Query",
            json!({"TableName": TWO_KEYS, "IndexName": index,
                   "KeyConditionExpression": condition,
                   "ExpressionAttributeValues": values.clone(),
                   "Limit": 1}),
        )
        .await;
        assert_eq!(
            page["Count"],
            json!(1),
            "case {case:?}: the first page carries the one entry its limit admits, got {page}"
        );
        let resumed = ok(
            &router,
            "Query",
            json!({"TableName": TWO_KEYS, "IndexName": index,
                   "KeyConditionExpression": condition,
                   "ExpressionAttributeValues": values,
                   "ExclusiveStartKey": page["LastEvaluatedKey"].clone()}),
        )
        .await;
        assert!(
            resumed["Count"].as_u64().unwrap_or_default() >= 1,
            "case {case:?}: the token this read reported resumes it, got {resumed}"
        );
    }

    // ...and the query that cannot be restarted hands out no token to resume from, while the
    // INDEX read that stays restartable does: a fully pinned index read stopped by its own
    // `Limit` reports where it stopped, and that token pages the rest, so this service offers a
    // key exactly where it accepts one back.
    let limited = ok(
        &router,
        "Query",
        json!({"TableName": TWO_KEYS, "IndexName": GLOBAL_INDEX,
               "KeyConditionExpression": "gpk = :g AND gsk = :s",
               "ExpressionAttributeValues": {":g": {"S": "g"}, ":s": {"N": "1"}},
               "Limit": 1}),
    )
    .await;
    let stopped_at = limited.get("LastEvaluatedKey").cloned().unwrap_or(Value::Null);
    assert!(
        stopped_at.is_object(),
        "case a fully pinned index read stopped by its Limit: it reports where it stopped, got \
         {limited}"
    );
    let rest = ok(
        &router,
        "Query",
        json!({"TableName": TWO_KEYS, "IndexName": GLOBAL_INDEX,
               "KeyConditionExpression": "gpk = :g AND gsk = :s",
               "ExpressionAttributeValues": {":g": {"S": "g"}, ":s": {"N": "1"}},
               "ExclusiveStartKey": stopped_at}),
    )
    .await;
    assert_eq!(
        rest["Count"],
        json!(1),
        "case a fully pinned index read resumed from its own token: it pages the rest, got {rest}"
    );

    // The TABLE's own key names one item, so such a read hands out no token at all: nothing it
    // would then refuse.
    let pinned_table = ok(
        &router,
        "Query",
        json!({"TableName": TWO_KEYS,
               "KeyConditionExpression": "pk = :p AND sk = :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
               "Limit": 1}),
    )
    .await;
    assert_eq!(
        pinned_table.get("LastEvaluatedKey"),
        None,
        "case the table's own key pinned whole and stopped by its Limit: it reports no key to \
         resume from, got {pinned_table}"
    );
}
