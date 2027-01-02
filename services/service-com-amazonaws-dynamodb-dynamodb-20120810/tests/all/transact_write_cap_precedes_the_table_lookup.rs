// SPDX-License-Identifier: CC0-1.0

//! WHEN the `TransactWriteItems` action cap is applied, relative to everything the service
//! would have to look a table up for, and WHICH actions count toward it.
//!
//! RULE under test: the number of elements a transactional action list carries is held to the
//! `@length` maximum the model declares on the list member BEFORE any element's table is
//! resolved, and EVERY element counts one toward it whichever of the action members it states
//! — so a list past the cap is refused 400 `ValidationException` with the constraint envelope
//! over the clause that names that member, quotes the rejected list and states the bound it
//! broke, whatever else about the request
//! is wrong, while a list AT the cap is served and answered by what its elements actually
//! address.
//!
//! The bound is the model's (`smithy_query(query="operation",
//! operation="TransactWriteItems")` gives `TransactItems` `@required` targeting
//! `TransactWriteItemList`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactWriteItemList")` gives `@length{min:1,max:100}` over
//! a `TransactWriteItem` member, whose `ConditionCheck`, `Put`, `Delete` and `Update` entries
//! are four optional members of one element — one element, one action, one unit of the bound).
//!
//! The message that refusal carries is the sibling suite's to state
//! (`crate::transact_items_cap_refusal`, which drives it over every shape an action comes in);
//! what this suite adds is the PRECEDENCE and the COUNTING:
//!
//! * one element naming a table that was never created makes a list AT the cap
//!   `ResourceNotFoundException` — the per-element table lookup — while the SAME stray element
//!   in a list ONE PAST the cap earns the cap's `ValidationException` instead, so the bound on
//!   the request's own shape is answered first;
//! * a list mixing `ConditionCheck` actions with writes is capped by its element COUNT and not
//!   by how many of them write, so the same actions commit at the cap and are refused one past
//!   it.
//!
//! The rows differ along what the rule generalises over: which action the stray table name
//! arrives in (`Put`, `Delete`, `Update`, `ConditionCheck`), where in the list that element
//! sits (first, in the middle, last), how far past the bound the list goes (one past it and
//! half again as many), and — for the counting — how the elements divide between writes and
//! condition checks. Both refusals are read back against the stored items, so a refused
//! transaction is shown to write nothing.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`), so nothing is asserted that a client could
//! not observe.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_tables;
// The wording of the cap's refusal is stated once, by the suite that drives it over every
// shape an action comes in.
use crate::transact_items_cap_refusal::states_the_quoted_cap_refusal;

/// The table the sound actions address.
const ORDERS: &str = "TransactCapOrders";

/// The second table, holding the items the `ConditionCheck` actions guard.
const GUARDS: &str = "TransactCapGuards";

/// A table name no call of this suite ever creates, so an element naming it addresses nothing.
const ABSENT: &str = "TransactCapNeverCreated";

/// The one attribute both tables are keyed on.
const KEY: &str = "pk";

/// The cap the model declares on the action list.
const CAP: usize = 100;

/// How many guard items the second table holds, which is the most `ConditionCheck` actions a
/// row can state.
const GUARDS_SEEDED: usize = 2;

/// The whole message a data-plane call against a table that is not there earns: AWS's fixed
/// sentence, with no resource detail appended.
const NOT_FOUND: &str = "Requested resource not found";

/// The key of guard item `index`.
fn guard_key(index: usize) -> String {
    format!("guard-{index}")
}

/// One emulator with both tables active and the guard items in place.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_tables(
        &router,
        &[ORDERS.to_string(), GUARDS.to_string()],
        &[(KEY, "HASH", "S")],
    )
    .await;
    for index in 0..GUARDS_SEEDED {
        ok(
            &router,
            "PutItem",
            json!({"TableName": GUARDS, "Item": {KEY: {"S": guard_key(index)}}}),
        )
        .await;
    }
    router
}

/// A `Put` of one item into `table`, keyed on `key`.
fn put(table: &str, key: &str) -> Value {
    json!({"Put": {"TableName": table, "Item": {KEY: {"S": key}, "tally": {"N": "1"}}}})
}

