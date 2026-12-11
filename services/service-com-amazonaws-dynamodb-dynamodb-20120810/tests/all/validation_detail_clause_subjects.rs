// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a `ValidationException`'s detail clause is ABOUT: the subject it
//! names, the place it names inside the request, and how many clauses one envelope states.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one example:
//!
//! 1. a refusal of a per-table index QUOTA names the KIND of index that quota is on — the
//!    singular shape the model names the element of each declaration list by
//!    (`smithy_query(query="shape", shape="GlobalSecondaryIndexList,LocalSecondaryIndexList,
//!    VectorIndexList")` gives `GlobalSecondaryIndex`, `LocalSecondaryIndex` and
//!    `VectorIndex`) — and not the member the declarations arrived in, because the quota is on
//!    the indexes a table CARRIES;
//! 2. a substitution table a request sends EMPTY defines no token at all, so it is refused for
//!    the member that carried it, BEFORE the expression it would have been substituted into is
//!    read — whichever expression member that is;
//! 3. a key schema element whose key type is not the one its position requires is named by that
//!    position alone, with nothing of the schema that carried it, so a table's own primary key
//!    and a secondary index's key are refused in the same words; and a schema that names one
//!    attribute in two elements is refused for the repeat, by the roles the two elements claim;
//! 4. a `Key`-shaped member whose element carries the NULL datatype states no key value, which
//!    AWS words as the null value it is wherever such a member stands;
//! 5. a number a PartiQL statement SPELLS is reported by its PATH inside the value of the
//!    attribute it belongs to — `root`, dotted through the members containing it and indexed
//!    through the collections — while a text that surface's own reader cannot state at all is no
//!    number the scanner could read, so the statement is not well formed;
//! 6. one `ValidationException` envelope states at most as many clauses as this service reports,
//!    and counts what it states.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The clause every refusal of a parameter value in this service opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// The table the item-surface rows address.
const TABLE: &str = "ClauseSubjects";

/// An emulator holding [`TABLE`], keyed `pk` HASH / `sk` RANGE, with one item in it.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}, "l": {"L": [{"S": "y"}]}}}),
    )
    .await;
    router
}

/// The whole message `operation` answered `body` with, asserted to be a 400
/// `ValidationException` first.
async fn refusal(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> String {
    let (status, answered) = call(router, operation, body).await;
    let (code, stated) = (error_code(&answered), message(&answered));
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected a 400 ValidationException, got {status} {code} \
         with {stated:?}"
    );
    stated
}

// ===========================================================================
// 1. A per-table index quota names the kind of index
// ===========================================================================

