// SPDX-License-Identifier: CC0-1.0

//! That a client can pair `Responses` with `TransactItems` POSITIONALLY and tell, slot by slot,
//! which of its gets retrieved something — driven end to end over the wire.
//!
//! RULE under test: `TransactGetItems` answers one `ItemResponse` per `TransactItems` entry, in
//! request order, and that envelope's single optional `Item` member
//! (`smithy_query(query="shape", shape="ItemResponse")`) is carried exactly where that get has an
//! attribute to report: a get whose key held no item is the `ItemResponse` with
//! nothing in it, "If a requested item could not be retrieved, the corresponding ItemResponse
//! object is Null, or if the requested item has no projected attributes, the corresponding
//! ItemResponse object is an empty Map" (`TransactGetItems$Responses`). Every get below states no
//! projection, so the member's presence is the one signal a client has for "this key resolved to
//! something", and it is decided per ELEMENT rather than for the list.
//!
//! The suites beside this one drive the reasons a single get comes to no pair
//! (`transact_get_unproductive_slot_is_empty`) and the same envelope as the PartiQL read
//! transaction answers it (`transactional_item_response_object`). What this one adds are the
//! axes a positional client meets: how many TABLES one transaction reads (one, and two at once,
//! where each slot must resolve against the table its own element named), and how many ELEMENTS
//! it carries — one, a few, and the documented ceiling of 100 — with the retrieved and
//! unretrieved keys interleaved in request order.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The two tables one transaction reads at once: "A call to TransactGetItems cannot retrieve items
/// from tables in more than one Amazon Web Services account or Region", but it may read several
/// tables of this one.
const FIRST: &str = "SlotsPairFirst";
const SECOND: &str = "SlotsPairSecond";

/// The documented ceiling on one transaction, which is the model's own `@length` maximum on
/// `TransactGetItemsInput$TransactItems` (`smithy_query(query="operation",
/// operation="TransactGetItems")` gives len 1..100).
const MAX_ELEMENTS: usize = 100;

/// The item stored at `partition` of `table`, carrying which table it came from so a slot read
/// against the wrong table would report the wrong pair rather than none.
fn stored_item(table: &str, partition: &str) -> Value {
    json!({"pk": {"S": partition}, "src": {"S": table}})
}

/// A `Get` of `partition` in `table`.
fn get(table: &str, partition: &str) -> Value {
    json!({"Get": {"TableName": table, "Key": {"pk": {"S": partition}}}})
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

/// Both tables, each holding an item at `pk = "x"`.
async fn two_tables() -> MultiServiceRouter {
    let router = emulator();
    for table in [FIRST, SECOND] {
        create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
        ok(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": stored_item(table, "x")}),
        )
        .await;
    }
    router
}

#[tokio::test]
async fn a_slot_resolves_against_the_table_its_own_element_named() {
    let router = two_tables().await;

    // The rows differ in WHICH tables the transaction reads and where the key that holds nothing
    // sits: one table alone, both tables, and the unretrieved key first, between and last. Every
    // retrieved slot must carry the item of the table ITS element named, which is what the `src`
    // attribute of the stored items says.
    let present_first = json!({"Item": stored_item(FIRST, "x")});
    let present_second = json!({"Item": stored_item(SECOND, "x")});
    let rows: Vec<(&str, Vec<Value>, Value)> = vec![
        (
            "one table, the retrieved key alone",
            vec![get(FIRST, "x")],
            json!([present_first.clone()]),
        ),
        (
            "one table, the unretrieved key alone",
            vec![get(FIRST, "nothing")],
            json!([{}]),
        ),
        (
            "two tables and an unretrieved key of the first",
            vec![get(FIRST, "x"), get(SECOND, "x"), get(FIRST, "nothing")],
            json!([present_first.clone(), present_second.clone(), {}]),
        ),
        (
            "two tables and an unretrieved key of the second",
            vec![get(SECOND, "nothing"), get(FIRST, "x"), get(SECOND, "x")],
            json!([{}, present_first.clone(), present_second.clone()]),
        ),
        (
            "an unretrieved key of each table around a retrieved one",
            vec![
                get(FIRST, "nothing"),
                get(SECOND, "x"),
                get(SECOND, "nothing"),
            ],
            json!([{}, present_second.clone(), {}]),
        ),
        (
            "both tables read with nothing retrieved at all",
            vec![get(FIRST, "nothing"), get(SECOND, "nothing")],
            json!([{}, {}]),
        ),
    ];

    for (case, elements, expected) in rows {
        let responses = transacted(&router, elements).await;
        assert_eq!(
            responses, expected,
            "case {case:?}: expected the responses {expected}, got {responses}"
        );
    }
}

#[tokio::test]
async fn every_slot_of_a_hundred_element_transaction_is_decided_on_its_own() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;

    // The keys that HOLD an item, chosen at the two ends and the middle of the run so a stored
    // slot sits first, last and between unretrieved ones once the gets are issued in descending
    // key order.
    let stored: [usize; 3] = [0, 50, MAX_ELEMENTS - 1];
    for at in stored {
        ok(
            &router,
            "PutItem",
            json!({"TableName": FIRST, "Item": stored_item(FIRST, &format!("k{at}"))}),
        )
        .await;
    }

    // The rows differ in how MANY elements the transaction carries: one, a few, and the
    // documented ceiling. Each is issued in DESCENDING key order, so request order is not the
    // store's order and a slot that took its neighbour's answer would show up as a shifted pair.
    for count in [1usize, 2, 7, MAX_ELEMENTS] {
        let keys: Vec<String> = (0..count).rev().map(|at| format!("k{at}")).collect();
        let elements: Vec<Value> = keys.iter().map(|key| get(FIRST, key)).collect();
        let responses = transacted(&router, elements).await;
        let slots = responses
            .as_array()
            .unwrap_or_else(|| panic!("case {count} elements: expected a list, got {responses}"));
        assert_eq!(
            slots.len(),
            count,
            "case {count} elements: one ItemResponse per element, got {responses}"
        );
        for (at, key) in keys.iter().enumerate() {
            let holds = stored
                .iter()
                .any(|position| format!("k{position}") == *key);
            let expected = if holds {
                json!({"Item": stored_item(FIRST, key)})
            } else {
                json!({})
            };
            assert_eq!(
                slots[at], expected,
                "case {count} elements: slot {at} reads {key}, so it must be {expected}, got {}",
                slots[at]
            );
        }
    }

    // The reads minted nothing at the keys that held no item, whatever their slots reported.
    for at in [1usize, 2, MAX_ELEMENTS - 2] {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": FIRST, "Key": {"pk": {"S": format!("k{at}")}},
                   "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read.get("Item"),
            None,
            "case k{at}: a slot that reported nothing must not mint an item, got {read}"
        );
    }
}