/// A `ConditionCheck` that one item of `table` exists, which writes nothing.
fn condition_check(table: &str, key: &str) -> Value {
    json!({"ConditionCheck": {
        "TableName": table,
        "Key": {KEY: {"S": key}},
        "ConditionExpression": "attribute_exists(pk)",
    }})
}

/// The action an element naming the absent table arrives in.
#[derive(Clone, Copy, Debug)]
enum Stray {
    Put,
    Delete,
    Update,
    ConditionCheck,
}

impl Stray {
    /// That element, addressing the table that was never created.
    fn element(self) -> Value {
        let key = json!({KEY: {"S": "stray"}});
        match self {
            Self::Put => put(ABSENT, "stray"),
            Self::Delete => json!({"Delete": {"TableName": ABSENT, "Key": key}}),
            Self::Update => json!({"Update": {
                "TableName": ABSENT,
                "Key": key,
                "UpdateExpression": "SET tally = :n",
                "ExpressionAttributeValues": {":n": {"N": "1"}},
            }}),
            Self::ConditionCheck => condition_check(ABSENT, "stray"),
        }
    }
}

/// Where in the list the stray element sits.
#[derive(Clone, Copy, Debug)]
enum At {
    First,
    Middle,
    Last,
}

impl At {
    /// Its 0-based position in a list of `total` elements.
    fn position(self, total: usize) -> usize {
        match self {
            Self::First => 0,
            Self::Middle => total / 2,
            Self::Last => total.saturating_sub(1),
        }
    }
}

/// A list of `total` actions: sound `Put`s into the orders table, with the stray element at
/// `at`. The sound keys carry `prefix`, so one row's writes cannot be confused with another's.
fn list_with_a_stray(total: usize, stray: Stray, at: At, prefix: &str) -> Vec<Value> {
    let position = at.position(total);
    (0..total)
        .map(|index| {
            if index == position {
                stray.element()
            } else {
                put(ORDERS, &format!("{prefix}-{index}"))
            }
        })
        .collect()
}

/// How many items `table` holds, read with a consistent scan.
async fn stored(router: &MultiServiceRouter, table: &str) -> i64 {
    let scanned = ok(
        router,
        "Scan",
        json!({"TableName": table, "ConsistentRead": true}),
    )
    .await;
    scanned["Count"].as_i64().unwrap_or_default()
}

#[tokio::test]
async fn the_action_cap_outranks_the_per_action_table_lookup() {
    let router = seeded().await;

    // (case, the action the stray table name arrives in, where it sits)
    let rows: Vec<(String, Stray, At)> = [
        Stray::Put,
        Stray::Delete,
        Stray::Update,
        Stray::ConditionCheck,
    ]
    .into_iter()
    .flat_map(|stray| {
        [At::First, At::Middle, At::Last]
            .into_iter()
            .map(move |at| (format!("a stray {stray:?} {at:?} in the list"), stray, at))
    })
    .collect();

    for (case, stray, at) in rows {
        // AT the cap the request is served, so the element that addresses nothing is what
        // the refusal is about.
        let at_the_cap = list_with_a_stray(CAP, stray, at, "capped");
        let (status, answered) = call(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": Value::Array(at_the_cap)}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                NOT_FOUND.to_string()
            ),
            "case {case:?} at the cap: expected the table lookup's refusal, got {status} with \
             {answered}"
        );

        // One past it — and half again as many — the cap's own refusal wins, with the same
        // stray element in the same place.
        for total in [CAP + 1, CAP + CAP / 2] {
            let over = list_with_a_stray(total, stray, at, "over");
            let (status, answered) = call(
                &router,
                "TransactWriteItems",
                json!({"TransactItems": Value::Array(over)}),
            )
            .await;
            let stated = message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?} at {total} actions: expected the cap's refusal to outrank the \
                 table lookup, got {status} with {answered}"
            );
            assert!(
                states_the_quoted_cap_refusal(&stated),
                "case {case:?} at {total} actions: expected the cap's own refusal, got \
                 {stated:?}"
            );
        }
    }

    // Neither refusal wrote anything: the orders table is still empty, and so is the guard
    // table beyond the items it was seeded with.
    let written = stored(&router, ORDERS).await;
    assert_eq!(
        written, 0,
        "case the refused transactions: expected no item written, got {written}"
    );
    let guards = stored(&router, GUARDS).await;
    assert_eq!(
        guards,
        i64::try_from(GUARDS_SEEDED).unwrap_or_default(),
        "case the refused transactions: expected the guard items untouched, got {guards}"
    );

    // And a list AT the cap whose every element resolves is applied in full, which is what
    // makes the rows above about the bound and the lookup rather than about the surface
    // turning the request down.
    let sound: Vec<Value> = (0..CAP)
        .map(|index| put(ORDERS, &format!("sound-{index}")))
        .collect();
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(sound)}),
    )
    .await;
    let written = stored(&router, ORDERS).await;
    assert_eq!(
        written,
        i64::try_from(CAP).unwrap_or_default(),
        "case a sound list at the cap: expected every action applied, got {written} items"
    );
}

