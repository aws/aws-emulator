// SPDX-License-Identifier: CC0-1.0

//! What a `TransactGetItems` slot hands a client that indexes `Responses` and then touches
//! `Item`, driven end to end over the wire.
//!
//! RULE under test: an `ItemResponse` of a served `TransactGetItems` carries its one optional
//! `Item` member (`smithy_query(query="shape", shape="ItemResponse")` is that member and nothing
//! else) exactly where that slot's get has an attribute to report — the map the retrieved item
//! projected to, with at least one pair in it — and is the object with no member at all wherever
//! the slot has none: a key that held no item, or an item whose projection named no location of it
//! ("If a requested item could not be retrieved, the corresponding
//! ItemResponse object is Null, or if the requested item has no projected attributes, the
//! corresponding ItemResponse object is an empty Map", `TransactGetItems$Responses` — what is empty
//! there is the ItemResponse OBJECT). So a client pairing `Responses` with its `TransactItems`
//! reads a slot that reported attributes from one that reported none.
//!
//! The rows span what the rule generalises over: what the addressed key holds (an item, an item
//! written and then deleted, a key never written), the key SCHEMA it is addressed by (a partition
//! key alone and a partition key with a sort key), the projection (none at all, one the item
//! answers, one it answers nothing of), and \u2014 in the second test \u2014 how many slots the transaction
//! carries and in which position each outcome sits, because an `ItemResponse` "corresponds to the
//! TransactGetItem object in the same position".

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table addressed by a partition key alone.
const SOLO: &str = "txnslotmapsolo";

/// The table addressed by a partition key and a sort key, so the rule is read for a key schema of
/// two elements as well as one.
const PAIRED: &str = "txnslotmappaired";

/// The item stored under the keys that hold one: attributes of several shapes, so a projection can
/// name nothing of it in more than one way.
fn stored_item(key: &Value) -> Value {
    let mut item = key.clone();
    item["note"] = json!({"S": "hello"});
    item["doc"] = json!({"M": {"leaf": {"S": "deep"}}});
    item
}

/// The partition-only key for `partition`.
fn solo_key(partition: &str) -> Value {
    json!({"pk": {"S": partition}})
}

/// The composite key for `partition` and `sort`.
fn paired_key(partition: &str, sort: i64) -> Value {
    json!({"pk": {"S": partition}, "sk": {"N": sort.to_string()}})
}

/// The emulator holding both tables: an item under the keys that hold one, one key written and
/// then deleted, and nothing at all under the keys that were never written.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, SOLO, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, PAIRED, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;
    for (table, key) in [
        (SOLO, solo_key("present")),
        (SOLO, solo_key("deleted")),
        (SOLO, solo_key("beside")),
        (SOLO, solo_key("beyond")),
        (PAIRED, paired_key("present", 1)),
    ] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": stored_item(&key)}),
        )
        .await;
    }
    // The key a client reads after its item is gone: the path the rule is most often met on.
    ok(
        &router,
        "DeleteItem",
        json!({"TableName": SOLO, "Key": solo_key("deleted")}),
    )
    .await;
    router
}

/// One row: the table and key a get addresses, the projection it states (`None` for a get that
/// states none), and the map its slot's `Item` member must hold — `None` where the slot must carry
/// no member at all, because it has no attribute to report.
struct Row {
    case: &'static str,
    table: &'static str,
    key: Value,
    projection: Option<&'static str>,
    reported: Option<Value>,
}

/// The rows, over what the key holds, the key schema it is addressed by and the projection.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a key holding an item, read with no projection",
            table: SOLO,
            key: solo_key("present"),
            projection: None,
            reported: Some(stored_item(&solo_key("present"))),
        },
        Row {
            case: "a key holding an item, projected on an attribute it holds",
            table: SOLO,
            key: solo_key("present"),
            projection: Some("note"),
            reported: Some(json!({"note": {"S": "hello"}})),
        },
        Row {
            case: "a key holding an item, projected on an attribute it does not hold",
            table: SOLO,
            key: solo_key("present"),
            projection: Some("absent"),
            reported: None,
        },
        Row {
            case: "a key holding an item, projected on a path into a map that holds nothing there",
            table: SOLO,
            key: solo_key("present"),
            projection: Some("doc.gap"),
            reported: None,
        },
        Row {
            case: "a key that was never written",
            table: SOLO,
            key: solo_key("nothing"),
            projection: None,
            reported: None,
        },
        Row {
            case: "a key that was never written, read under a projection",
            table: SOLO,
            key: solo_key("nothing"),
            projection: Some("note"),
            reported: None,
        },
        Row {
            case: "a key whose item was deleted",
            table: SOLO,
            key: solo_key("deleted"),
            projection: None,
            reported: None,
        },
        Row {
            case: "a composite key holding an item",
            table: PAIRED,
            key: paired_key("present", 1),
            projection: Some("note"),
            reported: Some(json!({"note": {"S": "hello"}})),
        },
        Row {
            case: "a composite key whose sort value matches no item",
            table: PAIRED,
            key: paired_key("present", 9),
            projection: None,
            reported: None,
        },
        Row {
            case: "a composite key whose partition matches no item",
            table: PAIRED,
            key: paired_key("nothing", 1),
            projection: Some("note"),
            reported: None,
        },
    ]
}