/// RULE: the refusal of a list past a per-table index quota names the KIND of index and the
/// quota, and nothing of the member the list arrived in.
#[tokio::test]
async fn an_index_quota_refusal_names_the_kind_of_index_and_the_quota() {
    let router = emulator();

    /// `count` global secondary index declarations, each keyed on its own spare attribute.
    fn global_indexes(count: usize) -> Value {
        Value::Array(
            (0..count)
                .map(|which| {
                    json!({
                        "IndexName": format!("gsi{which}"),
                        "KeySchema": [{"AttributeName": format!("alt{which}"),
                                       "KeyType": "HASH"}],
                        "Projection": {"ProjectionType": "KEYS_ONLY"},
                    })
                })
                .collect(),
        )
    }

    /// `count` local secondary index declarations over the table's partition key.
    fn local_indexes(count: usize) -> Value {
        Value::Array(
            (0..count)
                .map(|which| {
                    json!({
                        "IndexName": format!("lsi{which}"),
                        "KeySchema": [
                            {"AttributeName": "pk", "KeyType": "HASH"},
                            {"AttributeName": format!("alt{which}"), "KeyType": "RANGE"},
                        ],
                        "Projection": {"ProjectionType": "ALL"},
                    })
                })
                .collect(),
        )
    }

    /// A create for `name` keyed `pk`, defining `spares` spare attributes beside it.
    fn create(name: &str, spares: usize) -> Value {
        let mut definitions = vec![json!({"AttributeName": "pk", "AttributeType": "S"})];
        definitions.extend((0..spares).map(|which| {
            json!({"AttributeName": format!("alt{which}"), "AttributeType": "S"})
        }));
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": definitions,
        })
    }

    /// One row of the quota table: the member the declarations arrive in, the KIND of index
    /// that member carries, the published quota for that kind, and how the declarations are
    /// built.
    struct QuotaCase {
        case: &'static str,
        member: &'static str,
        kind: &'static str,
        limit: usize,
        declarations: fn(usize) -> Value,
    }

    // The rows span the kind of index, the member (a create's own list and a restore's
    // override of it) and the operation that carried them.
    let rows: Vec<QuotaCase> = vec![
        QuotaCase {
            case: "a create's global secondary indexes",
            member: "GlobalSecondaryIndexes",
            kind: "GlobalSecondaryIndex",
            limit: 20,
            declarations: global_indexes,
        },
        QuotaCase {
            case: "a create's local secondary indexes",
            member: "LocalSecondaryIndexes",
            kind: "LocalSecondaryIndex",
            limit: 5,
            declarations: local_indexes,
        },
        QuotaCase {
            case: "a restore's global secondary index override",
            member: "GlobalSecondaryIndexOverride",
            kind: "GlobalSecondaryIndex",
            limit: 20,
            declarations: global_indexes,
        },
        QuotaCase {
            case: "a restore's local secondary index override",
            member: "LocalSecondaryIndexOverride",
            kind: "LocalSecondaryIndex",
            limit: 5,
            declarations: local_indexes,
        },
    ];

    for row in rows {
        let QuotaCase {
            case,
            member,
            kind,
            limit,
            declarations,
        } = row;
        // One past the quota and far past it: the sentence states the quota, so it reads the
        // same however far past the list went.
        for count in [limit + 1, limit * 2] {
            let (operation, mut request) = if member.ends_with("Override") {
                (
                    "RestoreTableToPointInTime",
                    json!({"SourceTableName": "Source",
                           "TargetTableName": format!("Restored{count}"),
                           "UseLatestRestorableTime": true}),
                )
            } else {
                ("CreateTable", create(&format!("Created{count}"), count))
            };
            request[member] = declarations(count);
            let stated = refusal(&router, case, operation, request).await;
            assert_eq!(
                stated,
                format!("{INVALID}: {kind} count exceeds the per-table limit of {limit}"),
                "case {case:?} with {count} indexes: expected the quota's own sentence naming \
                 {kind}, got {stated:?}"
            );
        }
    }

    // The VECTOR quota states the same sentence over its own kind of index, which is what
    // makes the rows above about the kind of index rather than about one member; it is read
    // back over that member's own declarations in `vector_index_declaration_limits`.
}

// ===========================================================================
// 2. An empty substitution table is refused for its own member
// ===========================================================================

