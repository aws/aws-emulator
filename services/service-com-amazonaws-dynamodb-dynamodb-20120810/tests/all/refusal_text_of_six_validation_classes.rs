// SPDX-License-Identifier: CC0-1.0

//! The TEXT six classes of 400 `ValidationException` state, each driven over a TABLE of
//! requests rather than over one.
//!
//! Every rule here is about the MESSAGE alone — the status and the error class are the same for
//! every row — and each is read back over the inputs it generalises over:
//!
//! * RULE A — a resume token that is no key of the schema being paged is refused with ONE fixed
//!   message: the invalid-token verdict and the phrase for that defect class behind it, with no
//!   attribute, no index and no type in it. The
//!   rows vary HOW the token fails to be that key, the schema it is read through and the read
//!   that carried it. The sibling sentence a token that IS that key but falls outside the
//!   query's own range predicate earns is read back beside it, and a token the previous page
//!   reported still resumes.
//! * RULE B — a per-table write-request list PAST the maximum its shape declares is a fact of
//!   the ENTRY that carried it, so it is stated at the element path the request validator builds
//!   down to that entry's collection, over the maximum alone and echoing nothing. The rows vary
//!   how far
//!   past the maximum the list goes and what the writes are; the control is a list AT the
//!   maximum, which is served.
//! * RULE C — every refusal about one entry of the legacy `Expected` map carries the counted
//!   `<N> validation error(s) detected: ` prefix, on each of the three writes that carry the
//!   map. The rows vary the member combination the entry got wrong and the attribute it was
//!   keyed by.
//! * RULE D — the single-item PUT states the clause about the legacy combining member as the
//!   requirement ALONE, over the set that form publishes; the keyed DELETE names the member path
//!   and the rejected value. The rows vary the spelling refused.
//! * RULE E — a table-naming member outside the form a table NAME takes is refused by ONE CLAUSE
//!   PER RULE of that form it breaks, in the form's order. The rows vary which rules the value
//!   breaks and the operation that read it.
//! * RULE F — an output configuration naming a KMS key beside the S3-managed algorithm is
//!   refused with the sentence for that pair; every combination the destination can serve is not
//!   refused by it.
//!
//! Everything is driven over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and each table is waited for by POLLING the reader for the status the clock owes
//! it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, validation_envelope,
};
use crate::table_items::create_active_table;

/// The table RULE A pages: a composite primary key and a global secondary index with a key
/// space of its own, so a cursor can be read through two schemas.
const PAGED: &str = "SixClassesPaged";

/// That index.
const INDEX: &str = "BySixClassesGpk";

/// The table the batched write of RULE B addresses.
const BATCHED: &str = "SixClassesBatched";

/// The table the legacy-condition rules address.
const GUARDED: &str = "SixClassesGuarded";

/// AWS's whole refusal of a resume token that is no key of the schema being paged, written out
/// here as a literal so the WORDING is what the rows are held to: the verdict and the phrase for
/// that defect class behind it.
const START_KEY_INVALID: &str =
    "The provided starting key is invalid: The provided key element does not match the schema";

/// The clause a `Key`-shaped member earns ALONE for the same mismatch, which the message above
/// states behind its verdict.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The counted prefix every refusal about a member of a write's own request opens with.
const ENVELOPE: &str = "1 validation error detected: ";

/// The clause every refusal of a parameter VALUE opens with, behind that prefix.
const INVALID_PARAMETER: &str = "One or more parameter values were invalid";

/// The bound the model declares on a `RequestItems` VALUE (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")` gives a value of `WriteRequests`,
/// `@length{min:1,max:25}`).
const MOST_REQUESTS: usize = 25;

/// The ends of the form a bare table NAME takes (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TableName")` gives `@length` 3..255 and
/// `@pattern ^[a-zA-Z0-9_.-]+$`), and the ceiling the ARN-accepting member itself declares
/// (`com.amazonaws.dynamodb#TableArn`, `@length` 1..1024).
const SHORTEST_NAME: usize = 3;
const LONGEST_MEMBER: usize = 1024;

