// SPDX-License-Identifier: CC0-1.0

//! The BODY a 400 of this service carries for four refusal classes, each driven over a table of
//! requests rather than over one:
//!
//! 1. an `ExclusiveStartKey` that is no key of the schema being paged earns the fixed verdict
//!    "The provided starting key is invalid" with the key schema's own mismatch phrase behind
//!    it — whichever
//!    paged read carries
//!    it, whichever schema it is read through and however the token differs from that schema;
//! 2. a legacy COMBINING member outside its value set is refused in the form the write that
//!    carried it states: the keyed update and the keyed delete name the member path and
//!    the value the request carried, over the set the member's own enum declares
//!    (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")` gives
//!    `AND OR`), while the single-item put states the requirement alone over the set that form
//!    publishes;
//! 3. a refusal that reports two members at once lists their clauses in the order the served
//!    operation's input declares those members, so a paged read whose table name breaks the form
//!    that member takes beside a capacity member outside its set states the NAME's clause first
//!    (`smithy_query(query="operation", operation="Query")` declares `TableName` first and
//!    `ReturnConsumedCapacity` far behind it);
//! 4. an entry of a filtered export's substitution map past the length a token may carry is a
//!    fault of the request alone, so it is refused as `ValidationException` whichever table the
//!    `TableArn` named — while a fault only the criteria's own languages can find leaves a
//!    missing table to be reported as the miss that operation models;
//! 5. a constraint violation on the batched write's `RequestItems` map is refused in AWS's
//!    constraint template — the counting envelope, `Value `, the submitted map in the object
//!    rendering of its write requests where the clause quotes a value, `at '`, the member
//!    path the request validator builds, `' failed to satisfy constraint: ` and the constraint
//!    sentence — so a caller reads the member path and the offending value
//!    out of the message, for the form the map's KEYS must take. A list OUTSIDE the bound its own
//!    shape declares is a fact of that ENTRY's collection instead, so it is
//!    stated at the path down to that collection and echoes nothing (`smithy_query(query="shape",
//!    shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")` gives a key of `TableArn` and a
//!    value of `WriteRequests`, `@length{min:1,max:25}`).
//!
//! The rows differ along what each rule generalises over: for rule 1 the shape of the token (an
//! attribute the schema keys nothing on, a spare attribute beside the key, a declared element
//! left out, a declared element in another type, a nested empty value, no attribute at all), the
//! schema it is read through (a composite table and a global secondary index) and the read that
//! carries it; for rule 2 the spelling refused and the write that carried it; for rule 3 the
//! paged read and the two values; for rule 4 which half of which substitution table ran past the
//! bound, and the defect classes on the other side of the line; for rule 5 which constraint of
//! the map was broken (the form its keys must take, and either end of the bound on its values —
//! which are stated at two different paths), how many requests each entry carries and whether a
//! put or a delete carried the item.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front doors
//! use, and the table is waited for by POLLING the reader for the status the clock owes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, error_type, message, ok, REGION,
};

/// The table every row of rules 1 to 3 pages: `pk` (S) HASH, `sk` (N) RANGE, with a global
/// secondary index of its own (`gpk` S HASH).
const TABLE: &str = "RecordedRefusalBodies";
const INDEX: &str = "ByGpk";

/// The table rule 4 exports, and a name this store holds nothing under.
const EXPORTED: &str = "RecordedRefusalExported";
const ABSENT: &str = "RecordedRefusalAbsent";

/// AWS's whole refusal of a resume token that is no key of the schema being paged, written out
/// here rather than read off the crate under test so the WORDING is what these rows are held to:
/// the fixed invalid-token verdict and the defect class's phrase behind it.
const START_KEY_INVALID: &str =
    "The provided starting key is invalid: The provided key element does not match the schema";

