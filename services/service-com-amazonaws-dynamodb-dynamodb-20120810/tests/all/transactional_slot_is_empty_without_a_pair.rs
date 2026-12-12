// SPDX-License-Identifier: CC0-1.0

//! That a slot of a transactional read whose read came to NO name-value pair states WHY in the
//! shape of its `ItemResponse`, driven end to end over the wire.
//!
//! RULE under test: an `ItemResponse` carries one optional `Item` member and nothing else
//! (`smithy_query(query="shape", shape="ItemResponse")`), holding the pairs that slot's read
//! projected to, and which reads leave it out is decided per reader of that envelope:
//! `TransactGetItems` leaves it out wherever the get came to NO pair, so an item whose projection
//! named no location of it and a key that held no item alike are the `ItemResponse` with nothing
//! in it, while the PartiQL read transaction leaves it out only where the statement's key held NO
//! ITEM — a row it matched and projected nothing of carries the member present and empty.
//!
//! The rows differ along what the rule generalises over: why the read came to no pair (a key that
//! holds no item, an attribute the item does not hold, that attribute behind an alias, a path
//! into a map that holds nothing there, a path past the end of a stored list, a path through a
//! scalar, several such paths at once), each read beside a projection that DOES come to a pair,
//! and both readers that answer in that envelope (`TransactGetItems` and the PartiQL read
//! transaction).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every read below addresses, named in lower case so a PartiQL statement can address
/// it unquoted.
const TABLE: &str = "emptyslotwithoutpair";

/// The stored item the projections are applied to: attributes of several shapes, so a path can
/// come to nothing inside a map, past the end of a list and through a scalar.
fn stored_item() -> Value {
    json!({
        "pk": {"S": "seed"},
        "note": {"S": "hello"},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "parts": {"L": [{"S": "zero"}, {"S": "one"}]},
    })
}

/// A second item under its own key: "Transaction requests cannot include multiple operations on
/// one item", so a slot read BESIDE another addresses its own key.
fn neighbour_item() -> Value {
    json!({"pk": {"S": "other"}, "note": {"S": "hello"}})
}

/// The emulator holding that table and those two items.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    for item in [stored_item(), neighbour_item()] {
        ok(&router, "PutItem", json!({"TableName": TABLE, "Item": item})).await;
    }
    router
}

/// One row: the key a read addresses and the projection it states, both written so the read comes
/// to no pair.
struct Row {
    case: &'static str,
    partition: &'static str,
    projection: &'static str,
    /// The aliases the projection is stated through, where it is stated through any.
    names: Option<Value>,
    /// Whether the key this row addresses HOLDS an item: `TransactGetItems` reads the slot the
    /// same either way, since neither get came to a pair, while the PartiQL read transaction tells
    /// the two apart.
    retrieved: bool,
}

impl Row {
    /// The whole `ItemResponse` this row's read earns from `TransactGetItems`: no member at all,
    /// there being no pair to report.
    fn envelope(&self) -> Value {
        json!({})
    }

    /// The whole `ItemResponse` this row's read earns from the PartiQL read transaction: the member
    /// present and empty wherever the statement's key held an item, and no member where it held
    /// none.
    fn selected_envelope(&self) -> Value {
        if self.retrieved {
            json!({"Item": {}})
        } else {
            json!({})
        }
    }
}

/// The rows, over every reason a read of this envelope comes to no pair.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a key that holds no item",
            partition: "nothing",
            projection: "note",
            names: None,
            retrieved: false,
        },
        Row {
            case: "a key that holds no item, projected on an attribute no item holds",
            partition: "nothing",
            projection: "absent",
            names: None,
            retrieved: false,
        },
        Row {
            case: "an attribute the item does not hold",
            partition: "seed",
            projection: "absent",
            names: None,
            retrieved: true,
        },
        Row {
            case: "that attribute behind an alias",
            partition: "seed",
            projection: "#a",
            names: Some(json!({"#a": "absent"})),
            retrieved: true,
        },
        Row {
            case: "a path into a map that holds nothing there",
            partition: "seed",
            projection: "doc.gap",
            names: None,
            retrieved: true,
        },
        Row {
            case: "a path past the end of a stored list",
            partition: "seed",
            projection: "parts[9]",
            names: None,
            retrieved: true,
        },
        Row {
            case: "a path through a scalar, which holds no member",
            partition: "seed",
            projection: "note.gap",
            names: None,
            retrieved: true,
        },
        Row {
            case: "several paths that all come to nothing",
            partition: "seed",
            projection: "absent, doc.gap, parts[9]",
            names: None,
            retrieved: true,
        },
    ]
}

/// The `Get` element a row submits.
fn element(row: &Row) -> Value {
    let mut get = json!({
        "TableName": TABLE,
        "Key": {"pk": {"S": row.partition}},
        "ProjectionExpression": row.projection,
    });
    if let Some(names) = row.names.clone() {
        get["ExpressionAttributeNames"] = names;
    }
    json!({"Get": get})
}