/// RULE: a substitution table sent with no entries is refused for the member that carried it,
/// ahead of the expression it would have been substituted into.
#[tokio::test]
async fn an_empty_substitution_table_is_refused_before_the_expression_it_has_none_for() {
    let router = seeded().await;

    // Each row: the case, the operation, the request it sends beside the empty table, and the
    // member the empty table arrives in. Every row ALSO carries an expression the service
    // would refuse on its own — an empty projection, an empty filter, a key condition that
    // dereferences nothing — so a row passing proves the ORDER and not just the sentence.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a batched read's per-table entry",
            "BatchGetItem",
            json!({"RequestItems": {TABLE: {
                "Keys": [{"pk": {"S": "one"}, "sk": {"N": "1"}}],
                "ProjectionExpression": "",
                "ExpressionAttributeNames": {},
            }}}),
            "ExpressionAttributeNames",
        ),
        (
            "a keyed read",
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}},
                   "ProjectionExpression": "", "ExpressionAttributeNames": {}}),
            "ExpressionAttributeNames",
        ),
        (
            "a scan narrowing its result",
            "Scan",
            json!({"TableName": TABLE, "FilterExpression": "",
                   "ExpressionAttributeNames": {}}),
            "ExpressionAttributeNames",
        ),
        (
            "a query stating its key condition",
            "Query",
            json!({"TableName": TABLE, "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {}}),
            "ExpressionAttributeValues",
        ),
        (
            "a transactional read's element",
            "TransactGetItems",
            json!({"TransactItems": [{"Get": {
                "TableName": TABLE, "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}},
                "ProjectionExpression": "", "ExpressionAttributeNames": {},
            }}]}),
            "ExpressionAttributeNames",
        ),
    ];

    for (case, operation, request, member) in rows {
        let stated = refusal(&router, case, operation, request).await;
        assert_eq!(
            stated,
            format!("{member} must not be empty"),
            "case {case:?}: expected the empty table's own sentence, got {stated:?}"
        );
    }

    // The CONTROL: with a names table that DOES define a token, the same empty projection is
    // refused for the projection — so the rows above are the precedence between the two and
    // not the projection check going missing.
    let stated = refusal(
        &router,
        "a names table that defines a token beside an empty projection",
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}},
               "ProjectionExpression": "", "ExpressionAttributeNames": {"#p": "pk"}}),
    )
    .await;
    assert_eq!(
        stated, "Invalid ProjectionExpression: The expression can not be empty;",
        "case a names table that defines a token: expected the projection's own sentence, got \
         {stated:?}"
    );
}

// ===========================================================================
// 3. A key schema's element is named by its position, and a repeat by its roles
// ===========================================================================

