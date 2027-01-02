// SPDX-License-Identifier: CC0-1.0

//! How this service reports a bound the model declares on a MAP member's VALUES, over the
//! one map input whose values carry one: a batched write's `RequestItems`.
//!
//! ONE RULE, driven over a table of inputs rather than one recorded request. A value the map
//! holds under one key that is OUTSIDE the bound declared for it breaks the constraint that
//! bound is declared as — one on the map's VALUE SHAPE — so what it violates is the MAP MEMBER,
//! and the request is refused with HTTP 400 `ValidationException` stating ONE clause at that
//! member's own path (`requestItems`), quoting the map the request submitted and listing the
//! WHOLE requirement set that value shape declares: both ends of the bound, whichever end a list
//! left and however many of the map's lists left it. The envelope counts the one clause stated.
//!
//! An entry outside the bound is refused whatever the map's other entries carry.
//!
//! The bound comes from the Smithy model, through `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")`: its value targets
//! `WriteRequests`, `@length{min:1,max:25}` (the map's own entries carry the same bound,
//! which is a different count and a different clause —
//! `tests/all/collection_cap_constraint_reports.rs` pins that one).
//!
//! The rows differ along what the rule generalises over: which end of the bound was broken,
//! how far past the maximum the list went (one past it, half again as many and twice as many),
//! the shape of the write requests the list carries (puts, deletes and both together), how many
//! entries the map has (one and two), whether the map's other entry is itself inside the bound,
//! how many entries broke the bound at once, whether ONE map broke both ends of it, and the
//! order the entries were sent in — one clause about the member for every one of them. At the
//! bound
//! the request is served, and a map whose every entry is inside the bound but whose
//! operations sum past what one call may carry states the CALL's own fixed sentence instead,
//! which names no member and echoes nothing of the request.
//!
//! The clause is ONE member's whichever LAYER of this service answers for it: the handler that
//! has the decoded map in hand, and the reader that words the whole refusal of a request the
//! validating walk stopped ahead of it, state the identical sentence.
use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The bound the model declares for a `RequestItems` value, read off the shape named in the
/// module doc.
const LEAST: usize = 1;
const MOST: usize = 25;

/// The tables the rows address. Two of them, so a row can spread its entries.
const FIRST: &str = "Valued";
const SECOND: &str = "Valued2";

/// One write request a row sends: a put of an item keyed `pk`, or a delete of such a key.
#[derive(Clone)]
enum Write {
    Put(String),
    Delete(String),
}

impl Write {
    /// The JSON the request carries this write request as.
    fn json(&self) -> Value {
        match self {
            Self::Put(key) => json!({"PutRequest": {"Item": {"pk": {"S": key}}}}),
            Self::Delete(key) => json!({"DeleteRequest": {"Key": {"pk": {"S": key}}}}),
        }
    }
}

/// The map one row sends: the tables it addresses and the write requests each was given.
type Entries<'a> = Vec<(&'a str, Vec<Write>)>;

/// `count` puts of distinct items, keyed from `prefix`.
fn puts(prefix: &str, count: usize) -> Vec<Write> {
    (0..count)
        .map(|at| Write::Put(format!("{prefix}{at}")))
        .collect()
}

/// `count` deletes of distinct keys, keyed from `prefix`.
fn deletes(prefix: &str, count: usize) -> Vec<Write> {
    (0..count)
        .map(|at| Write::Delete(format!("{prefix}{at}")))
        .collect()
}

/// The `RequestItems` map a row sends, as the JSON the request carries.
fn request_items(entries: &[(&str, Vec<Write>)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(table, writes)| {
                (
                    (*table).to_string(),
                    Value::Array(writes.iter().map(Write::json).collect()),
                )
            })
            .collect(),
    )
}