/// The `Get` element of the neighbour, whose read does come to a pair.
fn neighbour_element() -> Value {
    json!({"Get": {
        "TableName": TABLE,
        "Key": {"pk": {"S": "other"}},
        "ProjectionExpression": "note",
    }})
}

/// The `ItemResponse` the neighbour's read earns.
fn neighbour_slot() -> Value {
    json!({"Item": {"note": {"S": "hello"}}})
}

/// The `Responses` a `TransactGetItems` over `elements` reports.
async fn transacted(router: &MultiServiceRouter, elements: Vec<Value>) -> Value {
    ok(
        router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await["Responses"]
        .clone()
}

#[tokio::test]
async fn a_read_that_came_to_no_pair_reports_the_slot_its_outcome_calls_for() {
    let router = seeded().await;

    for row in rows() {
        let responses = transacted(&router, vec![element(&row)]).await;
        assert_eq!(
            responses,
            json!([row.envelope()]),
            "case {:?}: expected the slot {}, got {responses}",
            row.case,
            row.envelope()
        );
        // Whether the member is there is this reader's whole report of whether the read came to a
        // pair, and none of these reads did — whether or not the key held an item at all.
        assert_eq!(
            responses[0].get("Item"),
            None,
            "case {:?}: a read that came to no pair carries no Item member (the key {} an item), \
             got {responses}",
            row.case,
            if row.retrieved { "held" } else { "held no" }
        );
    }
}

#[tokio::test]
async fn such_a_slot_leaves_its_neighbour_its_own_pairs() {
    let router = seeded().await;

    // An `ItemResponse` "corresponds to the TransactGetItem object in the same position", so the
    // pairless slot neither takes the neighbour's member nor lends it one, in either order.
    for row in rows() {
        for (case, elements, expected) in [
            (
                format!("{} first", row.case),
                vec![element(&row), neighbour_element()],
                json!([row.envelope(), neighbour_slot()]),
            ),
            (
                format!("{} last", row.case),
                vec![neighbour_element(), element(&row)],
                json!([neighbour_slot(), row.envelope()]),
            ),
        ] {
            let responses = transacted(&router, elements).await;
            assert_eq!(
                responses, expected,
                "case {case:?}: expected the responses {expected}, got {responses}"
            );
        }
    }
}

#[tokio::test]
async fn the_partiql_read_transaction_reports_its_own_slot() {
    let router = seeded().await;

    // The other reader of this envelope answers the same reads on its own rule: the member present
    // and empty where the statement MATCHED a row, and no member at all where it matched none.
    for row in rows() {
        // The aliases a `Get` states are spelled into the statement, which names attributes
        // directly; the projection itself is the same one.
        let projection = match row.names.as_ref() {
            Some(_) => "absent",
            None => row.projection,
        };
        let answered = ok(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [{"Statement": format!(
                "SELECT {projection} FROM {TABLE} WHERE pk = '{}'",
                row.partition
            )}]}),
        )
        .await;
        assert_eq!(
            answered["Responses"],
            json!([row.selected_envelope()]),
            "case {:?} (ExecuteTransaction): expected the slot {}, got {answered}",
            row.case,
            row.selected_envelope()
        );
    }
}

#[tokio::test]
async fn a_read_that_came_to_a_pair_still_carries_its_item() {
    let router = seeded().await;

    // The complement of the rule: the member holds the PAIRS wherever the read came to some, so
    // the pairless slots above are a statement about the read and not about the envelope.
    for (case, projection, expected) in [
        (
            "one stored attribute",
            "note",
            json!({"note": {"S": "hello"}}),
        ),
        (
            "one stored attribute beside two paths that come to nothing",
            "absent, note, parts[9]",
            json!({"note": {"S": "hello"}}),
        ),
        (
            "a path into a map that does name a member",
            "doc.leaf",
            json!({"doc": {"M": {"leaf": {"S": "deep"}}}}),
        ),
        (
            "a path at an index the stored list holds",
            "parts[1]",
            json!({"parts": {"L": [{"S": "one"}]}}),
        ),
    ] {
        let responses = transacted(
            &router,
            vec![json!({"Get": {
                "TableName": TABLE,
                "Key": {"pk": {"S": "seed"}},
                "ProjectionExpression": projection,
            }})],
        )
        .await;
        assert_eq!(
            responses,
            json!([{"Item": expected.clone()}]),
            "case {case:?}: expected the slot to carry Item {expected}, got {responses}"
        );
    }
}

#[tokio::test]
async fn the_pairless_slots_leave_the_store_as_it_was() {
    let router = seeded().await;

    for row in rows() {
        transacted(&router, vec![element(&row)]).await;
    }
    // A read reports what a projection came to: it neither narrows the stored item nor mints one
    // at a key that held none.
    let whole = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        whole["Item"],
        stored_item(),
        "the projected reads must leave the stored item whole, got {whole}"
    );
    let absent = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "nothing"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        absent.get("Item"),
        None,
        "the read must not mint the item its slot reported nothing for, got {absent}"
    );
}
