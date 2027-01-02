// SPDX-License-Identifier: CC0-1.0

//! WHEN the returned-values member is checked against the set this service STATES, and what that
//! check's clause names — driven over every operation that carries the member, every way a value
//! can sit outside the set, and every documented value rule the same request can break beside it.
//!
//! THE RULE UNDER TEST: the report a write asks to be given back is checked by the service
//! against the value set ITS OWN SENTENCE words for the operation that was served — the spellings
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#ReturnValue")` declares
//! (`NONE ALL_OLD UPDATED_OLD ALL_NEW UPDATED_NEW`) read out with the value that reports nothing
//! LAST, and the value that reports the updated attributes spelled as that operation's own
//! sentence spells it (`UPDATE_NEW` for the single-item writes, the declared `UPDATED_NEW` for
//! the keyed update) — and that check is made BEFORE the values the request carries are walked: a
//! request naming the member outside that set is refused with that clause ALONE, whatever
//! documented rule its own attribute values also break. The clause's FORM (the requirement with
//! neither the member path nor the rejected value) and the two sets themselves are
//! `tests/all/return_values_stated_value_set.rs`'s subject, where the values the member ADMITS
//! are driven too; this suite is about the clause winning over the rules a carried VALUE is held
//! to, and about those rules surfacing the moment the member is inside the set.
//!
//! The rows differ along what the rule generalises over: WHICH operation carries the member (a
//! single-item put, a single-item delete, a keyed update — two of them publishing one set and one
//! the other), HOW the named value sits outside the set (a value nothing like a declared one, a
//! spelling only one of the two clauses lists, a declared spelling in another case, a prefix of
//! one, one with a trailing space), and WHICH documented rule the same request's values break
//! beside it (none at all, an attribute one level past the documented 32 nesting levels, one far
//! past them, a set with no members, a number past the documented 38 significant digits) — and
//! WHERE that value rides (an item's attribute, an expression's substitution value).
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front doors
//! use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok, validation_envelope};
use crate::probe::{probe_table, refusal};

/// The table every row addresses, so the only thing a row can be refused for is what it states
/// about the member or carries as a value.
const TABLE: &str = "ReportMemberPrecedence";

/// The clause the single-item WRITES state for the returned-values member: the requirement alone,
/// over the set those operations print — the value that reports the updated attributes spelled
/// `UPDATE_NEW`, which is the service's own wording rather than the member's declared spelling.
const WRITE_CLAUSE: &str = "Failed to satisfy constraint: Member must satisfy enum value set: \
                            [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]";

/// The same clause as the keyed UPDATE states it, which prints that value as the member's enum
/// DECLARES it: one member, two operations, two sentences — the split
/// `tests/all/return_values_stated_value_set.rs` pins and the service records per operation.
const UPDATE_CLAUSE: &str = "Failed to satisfy constraint: Member must satisfy enum value set: \
                             [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]";

/// The sentence the check states for `operation`, which is the set THAT operation publishes.
fn stated_clause(operation: &str) -> &'static str {
    if operation == "UpdateItem" {
        UPDATE_CLAUSE
    } else {
        WRITE_CLAUSE
    }
}

/// What every such clause carries, whichever set it names — read back where a refusal must name
/// NO set at all.
const SET_REQUIREMENT: &str = "Member must satisfy enum value set:";

/// The documented depth an attribute value may nest to: "DynamoDB supports nested attributes up
/// to 32 levels deep" ("Service, Account, and Table Quotas"), read off the service so no row
/// carries a second copy of it.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// AWS's fixed sentence for that ceiling: the quota lead-in and the clause naming the item's
/// attributes.
const NESTING: &str = "Nesting Levels have exceeded supported limits: Attributes in the item \
                       have nested levels beyond supported limit";

/// The documented precision a number carries: "Number: ... can have up to 38 digits of precision"
/// (same source).
const MAX_SIGNIFICANT_DIGITS: usize = 38;

/// A value nesting `levels` deep, counting the value itself: `levels - 1` containers around a
/// string, alternating map and list so the walk is held to the DEPTH and not to one container.
fn nested(levels: usize) -> Value {
    let mut value = json!({"S": "leaf"});
    for level in 1..levels {
        value = if level % 2 == 0 {
            json!({"L": [value]})
        } else {
            json!({"M": {"inner": value}})
        };
    }
    value
}

/// A number carrying one significant digit more than the documented precision.
fn past_the_precision() -> Value {
    json!({"N": "1".repeat(MAX_SIGNIFICANT_DIGITS + 1)})
}

/// The request `operation` sends for one row: a well-formed call on `TABLE` that carries
/// `carried` as a value and names the returned-values member `asked`.
///
/// The put carries it as an ITEM attribute; the delete and the update carry it as an expression
/// SUBSTITUTION value, which is the other place a single request's values ride in.
fn request(operation: &str, carried: &Value, asked: &str) -> Value {
    let key = json!({"pk": {"S": "one"}});
    match operation {
        "PutItem" => json!({"TableName": TABLE,
                            "Item": {"pk": {"S": "one"}, "payload": carried.clone()},
                            "ReturnValues": asked}),
        "DeleteItem" => json!({"TableName": TABLE, "Key": key,
                               "ConditionExpression": "payload = :v",
                               "ExpressionAttributeValues": {":v": carried.clone()},
                               "ReturnValues": asked}),
        _ => json!({"TableName": TABLE, "Key": key,
                    "UpdateExpression": "SET payload = :v",
                    "ExpressionAttributeValues": {":v": carried.clone()},
                    "ReturnValues": asked}),
    }
}

