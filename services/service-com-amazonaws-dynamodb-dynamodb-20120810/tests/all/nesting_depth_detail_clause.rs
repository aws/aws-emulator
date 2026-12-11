// SPDX-License-Identifier: CC0-1.0

//! The WHOLE sentence a value nesting past the documented attribute-depth quota is refused
//! with, on every surface that holds a value to that quota.
//!
//! The quota itself is documented ("DynamoDB supports nested attributes up to 32 levels
//! deep" — "Service, Account, and Table Quotas"); the refusal is the service-common
//! `ValidationException`, and its message is ONE fixed sentence in two halves: the quota
//! lead-in, a `: ` separator, and the detail clause that says WHAT about the request nested
//! too deeply. The lead-in alone says only that some nesting limit was reached, so a client
//! that branches on, logs or asserts the message needs the clause; it is therefore part of
//! the sentence wherever the quota is raised and not an addition one surface makes.
//!
//! What varies between surfaces is the ENVELOPE around that sentence, never the sentence:
//! a single-item write states it as one counted member violation
//! (`1 validation error detected: `), while the batched write, the transactional write and
//! the statement surfaces state it bare, as a top-level validation of the call. The PartiQL
//! batch answers 200 instead and reports it per statement, as `Code: ValidationError` with
//! that same `Message`, leaving its sibling slots served.
//!
//! Three rules, each driven over a TABLE of inputs rather than one request:
//!
//! RULE 1 — every surface states the whole sentence, in the envelope that surface uses. The
//! rows span the nine surfaces a value reaches the quota through, the datatype that nests
//! it (`L`, `M`, and the two alternating so both nesting members are walked), and how far
//! past the quota it goes (one level, and nine).
//!
//! RULE 2 — a transactional write refused for the quota answers exactly the two-member
//! refusal document, `__type` and `message`, with that sentence and nothing else: no
//! cancellation reasons, no appended diagnosis.
//!
//! RULE 3 — the PartiQL batch reports the sentence in the slot that carried the value and
//! serves the sibling slot, and a value AT the documented depth is stored and read back
//! whole — which is what makes the rows above about the quota rather than a blanket refusal.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row writes to or reads through: one string partition key, so the deep
/// value is always a non-key attribute.
const TABLE: &str = "NestingDetailClause";

/// The documented depth a value may nest to, read off the store so the rows cannot drift
/// from the ceiling the service holds.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// AWS's sentence for a value past that quota, WHOLE: the quota lead-in, the `: ` separator
/// and the detail clause naming the item's attributes. Written out here rather than read off
/// the crate under test, so the WORDING is what these rows are held to.
const NESTING_EXCEEDED: &str = "Nesting Levels have exceeded supported limits: Attributes in \
                                the item have nested levels beyond supported limit";

/// The envelope AWS counts ONE violated member of an input in.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// The whole `__type` a refused request carries, namespace included.
const VALIDATION_TYPE: &str = "com.amazon.coral.validate#ValidationException";

/// The `BatchStatementError$Code` a statement refused on its own merits carries — the batch
/// response's spelling, which is not the exception's shape name.
const BATCH_VALIDATION_CODE: &str = "ValidationError";

/// Which datatype a row nests its value in: a list, a map, or the two alternating so both
/// nesting members of `AttributeValue` are walked on the way down.
#[derive(Clone, Copy, Debug)]
enum Nesting {
    Lists,
    Maps,
    Alternating,
}

/// A value nesting `levels` deep, counting the value itself: `levels - 1` containers of the
/// requested datatype around one scalar leaf.
fn nested(levels: usize, how: Nesting) -> Value {
    let mut value = json!({"S": "leaf"});
    for level in 1..levels {
        let as_list = match how {
            Nesting::Lists => true,
            Nesting::Maps => false,
            Nesting::Alternating => level % 2 == 0,
        };
        value = if as_list {
            json!({"L": [value]})
        } else {
            json!({"M": {"inner": value}})
        };
    }
    value
}

