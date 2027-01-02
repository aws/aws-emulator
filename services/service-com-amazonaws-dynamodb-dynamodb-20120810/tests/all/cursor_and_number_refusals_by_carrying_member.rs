// SPDX-License-Identifier: CC0-1.0

//! Two refusal templates held to their halves: what a resume token that is no key of the schema
//! being paged is told, and what a text an `N` carries that denotes no number is told.
//!
//! The rules, each one level above the cases that were recorded (one plain-table cursor short of
//! a key attribute, one index cursor short of the index sort key, one condition value and one
//! `GetItem` key carrying one malformed text):
//!
//! 1. an `ExclusiveStartKey` that is no key of the schema being paged — HOWEVER it differs from
//!    that schema — is refused `ValidationException` (400) whose message is the fixed
//!    invalid-token verdict, "The provided starting key is invalid", and nothing else: the whole
//!    message
//!    is fixed text for that class, so neither the attribute, nor the schema's own key, nor the
//!    index being paged reaches it. Which paged read carries the token and which projection it
//!    asks for change nothing, because the token is read through the key schema before any of
//!    that is applied.
//! 2. a text an `N` carries that denotes no number at all is refused `ValidationException` (400)
//!    with the fixed sentence "The parameter cannot be converted to a numeric value", the `: `
//!    separator belonging to it, and the text the request sent behind that separator; only the
//!    ENVELOPE differs by the member that carried the value — a member a write states its intent
//!    through carries the `<N> validation error(s) detected: ` envelope, and a member a read is
//!    pointed at states the clause alone. A text that denotes a number too large to store is a
//!    different class and draws the magnitude sentence instead, which echoes nothing.
//!
//! Rule 1's rows span the schema being paged (a SIMPLE key schema, a composite one and a global
//! secondary index), how the token differs from it (an attribute the schema declares no key for, a
//! declared element left out, an element in another type than declared, a spare attribute beside
//! the key, no attribute at all), the read that carries it and the `Select` it asks for. Rule 2's
//! rows span the form of the text and the member that carried it: a key of a write, a condition
//! value, an update value, an attribute of a written item, a key of a read, a filter value and a
//! batched key. Each half carries a control that is SERVED, so neither passes by refusing
//! everything.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front doors
//! use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The WHOLE refusal a token that is no key of the schema being paged earns, written out here as
/// a literal rather than read off the crate under test, so the wording is what these rows are held
/// to: the fixed invalid-token verdict, and nothing behind it.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// The fixed half of the numeric-conversion template, the separator that introduces the text
/// included.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value: ";

/// The envelope a clause about a value a WRITTEN member carried is stated in.
const ENVELOPE: &str = "1 validation error detected: ";

/// The sentence a text that denotes a number of too great a magnitude earns instead of the
/// conversion sentence — a different class, which echoes nothing of the request.
const NUMBER_OVERFLOW: &str =
    "Number overflow. Attempting to store a number with magnitude larger than supported range";

/// A table whose primary key is ONE attribute, so a token can fail to be that key without an
/// element being missing.
const SIMPLE_TABLE: &str = "CarriedMemberSimpleKey";

/// A table whose primary key is composite, carrying a global secondary index of its own composite
/// key, so a cursor can be short of either schema's element.
const COMPOSITE_TABLE: &str = "CarriedMemberCompositeKey";

/// That table's global secondary index: `tenant` HASH, `rank` RANGE.
const GLOBAL_INDEX: &str = "ByTenantRank";

