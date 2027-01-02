// SPDX-License-Identifier: CC0-1.0

//! WHAT of a rejected value a `ValidationException` states, and WHICH bound it reports it
//! against — three rules, each over a TABLE of inputs rather than one recorded request.
//!
//! RULE 1 — the sentence a text that denotes no number earns names the text the request
//! sent, behind the separator that introduces it: `The parameter cannot be converted
//! to a numeric value: <the text>`, whatever that text is — the SENTENCE and its separator are
//! the FIXED half and the text behind them the variable one, so a text of NO characters is
//! named behind that separator as the nothing it is. The
//! numeric domain is
//! service behaviour and not a model trait (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#AttributeValue")` types `N` as a plain string), and the
//! FORM the sentence is stated in follows the operation: the writes state it inside the
//! `<N> validation error(s) detected: ` envelope and the reads state it alone. The rows span
//! the malformed texts (a word, an exponent with no mantissa, a sign alone, two decimal
//! points, a hexadecimal spelling, the empty text), the member the text arrived in (a `Key`,
//! an `ExpressionAttributeValues` entry, a legacy `Expected` value, an item attribute) and
//! both forms.
//!
//! RULE 2 — a transactional action list outside the `@length` bound the model declares for
//! it is reported by the bound it broke at the member the refusal names: past the MAXIMUM the
//! clause QUOTES the rejected list at the member path the request validator reports it under.
//! The bound comes from the model
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TransactGetItemList")` and
//! `TransactWriteItemList` are `@length{min:1,max:100}`). The rows span both transactional
//! surfaces, the action their elements state and how far past the cap the list went, with the
//! bound itself driven as the served call it is. The MINIMUM of the same bound, where there is
//! no element to quote, is pinned beside the maximum by
//! `tests/all/transact_items_cap_refusal.rs`.
//!
//! RULE 3 — WHICH bound an EMPTY table name is reported against follows the refusal that
//! states it. The member admits a table's ARN as well as a name
//! (`smithy_query(query="operation", operation="UpdateItem,GetItem,PutItem,Scan")` gives
//! `TableName` target `TableArn`, `@length` 1..1024), so on the operations whose refusal of a
//! request stating no value for another required member masks the name form the empty name is
//! ONE clause naming that member's own minimum, with the submitted value quoted, counted
//! beside every other member the same request broke. Every other refusal states the 3..255
//! form a table NAME takes, as the ONE clause a member contributes: the first rule of that
//! form the value breaks — for the empty name the floor of 3, with nothing of the expression
//! the same value is also outside of. The
//! 3..255 form also answers for every value the minimum ADMITS, on every operation alike. The
//! rows span both groups, the operations inside each, how many other members the same request
//! breaks, and the names on either side of the minimum.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};

use crate::emulator::{
    absent_clause, call, emulator, error_code, message, ok, validation_envelope,
};
use crate::table_items::create_active_table;

/// The table the rows address: a string partition key and a NUMBER sort key, so a malformed
/// `N` can arrive as a key as well as an attribute.
const TABLE: &str = "RefusedValueEchoes";

/// The fixed text of the sentence a text that denotes no number earns.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// That sentence over `text`: the fixed sentence, and behind it — introduced by the `: `
/// separator that belongs to the sentence rather than to the text — the text the request sent,
/// a request that carried no characters being named behind that separator as the nothing it is.
fn not_numeric(text: &str) -> String {
    format!("{NOT_NUMERIC}: {text}")
}

/// The cap both transactional action lists declare.
const CAP: usize = 100;

/// An emulator holding one ACTIVE table of that schema.
async fn seeded() -> smithy_server_runtime::MultiServiceRouter {
    let router = emulator();
    create_active_table(
        &router,
        TABLE,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    router
}

/// The refusal `request` earns, asserted a 400 `ValidationException` first so a different
/// answer is reported as itself.
async fn refusal(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with {body}"
    );
    message(&body)
}