/// An emulator holding the paged table with one item, so a token that IS the key of the schema
/// being paged has somewhere to resume from.
async fn paged() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": PAGED,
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
    describe_when_active(&router, "the paged table", PAGED).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": PAGED,
               "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}, "gpk": {"S": "g"}}}),
    )
    .await;
    router
}

/// The paged read `operation` makes of `token`, through `index` where a row names one.
fn paged_read(operation: &str, index: Option<&str>, token: &Value) -> Value {
    let mut request = json!({"TableName": PAGED, "ExclusiveStartKey": token.clone()});
    if let Some(index) = index {
        request["IndexName"] = json!(index);
    }
    if operation == "Query" {
        let (attribute, value) = match index {
            Some(_) => ("gpk", json!({"S": "g"})),
            None => ("pk", json!({"S": "one"})),
        };
        request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
        request["ExpressionAttributeValues"] = json!({":p": value});
    }
    request
}

#[tokio::test]
async fn a_cursor_that_is_no_key_of_the_paged_schema_states_one_fixed_sentence() {
    let router = paged().await;

    // (case, the index the read pages, the token). The rows span every way a token can fail to
    // be a key of the schema being paged.
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        ("a token short of the table's sort key", None, json!({"pk": {"S": "one"}})),
        (
            "a token naming an attribute the schema declares no key for",
            None,
            json!({"other": {"S": "one"}}),
        ),
        (
            "a spare attribute beside the table's key",
            None,
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
        ),
        (
            "the partition key stated in another type than the schema declares",
            None,
            json!({"pk": {"N": "1"}, "sk": {"N": "1"}}),
        ),
        ("a token stating no element at all", None, json!({})),
        (
            "an index cursor short of the table's half",
            Some(INDEX),
            json!({"gpk": {"S": "g"}}),
        ),
        (
            "an index cursor carrying an attribute neither schema declares",
            Some(INDEX),
            json!({"gpk": {"S": "g"}, "pk": {"S": "one"}, "sk": {"N": "1"},
                   "spare": {"S": "x"}}),
        ),
    ];

    for (case, index, token) in rows {
        for operation in ["Query", "Scan"] {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, paged_read(operation, index, &token))
                .await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str(), stated.as_str()),
                (400, "ValidationException", START_KEY_INVALID),
                "case {case:?}: expected exactly {START_KEY_INVALID:?}, got {status} with {body}"
            );
            // Nothing of the token, the schema or the index: the whole message is fixed text for
            // the class — the verdict and the key schema's own mismatch phrase behind it.
            assert!(
                stated.ends_with(KEY_SCHEMA_MISMATCH),
                "case {case:?}: the key-schema phrase stands behind the verdict, got {stated:?}"
            );
            for absent in ["pk", "sk", "gpk", "spare", "other", INDEX] {
                assert!(
                    !stated.contains(absent),
                    "case {case:?}: the refusal must not state {absent:?}, got {stated:?}"
                );
            }
        }
    }

    // The sibling sentence, read back so the rule above is about tokens that are no key of the
    // schema rather than about every token a read turns down.
    let (_, body) = call(
        &router,
        "Query",
        json!({"TableName": PAGED,
               "KeyConditionExpression": "pk = :p AND sk > :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "5"}},
               "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        message(&body),
        "The provided starting key does not match the range key predicate",
        "case \"a token outside the range predicate\": it keeps its own sentence, got {body}"
    );

    // And the CONTROL: the token a page itself reported resumes the read.
    let page = ok(
        &router,
        "Scan",
        json!({"TableName": PAGED, "Limit": 1, "ConsistentRead": true}),
    )
    .await;
    let resumed = ok(
        &router,
        "Scan",
        json!({"TableName": PAGED, "ConsistentRead": true,
               "ExclusiveStartKey": page["LastEvaluatedKey"].clone()}),
    )
    .await;
    assert_eq!(
        resumed["Count"],
        json!(0),
        "case \"the reported token\": it resumes past the only item, got {resumed}"
    );
}

/// `count` puts of distinct items, or deletes of distinct keys.
fn write_requests(count: usize, puts: bool) -> Vec<Value> {
    (0..count)
        .map(|at| match puts {
            true => json!({"PutRequest": {"Item": {"pk": {"S": format!("over-{at}")}}}}),
            false => json!({"DeleteRequest": {"Key": {"pk": {"S": format!("gone-{at}")}}}}),
        })
        .collect()
}

#[tokio::test]
async fn a_write_list_past_its_maximum_states_the_bound_at_its_own_entry() {
    let router = emulator();
    create_active_table(&router, BATCHED, &[("pk", "HASH", "S")]).await;

    // The rows vary how far past the maximum the list goes and what the writes are.
    for (case, count, puts) in [
        ("one request past the maximum, puts", MOST_REQUESTS + 1, true),
        ("one request past the maximum, deletes", MOST_REQUESTS + 1, false),
        ("twice the maximum, puts", MOST_REQUESTS * 2, true),
    ] {
        let request_items = json!({BATCHED: write_requests(count, puts)});
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items.clone()}),
        )
        .await;
        let stated = message(&body);
        let expected = validation_envelope(&[
            crate::coral_value_rendering::write_request_value_bound_clause(&request_items),
        ]);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {stated:?}"
        );
    }

    // THE CONTROL: a list AT the maximum is served in full, so the rows above are about the
    // bound and not about the batched write refusing everything.
    let served = ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {BATCHED: write_requests(MOST_REQUESTS, true)}}),
    )
    .await;
    assert_eq!(
        served["UnprocessedItems"],
        json!({}),
        "case \"a list at the maximum\": every write lands, got {served}"
    );
}