/// The clause a `Key` MEMBER that is not the table's primary key earns ALONE, which the message
/// above states BEHIND its verdict: one key schema, two members read through it, and only the
/// `Key` member's refusal states the mismatch on its own.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The longest an ENTRY of a filtered export's substitution map may be, in bytes: the documented
/// limit on a substitution token, the member's prefix character included
/// (`state::MAX_SUBSTITUTION_KEY_BYTES`).
const MAX_SUBSTITUTION_KEY_BYTES: usize = 255;

/// AWS's sentence for an entry past that bound, which carries no variable part.
const ENTRY_TOO_LONG: &str =
    "Invalid Request: The expression attribute map contains a key that is too long";

/// An emulator holding the paged table, ACTIVE, with one stored item — so a token that IS the
/// key of the schema being paged has somewhere to resume from.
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
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the paged table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}, "gpk": {"S": "g"}},
        }),
    )
    .await;
    router
}

/// The request `operation` carries `token` in, against the schema `index` names.
fn paged_read(operation: &str, index: Option<&str>, token: &Value) -> Value {
    let mut request = json!({"TableName": TABLE, "ExclusiveStartKey": token.clone()});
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
async fn a_cursor_that_is_no_key_of_the_schema_states_the_fixed_class_message() {
    let router = seeded().await;

    // Each row: HOW the token fails to be a key of the schema being paged, and the index that
    // schema belongs to (`None` for the table's own order).
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        (
            "an attribute the schema keys nothing on",
            None,
            json!({"nope": {"S": "x"}}),
        ),
        (
            "a spare attribute beside the key",
            None,
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
        ),
        (
            "the sort key left out",
            None,
            json!({"pk": {"S": "one"}}),
        ),
        (
            "the sort key declared N carried as a string",
            None,
            json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
        ),
        (
            "the partition key carried as a map of an empty value",
            None,
            json!({"pk": {"M": {"inner": {"S": ""}}}, "sk": {"N": "1"}}),
        ),
        ("no attribute at all", None, json!({})),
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
            let (status, body) = call(&router, operation, paged_read(operation, index, &token)).await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str(), stated.as_str()),
                (400, "ValidationException", START_KEY_INVALID),
                "case {case:?}: expected exactly {START_KEY_INVALID:?}, got {status} with {body}"
            );
            assert!(
                stated.ends_with(KEY_SCHEMA_MISMATCH),
                "case {case:?}: the key schema's own clause stands behind this verdict, \
                 got {stated:?}"
            );
        }
    }

    // THE OTHER SIDE of the line: that clause is what a `Key` member that is not this
    // table's primary key earns ALONE, the envelope around it belonging to the member that
    // carried the key rather than to the key schema.
    let (status, body) = call(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"nope": {"S": "x"}}}),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (400, "ValidationException", KEY_SCHEMA_MISMATCH),
        "case \"a Key member that is not the primary key\": expected the key-schema clause, got \
         {status} with {body}"
    );

    // THE CONTROL: the token a page reported resumes the read, so the rows are about the
    // token's own shape and not about paging at all.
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
        json!(0),
        "case \"resuming from the reported token\": the page past the only item is empty, got \
         {resumed}"
    );
}

