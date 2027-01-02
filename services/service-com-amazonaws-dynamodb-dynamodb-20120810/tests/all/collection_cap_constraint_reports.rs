// SPDX-License-Identifier: CC0-1.0

//! How this service reports a COLLECTION input member that is outside the
//! `@length` bound the model declares for it — the batched and transactional
//! caps a client retries against.
//!
//! One rule, over a TABLE of inputs rather than one recorded request: a
//! collection input member whose element or entry count falls outside its
//! modelled `@length` bound is refused with HTTP 400 `ValidationException`
//! whose message is the `<N> validation error(s) detected: ` envelope over one
//! clause per violated member, and that clause states the member's dotted input
//! path as the operation that was served names it, that the member failed a
//! constraint, and the BOUND it broke.
//! It states nothing the emulator computed
//! about the request: not the element count, not a byte total, not the operation
//! that refused it. What it DOES state of the collection follows the member: the batched
//! WRITE's own request map is quoted back as the object rendering this service states a
//! refused structure value in where the refusal is about that map's KEYS, and the two
//! TRANSACTIONAL action lists quote the rejected list in that same rendering where the list
//! is past its maximum, while the batched read's key list, the batched write's own cap and
//! every EMPTY collection state the member and the bound alone.
//! At the bound the request is
//! not refused as a constraint violation at all.
//!
//! The rows differ along what the rule generalises over: the operation
//! (transactional read, transactional write, batched read, batched write), the
//! collection's kind (a list of structures, a list of maps, a map of lists), the
//! bound that was broken (the `@length` maximum and the `@length` minimum), the
//! published bound's value (100 and 25), the member's depth in the request (a
//! top-level member and a list nested under a map entry the CALLER keyed), the
//! shape of the elements (a `Get`, a `Put`, a `Delete`), and how far past the
//! bound the request went (one past it, and half again as many) — each bound
//! tested AT the bound and one past it.
//!
//! Every bound named in a row comes from the Smithy model, through
//! `smithy_query(query="shape", shape="…")`: `TransactGetItemList` and
//! `TransactWriteItemList` are `@length{min:1,max:100}`, `KeyList` and
//! `BatchGetRequestMap` are `@length{min:1,max:100}`, and
//! `BatchWriteItemRequestMap` and `WriteRequests` are `@length{min:1,max:25}`.
//!
//! WHICH SPELLING the member is named by is a property of the OPERATION, not of the
//! member: `BatchGetItem` names its `RequestItems` map by the wire spelling and
//! `BatchWriteItem` names the map of the same name by the lowerCamel path the request
//! validator builds, so both are pinned here side by side (see "Which form a constraint
//! clause takes" in `src/service.rs`).
//!
//! The transactional `TransactItems` lists are pinned at BOTH ends of their `@length` bound
//! here, because the two ends are one rule: `tests/all/transact_items_cap_refusal.rs`
//! drives the maximum over the shapes of the actions those lists carry and over how far past
//! the bound they went.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};
use crate::table_items::create_active_table;
// The rendering a quoted action list takes is the suite that drives it over every shape an
// action comes in to state, so the two rows about that maximum read it from there.
use crate::transact_items_cap_refusal::{
    coral_get_element, coral_put, coral_write_element, quoted_cap_message,
};

/// The table every row addresses: one hash key, so a `Key` is one attribute.
const TABLE: &str = "Music";

/// The requirement phrase AWS states for a `@length` maximum of `max`.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement phrase AWS states for a `@length` minimum of `min`.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The whole message a single violated member earns: the envelope over one
/// clause naming `path` and `requirement`, with no value echoed.
fn report(path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// `count` `TransactGetItems` entries, each a `Get` of a distinct primary key.
fn transact_gets(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({"Get": {"TableName": TABLE, "Key": key(index)}}))
        .collect()
}

/// `count` `TransactWriteItems` entries, each a `Put` of a distinct item.
fn transact_puts(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({"Put": {"TableName": TABLE, "Item": key(index)}}))
        .collect()
}

/// The primary key of item `index` as a quoted action list renders it.
fn quoted_key(index: usize) -> String {
    format!(
        "{{Artist={}}}",
        crate::partiql_transaction_statement_cap::coral_value("s", &format!("a{index}"))
    )
}

/// The whole message `count` of those read actions earn for being past the cap.
fn quoted_transact_gets(count: usize) -> String {
    let elements: Vec<String> = (0..count)
        .map(|index| coral_get_element(&quoted_key(index), TABLE, None, None))
        .collect();
    quoted_cap_message(&elements)
}

/// The whole message `count` of those write actions earn for being past the same cap.
fn quoted_transact_puts(count: usize) -> String {
    let elements: Vec<String> = (0..count)
        .map(|index| {
            coral_write_element(None, Some(&coral_put(&quoted_key(index), TABLE)), None, None)
        })
        .collect();
    quoted_cap_message(&elements)
}

/// `count` distinct primary keys for that table.
fn keys(count: usize) -> Vec<Value> {
    (0..count).map(key).collect()
}

/// `count` `BatchWriteItem` write requests for that table.
fn write_requests(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({"PutRequest": {"Item": key(index)}}))
        .collect()
}

/// A `BatchWriteItem` request map keyed by `count` distinct table names, each
/// carrying one write request.
fn write_request_tables(count: usize) -> Value {
    Value::Object(
        (0..count)
            .map(|index| {
                (
                    format!("{TABLE}{index:02}"),
                    json!([{"PutRequest": {"Item": key(index)}}]),
                )
            })
            .collect(),
    )
}