/// An emulator holding the guarded table with one item, so a legacy condition has something to
/// be read against.
async fn guarded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, GUARDED, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": GUARDED, "Item": {"pk": {"S": "k1"}, "s": {"S": "beta"}}}),
    )
    .await;
    router
}

/// The whole request `operation` sends with `condition` as the members it states its condition
/// through.
fn guarded_write(operation: &str, condition: &Value) -> Value {
    let mut request = match operation {
        "PutItem" => json!({"TableName": GUARDED, "Item": {"pk": {"S": "k1"}}}),
        "UpdateItem" => json!({"TableName": GUARDED, "Key": {"pk": {"S": "k1"}},
                               "AttributeUpdates": {"s": {"Action": "PUT",
                                                          "Value": {"S": "gamma"}}}}),
        _ => json!({"TableName": GUARDED, "Key": {"pk": {"S": "k1"}}}),
    };
    for (member, value) in condition
        .as_object()
        .expect("a condition is an object of request members")
    {
        request[member.as_str()] = value.clone();
    }
    request
}

#[tokio::test]
async fn every_legacy_expected_refusal_carries_the_counted_prefix() {
    let router = guarded().await;

    // (case, the attribute the entry is keyed by, the entry, the sentence the rule it broke
    // states). The rows span the member combinations an entry can get wrong — what it EXPECTS
    // and the COMPARISON it names alike — each keyed by its own attribute name, so a clause that
    // hard-codes one fails.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an expectation of existence with no value",
            "alpha",
            json!({"Exists": true}),
            "Value must be provided when Exists is true for Attribute: alpha".to_string(),
        ),
        (
            "a value beside an expectation of absence",
            "bravo",
            json!({"Exists": false, "Value": {"S": "beta"}}),
            "Value cannot be used when Exists is false for Attribute: bravo".to_string(),
        ),
        (
            "an entry stating neither member",
            "charlie",
            json!({}),
            "Value must be provided when Exists is null for Attribute: charlie".to_string(),
        ),
        (
            "an existence test beside a comparison",
            "delta",
            json!({"Exists": true, "ComparisonOperator": "NOT_NULL"}),
            "Exists and ComparisonOperator cannot be used together for Attribute: delta"
                .to_string(),
        ),
        (
            "a value beside the operands of a comparison",
            "echo",
            json!({"ComparisonOperator": "EQ", "Value": {"S": "beta"},
                   "AttributeValueList": [{"S": "beta"}]}),
            "Value and AttributeValueList cannot be used together for Attribute: echo"
                .to_string(),
        ),
    ];

    for (case, attribute, entry, sentence) in rows {
        for operation in ["PutItem", "UpdateItem", "DeleteItem"] {
            let case = format!("{case} on {operation}");
            let condition = json!({"Expected": {attribute: entry.clone()}});
            let (status, body) = call(&router, operation, guarded_write(operation, &condition))
                .await;
            let expected = format!("{ENVELOPE}{INVALID_PARAMETER}: {sentence}");
            assert_eq!(
                (status, error_code(&body).as_str(), message(&body)),
                (400, "ValidationException", expected.clone()),
                "case {case:?}: expected {expected:?}, got {status} with {body}"
            );
        }
    }

    // THE CONTROL: an entry this service CAN read states a condition that is evaluated, so the
    // rows above are about the entry's shape and not about the map being refused outright.
    let condition = json!({"Expected": {"s": {"Value": {"S": "beta"}}}});
    let served = ok(&router, "PutItem", guarded_write("PutItem", &condition)).await;
    assert!(
        served.is_object(),
        "case \"a readable entry the item satisfies\": expected it served, got {served}"
    );
}