#[tokio::test]
async fn a_combining_member_outside_its_set_is_refused_as_each_write_words_it() {
    let router = seeded().await;

    // The maps a single-item write states its intent through: two entries, so the member HAS
    // entries to combine and the clause under test is the one about its VALUE.
    let expected_entries = json!({"a": {"Exists": false}, "b": {"Exists": false}});

    // The rows vary the spelling refused — a value of no enum, a declared value in the wrong
    // case, the empty string, a value of another enum, and the spelling the service's own
    // requirement-alone clause publishes — and the write that carried it.
    for value in ["XOR", "and", "", "ALL_OLD", "ALL"] {
        for operation in ["PutItem", "UpdateItem", "DeleteItem"] {
            let case = format!("{operation} carrying the operator {value:?}");
            let mut request = json!({
                "TableName": TABLE,
                "ConditionalOperator": value,
                "Expected": expected_entries.clone(),
            });
            match operation {
                "PutItem" => {
                    request["Item"] = json!({"pk": {"S": "written"}, "sk": {"N": "9"}});
                }
                "UpdateItem" => {
                    request["Key"] = json!({"pk": {"S": "one"}, "sk": {"N": "1"}});
                    request["AttributeUpdates"] =
                        json!({"c": {"Action": "PUT", "Value": {"S": "z"}}});
                }
                _ => request["Key"] = json!({"pk": {"S": "one"}, "sk": {"N": "1"}}),
            }
            let (status, body) = call(&router, operation, request).await;
            // The keyed UPDATE and the keyed DELETE name the member path and the value they
            // refused, while the single-item PUT states the requirement alone over the set that
            // form publishes
            // (`tests/all/legacy_conditional_operator_refusals.rs` reads both forms back beside
            // the one the table walk states).
            let expected = if operation == "PutItem" {
                "1 validation error detected: Failed to satisfy constraint: Member must satisfy \
                 enum value set: [ALL, OR]"
                    .to_string()
            } else {
                format!(
                    "1 validation error detected: Value '{value}' at 'conditionalOperator' failed \
                     to satisfy constraint: Member must satisfy enum value set: [AND, OR]"
                )
            };
            assert_eq!(
                (status, error_code(&body).as_str(), message(&body).as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected {expected:?}, got {status} with {body}"
            );
        }
    }

    // THE CONTROL: both values the member's enum declares are served, so the rows above are
    // about the set and not about the member being refused outright.
    for value in ["AND", "OR"] {
        let served = ok(
            &router,
            "UpdateItem",
            json!({
                "TableName": TABLE,
                "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}},
                "AttributeUpdates": {"c": {"Action": "PUT", "Value": {"S": "z"}}},
                "ConditionalOperator": value,
                "Expected": {"c": {"Exists": false}, "d": {"Exists": false}},
            }),
        )
        .await;
        assert!(
            served.is_object(),
            "case \"the declared {value}\": expected it served, got {served}"
        );
    }
}

#[tokio::test]
async fn two_violated_members_are_listed_in_the_order_the_input_declares_them() {
    let router = seeded().await;

    // Each row: the paged read, the table name the form refuses, and the capacity value outside
    // its set. The clauses follow the input's own member order, so the NAME's comes first.
    for (operation, name, capacity) in [
        ("Query", "q q", "Y"),
        ("Scan", "s/s", "MAYBE"),
        ("Query", "tab?le", "indexes"),
    ] {
        let case = format!("{operation} naming {name:?} with the capacity report {capacity:?}");
        let mut request = json!({"TableName": name, "ReturnConsumedCapacity": capacity});
        if operation == "Query" {
            request["KeyConditionExpression"] = json!("pk = :p");
            request["ExpressionAttributeValues"] = json!({":p": {"S": "one"}});
        }
        let (status, body) = call(&router, operation, request).await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the aggregated refusal, got {status} with {body}"
        );
        let name_at = stated.find("at 'tableName'");
        let capacity_at = stated.find("at 'returnConsumedCapacity'");
        assert!(
            name_at.is_some() && capacity_at.is_some() && name_at < capacity_at,
            "case {case:?}: expected the tableName clause before the returnConsumedCapacity \
             one, got {stated:?}"
        );
        assert!(
            stated.starts_with("2 validation errors detected: "),
            "case {case:?}: expected both clauses counted in one envelope, got {stated:?}"
        );
    }
}

/// One `FilterSpecification` whose NAMES table defines `key`, referenced by a filter so the
/// token the request defines is one an expression uses.
fn names_filter(key: &str) -> Value {    json!({
        "FilterExpression": format!("{key} = :colour"),
        "ExpressionAttributeNames": {key: "Colour"},
        "ExpressionAttributeValues": {":colour": {"S": "red"}},
    })
}

