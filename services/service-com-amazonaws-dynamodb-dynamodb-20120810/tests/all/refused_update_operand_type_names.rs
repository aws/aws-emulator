// SPDX-License-Identifier: CC0-1.0

//! The type name a REFUSED update operand is reported under, and the item such a refusal
//! leaves behind.
//!
//! RULE under test: an `ADD` or `DELETE` whose value operand is of a type that operator is
//! not defined over — "The ADD action only supports Number and set data types", "The DELETE
//! action only supports set data types" (`UpdateItem$UpdateExpression`) — is refused
//! `ValidationException` (HTTP 400) with the clause `Incorrect operand type for operator or
//! function; operator: <OP>, operand type: <TYPE>, typeSet: <SET>`, in which `<TYPE>` is the
//! name DynamoDB PUBLISHES for the operand's type in this clause. That vocabulary is a
//! catalogue, not one rendering of the type's name: the binary scalar is published as
//! `Binary` while a string is `STRING`, a number `NUMBER`, a map `MAP`, a list `LIST`, a null
//! `NULL` and a boolean `BOOL`. The refusal is a fact of the REQUEST — the operator and the
//! operand's type — so it is the same clause whatever the addressed attribute holds, and the
//! item is left exactly as it stood.
//!
//! Rows differ along what the rule generalises over: the operand's TYPE (every scalar and
//! document type either operator refuses), the OPERATOR that refused it, and the type the
//! addressed attribute already holds (a binary set, a string set, a number set, a number) —
//! so the published name follows the operand and nothing else. `operand_type_vocabulary`
//! pins the same catalogue over the two surfaces that read an `UpdateExpression`; this suite
//! pins it against stored values of each set type together with the absence of any effect.
//!
//! Every call is driven over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The table every row addresses: one string partition key.
const TABLE: &str = "RefusedOperandTypes";

/// The item every row addresses.
fn key() -> Value {
    json!({"pk": {"S": "k1"}})
}

/// The stored item every row is refused against: one attribute of each set type and one
/// number, so a row can address an attribute of the kind its operator serves.
fn stored() -> Value {
    json!({
        "pk": {"S": "k1"},
        "bs": {"BS": ["AQI=", "AwQ="]},
        "ss": {"SS": ["a", "b"]},
        "ns": {"NS": ["1", "2"]},
        "n": {"N": "7"},
    })
}

/// A table holding that item.
async fn seeded() -> smithy_server_runtime::MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": stored()}),
    )
    .await;
    router
}

/// The item as the table serves it now.
async fn read_back(router: &smithy_server_runtime::MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": key(), "ConsistentRead": true}),
    )
    .await["Item"]
        .clone()
}

/// One row: the operator the expression writes, the attribute it addresses, the operand it
/// is given, the name the clause must publish for that operand's type, and the type set the
/// clause names.
struct Row {
    case: &'static str,
    operator: &'static str,
    path: &'static str,
    operand: Value,
    published: &'static str,
    type_set: &'static str,
}

/// The ADD-operand and DELETE-operand type-set tokens, which stay in upper snake case
/// whichever type was refused.
const ADD_TYPE_SET: &str = "ALLOWED_FOR_ADD_OPERAND";
const DELETE_TYPE_SET: &str = "ALLOWED_FOR_DELETE_OPERAND";

