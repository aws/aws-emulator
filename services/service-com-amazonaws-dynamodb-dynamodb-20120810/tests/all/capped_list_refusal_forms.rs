// SPDX-License-Identifier: CC0-1.0

//! The form a CAPPED LIST's refusal takes, over every list of this service that declares a
//! `@length` maximum, side by side in one test.
//!
//! A list member past that maximum is refused 400 `ValidationException` over one clause that
//! names the member and states the bound it broke — and WHAT ELSE that clause states follows
//! the END of the bound the value is outside of:
//!
//! * past the MAXIMUM a capped list of STRUCTURES QUOTES the rejected list in the object
//!   form this service renders a refused structure value in, under the path the request
//!   validator reports the member at — the PartiQL transaction's statement list
//!   (`crate::partiql_transaction_statement_cap` drives that form over the members a statement
//!   states) and the two TRANSACTIONAL action lists
//!   (`crate::transact_items_cap_refusal` drives it over the shapes those actions come in);
//! * below the MINIMUM — the empty list — there is no element to quote, so a transactional
//!   list states the member by its wire spelling and the bound alone.
//!
//! This suite is the one place those lists stand in the SAME test, over the same defect — one
//! element past a 100-element cap — beside the OTHER end of the same bound, where an empty
//! transactional list states the member and the bound alone. A change that gave one of them
//! another member's form fails here instead of silently flipping a message a client branches
//! on.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};
// The quoting form, and the statements it is driven over, are the sibling suite's to state
// ([`crate::partiql_transaction_statement_cap`] pins that form over the members a statement
// may carry), so this suite borrows them rather than keeping a second copy that could drift.
use crate::partiql_transaction_statement_cap::{
    coral_statement, quoted_cap_message, statement_text, statements,
};
// The transactional lists' own rendering is the other sibling's to state, over the shapes of
// the actions those lists carry.
use crate::transact_items_cap_refusal::{
    coral_get_element, coral_put, coral_write_element, quoted_cap_message as quoted_action_list,
};

/// The cap all three lists declare (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TransactGetItemList")`, `…#TransactWriteItemList` and
/// `ExecuteTransaction$TransactStatements` are each `@length{min:1,max:100}`).
const CAP: usize = 100;

/// The table the actions name — no table has to exist for a bound on the request's own shape.
const TABLE: &str = "CappedListForms";

/// The key element `which` addresses, as the request sends it.
fn addressed(which: usize) -> Value {
    json!({"pk": {"S": format!("k{which}")}})
}

/// That same key as a quoted list renders it.
fn quoted_addressed(which: usize) -> String {
    format!(
        "{{pk={}}}",
        crate::partiql_transaction_statement_cap::coral_value("s", &format!("k{which}"))
    )
}

/// `count` transactional read actions, each addressing a distinct key.
fn gets(count: usize) -> Vec<Value> {
    (0..count)
        .map(|which| json!({"Get": {"TableName": TABLE, "Key": addressed(which)}}))
        .collect()
}

/// `count` transactional write actions, each putting a distinct item.
fn puts(count: usize) -> Vec<Value> {
    (0..count)
        .map(|which| json!({"Put": {"TableName": TABLE, "Item": addressed(which)}}))
        .collect()
}

/// The message those read actions earn: the envelope over the quoted list.
fn quoted_gets(count: usize) -> String {
    let elements: Vec<String> = (0..count)
        .map(|which| coral_get_element(&quoted_addressed(which), TABLE, None, None))
        .collect();
    quoted_action_list(&elements)
}

/// The message those write actions earn.
fn quoted_puts(count: usize) -> String {
    let elements: Vec<String> = (0..count)
        .map(|which| {
            coral_write_element(None, Some(&coral_put(&quoted_addressed(which), TABLE)), None, None)
        })
        .collect();
    quoted_action_list(&elements)
}

/// The statement list as the clause that quotes it renders it: one frame per statement, each
/// stating the two members the request left out as the unset fields they are.
fn quoted_statements(count: usize) -> String {
    let frames: Vec<String> = (0..count)
        .map(|which| coral_statement(&statement_text(which), None, None))
        .collect();
    quoted_cap_message(&frames)
}

#[tokio::test]
async fn every_capped_list_states_the_form_its_member_is_refused_in() {
    let router = emulator();

    // Each row: the case, the operation, the request one element past the cap, and the WHOLE
    // message it earns — the bound it broke at the member the refusal names, with the
    // rejected list quoted only where that member's refusal quotes it.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a transactional read one past the cap",
            "TransactGetItems",
            json!({"TransactItems": gets(CAP + 1)}),
            quoted_gets(CAP + 1),
        ),
        (
            "a transactional write one past the same cap",
            "TransactWriteItems",
            json!({"TransactItems": puts(CAP + 1)}),
            quoted_puts(CAP + 1),
        ),
        (
            "a PartiQL transaction one past the same cap",
            "ExecuteTransaction",
            json!({"TransactStatements": statements(CAP + 1, &json!({}))}),
            quoted_statements(CAP + 1),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let (status, body) = call(&router, operation, request).await;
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
    }
}

#[tokio::test]
async fn the_other_end_of_the_same_bound_states_the_same_transactional_form() {
    let router = emulator();

    // Below the member's MINIMUM there is no element to quote, so the transactional lists
    // state the member as the API spells it and the bound alone: the two ends of one bound
    // stand side by side here too.
    for (case, operation) in [
        ("an empty transactional read", "TransactGetItems"),
        ("an empty transactional write", "TransactWriteItems"),
    ] {
        let (status, body) = call(&router, operation, json!({"TransactItems": []})).await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code} with {stated:?}"
        );
        assert_eq!(
            stated,
            "1 validation error detected: Value at 'TransactItems' failed to satisfy \
             constraint: Member must have length greater than or equal to 1",
            "case {case:?}: expected the minimum's own clause, got {stated:?}"
        );
        for quoted in ["TransactGetItem(", "TransactWriteItem(", "AttributeValue"] {
            assert!(
                !stated.contains(quoted),
                "case {case:?}: the minimum's clause quotes nothing, got {stated:?}"
            );
        }
    }
}