/// One `FilterSpecification` whose VALUES table defines `key`, referenced the same way.
fn values_filter(key: &str) -> Value {
    json!({
        "FilterExpression": format!("Colour = {key}"),
        "ExpressionAttributeValues": {key: {"S": "red"}},
    })
}

/// A substitution key of `bytes` bytes under `prefix`.
fn key_of(prefix: char, bytes: usize) -> String {
    format!("{prefix}{}", "a".repeat(bytes - prefix.len_utf8()))
}

#[tokio::test]
async fn an_over_long_substitution_entry_is_refused_for_either_table() {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": EXPORTED,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the exported table", EXPORTED).await;

    // Each row: which half of which substitution table ran past the bound, and by how much.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a names-table key one byte past the bound",
            names_filter(&key_of('#', MAX_SUBSTITUTION_KEY_BYTES + 1)),
        ),
        (
            "a values-table key one byte past the bound",
            values_filter(&key_of(':', MAX_SUBSTITUTION_KEY_BYTES + 1)),
        ),
        (
            "a names-table key far past the bound",
            names_filter(&key_of('#', 4 * MAX_SUBSTITUTION_KEY_BYTES)),
        ),
        (
            "a names-table value one byte past the bound",
            json!({
                "FilterExpression": "#named = :colour",
                "ExpressionAttributeNames": {
                    "#named": "n".repeat(MAX_SUBSTITUTION_KEY_BYTES + 1),
                },
                "ExpressionAttributeValues": {":colour": {"S": "red"}},
            }),
        ),
    ];

    for (table, missing) in [(EXPORTED, false), (ABSENT, true)] {
        for (at, (case, filter)) in rows.iter().enumerate() {
            let case = format!("{case}: addressing {table}");
            let (status, body) = call(
                &router,
                "ExportTableToPointInTime",
                json!({
                    "TableArn": state::table_arn(REGION, table),
                    "S3Bucket": "recorded-refusal-bodies",
                    "ClientToken": format!("entry-{table}-{at}"),
                    "FilterSpecification": filter.clone(),
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str(), message(&body).as_str()),
                (400, "ValidationException", ENTRY_TOO_LONG),
                "case {case:?}: expected the entry-length refusal whether or not the table is \
                 there (missing: {missing}), got {status} with {body}"
            );
            assert_eq!(
                error_type(&body),
                "com.amazon.coral.validate#ValidationException",
                "case {case:?}: expected the validation class, got {body}"
            );
        }
    }

    // THE OTHER SIDE of the line: a fault only the criteria's own LANGUAGES can find is read
    // once the source table has been found, so the name this store holds nothing under is told
    // the miss that operation models instead.
    let (status, body) = call(
        &router,
        "ExportTableToPointInTime",
        json!({
            "TableArn": state::table_arn(REGION, ABSENT),
            "S3Bucket": "recorded-refusal-bodies",
            "ClientToken": "absent-and-unparsable",
            "FilterSpecification": {"ExpressionAttributeNames": {"": "pk"}},
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (
            400,
            "TableNotFoundException",
            format!("Table not found: {}", state::table_arn(REGION, ABSENT)).as_str()
        ),
        "case \"an unreadable filter against an absent table\": expected the modelled miss, got \
         {status} with {body}"
    );

    // AND THE BOUND: an entry AT the length a token may carry passes that stage, so what
    // answers it is the state of the table it addressed.
    let (status, body) = call(
        &router,
        "ExportTableToPointInTime",
        json!({
            "TableArn": state::table_arn(REGION, EXPORTED),
            "S3Bucket": "recorded-refusal-bodies",
            "ClientToken": "entry-at-the-bound",
            "FilterSpecification": names_filter(&key_of('#', MAX_SUBSTITUTION_KEY_BYTES)),
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "PointInTimeRecoveryUnavailableException"),
        "case \"an entry at the bound\": expected the table's own state to answer, got {status} \
         with {body}"
    );
}

/// The most write requests one table's list may carry, as the model declares it (the module doc
/// names the shape).
const MOST_WRITE_REQUESTS: usize = 25;

/// The member path the request validator builds for the batched write's map, which the clauses
/// about that member itself name.
const REQUEST_ITEMS_PATH: &str = "requestItems";

#[tokio::test]
async fn a_refused_request_items_map_states_each_constraint_where_it_belongs() {
    let router = seeded().await;

    // Each row: the case and the map the request sends. BOTH constraints of the member are facts
    // of the MAP — the form its KEYS must take is declared on the key shape and the bound its
    // lists are held to on the value shape — so each clause quotes the submitted map at the map's
    // member path, in the one rendering every clause about that member carries, and states the
    // whole requirement set the shape it belongs to declares.
    let put = |at: usize| json!({"PutRequest": {"Item": {"pk": {"S": format!("k{at}")}}}});
    let delete = |at: usize| json!({"DeleteRequest": {"Key": {"pk": {"S": format!("k{at}")}}}});
    let rows: Vec<(&str, Value)> = vec![
        (
            "one entry one put past the maximum",
            json!({TABLE: (0..=MOST_WRITE_REQUESTS).map(put).collect::<Vec<Value>>()}),
        ),
        (
            "one entry one delete past the maximum",
            json!({TABLE: (0..=MOST_WRITE_REQUESTS).map(delete).collect::<Vec<Value>>()}),
        ),
        (
            "one entry past the maximum mixing puts and deletes",
            json!({TABLE: (0..=MOST_WRITE_REQUESTS)
                .map(|at| if at % 2 == 0 { put(at) } else { delete(at) })
                .collect::<Vec<Value>>()}),
        ),
        (
            "one entry carrying no write at all",
            json!({TABLE: Vec::<Value>::new()}),
        ),
    ];

    for (case, request_items) in rows {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": request_items.clone()}),
        )
        .await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the constraint refusal, got {status} with {body}"
        );
        // The template a constraint on the map's VALUE shape takes: the counting envelope, the
        // submitted map quoted, the map's member path and the whole set that shape declares.
        let expected = format!(
            "1 validation error detected: {}",
            crate::coral_value_rendering::write_request_value_bound_clause(&request_items)
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The KEY half of the same member, which IS a fact of the map: the clause quotes the
    // submitted map at the map's member path, in the object rendering every clause about that
    // member carries.
    let case = "a key that names no table";
    let (status, body) = call(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {"ab": [put(0), delete(1)]}}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the constraint refusal, got {status} with {body}"
    );
    assert!(
        stated.starts_with("1 validation error detected: Value '{"),
        "case {case:?}: expected the envelope and the quoted map, got {stated:?}"
    );
    let at_member = format!("' at '{REQUEST_ITEMS_PATH}' failed to satisfy constraint: ");
    let quoted = stated.find(&at_member).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the member path {REQUEST_ITEMS_PATH:?} behind the quoted \
             value, got {stated:?}"
        )
    });
    let value = &stated["1 validation error detected: Value '".len()..quoted];
    // The object rendering: both members of every request, the one it carried rendered and the
    // other unset.
    for part in [
        "WriteRequest(putRequest=",
        ", deleteRequest=",
        "pk=AttributeValue(",
    ] {
        assert!(
            value.contains(part),
            "case {case:?}: expected the quoted map to carry {part:?}, got {value:?}"
        );
    }
    assert!(
        stated.ends_with(']'),
        "case {case:?}: expected the constraint sentence to close the message, got {stated:?}"
    );

    // THE CONTROL: a map inside both constraints is served, so the rows above are about the
    // member's bounds and not about the batched write refusing everything.
    let answered = ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {TABLE: [
            {"PutRequest": {"Item": {"pk": {"S": "served"}, "sk": {"N": "7"}}}},
        ]}}),
    )
    .await;
    assert_eq!(
        answered["UnprocessedItems"],
        json!({}),
        "case \"a map inside both constraints\": the write lands whole, got {answered}"
    );
}