/// The refusal a map earns: ONE clause at the MAP member whose value shape declares the bound,
/// quoting the submitted map in the object rendering every clause about that member carries and
/// stating the whole requirement set that shape declares — whichever end a list left and however
/// many of the map's lists left it. The envelope counts the one clause stated.
fn map_value_refusal(entries: &[(&str, Vec<Write>)]) -> String {
    format!(
        "1 validation error detected: {}",
        crate::coral_value_rendering::write_request_value_bound_clause(&request_items(entries))
    )
}

/// The refusal the entries whose lists ran PAST the maximum earn, which is the same clause the
/// rule above states for them: the requirement set belongs to the value shape, not to the end a
/// list left.
fn past_the_maximum_refusal(entries: &[(&str, Vec<Write>)]) -> String {
    map_value_refusal(entries)
}

#[tokio::test]
async fn a_map_value_past_its_declared_maximum_states_the_bound_at_the_map() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, SECOND, &[("pk", "HASH", "S")]).await;

    // Each row: the case and the map the request sends. Every one of them earns the one clause
    // about the member, quoting the map it submitted.
    let rows: Vec<(&str, Entries<'_>)> = vec![
        (
            "one table given one put past the maximum",
            vec![(FIRST, puts("over-", MOST + 1))],
        ),
        (
            "one table given one delete past the maximum",
            vec![(FIRST, deletes("gone-", MOST + 1))],
        ),
        (
            "one table given puts and deletes together, one past the maximum",
            vec![(FIRST, {
                let half = MOST.div_ceil(2);
                let mut writes = puts("mixed-", half);
                writes.extend(deletes("mixed-gone-", MOST + 1 - half));
                writes
            })],
        ),
        (
            "one table given half again past the maximum",
            vec![(FIRST, puts("far-", MOST + MOST / 2))],
        ),
        (
            // The entry past the maximum is refused beside an entry inside the bound, and
            // the two together also sum past what one call may carry: the VALUE's bound is
            // stated, not the call's quota.
            "two tables, the first past the maximum and the second inside the bound",
            vec![
                (FIRST, puts("both-", MOST + 1)),
                (SECOND, deletes("both-gone-", 1)),
            ],
        ),
        (
            // Two entries past the maximum: the member is violated once, so the refusal is the
            // same one clause, quoting the whole map.
            "two tables, both past the maximum",
            vec![
                (FIRST, puts("two-a-", MOST + 1)),
                (SECOND, puts("two-b-", MOST + 2)),
            ],
        ),
        (
            // The entries written in the order the request did NOT list them: the map is quoted
            // with its entries in name order, so one submitted map earns one refusal.
            "the entries sent in reverse name order",
            vec![
                (SECOND, puts("rev-b-", MOST + 1)),
                (FIRST, puts("rev-a-", MOST + 1)),
            ],
        ),
    ];

    for (case, entries) in rows {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries)}),
        )
        .await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code} with \
             {stated:?}"
        );
        let expected = past_the_maximum_refusal(&entries);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn an_empty_map_value_states_the_bound_at_the_map() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, SECOND, &[("pk", "HASH", "S")]).await;

    // The other end of the same bound, over the rows that differ in which entry is empty and
    // what the map's other entry carries: the clause names the map and states the same
    // requirement set, exactly as the end past the maximum does.
    let rows: Vec<(&str, Entries<'_>)> = vec![
        (
            "one table given no request at all",
            vec![(FIRST, Vec::new())],
        ),
        (
            "two tables, the second given no request",
            vec![(FIRST, puts("kept-", 1)), (SECOND, Vec::new())],
        ),
        (
            "two tables, both given no request",
            vec![(FIRST, Vec::new()), (SECOND, Vec::new())],
        ),
        (
            // The entries written in the order the request did NOT list them: the map is quoted
            // with its entries in name order, so one submitted map earns one refusal.
            "the entries sent in reverse name order",
            vec![(SECOND, puts("rev-", 1)), (FIRST, Vec::new())],
        ),
    ];

    for (case, entries) in rows {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries)}),
        )
        .await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code} with \
             {stated:?}"
        );
        let expected = map_value_refusal(&entries);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }
}