/// RULE: the sentence for an element whose key type is not the one its position requires names
/// that position and nothing of the schema that carried it; a schema naming one attribute
/// twice is refused for the repeat.
#[tokio::test]
async fn a_key_schema_refusal_names_the_position_and_not_the_schema() {
    let router = emulator();

    /// A create for `name` whose table key is `table_key`, with `indexes` declared beside it,
    /// one `AttributeDefinition` per attribute either schema names — a definition no schema
    /// uses is its own refusal, so each row declares just what it names — and `spares` more
    /// beside them, for a row whose schema names one attribute twice and would otherwise
    /// declare fewer definitions than it has elements.
    fn create(name: &str, table_key: Value, indexes: Option<(&str, Value)>, spares: usize) -> Value {
        let mut named: Vec<String> = Vec::new();
        let mut collect = |schema: &Value| {
            for element in schema.as_array().into_iter().flatten() {
                let attribute = element["AttributeName"].as_str().unwrap_or_default().to_string();
                if !attribute.is_empty() && !named.contains(&attribute) {
                    named.push(attribute);
                }
            }
        };
        collect(&table_key);
        if let Some((_, declared)) = &indexes {
            for index in declared.as_array().into_iter().flatten() {
                collect(&index["KeySchema"]);
            }
        }
        let definitions: Vec<Value> = named
            .iter()
            .map(|attribute| {
                let attribute_type = if attribute == "sk" { "N" } else { "S" };
                json!({"AttributeName": attribute, "AttributeType": attribute_type})
            })
            .chain((0..spares).map(|which| {
                json!({"AttributeName": format!("spare{which}"), "AttributeType": "S"})
            }))
            .collect();
        let mut request = json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": table_key,
            "AttributeDefinitions": definitions,
        });
        if let Some((member, declared)) = indexes {
            request[member] = declared;
        }
        request
    }

    let hash = |name: &str| json!({"AttributeName": name, "KeyType": "HASH"});
    let range = |name: &str| json!({"AttributeName": name, "KeyType": "RANGE"});

    // Each row: the case, the whole request, and the sentence it earns. The rows span WHICH
    // schema carried the element (the table's own key, a global secondary index's, a local
    // one's), which POSITION was wrong, and whether the defect is the position or a repeated
    // attribute name.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a table key leading with a sort key",
            create("TableLeadingRange", json!([range("sk")]), None, 0),
            "Invalid KeySchema: The first KeySchemaElement is not a HASH key type",
        ),
        (
            "a table key whose second element is a partition key",
            create("TableSecondHash", json!([hash("pk"), hash("alt")]), None, 0),
            "Invalid KeySchema: The second KeySchemaElement is not a RANGE key type",
        ),
        (
            "a global index key leading with a sort key",
            create(
                "GlobalLeadingRange",
                json!([hash("pk")]),
                Some((
                    "GlobalSecondaryIndexes",
                    json!([{"IndexName": "idx", "KeySchema": [range("sk")],
                            "Projection": {"ProjectionType": "ALL"}}]),
                )),
                0,
            ),
            "Invalid KeySchema: The first KeySchemaElement is not a HASH key type",
        ),
        (
            "a local index key whose second element is a partition key",
            create(
                "LocalSecondHash",
                json!([hash("pk"), range("sk")]),
                Some((
                    "LocalSecondaryIndexes",
                    json!([{"IndexName": "idx", "KeySchema": [hash("pk"), hash("alt")],
                            "Projection": {"ProjectionType": "ALL"}}]),
                )),
                0,
            ),
            "Invalid KeySchema: The second KeySchemaElement is not a RANGE key type",
        ),
        (
            "a table key naming one attribute as both of its keys",
            create("TableBothRoles", json!([hash("pk"), range("pk")]), None, 1),
            "Both the Hash Key and the Range Key element in the KeySchema have the same name",
        ),
        (
            "a table key naming one attribute in two partition keys",
            create("TableTwiceHash", json!([hash("pk"), hash("pk")]), None, 1),
            "The KeySchema contains multiple key attributes with the same name",
        ),
        (
            "an index key naming one attribute in two elements",
            create(
                "IndexTwiceHash",
                json!([hash("pk"), range("sk")]),
                Some((
                    "LocalSecondaryIndexes",
                    json!([{"IndexName": "idx", "KeySchema": [hash("pk"), hash("pk")],
                            "Projection": {"ProjectionType": "ALL"}}]),
                )),
                0,
            ),
            "The KeySchema contains multiple key attributes with the same name",
        ),
    ];

    for (case, request, expected) in rows {
        let stated = refusal(&router, case, "CreateTable", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

// ===========================================================================
// 4. A key element carrying the NULL datatype names no key of the schema
// ===========================================================================

/// RULE: a `Key`-shaped member whose element carries the NULL datatype is refused as the key
/// of another type than the schema declares that it is, wherever such a member stands — the
/// schema declares a datatype for every key element it has, and NULL is none of them.
#[tokio::test]
async fn a_key_element_of_the_null_datatype_is_refused_as_the_null_value_it_is() {
    let router = seeded().await;
    const MISMATCH: &str = "The provided key element does not match the schema";

    // Each row: the case, the operation, and the request whose key carries a NULL element —
    // in the partition key, in the sort key, and inside each surface that names a key.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a keyed read's partition key",
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"NULL": true}, "sk": {"N": "1"}}}),
        ),
        (
            "a keyed read's sort key",
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}, "sk": {"NULL": true}}}),
        ),
        (
            "a keyed write's key",
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": {"NULL": true}, "sk": {"N": "1"}}}),
        ),
        (
            "a batched read's key",
            "BatchGetItem",
            json!({"RequestItems": {TABLE: {
                "Keys": [{"pk": {"NULL": true}, "sk": {"N": "1"}}],
            }}}),
        ),
    ];

    for (case, operation, request) in rows {
        let stated = refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, MISMATCH,
            "case {case:?}: expected the key-schema mismatch sentence, got {stated:?}"
        );
    }

    // The CONTROL: the same key in the datatypes the schema declares is read as the key it
    // is, so the rows above are about the NULL datatype and not about the key's shape.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        read["Item"]["pk"], json!({"S": "one"}),
        "case a key in the declared datatypes: expected the item back, got {read}"
    );
}

// ===========================================================================
// 5. A statement's number is reported by its path, or its text is unreadable
// ===========================================================================