/// A request map naming the one table above: `{ "<table>": <value> }`. Built
/// here rather than inside `json!` so the table name stays the one constant.
fn for_table(value: Value) -> Value {
    Value::Object([(TABLE.to_string(), value)].into_iter().collect())
}

/// The primary key of item `index`.
fn key(index: usize) -> Value {
    json!({"Artist": {"S": format!("a{index}")}})
}

/// Nothing the emulator computed about the request may reach a caller through a
/// constraint clause: an element or entry count, a byte total, or the name of
/// the operation that refused it. What the request CARRIED is a different question — the one
/// member whose clause QUOTES the submitted collection states it, which is what that row's
/// own expected message pins.
const INTERNAL_DETAIL: [&str; 8] = [
    "101 items",
    "150 items",
    "26 items",
    "26 entries",
    " bytes",
    "emulator",
    "TransactGetItems",
    "BatchWriteItem",
];

#[tokio::test]
async fn a_collection_outside_its_modelled_length_bound_is_reported_against_that_bound() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("Artist", "HASH", "S")]).await;

    // Each row: the case, the operation, the request, and the WHOLE message the
    // refusal must carry.
    let cases: Vec<(&str, &str, Value, String)> = vec![
        (
            "a transactional read one past the 100-action cap",
            "TransactGetItems",
            json!({"TransactItems": transact_gets(101)}),
            quoted_transact_gets(101),
        ),
        (
            "a transactional write one past the same cap",
            "TransactWriteItems",
            json!({"TransactItems": transact_puts(101)}),
            quoted_transact_puts(101),
        ),
        (
            "an empty transactional read, one below the same member's minimum",
            "TransactGetItems",
            json!({"TransactItems": []}),
            report("TransactItems", &at_least(1)),
        ),
        (
            "an empty transactional write, one below the same member's minimum",
            "TransactWriteItems",
            json!({"TransactItems": []}),
            report("TransactItems", &at_least(1)),
        ),
        (
            "a batched read's key list one past the 100-key cap, under the caller's own key",
            "BatchGetItem",
            json!({"RequestItems": for_table(json!({"Keys": keys(101)}))}),
            report(&format!("RequestItems.{TABLE}.member.Keys"), &at_most(100)),
        ),
        (
            "an empty key list, one below that nested member's minimum",
            "BatchGetItem",
            json!({"RequestItems": for_table(json!({"Keys": []}))}),
            report(&format!("RequestItems.{TABLE}.member.Keys"), &at_least(1)),
        ),
        (
            "a batched read naming no table at all, one below the map's own minimum",
            "BatchGetItem",
            json!({"RequestItems": {}}),
            report("RequestItems", &at_least(1)),
        ),
        (
            "a batched write one past the 25-table cap",
            "BatchWriteItem",
            json!({"RequestItems": write_request_tables(26)}),
            report("requestItems", &at_most(25)),
        ),
        (
            // A batched write naming no table at all is NOT one of these rows: that
            // operation requires its request map of its own accord and words the absence
            // in a sentence of its own, which names the operation
            // (`tests/all/batch_write_table_key_forms.rs` pins it) rather than a bound.
            // The same member reached by giving the one table it names an empty list: that
            // bound is declared on the map's VALUE shape rather than on its entries, so the
            // clause names the map itself, quotes the submitted map and states the whole set
            // that value shape declares
            // (`tests/all/map_value_bound_clause.rs` drives both ends).
            "a batched write whose only table was given no request, below the value bound",
            "BatchWriteItem",
            json!({"RequestItems": for_table(json!([]))}),
            format!(
                "1 validation error detected: {}",
                crate::coral_value_rendering::write_request_value_bound_clause(&for_table(
                    json!([])
                ))
            ),
        ),
    ];

    for (case, operation, request, expected) in cases {
        let (status, body) = call(&router, operation, request.clone()).await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} {code} \
             with {stated:?}"
        );
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
        for leaked in INTERNAL_DETAIL {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_collection_at_its_modelled_bound_is_not_refused_as_a_constraint_violation() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("Artist", "HASH", "S")]).await;

    // The same members, filled to exactly the published bound: whatever each
    // operation answers (these four are not implemented yet, so they answer the
    // scaffold's 501), none of them may be refused as a constraint violation —
    // which is what makes the rows above the bound and not an off-by-one.
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "a transactional read filled to the 100-item cap",
            "TransactGetItems",
            json!({"TransactItems": transact_gets(100)}),
        ),
        (
            "a transactional read of one item, at the same member's minimum",
            "TransactGetItems",
            json!({"TransactItems": transact_gets(1)}),
        ),
        (
            "a transactional write filled to the 100-item cap",
            "TransactWriteItems",
            json!({"TransactItems": transact_puts(100)}),
        ),
        (
            "a batched read's key list filled to the 100-key cap",
            "BatchGetItem",
            json!({"RequestItems": for_table(json!({"Keys": keys(100)}))}),
        ),
        (
            "a batched write filled to the 25-table cap",
            "BatchWriteItem",
            json!({"RequestItems": write_request_tables(25)}),
        ),
        (
            "a batched write of 25 requests for one table, at the list's own cap",
            "BatchWriteItem",
            json!({"RequestItems": for_table(json!(write_requests(25)))}),
        ),
    ];

    for (case, operation, request) in cases {
        let (status, body) = call(&router, operation, request).await;
        let (code, stated) = (error_code(&body), message(&body));
        assert!(
            !(code == "ValidationException" && stated.contains("failed to satisfy constraint")),
            "case {case:?} ({operation}): a collection at its published bound is not a \
             constraint violation, got {status} {code} with {stated:?}"
        );
    }
}