/// The two ends of ONE bound, met by one map: the requirement set the clause states is the value
/// shape's whole set, so a map two of whose entries left the bound at opposite ends states that
/// one clause, quoting the map that left it.
#[tokio::test]
async fn both_ends_of_the_bound_in_one_map_are_stated_at_the_map() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, SECOND, &[("pk", "HASH", "S")]).await;

    // Each row: the case and the map the request sends. The rows differ in WHICH end each
    // entry left, which entry left which end, how far past the maximum the long list went,
    // and whether the writes are puts or deletes.
    let rows: Vec<(&str, Entries<'_>)> = vec![
        (
            "the first table past the maximum and the second given no write",
            vec![(FIRST, puts("ends-a-", MOST + 1)), (SECOND, Vec::new())],
        ),
        (
            "the first table given no write and the second past the maximum",
            vec![(FIRST, Vec::new()), (SECOND, deletes("ends-b-", MOST + 1))],
        ),
        (
            "the empty entry beside one twice the maximum, sent in reverse name order",
            vec![(SECOND, Vec::new()), (FIRST, puts("ends-c-", MOST * 2))],
        ),
    ];

    for (case, entries) in rows {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries)}),
        )
        .await;
        let (code, stated) = (error_code(&body), message(&body));
        let expected = past_the_maximum_refusal(&entries);
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected 400 ValidationException with {expected:?}, got {status} \
             {code} with {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_map_whose_values_are_inside_the_bound_is_not_refused_at_that_member() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, SECOND, &[("pk", "HASH", "S")]).await;

    // AT each end of the bound, and spread over two entries: served in full, so the rows
    // above are about the bound and not about the operation.
    for (case, entries) in [
        (
            "one table at the bound's minimum",
            vec![(FIRST, puts("at-least-", LEAST))],
        ),
        (
            "one table at the bound's maximum",
            vec![(FIRST, puts("at-most-", MOST))],
        ),
        (
            "the maximum shared by two tables, each inside the bound",
            vec![
                (FIRST, puts("shared-a-", MOST - 1)),
                (SECOND, puts("shared-b-", 1)),
            ],
        ),
    ] {
        let served = ok(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries)}),
        )
        .await;
        assert_eq!(
            served["UnprocessedItems"],
            json!({}),
            "case {case:?}: expected every write applied, got {served}"
        );
    }

    // Every entry inside the bound and the OPERATIONS summed past what one call may carry:
    // the call's own quota, stated as the fixed sentence that names no member and echoes
    // nothing of the request.
    let (status, body) = call(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": request_items(&[
            (FIRST, puts("quota-a-", MOST)),
            (SECOND, puts("quota-b-", LEAST)),
        ])}),
    )
    .await;
    let (code, stated) = (error_code(&body), message(&body));
    assert_eq!(
        (status, code.as_str(), stated.as_str()),
        (
            400,
            "ValidationException",
            "Too many items requested for the BatchWriteItem call"
        ),
        "case the call's own quota: expected the fixed aggregate sentence, got {status} {code} \
         with {stated:?}"
    );
}

/// The item the parity rows' deletes address and their puts would overwrite, so a batch that
/// was applied at all would show in the table whichever way it was applied.
const SEEDED: &str = "seeded-0";