/// Create both tables and seed one item each, so a resumed page would have somewhere to resume
/// from and the refusals below are about the token rather than about an empty table.
async fn seed_tables(router: &MultiServiceRouter) {
    create_active_table(router, SIMPLE_TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": COMPOSITE_TABLE,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "tenant", "AttributeType": "S"},
                {"AttributeName": "rank", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": GLOBAL_INDEX,
                "KeySchema": [
                    {"AttributeName": "tenant", "KeyType": "HASH"},
                    {"AttributeName": "rank", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, "the composite table", COMPOSITE_TABLE).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": SIMPLE_TABLE, "Item": {"pk": {"S": "one"}}}),
    )
    .await;
    ok(
        router,
        "PutItem",
        json!({
            "TableName": COMPOSITE_TABLE,
            "Item": {"pk": {"S": "one"}, "sk": {"N": "1"},
                     "tenant": {"S": "OPEN"}, "rank": {"N": "2"}},
        }),
    )
    .await;
}

/// One cursor row: the schema a read pages, the token it carries, and — for the reads that state
/// a key condition — the partition that condition selects.
struct Cursor {
    case: &'static str,
    table: &'static str,
    index: Option<&'static str>,
    /// The partition a `Query` selects, named for the schema being paged; `None` where this row
    /// is driven by `Scan` alone.
    partition: Option<(&'static str, Value)>,
    token: Value,
}

/// The cursor rows: every way a token can fail to be the key of the schema it is read through,
/// over the three schemas.
///
/// A `Query` whose condition pins EVERY element of the key schema it reads can return at most one
/// row and is refused for not being restartable whatever token it carries, which is a rule of its
/// own: the rows on the SIMPLE schema are therefore driven by `Scan`, whose projection cannot pin
/// a key, while the composite rows are driven by both reads.
fn cursors() -> Vec<Cursor> {
    let table_partition = ("pk", json!({"S": "one"}));
    let index_partition = ("tenant", json!({"S": "OPEN"}));
    vec![
        Cursor {
            case: "a simple key schema, an attribute it declares no key for",
            table: SIMPLE_TABLE,
            index: None,
            partition: None,
            token: json!({"nope": {"S": "one"}}),
        },
        Cursor {
            case: "a simple key schema, its key in another type than declared",
            table: SIMPLE_TABLE,
            index: None,
            partition: None,
            token: json!({"pk": {"N": "1"}}),
        },
        Cursor {
            case: "a simple key schema, a spare attribute beside its key",
            table: SIMPLE_TABLE,
            index: None,
            partition: None,
            token: json!({"pk": {"S": "one"}, "spare": {"S": "x"}}),
        },
        Cursor {
            case: "a simple key schema, no attribute at all",
            table: SIMPLE_TABLE,
            index: None,
            partition: None,
            token: json!({}),
        },
        Cursor {
            case: "a composite key schema, the sort key left out",
            table: COMPOSITE_TABLE,
            index: None,
            partition: Some(table_partition.clone()),
            token: json!({"pk": {"S": "one"}}),
        },
        Cursor {
            case: "a composite key schema, the partition key left out",
            table: COMPOSITE_TABLE,
            index: None,
            partition: Some(table_partition.clone()),
            token: json!({"sk": {"N": "1"}}),
        },
        Cursor {
            case: "a composite key schema, the sort key in another type than declared",
            table: COMPOSITE_TABLE,
            index: None,
            partition: Some(table_partition.clone()),
            token: json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
        },
        Cursor {
            case: "a global index, the index sort key left out",
            table: COMPOSITE_TABLE,
            index: Some(GLOBAL_INDEX),
            partition: Some(index_partition.clone()),
            token: json!({"tenant": {"S": "OPEN"}, "pk": {"S": "one"}, "sk": {"N": "1"}}),
        },
        Cursor {
            case: "a global index, the table's sort key left out",
            table: COMPOSITE_TABLE,
            index: Some(GLOBAL_INDEX),
            partition: Some(index_partition.clone()),
            token: json!({"tenant": {"S": "OPEN"}, "rank": {"N": "2"}, "pk": {"S": "one"}}),
        },
        Cursor {
            case: "a global index, an attribute neither schema declares a key for",
            table: COMPOSITE_TABLE,
            index: Some(GLOBAL_INDEX),
            partition: Some(index_partition),
            token: json!({"nope": {"S": "one"}}),
        },
    ]
}

/// The projections a cursor row is driven under: the one each read defaults to, the `COUNT` that
/// projects nothing, the whole item, and a named projection — the token is read through the key
/// schema whichever of them the read asks for.
const PROJECTIONS: [Option<&str>; 4] = [
    None,
    Some("COUNT"),
    Some("ALL_ATTRIBUTES"),
    Some("SPECIFIC_ATTRIBUTES"),
];

/// RULE 1: a token that is no key of the schema being paged earns the invalid-token sentence and
/// nothing behind it, from either paged read and under every projection.
#[tokio::test]
async fn a_cursor_that_is_no_key_of_the_paged_schema_states_the_fixed_sentence() {
    let router = emulator();
    seed_tables(&router).await;

    for cursor in cursors() {
        let reads: Vec<&str> = if cursor.partition.is_some() {
            vec!["Scan", "Query"]
        } else {
            vec!["Scan"]
        };
        for read in reads {
            for projection in PROJECTIONS {
                let case = format!(
                    "{} on {read} with Select {}",
                    cursor.case,
                    projection.unwrap_or("absent")
                );
                let mut request = json!({
                    "TableName": cursor.table,
                    "ExclusiveStartKey": cursor.token.clone(),
                });
                if let Some(index) = cursor.index {
                    request["IndexName"] = json!(index);
                }
                if let Some(projection) = projection {
                    request["Select"] = json!(projection);
                    if projection == "SPECIFIC_ATTRIBUTES" {
                        request["ProjectionExpression"] = json!("pk");
                    }
                }
                if read == "Query" {
                    let (attribute, value) = cursor
                        .partition
                        .clone()
                        .expect("a Query row states the partition its condition selects");
                    request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                    request["ExpressionAttributeValues"] = json!({":p": value});
                }
                let (status, body) = call(&router, read, request).await;
                let stated = message(&body);
                assert_eq!(
                    (status, error_code(&body).as_str(), stated.as_str()),
                    (400, "ValidationException", START_KEY_INVALID),
                    "case {case:?}: expected the refusal {START_KEY_INVALID:?}, got {status} \
                     with {body}"
                );
                // The whole message is fixed text, so nothing the token named and nothing the
                // schema declares reaches it.
                for named in ["pk", "sk", "tenant", "rank", "nope", "spare", GLOBAL_INDEX] {
                    assert!(
                        !stated.contains(named),
                        "case {case:?}: the refusal must not name {named:?}, got {stated:?}"
                    );
                }
            }
        }
    }

    // The control: a token that IS the key of the schema being paged pages the read instead of
    // earning that sentence, so the rows above are about the token and not about the call.
    for (case, request) in [
        (
            "the simple schema's own key",
            json!({"TableName": SIMPLE_TABLE, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}}}),
        ),
        (
            "the composite schema's own key",
            json!({"TableName": COMPOSITE_TABLE, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
        ),
        (
            "the index's key beside the table's",
            json!({"TableName": COMPOSITE_TABLE, "IndexName": GLOBAL_INDEX, "Select": "COUNT",
                   "ExclusiveStartKey": {"tenant": {"S": "OPEN"}, "rank": {"N": "2"},
                                         "pk": {"S": "one"}, "sk": {"N": "1"}}}),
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

/// The table rule 2's rows address: a string partition key and a NUMBER sort key, so a malformed
/// `N` can arrive as a key as well as as a value an expression substitutes.
const NUMBER_TABLE: &str = "CarriedMemberNumberText";

/// One surface a malformed `N` arrives on: the operation, the request carrying the text, and
/// whether the member that carried it is one a write states its intent through (which is what
/// decides the envelope).
struct Surface {
    case: &'static str,
    operation: &'static str,
    /// The request this surface sends for `text`.
    request: fn(&str) -> Value,
    enveloped: bool,
}

/// The surfaces: the members a WRITE states its intent through, and the members a READ is pointed
/// at, each carrying the text at a different position.
fn surfaces() -> Vec<Surface> {
    vec![
        Surface {
            case: "the key of a write",
            operation: "UpdateItem",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "Key": {"pk": {"S": "a"}, "sk": {"N": text}},
                       "UpdateExpression": "SET v = :v",
                       "ExpressionAttributeValues": {":v": {"S": "x"}}})
            },
            enveloped: true,
        },
        Surface {
            case: "the key of a delete",
            operation: "DeleteItem",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "Key": {"pk": {"S": "a"}, "sk": {"N": text}}})
            },
            enveloped: true,
        },
        Surface {
            case: "a value a condition expression substitutes",
            operation: "UpdateItem",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "UpdateExpression": "SET v = :v",
                       "ConditionExpression": "attribute_not_exists(n) OR n < :cond",
                       "ExpressionAttributeValues": {":v": {"S": "x"}, ":cond": {"N": text}}})
            },
            enveloped: true,
        },
        Surface {
            case: "a value an update expression writes",
            operation: "UpdateItem",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "UpdateExpression": "SET n = :v",
                       "ExpressionAttributeValues": {":v": {"N": text}}})
            },
            enveloped: true,
        },
        Surface {
            case: "an attribute of a written item",
            operation: "PutItem",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "n": {"N": text}}})
            },
            enveloped: true,
        },
        Surface {
            case: "the key of a read",
            operation: "GetItem",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "Key": {"pk": {"S": "a"}, "sk": {"N": text}}})
            },
            enveloped: false,
        },
        Surface {
            case: "a key of a batched read",
            operation: "BatchGetItem",
            request: |text| {
                json!({"RequestItems": {
                    NUMBER_TABLE: {"Keys": [{"pk": {"S": "a"}, "sk": {"N": text}}]},
                }})
            },
            enveloped: false,
        },
        Surface {
            case: "a value a filter expression substitutes",
            operation: "Scan",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "FilterExpression": "n < :cond",
                       "ExpressionAttributeValues": {":cond": {"N": text}}})
            },
            enveloped: false,
        },
        Surface {
            case: "an operand of a key condition",
            operation: "Query",
            request: |text| {
                json!({"TableName": NUMBER_TABLE,
                       "KeyConditionExpression": "pk = :p AND sk = :s",
                       "ExpressionAttributeValues": {":p": {"S": "a"}, ":s": {"N": text}}})
            },
            enveloped: false,
        },
    ]
}

