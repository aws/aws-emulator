// SPDX-License-Identifier: CC0-1.0

//! Which of a `ValidationException`'s message is FIXED TEXT, and which part of it a request
//! may fill — over the refusal classes whose whole message AWS states as one sentence.
//!
//! A refusal message is part of the API contract: a client keys on it. So the sentence a
//! defect class earns is reproduced as AWS words it, and nothing of this emulator's own
//! diagnosis is appended to it. Four rules, each driven over a TABLE of inputs rather than
//! one request:
//!
//! RULE 1 — a resume token (`ExclusiveStartKey`) that is no key of the schema being paged is
//! refused with the fixed invalid-token verdict and the phrase for that defect class behind it:
//! one message for the class, with no attribute name, no
//! schema and no index in it. The rows span HOW the
//! token fails to be that key (a key attribute
//! left out, an attribute the schema declares no key for, a spare attribute beside the key, a
//! key attribute of another type, no attribute at all), the schema being paged (a composite
//! base table and a global secondary index), the read carrying it (`Query` and `Scan`) and the
//! `Select` it asks for. The sibling refusals of a token that IS that key but lies outside the
//! query's own condition keep their own sentences, which is the boundary of the rule.
//!
//! RULE 2 — the documented nesting quota is stated as its fixed sentence wherever it is
//! raised, lead-in and detail clause together. The rows span the surfaces that hold a value to it
//! (an item write, an update's substitution value, a transactional write, and a statement's
//! bound parameter) and drive the quota AT its documented depth, which is accepted, and one
//! level past it.
//!
//! RULE 3 — a constraint clause about a transactional action list outside its declared
//! `@length` bound states the bound it broke and nothing the emulator counted about the
//! request, at either end of that bound: past the MAXIMUM it quotes the rejected list at the
//! member path the request validator reports it under, and below the MINIMUM — where there is
//! no element to quote — it names the member as the API spells it with nothing beside it. The
//! rows span both transactional operations, the actions their elements state, how far past the
//! maximum the list went, and the empty list at the other end of the bound.
//!
//! RULE 4 — a value outside the legacy comparator's value set is refused with the constraint
//! clause BARE on the reads that narrow their result with such a condition map, and inside the
//! counting envelope on the single-item write that states its intent through one.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and every table is waited for by POLLING the reader for the status the clock
//! owes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table the rows page and write: a composite key (`pk` S, `sk` N) and a global secondary
/// index with a key space of its own, so a cursor is read through one schema or through two.
const TABLE: &str = "FixedSentences";

/// That index: `gpk` (S) HASH.
const INDEX: &str = "ByGpk";

/// AWS's refusal of a resume token that is no key of the schema being paged — the whole
/// message, written out here rather than read off the crate under test so the WORDING is what
/// these rows are held to: the fixed invalid-token verdict and the phrase for that defect class
/// behind it.
const START_KEY_INVALID: &str =
    "The provided starting key is invalid: The provided key element does not match the schema";

/// The verdict that message opens with, before the reason it states behind it.
const START_KEY_VERDICT: &str = "The provided starting key is invalid";

/// The clause the key schema states for a key that is not the one it declares, which a
/// `Key`-shaped member earns ALONE and which this message states behind its verdict.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// AWS's fixed sentence for the documented nesting quota ("DynamoDB supports nested
/// attributes up to 32 levels deep", "Service, Account, and Table Quotas"), whole: the
/// quota lead-in, a `: ` separator and the detail clause naming the item's attributes.
const NESTING_EXCEEDED: &str = "Nesting Levels have exceeded supported limits: Attributes in \
                               the item have nested levels beyond supported limit";

/// The lead-in of that sentence alone, which is the whole message on the surface that runs
/// ONE statement.
const NESTING_LEAD_IN: &str = "Nesting Levels have exceeded supported limits";

/// That documented depth, which is the last one every surface accepts.
const MAX_ATTRIBUTE_DEPTH: usize = 32;

/// The envelope AWS counts one violated member of an input in.
const ENVELOPE: &str = "1 validation error detected: ";

/// The `@length` maximum both transactional action lists declare
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TransactGetItemList")` and
/// `TransactWriteItemList` are `@length{min:1,max:100}`).
const CAP: usize = 100;

/// The value set DynamoDB publishes for the legacy comparator, in the order it states it
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ComparisonOperator")` declares
/// the same thirteen values).
const COMPARISON_OPERATOR_SET: &str = "[IN, NULL, BETWEEN, LT, NOT_CONTAINS, EQ, GT, NOT_NULL, \
                                       NE, LE, BEGINS_WITH, GE, CONTAINS]";