#[tokio::test]
async fn either_end_of_the_bound_states_its_clause_and_applies_nothing() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": FIRST, "Item": {"pk": {"S": SEEDED}}}),
    )
    .await;

    // Each row: the case and the map it sends. The rows span the END of the bound the value
    // left, how far past the maximum it went, and whether the writes are puts, deletes of an
    // item the table holds, or both — each refused by the one clause about the member, and none
    // of them applied.
    let rows: Vec<(&str, Entries<'_>)> = vec![
        ("a table given no write at all", vec![(FIRST, Vec::new())]),
        (
            "one put past the maximum",
            vec![(FIRST, puts("parity-", MOST + 1))],
        ),
        (
            "deletes past the maximum, the first of them an item the table holds",
            vec![(FIRST, {
                let mut writes = vec![Write::Delete(SEEDED.to_string())];
                writes.extend(deletes("parity-gone-", MOST));
                writes
            })],
        ),
        (
            "twice the maximum, puts and deletes together",
            vec![(FIRST, {
                let mut writes = puts("parity-far-", MOST);
                writes.extend(deletes("parity-far-gone-", MOST));
                writes
            })],
        ),
    ];

    for (case, entries) in rows {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries)}),
        )
        .await;
        let (code, stated) = (error_code(&body), message(&body));
        // Either end of the bound earns the one clause the member is violated by, quoting the
        // map the request submitted.
        let expected = map_value_refusal(&entries);
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected 400 ValidationException with {expected:?}, got {status} \
             {code} with {stated:?}"
        );

        // A refused batch applies nothing: the table still holds the one item it was seeded
        // with, so neither a put nor a delete of the refused map reached it.
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": FIRST, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            scanned["Items"],
            json!([{"pk": {"S": SEEDED}}]),
            "case {case:?}: expected the refused batch to apply nothing, got {scanned}"
        );
    }
}

/// One member, one clause, whichever LAYER of the service answers for it.
///
/// A map whose list left the bound and whose every other member is well formed is refused by the
/// HANDLER, which has the decoded map in hand. The same map sent beside a member the validating
/// walk itself turns down never reaches that handler, and the clause is worded by the reader that
/// has the request BODY in hand instead — and the sentence a caller reads is the same one, because
/// it is the same member's.
#[tokio::test]
async fn one_clause_for_the_bound_whichever_layer_answers() {
    let router = emulator();
    create_active_table(&router, FIRST, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, SECOND, &[("pk", "HASH", "S")]).await;

    // The HANDLER's own answer, over both ends of the bound and over a map whose other entry is
    // inside it: nothing else of these requests is wrong, so the handler is what refuses them.
    for (case, entries) in [
        (
            "a list past the maximum",
            vec![(FIRST, puts("layers-a-", MOST + 1))],
        ),
        (
            "a list carrying no write",
            vec![(FIRST, Vec::<Write>::new())],
        ),
        (
            "a list carrying no write beside one inside the bound",
            vec![(FIRST, Vec::new()), (SECOND, puts("layers-b-", 1))],
        ),
    ] {
        let expected = map_value_refusal(&entries);
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries)}),
        )
        .await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} (the handler's answer): expected 400 ValidationException with \
             {expected:?}, got {status} {code} with {stated:?}"
        );
    }

    // The BODY READER's answer: the same maps sent beside a report member outside its own value
    // set, which the validating walk turns the request down for before any handler runs. A
    // request that asks one of its tables for nothing is refused by THAT and nothing else, and
    // in the same words.
    for (case, entries) in [
        (
            "a list carrying no write beside a report member outside its set",
            vec![(FIRST, Vec::<Write>::new())],
        ),
        (
            "a list carrying no write beside an entry inside the bound and a bad report member",
            vec![(FIRST, Vec::new()), (SECOND, puts("layers-c-", 1))],
        ),
    ] {
        let expected = map_value_refusal(&entries);
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items(&entries),
                   "ReturnConsumedCapacity": "NOT_A_VALUE"}),
        )
        .await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} (the body reader's answer): expected 400 ValidationException with \
             {expected:?}, got {status} {code} with {stated:?}"
        );
    }

    // THE CONTROL: the same bad report member beside a map INSIDE the bound is refused for that
    // member alone, so what the rows above read back is the map's clause and not the walk's.
    let (status, body) = call(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": request_items(&[(FIRST, puts("layers-d-", 1))]),
               "ReturnConsumedCapacity": "NOT_A_VALUE"}),
    )
    .await;
    let (code, stated) = (error_code(&body), message(&body));
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case the control: expected 400 ValidationException, got {status} {code} with {stated:?}"
    );
    assert!(
        !stated.contains("Map value must satisfy constraint"),
        "case the control: expected no clause about the map's values, got {stated:?}"
    );
}