// ===========================================================================
// RULE 1. The numeric sentence names the text the request sent
// ===========================================================================

#[tokio::test]
async fn a_text_that_denotes_no_number_is_named_by_the_sentence_that_refuses_it() {
    let router = seeded().await;

    // The texts: every way a text can denote no number at all, the empty text among them.
    let texts = ["abc", "e2", "-", "1.2.3", "0x10", ""];

    for text in texts {
        let clause = not_numeric(text);
        // The two forms a clause about a value the request carried takes: the reads state the
        // sentence alone and the writes state it inside the envelope that counts clauses.
        let enveloped = validation_envelope(std::slice::from_ref(&clause));
        // Each position the text can arrive in, with the form that surface states a clause
        // about a value the request carried in: a write inside the envelope, a read alone.
        let rows: Vec<(&str, &str, Value, String)> = vec![
            (
                "a key of a keyed read",
                "GetItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
                clause.clone(),
            ),
            (
                "a key of a keyed write",
                "DeleteItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
                enveloped.clone(),
            ),
            (
                "a condition's substituted value",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "ConditionExpression": "v = :cond",
                       "ExpressionAttributeValues": {":cond": {"N": text}}}),
                enveloped.clone(),
            ),
            (
                "a legacy expectation's value",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "Expected": {"v": {"Value": {"N": text}}}}),
                // A value a legacy condition map compares against earns the clause in the
                // envelope its write states its condition-member refusals in, whichever write
                // carried the map ([`crate::legacy_expected_shape_envelope`] owns that rule).
                enveloped.clone(),
            ),
            (
                "an update's substituted value",
                "UpdateItem",
                json!({"TableName": TABLE,
                       "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "UpdateExpression": "SET note = :val",
                       "ExpressionAttributeValues": {":val": {"N": text}}}),
                enveloped.clone(),
            ),
            (
                "an attribute of an item a write stores",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": text}}}),
                enveloped.clone(),
            ),
            (
                "a member of a number set nested in a list",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"},
                                "v": {"L": [{"NS": [text]}]}}}),
                enveloped.clone(),
            ),
        ];

        for (position, operation, request, expected) in rows {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_number_the_domain_holds_is_stored_and_read_back() {
    let router = seeded().await;

    // The other side of the same rule: a text the numeric domain DOES hold is no refusal at
    // all, so the rows above are about the texts and not about the member they arrived in.
    for (case, text, stored) in [
        ("a whole number", "12", "12"),
        ("a number with a fraction", "1.50", "1.5"),
        ("a negative number", "-3", "-3"),
        ("a number written with an exponent", "1e2", "100"),
    ] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": case}, "sk": {"N": "1"}, "v": {"N": text}}}),
        )
        .await;
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": case}, "sk": {"N": "1"}},
                   "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read["Item"]["v"]["N"],
            json!(stored),
            "case {case:?}: expected the stored number {stored:?}, got {read}"
        );
    }
}

// ===========================================================================
// RULE 2. A capped collection of request objects quotes the list it rejected
// ===========================================================================

/// One `Get` of element `index`.
fn get(index: usize) -> Value {
    json!({"Get": {"TableName": TABLE, "Key": {"pk": {"S": format!("k{index}")},
                                               "sk": {"N": index.to_string()}}}})
}

/// One `Put` of element `index`, carrying attributes of several datatypes so the refusal is
/// driven over every shape a value comes in rather than over one string.
fn put(index: usize) -> Value {
    json!({"Put": {"TableName": TABLE,
                   "Item": {"pk": {"S": format!("k{index}")},
                            "sk": {"N": index.to_string()},
                            "note": {"S": "quoted"},
                            "tags": {"SS": ["a", "b"]}}}})
}

/// One `Delete` of element `index`.
fn delete(index: usize) -> Value {
    json!({"Delete": {"TableName": TABLE, "Key": {"pk": {"S": format!("k{index}")},
                                                  "sk": {"N": index.to_string()}}}})
}