/// An emulator holding that table and index, with two items stored under one partition.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "seed the fixed-sentence table", TABLE).await;
    for position in 1..3 {
        ok(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "p"}, "sk": {"N": position.to_string()},
                                                "gpk": {"S": "g"}, "title": {"S": "river song"}}}),
        )
        .await;
    }
    router
}

/// Drive one call that must be refused 400 `ValidationException`, and answer its message.
async fn refused(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> String {
    let (status, answered) = call(router, operation, body).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
         {answered}"
    );
    message(&answered)
}

/// A value nesting `levels` deep, counting the value itself: `levels - 1` wrapping maps
/// around one scalar leaf.
fn nested(levels: usize) -> Value {
    let mut value = json!({"S": "leaf"});
    for _ in 1..levels {
        value = json!({"M": {"inner": value}});
    }
    value
}

#[tokio::test]
async fn a_resume_token_that_is_no_key_of_the_schema_states_the_fixed_class_sentence() {
    let router = seeded().await;

    // Each row: HOW the token fails to be a key of the schema being paged, and the index the
    // read pages (`None` for the base table). Every one of them earns the one fixed sentence,
    // whichever read carries it.
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        ("a key attribute left out", None, json!({"pk": {"S": "p"}})),
        (
            "an attribute the schema declares no key for",
            None,
            json!({"title": {"S": "river song"}}),
        ),
        (
            "a spare attribute beside the key",
            None,
            json!({"pk": {"S": "p"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
        ),
        (
            "a key attribute of another type",
            None,
            json!({"pk": {"N": "1"}, "sk": {"N": "1"}}),
        ),
        ("no attribute at all", None, json!({})),
        (
            "an index cursor missing the table's half",
            Some(INDEX),
            json!({"gpk": {"S": "g"}}),
        ),
        (
            "an index cursor carrying an attribute neither schema declares",
            Some(INDEX),
            json!({"gpk": {"S": "g"}, "pk": {"S": "p"}, "sk": {"N": "1"},
                   "spare": {"S": "x"}}),
        ),
    ];

    for (case, index, token) in rows {
        for operation in ["Query", "Scan"] {
            let expected = START_KEY_INVALID;
            // The projection the read asks for does not decide the token: the default and
            // the one that projects nothing earn the same sentence.
            for select in [Value::Null, json!("COUNT")] {
                let case = format!("{case} on {operation} with Select {select}");
                let mut request = json!({"TableName": TABLE, "ExclusiveStartKey": token.clone()});
                if let Some(index) = index {
                    request["IndexName"] = json!(index);
                }
                if !select.is_null() {
                    request["Select"] = select.clone();
                }
                if operation == "Query" {
                    let (attribute, value) = match index {
                        Some(_) => ("gpk", json!({"S": "g"})),
                        None => ("pk", json!({"S": "p"})),
                    };
                    request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                    request["ExpressionAttributeValues"] = json!({":p": value});
                }
                let stated = refused(&router, &case, operation, request).await;
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected exactly {expected:?}, got {stated:?}"
                );
                assert!(
                    stated.starts_with(START_KEY_VERDICT)
                        && stated.ends_with(KEY_SCHEMA_MISMATCH),
                    "case {case:?}: the verdict {START_KEY_VERDICT:?} states \
                     {KEY_SCHEMA_MISMATCH:?} behind it, got {stated:?}"
                );
            }
        }
    }

    // The boundary: a token that IS a key of the schema but lies outside the query's own
    // condition keeps its own sentence, so the rows above are about the token's shape and not
    // about every unusable token.
    let outside = refused(
        &router,
        "a token in another partition",
        "Query",
        json!({"TableName": TABLE,
               "KeyConditionExpression": "pk = :p",
               "ExpressionAttributeValues": {":p": {"S": "p"}},
               "ExclusiveStartKey": {"pk": {"S": "other"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        outside, "The provided starting key is outside query boundaries based on provided \
                  conditions",
        "case a token in another partition: expected the boundaries sentence, got {outside:?}"
    );
    let predicate = refused(
        &router,
        "a token the range predicate excludes",
        "Query",
        json!({"TableName": TABLE,
               "KeyConditionExpression": "pk = :p AND sk > :s",
               "ExpressionAttributeValues": {":p": {"S": "p"}, ":s": {"N": "5"}},
               "ExclusiveStartKey": {"pk": {"S": "p"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        predicate, "The provided starting key does not match the range key predicate",
        "case a token the range predicate excludes: expected the predicate sentence, got \
         {predicate:?}"
    );

    // And a token the page itself reported still resumes the read.
    let page = ok(
        &router,
        "Scan",
        json!({"TableName": TABLE, "Limit": 1, "ConsistentRead": true}),
    )
    .await;
    let resumed = ok(
        &router,
        "Scan",
        json!({"TableName": TABLE, "ConsistentRead": true,
               "ExclusiveStartKey": page["LastEvaluatedKey"].clone()}),
    )
    .await;
    assert_eq!(
        resumed["Count"],
        json!(1),
        "case the reported token: it resumes strictly after the first item, got {resumed}"
    );
}

#[tokio::test]
async fn the_nesting_quota_states_its_fixed_sentence_on_every_surface() {
    let router = seeded().await;
    let deep = nested(MAX_ATTRIBUTE_DEPTH + 1);
    let admitted = nested(MAX_ATTRIBUTE_DEPTH);

    // Each row: the surface holding the value to the quota, the request carrying a value one
    // level PAST the quota, and the WHOLE sentence that surface refuses it with — the quota's
    // sentence counted in the envelope, stated bare, or (where one statement is run) its
    // lead-in alone.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an item write",
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": "p"}, "sk": {"N": "9"}, "deep": deep.clone()}}),
            format!("{ENVELOPE}{NESTING_EXCEEDED}"),
        ),
        (
            "an update's substitution value",
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "p"}, "sk": {"N": "1"}},
                   "UpdateExpression": "SET deep = :d",
                   "ExpressionAttributeValues": {":d": deep.clone()}}),
            format!("{ENVELOPE}{NESTING_EXCEEDED}"),
        ),
        (
            "a transactional write",
            "TransactWriteItems",
            json!({"TransactItems": [{"Put": {
                "TableName": TABLE,
                "Item": {"pk": {"S": "p"}, "sk": {"N": "9"}, "deep": deep.clone()},
            }}]}),
            NESTING_EXCEEDED.to_string(),
        ),
        (
            "a statement's bound parameter",
            "ExecuteStatement",
            json!({"Statement": format!(
                "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 9, 'deep': ?}}"
            ), "Parameters": [deep.clone()]}),
            NESTING_LEAD_IN.to_string(),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let stated = refused(&router, case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }

    // AT the documented depth every surface writes the value, which is what makes the rows
    // above about the quota and not an off-by-one — and the value round-trips whole.
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "p"}, "sk": {"N": "8"}, "deep": admitted.clone()}}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "p"}, "sk": {"N": "8"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["deep"], admitted,
        "case a value at the documented depth: it is stored whole, got {read}"
    );
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
            "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'p', 'sk': 7, 'deep': ?}}"
        ), "Parameters": [admitted.clone()]}),
    )
    .await;
    let through_statement = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "p"}, "sk": {"N": "7"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        through_statement["Item"]["deep"], admitted,
        "case a bound parameter at the documented depth: it is stored whole, got \
         {through_statement}"
    );
}

