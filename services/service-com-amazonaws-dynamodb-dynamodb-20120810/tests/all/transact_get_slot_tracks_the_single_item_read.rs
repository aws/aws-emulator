// SPDX-License-Identifier: CC0-1.0

//! That a `TransactGetItems` slot answers exactly what the SINGLE-ITEM read of the same key under
//! the same projection answers, lifted into the `ItemResponse` envelope — driven end to end over
//! the wire.
//!
//! RULE under test: the one optional `Item` member of an `ItemResponse`
//! (`smithy_query(query="shape", shape="ItemResponse")` is that member and nothing else) is
//! carried wherever the get has an attribute to report, holding the map the retrieved item
//! projected to, and is absent wherever it has none — a key that held no item, or an item whose
//! projection named no location of it:
//! "If a requested item could not be retrieved, the corresponding ItemResponse object is Null, or
//! if the requested item has no projected attributes, the corresponding ItemResponse object is an
//! empty Map" (`TransactGetItems$Responses`), where what is empty is the ItemResponse OBJECT. What
//! the member HOLDS where it is carried is what `GetItem` reports in its own `Item` member for the
//! same key and projection ("If there is no matching item,
//! GetItem does not return any data and there will be no Item element in the response"), so that
//! reader is the reference each slot is held to here.
//!
//! The rows span what the rule generalises over: what the addressed key holds (an item, an item
//! written and then deleted, a key never written), the FORM of the projection (none at all, a
//! top-level attribute the item holds and one it does not, that attribute behind an alias, a
//! nested path that resolves and one that does not, a list index inside the stored list and one
//! past its end, a path through a scalar, several paths that all name nothing), the key SCHEMA the
//! item is addressed by (a partition key alone and a partition key with a sort key), and the
//! number and POSITION of the slots a transaction carries — because an `ItemResponse` "corresponds
//! to the TransactGetItem object in the same position".

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table addressed by a partition key alone.
const SOLO: &str = "slottracksolo";

/// The table addressed by a partition key and a sort key, so the rule is read for a key schema of
/// two elements as well as one.
const PAIRED: &str = "slottrackpaired";

/// The item stored under the keys that hold one: attributes of several shapes, so a projection can
/// name nothing of it inside a map, past the end of a list and through a scalar.
fn stored_item(key: &Value) -> Value {
    let mut item = key.clone();
    item["note"] = json!({"S": "hello"});
    item["doc"] = json!({"M": {"leaf": {"S": "deep"}}});
    item["parts"] = json!({"L": [{"S": "zero"}, {"S": "one"}]});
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
        (SOLO, solo_key("held")),
        (SOLO, solo_key("gone")),
        (SOLO, solo_key("beside")),
        (SOLO, solo_key("beyond")),
        (PAIRED, paired_key("held", 1)),
    ] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": stored_item(&key)}),
        )
        .await;
    }
    // The key a client reads after its item is gone: a key that holds no item for a second reason.
    ok(
        &router,
        "DeleteItem",
        json!({"TableName": SOLO, "Key": solo_key("gone")}),
    )
    .await;
    router
}

/// One row: the table and key a get addresses, the projection it states (`None` for a get that
/// states none) and the aliases that projection is stated through.
#[derive(Clone)]
struct Row {
    case: String,
    table: &'static str,
    key: Value,
    projection: Option<&'static str>,
    names: Option<Value>,
}

impl Row {
    /// A row with no aliases.
    fn of(case: &str, table: &'static str, key: Value, projection: Option<&'static str>) -> Self {
        Row {
            case: case.to_string(),
            table,
            key,
            projection,
            names: None,
        }
    }

    /// The `Get` element this row submits.
    fn element(&self) -> Value {
        let mut get = json!({"TableName": self.table, "Key": self.key.clone()});
        if let Some(projection) = self.projection {
            get["ProjectionExpression"] = Value::String(projection.to_string());
        }
        if let Some(names) = self.names.clone() {
            get["ExpressionAttributeNames"] = names;
        }
        json!({"Get": get})
    }

    /// The `GetItem` body for the same key under the same projection: the reference reader.
    fn single_item_body(&self) -> Value {
        let mut body = json!({
            "TableName": self.table,
            "Key": self.key.clone(),
            "ConsistentRead": true,
        });
        if let Some(projection) = self.projection {
            body["ProjectionExpression"] = Value::String(projection.to_string());
        }
        if let Some(names) = self.names.clone() {
            body["ExpressionAttributeNames"] = names;
        }
        body
    }
}