/// One row of the capped-list table: the case, the operation, the action its elements state,
/// and how many of them the request carries.
struct CappedList {
    case: &'static str,
    operation: &'static str,
    element: fn(usize) -> Value,
    count: usize,
}

#[tokio::test]
async fn a_capped_action_list_quotes_the_list_it_rejected_and_nothing_it_counted() {
    let router = seeded().await;

    // The rows: both surfaces, the action their elements state, and how far past the cap the
    // list went — one past it and half again as many.
    let rows: Vec<CappedList> = vec![
        CappedList {
            case: "a transactional read",
            operation: "TransactGetItems",
            element: get,
            count: CAP + 1,
        },
        CappedList {
            case: "a transactional read far past the cap",
            operation: "TransactGetItems",
            element: get,
            count: CAP + CAP / 2,
        },
        CappedList {
            case: "a transactional write",
            operation: "TransactWriteItems",
            element: put,
            count: CAP + 1,
        },
        CappedList {
            case: "a transactional write of deletes",
            operation: "TransactWriteItems",
            element: delete,
            count: CAP + CAP / 2,
        },
    ];

    for CappedList {
        case,
        operation,
        element,
        count,
    } in rows
    {
        let actions: Vec<Value> = (0..count).map(element).collect();
        let stated = refusal(
            &router,
            case,
            operation,
            json!({"TransactItems": Value::Array(actions)}),
        )
        .await;
        assert!(
            crate::transact_items_cap_refusal::states_the_quoted_cap_refusal(&stated),
            "case {case:?} ({operation}): expected the quoted-list cap refusal, got {stated:?}"
        );
        // What the clause quotes IS the list the request sent: the key every row's first
        // element addressed reaches the caller in the frame a value is rendered in.
        assert!(
            stated.contains("pk=AttributeValue(s=k0,"),
            "case {case:?} ({operation}): expected the submitted list quoted, got {stated:?}"
        );
        // What the clause quotes is what the request CARRIED; what this emulator COUNTED about
        // it reaches no caller: no summary of the collection, no byte total.
        for leaked in ["101 items", "150 items", " bytes", "emulator"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_list_at_the_cap_is_served_and_applied() {
    let router = seeded().await;

    // The bound itself: a list AT the cap is no constraint violation, which is what makes
    // the rows above about the bound and not an off-by-one.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": (0..CAP).map(put).collect::<Vec<Value>>()}),
    )
    .await;
    let read = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": (0..CAP).map(get).collect::<Vec<Value>>()}),
    )
    .await;
    let answered = read["Responses"].as_array().map(Vec::len);
    assert_eq!(
        answered,
        Some(CAP),
        "case \"a transaction at the cap\": expected one response per action, got {read}"
    );
}

// ===========================================================================
// RULE 3. WHICH bound an empty name is reported by follows the refusal
// ===========================================================================

#[tokio::test]
async fn an_empty_name_is_reported_by_the_bound_the_refusal_states_it_against() {
    let router = seeded().await;

    // The clause the minimum the member declares earns, with the submitted name quoted — what
    // the operations that mask the name FORM for a request stating no value for another
    // required member state.
    let below_the_minimum = "Value '' at 'tableName' failed to satisfy constraint: Member must \
                             have length greater than or equal to 1"
        .to_string();
    // The clause the FORM a table NAME takes earns for the same value: the form's floor, and
    // the expression the empty name is outside of too — the form is the whole shape the value
    // has to have, so a refusal that states it states every rule the value broke.
    let below_the_form = "Value '' at 'tableName' failed to satisfy constraint: Member must have \
                          length greater than or equal to 3"
        .to_string();
    let outside_the_form = "Value '' at 'tableName' failed to satisfy constraint: Member must \
                            satisfy regular expression pattern: [a-zA-Z0-9_.-]+"
        .to_string();
    let capacity = "Value 'BOGUS' at 'returnConsumedCapacity' failed to satisfy constraint: \
                    Member must satisfy enum value set: [INDEXES, TOTAL, NONE]"
        .to_string();
    let returned = "Value 'BOGUS2' at 'returnValues' failed to satisfy constraint: Member must \
                    satisfy enum value set: [ALL_NEW, UPDATED_OLD, ALL_OLD, NONE, UPDATED_NEW]"
        .to_string();

    // The rows: the operation that resolves a table, the request, and the clauses its
    // refusal states in order.
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "an update breaking two enumerated members and stating no key",
            "UpdateItem",
            json!({"TableName": "", "ReturnConsumedCapacity": "BOGUS",
                   "ReturnValues": "BOGUS2"}),
            vec![
                capacity.clone(),
                below_the_minimum.clone(),
                returned.clone(),
                absent_clause("key"),
            ],
        ),
        (
            "an update stating no key",
            "UpdateItem",
            json!({"TableName": "", "ReturnConsumedCapacity": "BOGUS"}),
            vec![
                capacity.clone(),
                below_the_minimum.clone(),
                absent_clause("key"),
            ],
        ),
        (
            "a keyed read stating no key",
            "GetItem",
            json!({"TableName": "", "ReturnConsumedCapacity": "BOGUS"}),
            vec![
                below_the_form.clone(),
                outside_the_form.clone(),
                absent_clause("key"),
                capacity.clone(),
            ],
        ),
        (
            "a single-item write stating no item",
            "PutItem",
            json!({"TableName": "", "ReturnConsumedCapacity": "BOGUS"}),
            vec![
                absent_clause("item"),
                capacity.clone(),
                below_the_minimum.clone(),
            ],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let masked = clauses.contains(&below_the_minimum);
        let stated = refusal(&router, case, operation, request).await;
        let expected = validation_envelope(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
        // Where the operation masks it, never the form a table NAME takes: one value, one
        // bound, and it is the one that refusal states it against.
        if masked {
            for absent in [
                "greater than or equal to 3",
                "regular expression pattern",
            ] {
                assert!(
                    !stated.contains(absent),
                    "case {case:?} ({operation}): the refusal must not state {absent:?}, got \
                     {stated:?}"
                );
            }
        }
    }

    // The other group, read back beside it: an operation whose refusal of that member is the
    // request validator's own states the FORM for the same value, so the line between the two
    // is visible rather than assumed.
    let form = validation_envelope(&[below_the_form, outside_the_form]);
    for operation in ["DescribeContinuousBackups", "DescribeTimeToLive"] {
        let case = format!("an empty name on {operation}");
        let stated = refusal(&router, &case, operation, json!({"TableName": ""})).await;
        assert_eq!(
            stated, form,
            "case {case:?}: expected the name form {form:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_name_the_minimum_admits_is_held_to_the_table_name_form() {
    let router = seeded().await;

    // The other side of the same rule: every name the minimum ADMITS is held to the form a
    // table name takes, at that minimum and past it.
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "a one-character name, at the minimum",
            "a",
            vec!["Member must have length greater than or equal to 3".to_string()],
        ),
        (
            "a two-character name, inside the minimum and below the form",
            "ab",
            vec!["Member must have length greater than or equal to 3".to_string()],
        ),
        (
            "a name spelled with a character the form does not admit",
            "bad name!",
            vec!["Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+".to_string()],
        ),
    ];

    for (case, name, requirements) in rows {
        let stated = refusal(
            &router,
            case,
            "PutItem",
            json!({"TableName": name, "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
        )
        .await;
        for requirement in requirements {
            let clause =
                format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}");
            assert!(
                stated.contains(&clause),
                "case {case:?}: expected the clause {clause:?}, got {stated:?}"
            );
        }
        assert!(
            !stated.contains("greater than or equal to 1"),
            "case {case:?}: a name the minimum admits is not reported by it, got {stated:?}"
        );
    }

    // And a name INSIDE the form is no constraint violation at all: the write is served.
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
    )
    .await;
}
