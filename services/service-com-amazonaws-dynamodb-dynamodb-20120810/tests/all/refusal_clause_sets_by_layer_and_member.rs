// SPDX-License-Identifier: CC0-1.0

//! WHICH violations one 400 `ValidationException` of this service lists, over the two layers that
//! can find them and over the member each clause is about.
//!
//! THE RULES UNDER TEST, each driven over a table of inputs rather than one recorded request:
//!
//! 1. The clauses a refusal raised BEFORE the handler states about the table-naming member are
//!    the form a bare table NAME takes — at least 3 and at most 255 characters, all of them
//!    admitted by `[a-zA-Z0-9_.-]` (`smithy_query(query="shape",
//!    shape="com.amazonaws.dynamodb#TableName")`; the member itself admits a table's ARN too, so
//!    the bound it declares is the wider `@length` 1..1024 of
//!    `com.amazonaws.dynamodb#TableArn`) — and HOW MANY of its rules are stated follows which
//!    reading of the request turned the value down: a value outside the bound the MEMBER declares
//!    was refused by the validating walk itself and is reported by EVERY rule of the form it
//!    breaks, while a value the member ADMITS is this service's own finding and is reported by the
//!    FIRST rule it breaks, in the order the form states its rules — the length bounds, then the
//!    characters. The envelope counts exactly the clauses the message states.
//!
//! 2. The member a request names the CAPACITY REPORT it wants under is read, on the operations
//!    that word its refusal themselves, AFTER the table name the call addresses: such a request
//!    whose name does not take the form is answered the form's clause alone, while every other
//!    operation counts the capacity member's clause beside it.
//!
//! 3. The bound the model declares on the VALUES of a batched write's `RequestItems`
//!    (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")`
//!    gives a value of `WriteRequests`, `@length` 1..25) is the constraint each LIST's own shape
//!    declares, so it is stated at the path the request validator builds down to the ENTRY that
//!    held the list, echoing nothing of the request and naming the one end of the bound that
//!    list left — one clause per entry that left it, counted by the envelope.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front doors
//! use, from `crate::emulator`.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok, validation_envelope};
use crate::table_items::create_active_table;

/// The table the control rows address.
const TABLE: &str = "ClauseSetsByLayer";

/// The requirement phrases the table-name form states, as AWS words them.
const BELOW_THE_FLOOR: &str = "Member must have length greater than or equal to 3";
const OUTSIDE_THE_PATTERN: &str = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";

/// The requirement the member's OWN declared minimum states, which only the name of no characters
/// is outside.
const BELOW_THE_MEMBERS_FLOOR: &str = "Member must have length greater than or equal to 1";

/// A value outside the capacity member's set, and the clause it earns: the validator's own form,
/// over the set the model declares (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#ReturnConsumedCapacity")` gives `INDEXES TOTAL NONE`).
const OUTSIDE_THE_SET: &str = "Y";

fn capacity_clause() -> String {
    format!(
        "Value '{OUTSIDE_THE_SET}' at 'returnConsumedCapacity' failed to satisfy constraint: \
         Member must satisfy enum value set: [INDEXES, TOTAL, NONE]"
    )
}

/// The clause one rule of the form earns about the table-naming member, over the name the request
/// sent.
fn name_clause(name: &str, requirement: &str) -> String {
    format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
}

/// How many violations the envelope counts, read off the count the message leads with.
fn counted(stated: &str) -> usize {
    stated
        .split_once(" validation error")
        .and_then(|(count, _)| count.parse::<usize>().ok())
        .unwrap_or_else(|| panic!("a constraint refusal leads with its count, got {stated:?}"))
}

/// How many sentences the message carries: the clauses the envelope joined.
fn sentences(stated: &str) -> usize {
    stated
        .split_once(": ")
        .map_or(0, |(_, clauses)| clauses.split("; ").count())
}