/// One surface that holds a value a request carries to the documented quota: how a request
/// carrying `deep` reaches it, and whether that surface states the sentence inside the
/// counting envelope.
struct Surface {
    case: &'static str,
    operation: &'static str,
    request: fn(&Value) -> Value,
    enveloped: bool,
}

/// Every surface the rule covers: the single-item writers (in both the expression and the
/// legacy generation), the batched write, both transactional actions that carry a value, and
/// the two statement surfaces that bind a parameter.
fn surfaces() -> Vec<Surface> {
    vec![
        Surface {
            case: "the item of a PutItem",
            operation: "PutItem",
            request: |deep| {
                json!({"TableName": TABLE, "Item": {"pk": {"S": "deep"}, "doc": deep}})
            },
            enveloped: true,
        },
        Surface {
            case: "the value an UpdateItem's expression binds",
            operation: "UpdateItem",
            request: |deep| {
                json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}},
                       "UpdateExpression": "SET doc = :v",
                       "ExpressionAttributeValues": {":v": deep}})
            },
            enveloped: true,
        },
        Surface {
            case: "the Value of a legacy AttributeUpdates PUT",
            operation: "UpdateItem",
            request: |deep| {
                json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}},
                       "AttributeUpdates": {"doc": {"Action": "PUT", "Value": deep}}})
            },
            enveloped: true,
        },
        Surface {
            case: "the operand a legacy Expected entry compares against",
            operation: "DeleteItem",
            request: |deep| {
                json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}},
                       "Expected": {"doc": {"Value": deep}}})
            },
            enveloped: true,
        },
        Surface {
            case: "the item of a batched write's PutRequest",
            operation: "BatchWriteItem",
            request: |deep| {
                json!({"RequestItems": {TABLE: [
                    {"PutRequest": {"Item": {"pk": {"S": "deep"}, "doc": deep}}}
                ]}})
            },
            enveloped: false,
        },
        Surface {
            case: "the item of a transaction's Put",
            operation: "TransactWriteItems",
            request: |deep| {
                json!({"TransactItems": [{"Put": {
                    "TableName": TABLE,
                    "Item": {"pk": {"S": "deep"}, "doc": deep},
                }}]})
            },
            enveloped: false,
        },
        Surface {
            case: "the value a transaction's ConditionCheck compares",
            operation: "TransactWriteItems",
            request: |deep| {
                json!({"TransactItems": [{"ConditionCheck": {
                    "TableName": TABLE,
                    "Key": {"pk": {"S": "seed"}},
                    "ConditionExpression": "doc = :v",
                    "ExpressionAttributeValues": {":v": deep},
                }}]})
            },
            enveloped: false,
        },
        Surface {
            case: "a parameter of ExecuteStatement",
            operation: "ExecuteStatement",
            request: |deep| {
                json!({"Statement": format!(
                           "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'deep', 'doc': ?}}"),
                       "Parameters": [deep]})
            },
            enveloped: false,
        },
        Surface {
            case: "a parameter of ExecuteTransaction",
            operation: "ExecuteTransaction",
            request: |deep| {
                json!({"TransactStatements": [{
                    "Statement": format!(
                        "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'deep', 'doc': ?}}"),
                    "Parameters": [deep],
                }]})
            },
            enveloped: false,
        },
    ]
}

/// An emulator holding that table, with one stored item the update and condition surfaces
/// address.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "seed the nesting-clause table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "seed"}, "doc": {"S": "shallow"}}}),
    )
    .await;
    router
}