/// The `Get` element a row submits.
fn element(row: &Row) -> Value {
    let mut get = json!({"TableName": row.table, "Key": row.key.clone()});
    if let Some(projection) = row.projection {
        get["ProjectionExpression"] = Value::String(projection.to_string());
    }
    json!({"Get": get})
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

/// Assert the slot at `at` is the `ItemResponse` its own get calls for: the `Item` member holding
/// `expected` wherever the get has an attribute to report, and the object with NO member at all
/// wherever `expected` is `None`.
fn assert_slot_reports(case: &str, responses: &Value, at: usize, expected: &Option<Value>) {
    let slot = &responses[at];
    let members = slot
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: slot {at} must be an ItemResponse, got {slot}"));
    let Some(expected) = expected else {
        assert!(
            members.is_empty(),
            "case {case:?}: slot {at} has no attribute to report, so its ItemResponse \
             carries no member, got {slot}"
        );
        return;
    };
    assert_eq!(
        members.keys().collect::<Vec<_>>(),
        vec!["Item"],
        "case {case:?}: slot {at} carries the Item member and nothing else, got {slot}"
    );
    assert_eq!(
        &members["Item"], expected,
        "case {case:?}: slot {at} expected Item {expected}, got {slot}"
    );
}

#[tokio::test]
async fn every_slot_reports_the_item_map_its_own_get_retrieved() {
    let router = seeded().await;

    for row in rows() {
        let responses = transacted(&router, vec![element(&row)]).await;
        assert_eq!(
            responses.as_array().map(Vec::len),
            Some(1),
            "case {:?}: one ItemResponse per element, got {responses}",
            row.case
        );
        assert_slot_reports(row.case, &responses, 0, &row.reported);
    }
}

#[tokio::test]
async fn every_position_and_count_reports_its_own_slot() {
    let router = seeded().await;

    // A slot that retrieved nothing beside one that did, in every position of a two- and a
    // three-element transaction: each addresses its own key, because "Transaction requests cannot
    // include multiple operations on one item".
    let beside = Row {
        case: "the neighbour, which retrieves its pair",
        table: SOLO,
        key: solo_key("beside"),
        projection: Some("note"),
        reported: Some(json!({"note": {"S": "hello"}})),
    };
    // A second neighbour under its own key, so the three-element arrangement addresses three
    // distinct items.
    let beyond = Row {
        case: "the second neighbour, which retrieves its pair",
        table: SOLO,
        key: solo_key("beyond"),
        projection: Some("note"),
        reported: Some(json!({"note": {"S": "hello"}})),
    };
    for row in rows() {
        for (position, elements, expected) in [
            (
                "alone",
                vec![element(&row)],
                vec![row.reported.clone()],
            ),
            (
                "first of two",
                vec![element(&row), element(&beside)],
                vec![row.reported.clone(), beside.reported.clone()],
            ),
            (
                "last of two",
                vec![element(&beside), element(&row)],
                vec![beside.reported.clone(), row.reported.clone()],
            ),
            (
                "between two neighbours",
                vec![element(&beside), element(&row), element(&beyond)],
                vec![
                    beside.reported.clone(),
                    row.reported.clone(),
                    beyond.reported.clone(),
                ],
            ),
        ] {
            let case = format!("{} ({position})", row.case);
            let responses = transacted(&router, elements).await;
            assert_eq!(
                responses.as_array().map(Vec::len),
                Some(expected.len()),
                "case {case:?}: one ItemResponse per element, got {responses}"
            );
            for (at, map) in expected.iter().enumerate() {
                assert_slot_reports(&case, &responses, at, map);
            }
        }
    }
}

#[tokio::test]
async fn the_reported_maps_leave_every_addressed_key_as_it_was() {
    let router = seeded().await;

    for row in rows() {
        transacted(&router, vec![element(&row)]).await;
    }
    // Reporting the empty slot neither narrows the item a projection was applied to nor mints one
    // at a key that holds none.
    let whole = ok(
        &router,
        "GetItem",
        json!({"TableName": SOLO, "Key": solo_key("present"), "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        whole["Item"],
        stored_item(&solo_key("present")),
        "the projected reads must leave the stored item whole, got {whole}"
    );
    for (case, table, key) in [
        ("a key that was never written", SOLO, solo_key("nothing")),
        ("a key whose item was deleted", SOLO, solo_key("deleted")),
        (
            "a composite key matching no item",
            PAIRED,
            paired_key("present", 9),
        ),
    ] {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": table, "Key": key, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read.get("Item"),
            None,
            "case {case:?}: the read must not mint the item its slot reported nothing for, got \
             {read}"
        );
    }
}