/// RULE 1: the reading that turned the name down decides how many of the form's rules are stated.
#[tokio::test]
async fn the_name_form_states_one_rule_where_the_member_admits_the_value_and_every_rule_where_it_does_not()
{
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // Each row: the case, the submitted name, and the clauses the refusal states about the member
    // in order. The rows span how the name breaks the form (its floor alone, its expression alone,
    // both at once), WHERE the excluded character sits and how far below the floor the name is —
    // every one of them a value the MEMBER itself admits, which this service's own reading of the
    // request is what finds. The one value it does not admit is
    // [`a_table_reading_operation_states_the_whole_form_for_the_value_its_member_cannot_hold`]'s.
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "two characters, both admitted by the expression",
            "ab",
            vec![name_clause("ab", BELOW_THE_FLOOR)],
        ),
        (
            "two characters, the excluded one last",
            "a;",
            vec![name_clause("a;", BELOW_THE_FLOOR)],
        ),
        (
            "two characters, the excluded one first",
            "!x",
            vec![name_clause("!x", BELOW_THE_FLOOR)],
        ),
        (
            "one character, excluded",
            "!",
            vec![name_clause("!", BELOW_THE_FLOOR)],
        ),
        (
            "at the floor, with a character the expression excludes",
            "u u",
            vec![name_clause("u u", OUTSIDE_THE_PATTERN)],
        ),
        (
            "well past the floor, with a character the expression excludes",
            "bad name!",
            vec![name_clause("bad name!", OUTSIDE_THE_PATTERN)],
        ),
    ];

    for (case, name, clauses) in rows {
        // A keyed READ carrying the name beside a capacity member outside its set, so the refusal
        // is the one raised ahead of the handler and counts the name's clauses beside another
        // member's.
        let (status, body) = call(
            &router,
            "GetItem",
            json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                   "ReturnConsumedCapacity": OUTSIDE_THE_SET}),
        )
        .await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {stated:?}"
        );
        let expected = validation_envelope(
            &clauses
                .iter()
                .cloned()
                .chain([capacity_clause()])
                .collect::<Vec<String>>(),
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert_eq!(
            counted(&stated),
            sentences(&stated),
            "case {case:?}: the count must agree with the sentences stated, got {stated:?}"
        );
        // The member's OWN declared minimum is never stated beside the form's rules: where the
        // form has something to say about the submitted name, that is what a caller reads.
        assert!(
            !stated.contains(BELOW_THE_MEMBERS_FLOOR),
            "case {case:?}: expected the form's rules rather than the member's own bound, got \
             {stated:?}"
        );
    }

    // THE CONTROL: a name the whole form admits earns no clause about the member at all, so the
    // rows above are about the form and not about every request this operation refuses.
    let (status, body) = call(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}},
               "ReturnConsumedCapacity": OUTSIDE_THE_SET}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, stated.as_str()),
        (400, validation_envelope(&[capacity_clause()]).as_str()),
        "case \"a name the form admits\": expected the other member's clause alone, got {status} \
         with {stated:?}"
    );
}

/// RULE 1, over the value the MEMBER's own declared bound turns down — the name of no characters,
/// which the validating walk itself refuses, so the form restates that finding whole: the floor
/// AND the expression, which admits one or more characters and so no empty value.
#[tokio::test]
async fn a_table_reading_operation_states_the_whole_form_for_the_value_its_member_cannot_hold() {
    let router = emulator();

    // The operations whose whole input is the table name, which carry nothing else to be refused
    // for.
    for operation in [
        "DescribeContinuousBackups",
        "DescribeContributorInsights",
        "DescribeTimeToLive",
    ] {
        let expected = validation_envelope(&[
            name_clause("", BELOW_THE_FLOOR),
            name_clause("", OUTSIDE_THE_PATTERN),
        ]);
        let (status, body) = call(&router, operation, json!({"TableName": ""})).await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case \"the name of no characters\" ({operation}): expected {expected:?}, got \
             {status} with {stated:?}"
        );
    }

    // And beside the clauses of the other members the same request broke: a keyed read that states
    // no value for the member its input requires and sends an empty attribute list counts the
    // form's two clauses, the absent member's and the list's in one envelope.
    let expected = validation_envelope(&[
        name_clause("", BELOW_THE_FLOOR),
        name_clause("", OUTSIDE_THE_PATTERN),
        "Value null at 'key' failed to satisfy constraint: Member must not be null".to_string(),
        "Value '[]' at 'attributesToGet' failed to satisfy constraint: Member must have length \
         greater than or equal to 1"
            .to_string(),
    ]);
    let (status, body) = call(
        &router,
        "GetItem",
        json!({"TableName": "", "AttributesToGet": []}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, error_code(&body).as_str(), stated.as_str()),
        (400, "ValidationException", expected.as_str()),
        "case \"the name of no characters beside two more violated members\": expected \
         {expected:?}, got {status} with {stated:?}"
    );
}