#[tokio::test]
async fn every_surface_states_the_whole_nesting_sentence_detail_clause_included() {
    let router = seeded().await;

    // The rows vary the surface, the datatype that nests the value, and how far past the
    // quota it goes: the sentence is the same for all of them, and only the envelope the
    // surface states it in differs.
    for surface in surfaces() {
        for how in [Nesting::Lists, Nesting::Maps, Nesting::Alternating] {
            for past in [1, 9] {
                let levels = MAX_ATTRIBUTE_DEPTH + past;
                let case = format!("{} nesting {levels} levels of {how:?}", surface.case);
                let deep = nested(levels, how);
                let (status, answered) =
                    call(&router, surface.operation, (surface.request)(&deep)).await;
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {case:?} ({}): expected 400 ValidationException, got {status} with \
                     {answered}",
                    surface.operation
                );
                let expected = if surface.enveloped {
                    format!("{ONE_VIOLATION}{NESTING_EXCEEDED}")
                } else {
                    NESTING_EXCEEDED.to_string()
                };
                let stated = message(&answered);
                assert_eq!(
                    stated, expected,
                    "case {case:?} ({}): expected {expected:?}, got {stated:?}",
                    surface.operation
                );
            }
        }
    }

    // Nothing any of those calls carried was written, and the seeded item is untouched.
    let refused_key = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "deep"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        refused_key.get("Item"),
        None,
        "case a refused write: it stores nothing, got {refused_key}"
    );
    let seed = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        seed["Item"]["doc"],
        json!({"S": "shallow"}),
        "case the seeded item: a refused update leaves it as it was, got {seed}"
    );
}

#[tokio::test]
async fn a_transaction_refused_for_the_quota_answers_the_two_member_document() {
    let router = seeded().await;

    // The whole BODY, not only its message: the refusal is a top-level validation of the
    // call, so it carries the class and the sentence and no third member — no cancellation
    // reasons, nothing of the action that carried the value.
    for how in [Nesting::Lists, Nesting::Maps] {
        let case = format!("a transaction carrying a {how:?}-nested value past the quota");
        let deep = nested(MAX_ATTRIBUTE_DEPTH + 1, how);
        let (status, answered) = call(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": [{"Put": {
                "TableName": TABLE,
                "Item": {"pk": {"S": "deep"}, "doc": deep},
            }}]}),
        )
        .await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {answered}");
        assert_eq!(
            answered,
            json!({"__type": VALIDATION_TYPE, "message": NESTING_EXCEEDED}),
            "case {case:?}: expected the two-member refusal document, got {answered}"
        );
    }
}

#[tokio::test]
async fn a_batch_statement_reports_the_whole_sentence_and_its_sibling_is_served() {
    let router = seeded().await;
    let past = nested(MAX_ATTRIBUTE_DEPTH + 1, Nesting::Alternating);
    let admitted = nested(MAX_ATTRIBUTE_DEPTH, Nesting::Alternating);

    let answered = ok(
        &router,
        "BatchExecuteStatement",
        json!({"Statements": [
            {"Statement": format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': ?, 'doc': ?}}"),
             "Parameters": [{"S": "batch-deep"}, past]},
            {"Statement": format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': ?, 'doc': ?}}"),
             "Parameters": [{"S": "batch-fine"}, admitted.clone()]},
        ]}),
    )
    .await;
    assert_eq!(
        answered["Responses"][0]["Error"],
        json!({"Code": BATCH_VALIDATION_CODE, "Message": NESTING_EXCEEDED}),
        "case a batch slot past the quota: expected the whole sentence in its own slot, got \
         {answered}"
    );
    assert_eq!(
        answered["Responses"][1].get("Error"),
        None,
        "case the slot at the quota: it is served beside the refused one, got {answered}"
    );

    // The refused slot stored nothing; the slot at the documented depth stored its value and
    // it reads back whole — the quota is a boundary, not a blanket refusal.
    let refused = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "batch-deep"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        refused.get("Item"),
        None,
        "case the refused batch slot: it stores nothing, got {refused}"
    );
    let served = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "batch-fine"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        served["Item"]["doc"], admitted,
        "case the slot at the quota: the value reads back whole, got {served}"
    );
}