/// RULE: a number a statement SPELLS outside the stored domain is reported by its PATH inside
/// the attribute's value, and a text this surface's reader cannot state at all makes the
/// statement one the parser could not read.
#[tokio::test]
async fn a_statements_number_is_reported_by_its_path_inside_the_attributes_value() {
    let router = seeded().await;
    const OVERFLOW: &str =
        "Number overflow. Attempting to store a number with magnitude larger than supported range";
    const UNREADABLE: &str = "Statement wasn't well formed, can't be processed: ";

    // Each row: the case, the statement, and the path the refusal names — `root` for a value
    // standing at the root of the attribute's own value, a dotted member for one inside a
    // nested document, and an index for a member of a collection.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a scalar the insert's tuple holds",
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 2, 'amt': 1e126}}"),
            "root",
        ),
        (
            "a member of a document the tuple holds",
            format!(
                "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 2, 'm': {{'x': 1e126}}}}"
            ),
            "root.x",
        ),
        (
            "a member of a document two levels down",
            format!(
                "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 2, \
                 'm': {{'inner': {{'deep': 1e126}}}}}}"
            ),
            "root.inner.deep",
        ),
        (
            "the second member of a list the tuple holds",
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 2, 'l': [1, 1e126]}}"),
            "root[1]",
        ),
        (
            "a scalar an update assigns",
            format!("UPDATE \"{TABLE}\" SET amt = 1e126 WHERE pk = 'one' AND sk = 1"),
            "root",
        ),
        (
            "a member of a list an update assigns",
            format!("UPDATE \"{TABLE}\" SET l = [1e126] WHERE pk = 'one' AND sk = 1"),
            "root[0]",
        ),
    ];

    for (case, statement, path) in rows {
        let stated = refusal(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            stated,
            format!("{OVERFLOW} under {path}"),
            "case {case:?}: expected the overflow reported under {path:?}, got {stated:?}"
        );
    }

    // A literal whose exponent this surface's own 32-bit reader cannot state is no number the
    // scanner could read, so the statement is the one it could not read — at the bottom of
    // that integer, one past its top, and far past any integer.
    for (case, exponent) in [
        ("at the bottom of that integer", "-2147483648"),
        ("one past its top", "2147483648"),
        ("far past any integer", "99999999999999999999"),
    ] {
        let stated = refusal(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement":
                   format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 1e{exponent}}}")}),
        )
        .await;
        assert_eq!(
            stated, UNREADABLE,
            "case {case:?}: expected the statement the parser could not read, got {stated:?}"
        );
    }

    // The CONTROL: a number INSIDE the documented range is stored, so the rows above are the
    // domain being left and not every exponent being refused.
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement":
               format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 2, 'amt': 1e125}}")}),
    )
    .await;
}

// ===========================================================================
// 6. One envelope states at most the clauses this service reports
// ===========================================================================

/// RULE: the `<N> validation error(s) detected: ` envelope states no more clauses than this
/// service reports, and the count it opens with is the number of clauses behind it.
#[tokio::test]
async fn one_envelope_counts_exactly_the_clauses_it_states() {
    let router = emulator();

    // Each row: how many index declarations carry no member at all — each such element breaks
    // the bounds of both members its shape requires, so the clause count grows with the list
    // until the envelope's own ceiling is reached.
    for count in [1usize, 2, 5, 12] {
        let indexes: Value = Value::Array(
            (0..count)
                .map(|_| json!({"Projection": {"ProjectionType": "ALL"}}))
                .collect(),
        );
        let stated = refusal(
            &router,
            &format!("a create declaring {count} index elements with no members"),
            "CreateTable",
            json!({
                "TableName": format!("Counted{count}"),
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "GlobalSecondaryIndexes": indexes,
            }),
        )
        .await;
        let (stated_count, clauses) = stated
            .split_once(" validation error")
            .map(|(count, rest)| {
                (
                    count.to_string(),
                    rest.split_once(": ").map_or(0, |(_, tail)| {
                        tail.split("; ").count()
                    }),
                )
            })
            .unwrap_or_default();
        assert_eq!(
            stated_count,
            clauses.to_string(),
            "case {count} index elements with no members: the envelope's count must be the \
             number of clauses behind it, got {stated:?}"
        );
        assert!(
            clauses <= 10,
            "case {count} index elements with no members: expected at most 10 clauses, got \
             {clauses} in {stated:?}"
        );
    }
}