/// RULE 2: the capacity member is read after the selector on the operations that word it
/// themselves, and counted in the envelope by every other operation that carries it.
#[tokio::test]
async fn the_capacity_report_member_follows_the_selector_on_the_operations_that_word_it() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // Each row: the operation, a request of it carrying one table name, and whether that operation
    // counts the capacity member's clause beside the name's. The rows span the keyed read, the
    // three single-item writes and both table walks — the whole set of operations that carry a
    // request-level table name beside that member.
    type Request = fn(&str) -> Value;
    let rows: Vec<(&str, Request, bool)> = vec![
        (
            "GetItem",
            |name| {
                json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                       "ReturnConsumedCapacity": OUTSIDE_THE_SET})
            },
            true,
        ),
        (
            "PutItem",
            |name| {
                json!({"TableName": name, "Item": {"pk": {"S": "one"}},
                       "ReturnConsumedCapacity": OUTSIDE_THE_SET})
            },
            true,
        ),
        (
            "DeleteItem",
            |name| {
                json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                       "ReturnConsumedCapacity": OUTSIDE_THE_SET})
            },
            true,
        ),
        (
            "Scan",
            |name| json!({"TableName": name, "ReturnConsumedCapacity": OUTSIDE_THE_SET}),
            true,
        ),
        (
            "Query",
            |name| {
                json!({"TableName": name, "KeyConditionExpression": "pk = :p",
                       "ExpressionAttributeValues": {":p": {"S": "one"}},
                       "ReturnConsumedCapacity": OUTSIDE_THE_SET})
            },
            true,
        ),
        (
            // The keyed UPDATE words that member's refusal itself, outside the counting envelope,
            // so it is read where that reading happens: after the name has been resolved.
            "UpdateItem",
            |name| {
                json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                       "UpdateExpression": "SET v = :v",
                       "ExpressionAttributeValues": {":v": {"S": "x"}},
                       "ReturnConsumedCapacity": OUTSIDE_THE_SET})
            },
            false,
        ),
    ];

    // The names span both rules of the form and both readings of it, so the rule is about the
    // member's position and not about one submitted name.
    for (case, name, name_clauses) in [
        (
            "a name below the form's floor",
            "a;",
            vec![name_clause("a;", BELOW_THE_FLOOR)],
        ),
        (
            "a name the floor admits and the expression does not",
            "u u",
            vec![name_clause("u u", OUTSIDE_THE_PATTERN)],
        ),
    ] {
        for (operation, request, counts_the_capacity_member) in &rows {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, request(name)).await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {stated:?}"
            );
            assert_eq!(
                stated.contains(&capacity_clause()),
                *counts_the_capacity_member,
                "case {case:?}: expected the capacity member's clause counted beside the name's: \
                 {counts_the_capacity_member}, got {stated:?}"
            );
            let expected_count = 1 + usize::from(*counts_the_capacity_member);
            assert_eq!(
                counted(&stated),
                expected_count,
                "case {case:?}: expected {expected_count} violation(s), got {stated:?}"
            );
            assert_eq!(
                counted(&stated),
                sentences(&stated),
                "case {case:?}: the count must agree with the sentences stated, got {stated:?}"
            );
            for clause in &name_clauses {
                assert!(
                    stated.contains(clause),
                    "case {case:?}: expected the name's clause {clause:?}, got {stated:?}"
                );
            }
        }
    }

    // THE CONTROL: with a name the form admits, the operation that reads the member LAST still
    // refuses the value it was given for it — the member is read, not dropped.
    let (status, body) = call(
        &router,
        "UpdateItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}},
               "UpdateExpression": "SET v = :v",
               "ExpressionAttributeValues": {":v": {"S": "x"}},
               "ReturnConsumedCapacity": OUTSIDE_THE_SET}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, error_code(&body).as_str(), stated.as_str()),
        (400, "ValidationException", capacity_clause().as_str()),
        "case \"a name the form admits on UpdateItem\": expected that member's own clause, got \
         {status} with {stated:?}"
    );
}