#[tokio::test]
async fn the_puts_combining_member_states_the_requirement_alone() {
    let router = guarded().await;

    // Two entries, so the member HAS a map to combine and the clause under test is the one about
    // its VALUE. The rows vary the rejected spelling: a value of no enum, a declared value in the
    // wrong case, a value of another enum, and the spelling the requirement-alone clause itself
    // lists, which the member's enum does not declare either.
    let two = json!({"a": {"Exists": false}, "b": {"Exists": false}});
    for value in ["XOR", "and", "ALL_OLD", "ALL"] {
        let condition = json!({"ConditionalOperator": value, "Expected": two.clone()});

        // The single-item PUT states the requirement ALONE, over the set that form publishes.
        let (status, body) = call(&router, "PutItem", guarded_write("PutItem", &condition)).await;
        let alone = format!(
            "{ENVELOPE}Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]"
        );
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body)),
            (400, "ValidationException", alone.clone()),
            "case \"a put carrying {value:?}\": expected {alone:?}, got {status} with {body}"
        );

        // The keyed DELETE names the member path and the rejected value instead, over the values
        // the member's enum declares — read back beside it so the two forms are visible.
        let (status, body) = call(
            &router,
            "DeleteItem",
            guarded_write("DeleteItem", &condition),
        )
        .await;
        let named = format!(
            "{ENVELOPE}Value '{value}' at 'conditionalOperator' failed to satisfy constraint: \
             Member must satisfy enum value set: [AND, OR]"
        );
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body)),
            (400, "ValidationException", named.clone()),
            "case \"a delete carrying {value:?}\": expected {named:?}, got {status} with {body}"
        );
    }
}

/// The clause the table-name form states over `name` for one requirement.
fn name_clause(requirement: &str) -> impl Fn(&str) -> String + '_ {
    move |name: &str| {
        format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
    }
}