#[tokio::test]
async fn a_collection_outside_its_bound_states_the_clause_its_end_of_the_bound_earns() {
    let router = seeded().await;

    // Each row: the operation, the elements its list carries, and how many of them — one past
    // the cap, half again as many, and the empty list at the other end of the bound.
    let get = |index: usize| {
        json!({"Get": {"TableName": TABLE,
                       "Key": {"pk": {"S": "p"}, "sk": {"N": index.to_string()}}}})
    };
    let put = |index: usize| {
        json!({"Put": {"TableName": TABLE,
                       "Item": {"pk": {"S": "p"}, "sk": {"N": index.to_string()},
                                "note": {"S": "written"}}}})
    };
    // Each row: the case, the operation, the elements, and the end of the bound they broke —
    // the MAXIMUM, whose clause quotes the rejected list.
    let rows: Vec<(&str, &str, Vec<Value>)> = vec![
        (
            "a transactional read one past the cap",
            "TransactGetItems",
            (0..CAP + 1).map(get).collect(),
        ),
        (
            "a transactional read half again past the cap",
            "TransactGetItems",
            (0..CAP + CAP / 2).map(get).collect(),
        ),
        (
            "a transactional write one past the cap",
            "TransactWriteItems",
            (0..CAP + 1).map(put).collect(),
        ),
    ];

    for (case, operation, elements) in rows {
        let stated = refused(
            &router,
            case,
            operation,
            json!({"TransactItems": Value::Array(elements)}),
        )
        .await;
        // The FIXED half of that refusal: the envelope and the quoted list, then the member
        // and the bound it broke — the sentence, whatever the rejected list held.
        let expected_tail = "' at 'transactItems' failed to satisfy constraint: Member must have \
                             length less than or equal to 100";
        assert!(
            stated.ends_with(expected_tail),
            "case {case:?} ({operation}): expected the refusal to end in {expected_tail:?}, got \
             {stated:?}"
        );
        assert!(
            crate::transact_items_cap_refusal::states_the_quoted_cap_refusal(&stated),
            "case {case:?} ({operation}): expected the quoted-list cap refusal, got {stated:?}"
        );
        // Nothing the emulator counted about the list reaches the clause.
        for leaked in ["101 items", "150 items", " entries", "emulator"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
    }

    // The EMPTY list is the other end of the same bound: the member and the bound alone,
    // there being no element to render.
    for (case, operation) in [
        ("an empty transactional read", "TransactGetItems"),
        ("an empty transactional write", "TransactWriteItems"),
    ] {
        let stated = refused(&router, case, operation, json!({"TransactItems": []})).await;
        let expected = format!(
            "{ENVELOPE}Value at 'TransactItems' failed to satisfy constraint: Member must have \
             length greater than or equal to 1"
        );
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
        for leaked in ["TransactWriteItem(", "AttributeValue", TABLE, "written"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
    }

    // AT the cap the call is served, so the rows above are about the bound.
    ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": Value::Array((0..CAP).map(get).collect())}),
    )
    .await;
}

#[tokio::test]
async fn the_legacy_comparator_clause_is_bare_on_a_read_and_counted_on_a_write() {
    let router = seeded().await;

    // Each row: the member the comparator stands in, the request carrying a value outside its
    // set, the member path the clause names, and whether that operation counts the clause.
    let rows: Vec<(&str, &str, Value, &str, bool)> = vec![
        (
            "a table walk's own filter",
            "Scan",
            json!({"TableName": TABLE, "ScanFilter": {
                "title": {"ComparisonOperator": "STARTS_WITH",
                          "AttributeValueList": [{"S": "river"}]},
            }}),
            "scanFilter.title.member.comparisonOperator",
            false,
        ),
        (
            "a keyed read's own filter",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "p"}},
                   "QueryFilter": {
                       "title": {"ComparisonOperator": "STARTS_WITH",
                                 "AttributeValueList": [{"S": "river"}]},
                   }}),
            "queryFilter.title.member.comparisonOperator",
            false,
        ),
        (
            "a keyed read's own key condition",
            "Query",
            json!({"TableName": TABLE, "KeyConditions": {
                "pk": {"ComparisonOperator": "STARTS_WITH", "AttributeValueList": [{"S": "p"}]},
            }}),
            "keyConditions.pk.member.comparisonOperator",
            false,
        ),
        (
            "a single-item write's expectation",
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": "p"}, "sk": {"N": "6"}},
                   "Expected": {
                       "title": {"ComparisonOperator": "STARTS_WITH",
                                 "AttributeValueList": [{"S": "river"}]},
                   }}),
            "expected.title.member.comparisonOperator",
            true,
        ),
    ];

    for (case, operation, request, path, counted) in rows {
        let stated = refused(&router, case, operation, request).await;
        let clause = format!(
            "Value 'STARTS_WITH' at '{path}' failed to satisfy constraint: Member must satisfy \
             enum value set: {COMPARISON_OPERATOR_SET}"
        );
        let expected = if counted {
            format!("{ENVELOPE}{clause}")
        } else {
            clause
        };
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }

    // The comparator the set DOES name is served, so the refusals above are about the value
    // and not about the member: `BEGINS_WITH` matches the stored titles.
    let matched = ok(
        &router,
        "Scan",
        json!({"TableName": TABLE, "ConsistentRead": true, "ScanFilter": {
            "title": {"ComparisonOperator": "BEGINS_WITH", "AttributeValueList": [{"S": "river"}]},
        }}),
    )
    .await;
    assert_eq!(
        matched["Count"],
        json!(2),
        "case BEGINS_WITH over the stored titles: expected both items, got {matched}"
    );
}