/// The rows: every projection form against a key that holds an item, both reasons a key holds
/// none, and both key schemas.
fn rows() -> Vec<Row> {
    let mut rows = vec![
        Row::of("no projection at all", SOLO, solo_key("held"), None),
        Row::of(
            "a top-level attribute the item holds",
            SOLO,
            solo_key("held"),
            Some("note"),
        ),
        Row::of(
            "a top-level attribute the item does not hold",
            SOLO,
            solo_key("held"),
            Some("absent"),
        ),
        Row::of(
            "a nested path that resolves",
            SOLO,
            solo_key("held"),
            Some("doc.leaf"),
        ),
        Row::of(
            "a nested path that resolves to nothing",
            SOLO,
            solo_key("held"),
            Some("doc.gap"),
        ),
        Row::of(
            "a list index the stored list holds",
            SOLO,
            solo_key("held"),
            Some("parts[1]"),
        ),
        Row::of(
            "a list index past the end of the stored list",
            SOLO,
            solo_key("held"),
            Some("parts[9]"),
        ),
        Row::of(
            "a path through a scalar, which holds no member",
            SOLO,
            solo_key("held"),
            Some("note.gap"),
        ),
        Row::of(
            "several paths that all name nothing",
            SOLO,
            solo_key("held"),
            Some("absent, doc.gap, parts[9]"),
        ),
        Row::of(
            "a key whose item was deleted",
            SOLO,
            solo_key("gone"),
            Some("note"),
        ),
        Row::of(
            "a key whose item was deleted, read with no projection",
            SOLO,
            solo_key("gone"),
            None,
        ),
        Row::of(
            "a key that was never written",
            SOLO,
            solo_key("nothing"),
            Some("note"),
        ),
        Row::of(
            "a key that was never written, projected on an attribute no item holds",
            SOLO,
            solo_key("nothing"),
            Some("absent"),
        ),
        Row::of(
            "a composite key holding an item, projected on an attribute it holds",
            PAIRED,
            paired_key("held", 1),
            Some("note"),
        ),
        Row::of(
            "a composite key holding an item, projected on an attribute it does not hold",
            PAIRED,
            paired_key("held", 1),
            Some("absent"),
        ),
        Row::of(
            "a composite key whose sort value matches no item",
            PAIRED,
            paired_key("held", 9),
            Some("note"),
        ),
        Row::of(
            "a composite key whose partition matches no item",
            PAIRED,
            paired_key("nothing", 1),
            None,
        ),
    ];
    // The same absent attribute reached through an alias, so the projection's FORM is read over
    // both spellings.
    rows.push(Row {
        case: "an absent attribute behind an alias".to_string(),
        table: SOLO,
        key: solo_key("held"),
        projection: Some("#a"),
        names: Some(json!({"#a": "absent"})),
    });
    rows
}