#[tokio::test]
async fn a_table_naming_member_states_every_rule_of_the_form_it_breaks() {
    let router = emulator();
    let past_the_member = "b".repeat(LONGEST_MEMBER + 1);
    let floor_requirement =
        format!("Member must have length greater than or equal to {SHORTEST_NAME}");
    let ceiling_requirement =
        format!("Member must have length less than or equal to {LONGEST_MEMBER}");
    let floor = name_clause(&floor_requirement);
    let pattern = name_clause("Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+");
    let member_ceiling = name_clause(&ceiling_requirement);

    // (case, the submitted name, the clauses the refusal states in order). A value breaking both
    // rules of the form earns both clauses, in the form's own order — the length bounds, then the
    // characters.
    let names: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "no name at all: below the floor AND outside the expression, which admits no empty \
             value",
            "",
            vec![floor(""), pattern("")],
        ),
        (
            "below the floor and outside the expression at once",
            "a!",
            vec![floor("a!"), pattern("a!")],
        ),
        (
            "below the floor, spelled only with admitted characters",
            "ab",
            vec![floor("ab")],
        ),
        (
            "a character the expression excludes, at an admitted length",
            "bad name!",
            vec![pattern("bad name!")],
        ),
        (
            "one character past the length the MEMBER declares",
            past_the_member.as_str(),
            vec![member_ceiling(&past_the_member)],
        ),
    ];

    // The operations whose refusal of that member is the request validator's own, each with the
    // rest of a request of its own so the only thing wrong with it is the name it carries.
    let operations: Vec<(&str, Value)> = vec![
        ("CreateBackup", json!({"BackupName": "six-classes"})),
        ("DescribeContinuousBackups", json!({})),
        ("DescribeTimeToLive", json!({})),
    ];

    for (operation, rest) in operations {
        for (case, name, clauses) in &names {
            let case = format!("{case} on {operation}");
            let mut request = rest.clone();
            request["TableName"] = json!(name);
            let expected = validation_envelope(clauses);
            let (status, body) = call(&router, operation, request).await;
            assert_eq!(
                (status, error_code(&body).as_str(), message(&body)),
                (400, "ValidationException", expected.clone()),
                "case {case:?}: expected {expected:?}, got {status} with {body}"
            );
        }
    }
}

/// One `StartBulkPutItems` body naming `encryption` members on its output configuration. The
/// encryption pair is read BEFORE the source is, so no object has to be staged for these rows.
fn bulk_put(encryption: &Value) -> Value {
    let mut body = json!({
        "TableName": GUARDED,
        "InputS3Configuration": {
            "S3Bucket": "six-classes-source",
            "S3KeyPrefix": "records/",
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": {
            "S3Bucket": "six-classes-outcomes",
            "S3KeyPrefix": "outcomes/",
            "OutputType": ["ERROR"],
        },
    });
    for (member, value) in encryption
        .as_object()
        .expect("the encryption is an object of members")
    {
        body["OutputS3Configuration"][member.as_str()] = value.clone();
    }
    body
}

#[tokio::test]
async fn an_output_key_beside_the_s3_managed_algorithm_is_refused_by_that_pair() {
    let router = guarded().await;
    let key = "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000";
    let refusal = "Invalid Request: Cannot provide OutputS3Configuration.S3SseKmsKeyId when \
                   OutputS3Configuration.S3SseAlgorithm is 'AES256'";

    let (status, body) = call(
        &router,
        "StartBulkPutItems",
        bulk_put(&json!({"S3SseAlgorithm": "AES256", "S3SseKmsKeyId": key})),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body)),
        (400, "ValidationException", refusal.to_string()),
        "case \"a key beside the S3-managed algorithm\": expected {refusal:?}, got {status} with \
         {body}"
    );

    // Every combination the destination CAN serve is not refused by that pair: the algorithm
    // alone, the key alone, the key beside the KMS algorithm, and neither member.
    for (case, encryption) in [
        ("the S3-managed algorithm alone", json!({"S3SseAlgorithm": "AES256"})),
        ("the KMS algorithm alone", json!({"S3SseAlgorithm": "KMS"})),
        (
            "the KMS algorithm beside the key it seals under",
            json!({"S3SseAlgorithm": "KMS", "S3SseKmsKeyId": key}),
        ),
        ("a key with no algorithm", json!({"S3SseKmsKeyId": key})),
        ("neither member", json!({})),
    ] {
        let (_, body) = call(&router, "StartBulkPutItems", bulk_put(&encryption)).await;
        let stated = message(&body);
        assert!(
            !stated.contains("Cannot provide OutputS3Configuration.S3SseKmsKeyId"),
            "case {case:?}: the pair is one the destination serves, got {stated:?}"
        );
    }
}