/// The forms a text that denotes no number takes: no characters at all, the blank between
/// characters, a word, a sign with no digits, two decimal points, a hexadecimal spelling, an
/// exponent with no mantissa.
const UNREADABLE: [&str; 7] = ["", " ", "abc", "-", "1.2.3", "0x10", "e2"];

/// RULE 2: the conversion sentence names the text the request sent, on every member a malformed
/// `N` arrives on; only the envelope follows the member.
#[tokio::test]
async fn the_numeric_conversion_sentence_names_the_text_the_carrying_member_held() {
    let router = emulator();
    create_active_table(
        &router,
        NUMBER_TABLE,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;

    for surface in surfaces() {
        for text in UNREADABLE {
            let case = format!("the text {text:?} as {}", surface.case);
            let expected = if surface.enveloped {
                format!("{ENVELOPE}{NOT_NUMERIC}{text}")
            } else {
                format!("{NOT_NUMERIC}{text}")
            };
            let (status, body) = call(&router, surface.operation, (surface.request)(text)).await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str(), stated.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?} on {}: expected {expected:?}, got {status} with {body}",
                surface.operation
            );
        }

        // A text that denotes a number of too great a magnitude is the OTHER class: the exponent
        // ceiling the Developer Guide publishes under "Service, Account, and Table Quotas" is
        // 9.9999999999999999999999999999999999999E+125, so one past that bound draws the
        // magnitude sentence, which echoes nothing of the request.
        let case = format!("a number past the exponent ceiling as {}", surface.case);
        let expected = if surface.enveloped {
            format!("{ENVELOPE}{NUMBER_OVERFLOW}")
        } else {
            NUMBER_OVERFLOW.to_string()
        };
        let (status, body) = call(&router, surface.operation, (surface.request)("1e126")).await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} on {}: expected {expected:?}, got {status} with {body}",
            surface.operation
        );

        // The control: a number AT that ceiling is read on every one of those members, so the
        // refusals above are about the text and not about the request around it.
        let case = format!("a number at the exponent ceiling as {}", surface.case);
        let (status, body) = call(&router, surface.operation, (surface.request)("1e125")).await;
        assert_eq!(
            status,
            200,
            "case {case:?} on {}: it is served, got {status} with {body}",
            surface.operation
        );
    }
}