#[tokio::test]
async fn a_condition_check_counts_one_toward_the_cap_like_every_other_action() {
    let router = seeded().await;

    // (case, how many of the elements write, how many are condition checks) — the two always
    // sum to the cap, so each row is one division of the same bound.
    let rows: Vec<(String, usize, usize)> = (0..=GUARDS_SEEDED)
        .map(|checks| {
            let writes = CAP - checks;
            (
                format!("{writes} puts and {checks} condition checks"),
                writes,
                checks,
            )
        })
        .collect();

    let mut expected_items = 0_i64;
    for (row, (case, writes, checks)) in rows.into_iter().enumerate() {
        let actions = |writes: usize, prefix: &str| -> Vec<Value> {
            (0..writes)
                .map(|index| put(ORDERS, &format!("{prefix}-{index}")))
                .chain((0..checks).map(|index| condition_check(GUARDS, &guard_key(index))))
                .collect()
        };

        // ONE more write than the row's division, so the same condition checks push the list
        // one element past the cap: the request is refused by the bound, and nothing it
        // carried is written.
        let refused_prefix = format!("r{row}-refused");
        let over = actions(writes + 1, &refused_prefix);
        let (status, answered) = call(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": Value::Array(over)}),
        )
        .await;
        let stated = message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} plus one write: expected the cap's refusal, got {status} with \
             {answered}"
        );
        assert!(
            states_the_quoted_cap_refusal(&stated),
            "case {case:?} plus one write: expected the cap's own refusal, got {stated:?}"
        );
        let after_the_refusal = stored(&router, ORDERS).await;
        assert_eq!(
            after_the_refusal, expected_items,
            "case {case:?} plus one write: expected no new item, got {after_the_refusal} where \
             {expected_items} stood"
        );

        // The row's own division is AT the cap, so it commits exactly its writes — the
        // condition checks counting toward the bound without writing anything themselves.
        let committed_prefix = format!("r{row}-committed");
        ok(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": Value::Array(actions(writes, &committed_prefix))}),
        )
        .await;
        expected_items += i64::try_from(writes).unwrap_or_default();
        let after_the_commit = stored(&router, ORDERS).await;
        assert_eq!(
            after_the_commit, expected_items,
            "case {case:?}: expected {expected_items} items stored, got {after_the_commit}"
        );
        let first = ok(
            &router,
            "GetItem",
            json!({
                "TableName": ORDERS,
                "Key": {KEY: {"S": format!("{committed_prefix}-0")}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            first["Item"][KEY],
            json!({"S": format!("{committed_prefix}-0")}),
            "case {case:?}: expected the committed items readable, got {first}"
        );
        let refused = ok(
            &router,
            "GetItem",
            json!({
                "TableName": ORDERS,
                "Key": {KEY: {"S": format!("{refused_prefix}-0")}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            refused.get("Item"),
            None,
            "case {case:?} plus one write: expected nothing of the refused list written, got \
             {refused}"
        );
    }

    // The guard items the condition checks read are untouched by either call.
    for index in 0..GUARDS_SEEDED {
        let guard = ok(
            &router,
            "GetItem",
            json!({
                "TableName": GUARDS,
                "Key": {KEY: {"S": guard_key(index)}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            guard["Item"],
            json!({KEY: {"S": guard_key(index)}}),
            "case guard {index}: expected the checked item unchanged, got {guard}"
        );
    }
}
