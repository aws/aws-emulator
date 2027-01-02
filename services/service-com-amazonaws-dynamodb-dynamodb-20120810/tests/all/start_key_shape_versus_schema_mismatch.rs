// SPDX-License-Identifier: CC0-1.0

//! WHERE the line runs between a resume token a read can resume from and one it cannot.
//!
//! RULE: a refusal of an `ExclusiveStartKey` that is no key of the schema being paged states the
//! fixed invalid-token verdict and nothing else
//!
//! > "The provided starting key is invalid"
//!
//! however the token differs from that schema: one naming an attribute
//! that schema declares no key for (a spare attribute beside the key included), one SHORT of an
//! element it declares, one naming only its key attributes while stating one of them in a type
//! other than the table's `AttributeDefinitions` declare for it, and one that states no element
//! at all. Both reads state it, for a cursor of the table's own order and for an INDEX cursor
//! alike: a caller does not compose a resume token, so what it is told is the CLASS of the fault
//! (the token is no key of the schema it was read through) and never which element of which key
//! schema the service compared it against, so no attribute, type or index name reaches the
//! message.
//!
//! The rows span what the rule generalises over: whether the schema declares ONE key attribute
//! or two, WHICH element the token is short of or types against the schema, the declared and
//! supplied type pair (`S` against `N`, `N` against `S`, and a scalar against a set), the
//! shapes that state no element of the schema at all, the read carrying the token (`Query` and
//! `Scan`) and the `Select` it asks for (the projection each read defaults to, and the `COUNT`
//! that projects nothing). Each row asserts the WHOLE message, and that nothing of the token
//! stands in it.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and each table is waited for by POLLING the reader for the status the clock owes
//! it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// AWS's whole refusal of a token that is no key of the schema being paged, written out here
/// as a literal rather than read off the crate under test so the WORDING is what these rows are
/// held to.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// The verdict that refusal opens with, which is the whole of every row's message.
const START_KEY_VERDICT: &str = START_KEY_INVALID;

/// The clause the key schema states for a key that is not the one it declares, which this
/// refusal does NOT state — it is what a `Key`-shaped member earns instead.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The table of ONE key attribute (`pk`, declared `S`).
const SOLO: &str = "CursorShapeSolo";

/// The table of TWO (`pk` `S` HASH, `sk` `N` RANGE).
const PAIR: &str = "CursorShapePair";

/// That table's global secondary index (`gpk` `S` HASH), whose cursor carries the index's key
/// attribute beside the table's own two.
const INDEX: &str = "ByGpk";

/// The `Select` values every row is driven under: the projection each read defaults to, and the
/// `COUNT` that projects nothing at all — a token is read through the schema either way.
const SELECTS: [Option<&str>; 2] = [None, Some("COUNT")];

/// Create both tables and seed one item in each, so a token that IS a key of the schema has
/// somewhere to resume from and the refusals below are about the token and not about the table.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": SOLO,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": PAIR,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the single-key table", SOLO).await;
    describe_when_active(&router, "the composite table", PAIR).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": SOLO, "Item": {"pk": {"S": "one"}}}),
    )
    .await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": PAIR,
            "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}, "gpk": {"S": "g"}},
        }),
    )
    .await;
    router
}