/// The rows: every type either operator refuses, against a stored attribute of the kind that
/// operator serves.
fn rows() -> Vec<Row> {
    vec![
        // The binary scalar, against a stored binary set — the shape a caller writes when it
        // means to subtract one member from a set.
        Row {
            case: "DELETE given a binary scalar against a binary set",
            operator: "DELETE",
            path: "bs",
            operand: json!({"B": "AQI="}),
            published: "Binary",
            type_set: DELETE_TYPE_SET,
        },
        Row {
            case: "DELETE given a binary scalar against a string set",
            operator: "DELETE",
            path: "ss",
            operand: json!({"B": "AQI="}),
            published: "Binary",
            type_set: DELETE_TYPE_SET,
        },
        Row {
            case: "ADD given a binary scalar against a number",
            operator: "ADD",
            path: "n",
            operand: json!({"B": "AQI="}),
            published: "Binary",
            type_set: ADD_TYPE_SET,
        },
        // And the other published names, so the catalogue is read per type rather than
        // upper-cased or mixed-cased throughout.
        Row {
            case: "DELETE given a string against a string set",
            operator: "DELETE",
            path: "ss",
            operand: json!({"S": "a"}),
            published: "STRING",
            type_set: ADD_TYPE_SET,
        },
        Row {
            case: "DELETE given a number against a number set",
            operator: "DELETE",
            path: "ns",
            operand: json!({"N": "1"}),
            published: "NUMBER",
            type_set: ADD_TYPE_SET,
        },
        Row {
            case: "DELETE given a map against a binary set",
            operator: "DELETE",
            path: "bs",
            operand: json!({"M": {"inner": {"S": "v"}}}),
            published: "MAP",
            type_set: DELETE_TYPE_SET,
        },
        Row {
            case: "DELETE given a list against a number set",
            operator: "DELETE",
            path: "ns",
            operand: json!({"L": [{"S": "v"}]}),
            published: "LIST",
            type_set: DELETE_TYPE_SET,
        },
        Row {
            case: "ADD given a null against a number",
            operator: "ADD",
            path: "n",
            operand: json!({"NULL": true}),
            published: "NULL",
            type_set: ADD_TYPE_SET,
        },
        Row {
            case: "ADD given a boolean against a number",
            operator: "ADD",
            path: "n",
            operand: json!({"BOOL": true}),
            published: "BOOL",
            type_set: ADD_TYPE_SET,
        },
    ]
}

#[tokio::test]
async fn a_refused_update_operand_names_its_published_type_and_changes_nothing() {
    let router = seeded().await;
    let before = read_back(&router).await;

    for row in rows() {
        let case = row.case;
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({
                "TableName": TABLE,
                "Key": key(),
                "UpdateExpression": format!("{} {} :v", row.operator, row.path),
                "ExpressionAttributeValues": {":v": row.operand.clone()},
            }),
        )
        .await;
        let expected = format!(
            "1 validation error detected: Invalid UpdateExpression: Incorrect operand type for \
             operator or function; operator: {}, operand type: {}, typeSet: {}",
            row.operator, row.published, row.type_set
        );
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
        // The item is untouched: a refusal applies none of the update it refused.
        let after = read_back(&router).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update leaves the item as it stood, got {after}"
        );
    }
}

#[tokio::test]
async fn the_published_name_is_not_the_union_member_tag_or_a_cased_variant_of_it() {
    let router = seeded().await;

    // The boundary, per type: the clause publishes neither the `AttributeValue` union member
    // tag (`B`, `S`, `M`) nor the other casing of the published name — `BINARY` for the
    // binary scalar, `String`/`Number` for the two whose published names are upper-cased.
    for (case, operand, published, refused_renderings) in [
        (
            "a binary scalar",
            json!({"B": "AQI="}),
            "Binary",
            vec!["BINARY", "B", "binary"],
        ),
        (
            "a string",
            json!({"S": "a"}),
            "STRING",
            vec!["String", "S", "string"],
        ),
        (
            "a number",
            json!({"N": "1"}),
            "NUMBER",
            vec!["Number", "N", "number"],
        ),
    ] {
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({
                "TableName": TABLE,
                "Key": key(),
                "UpdateExpression": "DELETE ss :v",
                "ExpressionAttributeValues": {":v": operand},
            }),
        )
        .await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        assert!(
            stated.contains(&format!("operand type: {published},")),
            "case {case:?}: expected the published name {published:?}, got {stated:?}"
        );
        for rendering in refused_renderings {
            assert!(
                !stated.contains(&format!("operand type: {rendering},")),
                "case {case:?}: expected {published:?}, got the {rendering:?} rendering in \
                 {stated:?}"
            );
        }
    }
}