/// Whether the table holds no item under the partition key every row writes to — what a refused
/// write must leave behind.
async fn nothing_stored(router: &MultiServiceRouter) -> bool {
    let read = ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}}, "ConsistentRead": true}),
    )
    .await;
    read.get("Item").is_none_or(|item| !item.is_object())
}

/// The documented value rules a row can break beside naming the member outside the set, each with
/// the value that breaks it.
fn carried_values() -> Vec<(&'static str, Value)> {
    vec![
        ("a value inside every documented rule", json!({"S": "fine"})),
        (
            "an attribute one level past the documented nesting levels",
            nested(MAX_ATTRIBUTE_DEPTH + 1),
        ),
        (
            "an attribute far past the documented nesting levels",
            nested(MAX_ATTRIBUTE_DEPTH + 9),
        ),
        ("a string set with no members", json!({"SS": []})),
        (
            "a number past the documented significant digits",
            past_the_precision(),
        ),
    ]
}

/// RULE: a request naming the returned-values member outside the set the operation that serves it
/// states is refused with that check's clause alone — whichever operation carried the member,
/// however the named value sits outside the set, and whatever documented rule the request's own
/// values break beside it — and it stores nothing.
#[tokio::test]
async fn the_stated_set_is_the_whole_refusal_whatever_else_the_request_carries() {
    let router = emulator();
    probe_table(&router, TABLE).await;

    // The ways a named value sits outside the set, cycled across the rows so each is driven
    // against more than one operation and more than one carried value.
    let outside = [
        "BOGUS_VALUE",
        "UPDATE_NEW",
        "updated_new",
        "UPDATED",
        "ALL_NEW ",
    ];
    let operations = ["PutItem", "DeleteItem", "UpdateItem"];

    for (at, (carried_case, carried)) in carried_values().into_iter().enumerate() {
        for (at_operation, operation) in operations.into_iter().enumerate() {
            let asked = outside[(at + at_operation) % outside.len()];
            let case = format!("{carried_case}, named {asked:?}");
            let expected = validation_envelope(&[stated_clause(operation).to_string()]);
            let stated = refusal(
                &router,
                &case,
                operation,
                request(operation, &carried, asked),
            )
            .await;
            assert_eq!(
                stated, expected,
                "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
            );
        }
    }

    assert!(
        nothing_stored(&router).await,
        "case after every refusal: a refused write stores nothing, got an item back"
    );
}

/// The OTHER half: the value rules the clause above wins over are really broken, so none of those
/// rows passed by refusing everything — the same requests with the member INSIDE the set are
/// refused about the value instead, each in that rule's own words.
#[tokio::test]
async fn the_same_values_are_reported_once_the_member_is_inside_the_set() {
    let router = emulator();
    probe_table(&router, TABLE).await;

    // (the case, the operation, the value carried, the sentence the refusal about that value must
    // carry) — the nesting rows assert the WHOLE message, the two value-domain rows the sentence
    // their rule states, which `tests/all/value_rules_and_resource_policy.rs` pins in full. The
    // value rides as an ITEM attribute for the put and as an expression SUBSTITUTION value for
    // the keyed update, so both paths a value arrives by are driven on this side too.
    let rows: Vec<(&str, &str, Value, String, bool)> = vec![
        (
            "an attribute one level past the documented nesting levels",
            "PutItem",
            nested(MAX_ATTRIBUTE_DEPTH + 1),
            validation_envelope(&[NESTING.to_string()]),
            true,
        ),
        (
            "an attribute far past the documented nesting levels",
            "PutItem",
            nested(MAX_ATTRIBUTE_DEPTH + 9),
            validation_envelope(&[NESTING.to_string()]),
            true,
        ),
        (
            "a substitution value one level past the documented nesting levels",
            "UpdateItem",
            nested(MAX_ATTRIBUTE_DEPTH + 1),
            validation_envelope(&[NESTING.to_string()]),
            true,
        ),
        (
            "a string set with no members",
            "PutItem",
            json!({"SS": []}),
            "may not be empty".to_string(),
            false,
        ),
        (
            "a number past the documented significant digits",
            "PutItem",
            past_the_precision(),
            format!(
                "Attempting to store more than {MAX_SIGNIFICANT_DIGITS} significant digits in a \
                 Number"
            ),
            false,
        ),
    ];

    // `NONE` is inside both sets and is what every operation that carries the member admits ("If
    // ReturnValues is not specified, or if its value is NONE, then nothing is returned").
    for (case, operation, carried, sentence, whole) in rows {
        let stated = refusal(
            &router,
            case,
            operation,
            request(operation, &carried, "NONE"),
        )
        .await;
        if whole {
            assert_eq!(
                stated, sentence,
                "case {case:?} ({operation}): expected the message {sentence:?}, got {stated:?}"
            );
        } else {
            assert!(
                stated.contains(&sentence),
                "case {case:?} ({operation}): expected a message carrying {sentence:?}, got \
                 {stated:?}"
            );
        }
        assert!(
            !stated.contains(SET_REQUIREMENT),
            "case {case:?}: the member is inside the set, so its clause has no part in this \
             refusal, got {stated:?}"
        );
    }

    // And the CONTROL: the same shape of request, its value inside every rule and its member
    // inside the set, is served — so the rows above are about the values and the member, not
    // about the request's shape.
    let served = ok(
        &router,
        "PutItem",
        request("PutItem", &json!({"S": "fine"}), "NONE"),
    )
    .await;
    assert_eq!(
        served.get("Attributes"),
        None,
        "case the served write: NONE asks for nothing back, got {served}"
    );
    assert!(
        !nothing_stored(&router).await,
        "case the served write: the item it wrote is in the store"
    );
}