/// One row: the token a read carries, and the schema it is read through.
struct Row {
    case: &'static str,
    table: &'static str,
    /// The index the read pages, where it pages one.
    index: Option<&'static str>,
    /// The partition a `Query`'s key condition selects, named for the schema being paged.
    partition: (&'static str, Value),
    token: Value,
}

impl Row {
    /// The whole message `operation` states for this token: the fixed invalid-token verdict
    /// and the defect class's phrase behind it.
    fn stated_by(&self, _operation: &str) -> String {
        START_KEY_INVALID.to_string()
    }
}

fn rows() -> Vec<Row> {
    let solo_partition = ("pk", json!({"S": "one"}));
    let pair_partition = ("pk", json!({"S": "one"}));
    let index_partition = ("gpk", json!({"S": "g"}));
    vec![
        // A schema of ONE key attribute: the token is that attribute or it is no key at all.
        Row {
            case: "a single-key schema, the key attribute declared S carried as a number",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"pk": {"N": "1"}}),
        },
        Row {
            case: "a single-key schema, the key attribute carried as a string set",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"pk": {"SS": ["one"]}}),
        },
        Row {
            case: "a single-key schema, no attribute at all",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({}),
        },
        Row {
            case: "a single-key schema, an attribute it declares no key for",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"other": {"S": "one"}}),
        },
        Row {
            case: "a single-key schema, a spare attribute beside the key",
            table: SOLO,
            index: None,
            partition: solo_partition,
            token: json!({"pk": {"S": "one"}, "spare": {"S": "x"}}),
        },
        // A COMPOSITE schema: a token short of one of its two elements is no key of it, and a
        // token carrying both with one typed against the schema is the mismatch.
        Row {
            case: "a composite schema, the sort key declared N carried as a string",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
        },
        Row {
            case: "a composite schema, the partition key declared S carried as a number",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"N": "1"}, "sk": {"N": "1"}}),
        },
        Row {
            case: "a composite schema, the sort key carried as a number set",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"NS": ["1"]}}),
        },
        Row {
            case: "a composite schema, the sort key left out",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}}),
        },
        Row {
            case: "a composite schema, the partition key left out",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"sk": {"N": "1"}}),
        },
        Row {
            case: "a composite schema, a third attribute beside both keys",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
        },
        Row {
            case: "a composite schema, no attribute at all",
            table: PAIR,
            index: None,
            partition: pair_partition,
            token: json!({}),
        },
        // An INDEX cursor carries both schemas' key attributes, so one short of an element is
        // no cursor of that index at all.
        Row {
            case: "an index cursor short of the table's sort key",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition.clone(),
            token: json!({"gpk": {"S": "g"}, "pk": {"S": "one"}}),
        },
        Row {
            case: "an index cursor carrying only the index's own key",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition.clone(),
            token: json!({"gpk": {"S": "g"}}),
        },
        Row {
            case: "an index cursor carrying an attribute neither schema declares",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition,
            token: json!({"gpk": {"S": "g"}, "pk": {"S": "one"}, "sk": {"N": "1"},
                          "spare": {"S": "x"}}),
        },
    ]
}

#[tokio::test]
async fn a_token_that_is_no_key_of_the_paged_schema_states_the_verdict_and_its_reason() {
    let router = seeded().await;

    for row in rows() {
        for operation in ["Query", "Scan"] {
            for select in SELECTS {
                let case = format!(
                    "{} on {operation} with Select {}",
                    row.case,
                    select.unwrap_or("absent")
                );
                let mut request = json!({
                    "TableName": row.table,
                    "ExclusiveStartKey": row.token.clone(),
                });
                if let Some(index) = row.index {
                    request["IndexName"] = json!(index);
                }
                if let Some(select) = select {
                    request["Select"] = json!(select);
                }
                if operation == "Query" {
                    let (attribute, value) = &row.partition;
                    request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                    request["ExpressionAttributeValues"] = json!({":p": value.clone()});
                }
                let (status, body) = call(&router, operation, request).await;
                let answered = message(&body);
                let expected = row.stated_by(operation);
                assert_eq!(
                    (status, error_code(&body).as_str(), answered.as_str()),
                    (400, "ValidationException", expected.as_str()),
                    "case {case:?}: expected the refusal {expected:?}, got {status} with {body}"
                );
                // The message is fixed text for the class: nothing the token named reaches it,
                // and the verdict stands alone — the phrase the key schema states for a key it
                // does not declare belongs to the member that ADDRESSES an item, not to a token.
                assert!(
                    answered == START_KEY_VERDICT && !answered.contains(KEY_SCHEMA_MISMATCH),
                    "case {case:?}: the refusal states {START_KEY_VERDICT:?} alone, without \
                     {KEY_SCHEMA_MISMATCH:?}, got {answered:?}"
                );
                for named in ["pk", "sk", "gpk", "spare", "other", INDEX] {
                    assert!(
                        !answered.contains(named),
                        "case {case:?}: the refusal must not name {named:?}, got {answered:?}"
                    );
                }
            }
        }
    }

    // The control: a token that carries every key attribute of the schema being paged in the
    // type that schema declares pages the read instead of earning either sentence, so the rows
    // above are about the token's shape and type and not about the call.
    for (case, request) in [
        (
            "the single-key table's own key",
            json!({"TableName": SOLO, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}}}),
        ),
        (
            "the composite table's own key",
            json!({"TableName": PAIR, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
        ),
        (
            "the index's key beside the table's",
            json!({"TableName": PAIR, "IndexName": INDEX, "Select": "COUNT",
                   "ExclusiveStartKey": {"gpk": {"S": "g"}, "pk": {"S": "one"},
                                         "sk": {"N": "1"}}}),
        ),
    ] {
        let page = ok(&router, "Scan", request).await;
        assert_eq!(
            page["Count"],
            json!(0),
            "case {case:?}: the page resumes strictly after the only item, got {page}"
        );
    }
}