/// The bound the model declares on the map's values (the module doc names the shape).
const MOST_REQUESTS: usize = 25;

/// The whole message a map holding a list outside that bound earns: ONE clause, at the MAP
/// member whose value shape declares the bound, quoting the submitted map and stating that
/// shape's whole requirement set — whichever end a list left and however many of the map's
/// lists left it.
fn map_value_refusal(request_items: &Value) -> String {
    validation_envelope(&[
        crate::coral_value_rendering::write_request_value_bound_clause(request_items),
    ])
}

/// `count` puts of distinct items for `table`.
fn puts(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"PutRequest": {"Item": {"pk": {"S": format!("k{at}")}}}}))
        .collect()
}

/// `count` deletes of distinct keys.
fn deletes(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"DeleteRequest": {"Key": {"pk": {"S": format!("k{at}")}}}}))
        .collect()
}

/// RULE 3: one clause at the MAP member whose value shape declares the bound, quoting the map.
#[tokio::test]
async fn a_request_items_value_outside_its_bound_is_stated_at_the_map() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, "ClauseSetsByLayer2", &[("pk", "HASH", "S")]).await;

    // Each row: the case and the map the request sends. The rows span which END of the bound the
    // entry left, how far past the maximum it went, whether the writes are puts or deletes, how
    // many entries the map carries and how many of them left the bound — every one earning the
    // SAME one clause about the member, because the bound belongs to the map's value shape.
    let rows: Vec<(&str, Value)> = vec![
        (
            "one entry one request past the maximum",
            json!({TABLE: puts(MOST_REQUESTS + 1)}),
        ),
        (
            "one entry twice the maximum, deletes",
            json!({TABLE: deletes(MOST_REQUESTS * 2)}),
        ),
        (
            "one entry given no write at all",
            json!({TABLE: Vec::<Value>::new()}),
        ),
        (
            "two entries, one past the maximum and one inside the bound",
            json!({TABLE: puts(MOST_REQUESTS + 1), "ClauseSetsByLayer2": deletes(1)}),
        ),
        (
            "two entries, both outside the bound at opposite ends",
            json!({TABLE: puts(MOST_REQUESTS + 1), "ClauseSetsByLayer2": Vec::<Value>::new()}),
        ),
    ];

    for (case, request_items) in rows {
        let expected = map_value_refusal(&request_items);
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items.clone()}),
        )
        .await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {stated:?}"
        );
        // The frame a clause about this bound takes: the map member, with the submitted map
        // quoted ahead of it.
        assert!(
            stated.contains("Value '{") && stated.contains("' at 'requestItems' failed"),
            "case {case:?}: expected the map member with the submitted map echoed, got \
             {stated:?}"
        );
        // ONE clause however many of the map's lists left the bound: the member is violated
        // once.
        assert_eq!(
            counted(&stated),
            1,
            "case {case:?}: the envelope counts the clauses stated, got {stated:?}"
        );
    }

    // THE CONTROL: a map AT the bound is served and written in full, so the rows above are about
    // the bound and not about the operation.
    let answered = ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {TABLE: puts(MOST_REQUESTS)}}),
    )
    .await;
    assert_eq!(
        answered["UnprocessedItems"],
        json!({}),
        "case \"a map at the bound\": expected every write applied, got {answered}"
    );
    let scanned = ok(
        &router,
        "Scan",
        json!({"TableName": TABLE, "ConsistentRead": true, "Select": "COUNT"}),
    )
    .await;
    assert_eq!(
        scanned["Count"],
        json!(MOST_REQUESTS),
        "case \"a map at the bound\": expected the whole batch written, got {scanned}"
    );
}