/// The `Responses` a `TransactGetItems` over `rows` reports.
async fn transacted(router: &MultiServiceRouter, rows: &[Row]) -> Value {
    let elements: Vec<Value> = rows.iter().map(Row::element).collect();
    ok(
        router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await["Responses"]
        .clone()
}

/// The `Item` member `GetItem` reports for `row`: the reference every slot is held to.
async fn single_item_member(router: &MultiServiceRouter, row: &Row) -> Option<Value> {
    ok(router, "GetItem", row.single_item_body())
        .await
        .get("Item")
        .cloned()
}

/// Whether the key `row` addresses HOLDS an item at all, read bare through `GetItem`: the fact the
/// slot's member presence has to follow.
async fn holds_an_item(router: &MultiServiceRouter, row: &Row) -> bool {
    ok(
        router,
        "GetItem",
        json!({"TableName": row.table, "Key": row.key.clone(), "ConsistentRead": true}),
    )
    .await
    .get("Item")
    .is_some()
}

/// The `Item` member the SLOT carries for a single-item read that reported `reference`: that map
/// wherever it holds an attribute, and no member at all wherever there is nothing to report.
fn slot_member(reference: &Option<Value>) -> Option<Value> {
    reference
        .clone()
        .filter(|map| map.as_object().is_some_and(|pairs| !pairs.is_empty()))
}

/// Assert the slot at `at` carries the member the rule calls for: present exactly where the read
/// has an attribute to report, holding the map the single-item reader projected for the same ask,
/// and carrying no other member either way.
fn assert_slot(case: &str, responses: &Value, at: usize, expected: &Option<Value>) {
    let slot = &responses[at];
    let members = slot
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: slot {at} must be an ItemResponse, got {slot}"));
    assert!(
        members.keys().all(|member| member == "Item"),
        "case {case:?}: slot {at} carries only the Item member, got {slot}"
    );
    assert_eq!(
        members.contains_key("Item"),
        expected.is_some(),
        "case {case:?}: slot {at} expected the Item member to be {}, got {slot}",
        if expected.is_some() { "present" } else { "absent" }
    );
    assert_eq!(
        members.get("Item"),
        expected.as_ref(),
        "case {case:?}: slot {at} expected Item {expected:?}, got {slot}"
    );
}

#[tokio::test]
async fn a_slot_reports_what_the_single_item_read_of_its_key_reports() {
    let router = seeded().await;

    for row in rows() {
        let held = holds_an_item(&router, &row).await;
        let reference = single_item_member(&router, &row).await;
        // The reference reader states the two facts apart: a key that holds no item reports no
        // member, and a projection that named nothing of an item it found reports the empty map.
        assert_eq!(
            reference.is_some(),
            held,
            "case {:?}: GetItem reports its Item member exactly where the key holds an item, got \
             {reference:?}",
            row.case
        );

        let responses = transacted(&router, std::slice::from_ref(&row)).await;
        assert_eq!(
            responses.as_array().map(Vec::len),
            Some(1),
            "case {:?}: one ItemResponse per element, got {responses}",
            row.case
        );
        assert_slot(&row.case, &responses, 0, &slot_member(&reference));
    }
}

#[tokio::test]
async fn every_position_of_a_transaction_reports_its_own_slot() {
    let router = seeded().await;

    // Two neighbours under their own keys, so a three-element transaction addresses three distinct
    // items — "Transaction requests cannot include multiple operations on one item".
    let beside = Row::of("the first neighbour", SOLO, solo_key("beside"), Some("note"));
    let beyond = Row::of("the second neighbour", SOLO, solo_key("beyond"), Some("note"));
    let pairs = json!({"note": {"S": "hello"}});

    for row in rows() {
        let reference = single_item_member(&router, &row).await;
        let expected = slot_member(&reference);
        for (position, elements, at) in [
            ("first of two", vec![row.clone(), beside.clone()], 0usize),
            ("last of two", vec![beside.clone(), row.clone()], 1),
            (
                "between two neighbours",
                vec![beside.clone(), row.clone(), beyond.clone()],
                1,
            ),
        ] {
            let case = format!("{} ({position})", row.case);
            let slots = elements.len();
            let responses = transacted(&router, &elements).await;
            assert_eq!(
                responses.as_array().map(Vec::len),
                Some(slots),
                "case {case:?}: one ItemResponse per element, got {responses}"
            );
            assert_slot(&case, &responses, at, &expected);
            // Each neighbour keeps the pair its own get retrieved, whatever the row beside it
            // reported.
            for other in (0..slots).filter(|other| *other != at) {
                assert_eq!(
                    responses[other]["Item"], pairs,
                    "case {case:?}: the slot at {other} reports its own projection, got \
                     {responses}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_slots_leave_every_addressed_key_as_it_was() {
    let router = seeded().await;

    for row in rows() {
        transacted(&router, &[row]).await;
    }
    // Reporting a slot neither narrows the item a projection was applied to nor mints one at a key
    // that holds none.
    for (table, key) in [(SOLO, solo_key("held")), (PAIRED, paired_key("held", 1))] {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": table, "Key": key.clone(), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read["Item"],
            stored_item(&key),
            "the reads must leave the stored item whole, got {read}"
        );
    }
    for (case, table, key) in [
        ("a key whose item was deleted", SOLO, solo_key("gone")),
        ("a key that was never written", SOLO, solo_key("nothing")),
        (
            "a composite key matching no item",
            PAIRED,
            paired_key("held", 9),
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
