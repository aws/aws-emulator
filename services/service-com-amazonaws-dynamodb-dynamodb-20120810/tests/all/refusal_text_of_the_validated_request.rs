// SPDX-License-Identifier: CC0-1.0

//! The TEXT five classes of request-validation refusal state, each driven over a table of
//! inputs rather than one request.
//!
//! RULE A — a resume token that is not a well-formed key of the schema being paged (a key
//! attribute missing, an attribute outside that key schema, or a key attribute whose
//! `AttributeValue` type is not the one the table's `AttributeDefinitions` declare) is
//! refused with the FIXED invalid-token verdict, "The provided starting key is invalid", and
//! the phrase for that defect class behind it — one
//! message for the class, with no variable part and nothing of the token in it. The rows span
//! HOW the token fails to be that key, the
//! schema
//! being paged (the base table, a global secondary index and a local one) and the paged read
//! carrying it. The sibling sentence a token that IS that key but falls outside the query's
//! own range predicate earns is a different sentence, read back beside it.
//!
//! RULE B — a value a table-naming member carries that is not an ARN is held to the form a
//! table NAME takes (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableName")`
//! gives `@length` 3..255 and `@pattern` ^[a-zA-Z0-9_.-]+$), and that member contributes ONE
//! clause PER RULE of that form the value breaks, the length
//! bounds before the characters — so the empty name, which no expression admitting a character
//! is satisfied by either, earns the floor clause AND the pattern's, and the count equals
//! the clauses stated. The rows span the member (a
//! request's `TableName` and `ListTables`' own page cursor, which targets that shape
//! directly and is held to it by the validating walk), the operation, which rules the value
//! breaks, and what else the same request breaks.
//!
//! RULE C — a value spelled as an ARN that no ARN OF A TABLE can be read from — a resource
//! portion that is not a bare name of that form included — states the ARN-FORM clause: the
//! template and the three resource-name rules in one sentence, over the value the request
//! sent and the member path it arrived at. The rows span the transactional read's and the
//! transactional write's indexed member paths and the legs each of them carries.
//!
//! RULE D — the sentence an `UpdateTable` that asks for no change earns enumerates every
//! member that operation accepts, `MultiRegionConsistency` among them: the whole message is
//! fixed text with no variable part.
//!
//! RULE E — a `BatchWriteItem` clause about the KEYS of `RequestItems` quotes the submitted map
//! in the OBJECT rendering the service's request validator states a refused structure value
//! with, while a list OUTSIDE the bound its own shape declares is stated at the path down to
//! that entry's collection and echoes nothing.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    absent_clause, call, describe_when_active, emulator, error_code, message, ok,
    validation_envelope, REGION,
};

/// The whole refusal a token that is no key of the schema being paged earns, written out as a
/// literal so the WORDING is what the rows are held to: the fixed invalid-token verdict and the
/// phrase for that defect class behind it.
const START_KEY_INVALID: &str =
    "The provided starting key is invalid: The provided key element does not match the schema";

/// The sibling sentence a token that IS that key but lies outside the comparison the query's
/// condition draws earns, which RULE A must not borrow.
const OUTSIDE_THE_PREDICATE: &str = "The provided starting key does not match the range key \
                                     predicate";

/// The clause the schema states for a key that is not the one it declares, which a `Key` MEMBER
/// earns ALONE — and which a refused resume token states behind its own verdict.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The table every row of RULE A pages: a composite primary key, a global secondary index of
/// its own composite key, and a local one over the table's partition key.
const PAGED: &str = "RefusalTextPaged";
const GLOBAL_INDEX: &str = "ByTenant";
const LOCAL_INDEX: &str = "ByRank";

/// The table-name form the model declares on the shape a table NAME targets.
const MIN_NAME_LENGTH: usize = 3;
const NAME_PATTERN: &str = "[a-zA-Z0-9_.-]+";

/// The account every ARN this emulator mints carries, so a caller spelling one by hand
/// addresses the same account.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// Create the paged table and seed one item, so a refusal is about the token and not about an
/// empty table. The transition the clock owes a new table is waited out by polling
/// `DescribeTable`, never by a fixed sleep.
async fn paged_table(router: &MultiServiceRouter) {
    ok(
        router,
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
                {"AttributeName": "tenant", "AttributeType": "S"},
                {"AttributeName": "rank", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": GLOBAL_INDEX,
                "KeySchema": [
                    {"AttributeName": "tenant", "KeyType": "HASH"},
                    {"AttributeName": "rank", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "LocalSecondaryIndexes": [{
                "IndexName": LOCAL_INDEX,
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "rank", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, "the paged table", PAGED).await;
    ok(
        router,
        "PutItem",
        json!({
            "TableName": PAGED,
            "Item": {"pk": {"S": "one"}, "sk": {"N": "1"},
                     "tenant": {"S": "OPEN"}, "rank": {"N": "2"}},
        }),
    )
    .await;
}

/// Drive one call that must be refused, answering the message it was refused with.
async fn refusal(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> String {
    let (status, answered) = call(router, operation, body).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
         {answered}"
    );
    message(&answered)
}

// ===========================================================================
// RULE A. A malformed resume token states the fixed sentence ALONE
// ===========================================================================

#[tokio::test]
async fn a_malformed_resume_token_states_the_fixed_class_message() {
    let router = emulator();
    paged_table(&router).await;

    // The rows span HOW the token fails to be a key of the schema being paged — a declared
    // key attribute left out, an attribute the schema declares no key for, a spare attribute
    // beside the key, no attribute at all, and a declared key attribute carrying another TYPE
    // than the table declares — crossed with the schema being paged. Every one of them earns
    // the one fixed sentence.
    let rows: Vec<(&str, Option<&str>, Value, &str)> = vec![
        (
            "the base table, the sort key left out",
            None,
            json!({"pk": {"S": "one"}}),
            START_KEY_INVALID,
        ),
        (
            "the base table, an attribute the schema declares no key for",
            None,
            json!({"nope": {"S": "x"}}),
            START_KEY_INVALID,
        ),
        (
            "the base table, a spare attribute beside the key",
            None,
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            START_KEY_INVALID,
        ),
        (
            "the base table, no attribute at all",
            None,
            json!({}),
            START_KEY_INVALID,
        ),
        (
            "the base table, the sort key typed against the schema",
            None,
            json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
            START_KEY_INVALID,
        ),
        (
            "a global index, the index sort key left out",
            Some(GLOBAL_INDEX),
            json!({"tenant": {"S": "OPEN"}, "pk": {"S": "one"}, "sk": {"N": "1"}}),
            START_KEY_INVALID,
        ),
        (
            "a global index, only the index key",
            Some(GLOBAL_INDEX),
            json!({"tenant": {"S": "OPEN"}, "rank": {"N": "2"}}),
            START_KEY_INVALID,
        ),
        (
            "a local index, the table sort key left out",
            Some(LOCAL_INDEX),
            json!({"pk": {"S": "one"}, "rank": {"N": "2"}}),
            START_KEY_INVALID,
        ),
        (
            "a local index, a spare attribute beside the cursor",
            Some(LOCAL_INDEX),
            json!({"pk": {"S": "one"}, "rank": {"N": "2"}, "sk": {"N": "1"},
                   "spare": {"S": "x"}}),
            START_KEY_INVALID,
        ),
    ];

    for (case, index, token, stated_for_it) in rows {
        // Both reads state this sentence for every token they cannot place in the schema they
        // page; a `Scan` details the one element an INDEX's own key schema declares in
        // another type (`tests/all/index_cursor_mistyped_element_by_read.rs` spans that
        // difference), so the typed index element is not a row above.
        for operation in ["Query", "Scan"] {
            let expected = stated_for_it;
            let case = format!("{case} on {operation}");
            let mut request = json!({"TableName": PAGED, "ExclusiveStartKey": token.clone()});
            if let Some(index) = index {
                request["IndexName"] = json!(index);
            }
            if operation == "Query" {
                let (attribute, value) = match index {
                    Some(GLOBAL_INDEX) => ("tenant", json!({"S": "OPEN"})),
                    _ => ("pk", json!({"S": "one"})),
                };
                request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                request["ExpressionAttributeValues"] = json!({":p": value});
            }
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected exactly {expected:?}, got {stated:?}"
            );
            // Fixed text for the class: the invalid-token verdict with the key schema's own
            // mismatch phrase behind it, and nothing the token or the request named.
            assert!(
                stated.ends_with(KEY_SCHEMA_MISMATCH),
                "case {case:?}: the key-schema clause stands behind this verdict, got {stated:?}"
            );
            for absent in [
                "pk",
                "sk",
                "tenant",
                "rank",
                GLOBAL_INDEX,
                LOCAL_INDEX,
            ] {
                assert!(
                    !stated.contains(absent),
                    "case {case:?}: the refusal must not state {absent:?}, got {stated:?}"
                );
            }
        }
    }

    // The sibling sentence, read back beside them: a token that IS the schema's key but sits
    // outside the comparison the condition draws earns its own fixed sentence, so the rows
    // above are about tokens that are no key of the schema and not about every refused cursor.
    let stated = refusal(
        &router,
        "a cursor the range predicate excludes",
        "Query",
        json!({"TableName": PAGED,
               "KeyConditionExpression": "pk = :p AND sk > :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "5"}},
               "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        stated, OUTSIDE_THE_PREDICATE,
        "case \"a cursor the range predicate excludes\": expected {OUTSIDE_THE_PREDICATE:?}, got \
         {stated:?}"
    );

    // And the token a page reported resumes the read, so none of the above is about paging.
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
        "case \"the reported token\": it resumes strictly after the only item, got {resumed}"
    );
}

// ===========================================================================
// RULE B. The table-name form reports a member by every rule it breaks
// ===========================================================================

/// The clause the form's FLOOR earns for `name`, at the member path `member`.
fn below_the_form(member: &str, name: &str) -> String {
    format!(
        "Value '{name}' at '{member}' failed to satisfy constraint: Member must have length \
         greater than or equal to {MIN_NAME_LENGTH}"
    )
}

/// The clause the form's PATTERN earns for `name`, at the same path.
fn outside_the_pattern(member: &str, name: &str) -> String {
    format!(
        "Value '{name}' at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {NAME_PATTERN}"
    )
}

#[tokio::test]
async fn a_name_outside_its_form_states_the_clause_the_rule_it_breaks_earns() {
    let router = emulator();

    // (case, operation, request, the clauses the refusal states in order). The rows span the
    // member the value arrived in, the operation reading it, WHICH rules of the form the value
    // breaks, and how many other members the same request breaks — because the count the
    // envelope declares is the number of clauses stated.
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            // The empty name is outside the floor AND the pattern, so the table-naming
            // member earns a clause for each; the request breaks two other members beside
            // it, so four clauses are stated and counted as four.
            "a keyed read with an empty name, no key and an empty projection list",
            "GetItem",
            json!({"TableName": "", "AttributesToGet": []}),
            vec![
                below_the_form("tableName", ""),
                outside_the_pattern("tableName", ""),
                absent_clause("key"),
                "Value '[]' at 'attributesToGet' failed to satisfy constraint: Member must have \
                 length greater than or equal to 1"
                    .to_string(),
            ],
        ),
        (
            // The same value on the member that targets the form's own shape directly.
            "a page cursor with an empty name",
            "ListTables",
            json!({"ExclusiveStartTableName": ""}),
            vec![
                below_the_form("exclusiveStartTableName", ""),
                outside_the_pattern("exclusiveStartTableName", ""),
            ],
        ),
        (
            // A name the floor turns down whose characters the expression DOES admit breaks
            // one rule, so one clause is stated.
            "a page cursor two characters long",
            "ListTables",
            json!({"ExclusiveStartTableName": "ab"}),
            vec![below_the_form("exclusiveStartTableName", "ab")],
        ),
        (
            // And a name long enough whose characters it does not: the other rule alone.
            "a page cursor spelled with a character the form excludes",
            "ListTables",
            json!({"ExclusiveStartTableName": "bad name!"}),
            vec![outside_the_pattern("exclusiveStartTableName", "bad name!")],
        ),
        (
            // The same value on an operation that resolves a table the account already holds,
            // where the member admits an ARN as well as a name: the form reports every rule
            // the value broke there too.
            "a settings reader with an empty name",
            "DescribeTimeToLive",
            json!({"TableName": ""}),
            vec![
                below_the_form("tableName", ""),
                outside_the_pattern("tableName", ""),
            ],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let stated = refusal(&router, case, operation, request).await;
        let expected = validation_envelope(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }

    // The control: a name the form ADMITS breaks no rule of it, so the refusal of such a
    // request states nothing about the member at all.
    let stated = refusal(
        &router,
        "a page cursor the form admits",
        "ListTables",
        json!({"ExclusiveStartTableName": "a-table.name_9", "Limit": 0}),
    )
    .await;
    assert_eq!(
        stated,
        validation_envelope(&["Value '0' at 'limit' failed to satisfy constraint: Member must \
                               have value greater than or equal to 1"
            .to_string()]),
        "case \"a page cursor the form admits\": expected the page size alone, got {stated:?}"
    );
}

// ===========================================================================
// RULE C. A value no ARN of a table reads from states the ARN FORM
// ===========================================================================

/// The clause such a value earns at `member`, over the value the request sent.
fn arn_form_clause(member: &str, value: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Valid ARN format is \
         'arn:<awsPartition>:<vendor>:<region>:<subscriber>:resourceType/resourceName', where \
         Resource name must have length less than or equal to 255, Resource name must have \
         length greater than or equal to {MIN_NAME_LENGTH}, Resource name must satisfy regular \
         expression pattern: {NAME_PATTERN}"
    )
}

/// One row of the transactional table: the case, the operation, the leg the member path
/// names, and the request that carries the value in that leg.
type Leg = (
    &'static str,
    &'static str,
    &'static str,
    fn(&str) -> Value,
);

#[tokio::test]
async fn a_transactional_leg_naming_no_table_arn_states_the_arn_form() {
    let router = emulator();

    // The rows span the two transactional operations, every LEG each of them carries, and the
    // ways the resource portion of a well-formed ARN names no table: a sub-resource path, a
    // name below the form's floor, and a character the form excludes. The member path is the
    // one the request validator builds down to the leg's own `TableName`: the list member, the
    // element's position in it, the `member` segment that path uses for what a collection
    // holds, the leg and the leaf.
    let deeper = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/Legged/index/by-pk");
    let short = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/ab");
    let spelled = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/bad name!");
    let legs: Vec<Leg> = vec![
        ("the read's get leg", "TransactGetItems", "get", |value| {
            json!({"TransactItems": [{"Get": {"TableName": value,
                                              "Key": {"pk": {"S": "one"}}}}]})
        }),
        (
            "the write's put leg",
            "TransactWriteItems",
            "put",
            |value| {
                json!({"TransactItems": [{"Put": {"TableName": value,
                                                  "Item": {"pk": {"S": "one"}}}}]})
            },
        ),
        (
            "the write's delete leg",
            "TransactWriteItems",
            "delete",
            |value| {
                json!({"TransactItems": [{"Delete": {"TableName": value,
                                                     "Key": {"pk": {"S": "one"}}}}]})
            },
        ),
        (
            "the write's update leg",
            "TransactWriteItems",
            "update",
            |value| {
                json!({"TransactItems": [{"Update": {
                    "TableName": value,
                    "Key": {"pk": {"S": "one"}},
                    "UpdateExpression": "SET a = :v",
                    "ExpressionAttributeValues": {":v": {"N": "1"}}}}]})
            },
        ),
        (
            "the write's condition-check leg",
            "TransactWriteItems",
            "conditionCheck",
            |value| {
                json!({"TransactItems": [{"ConditionCheck": {
                    "TableName": value,
                    "Key": {"pk": {"S": "one"}},
                    "ConditionExpression": "attribute_exists(pk)"}}]})
            },
        ),
    ];

    for (leg, operation, path, request) in legs {
        for (shape, value) in [
            ("a sub-resource path", &deeper),
            ("a resource name below the floor", &short),
            ("a resource name the pattern excludes", &spelled),
        ] {
            let case = format!("{leg} naming {shape}");
            let stated = refusal(&router, &case, operation, request(value)).await;
            let member = format!("transactItems.1.member.{path}.tableName");
            let expected = validation_envelope(&[arn_form_clause(&member, value)]);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // Never a clause about the characters of a bare NAME: the value took an ARN's
            // shape, so the shape is what it failed as.
            assert!(
                !stated.contains("Table name of ARN"),
                "case {case:?}: the ARN form is the whole clause, got {stated:?}"
            );
        }
    }
}

// ===========================================================================
// RULE D. The no-op update sentence enumerates every accepted member
// ===========================================================================

#[tokio::test]
async fn an_update_that_asks_for_nothing_lists_every_member_it_accepts() {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": "RefusalTextUpdated",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the updated table", "RefusalTextUpdated").await;

    const EXPECTED: &str = "At least one of ProvisionedThroughput, BillingMode, \
                            UpdateStreamEnabled, GlobalSecondaryIndexUpdates, SSESpecification, \
                            ReplicaUpdates, MultiAccountReplicaReady, ReplicaTransitRoleArn, \
                            MultiRegionConsistency, DeletionProtectionEnabled, \
                            OnDemandThroughput, WarmThroughput or TableClass is required";

    // The rows differ in what the request carries BESIDES the table name, none of which asks
    // for a change: the sentence is fixed text, so every row earns the same message.
    for (case, extra) in [
        ("the table name alone", json!({})),
        (
            "attribute definitions only",
            json!({"AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}]}),
        ),
        (
            "an empty index update list",
            json!({"GlobalSecondaryIndexUpdates": []}),
        ),
    ] {
        let mut request = json!({"TableName": "RefusalTextUpdated"});
        for (member, value) in extra.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let stated = refusal(&router, case, "UpdateTable", request).await;
        assert_eq!(
            stated, EXPECTED,
            "case {case:?}: expected {EXPECTED:?}, got {stated:?}"
        );
    }

    // The control: a member the sentence lists DOES ask for a change, so the update is served
    // rather than refused — which is what makes the rows above about asking for nothing.
    ok(
        &router,
        "UpdateTable",
        json!({"TableName": "RefusalTextUpdated", "DeletionProtectionEnabled": true}),
    )
    .await;
}

// ===========================================================================
// RULE F. The aggregated clauses of a keyed update are stated in ONE order
// ===========================================================================

#[tokio::test]
async fn a_keyed_update_states_its_report_members_before_the_key_it_names_none_for() {
    let router = emulator();

    // The three members a keyed update names the report it wants under, each outside its own
    // value set, beside the key the request states no value for. The order is the OPERATION's
    // — the capacity member, the returned-values member, the item-collection member, then the
    // absent one — and not the order the model declares them in
    // (`smithy_query(query="operation", operation="UpdateItem")` gives `ReturnValues` first).
    let capacity = "Value 'BOGUS_RCC' at 'returnConsumedCapacity' failed to satisfy constraint: \
                    Member must satisfy enum value set: [INDEXES, TOTAL, NONE]";
    let returned = "Value 'BOGUS_RV' at 'returnValues' failed to satisfy constraint: Member must \
                    satisfy enum value set: [ALL_NEW, UPDATED_OLD, ALL_OLD, NONE, UPDATED_NEW]";
    let metrics = "Value 'BOGUS_RICM' at 'returnItemCollectionMetrics' failed to satisfy \
                   constraint: Member must satisfy enum value set: [SIZE, NONE]";

    // The rows differ in WHICH of the three the request breaks, because the order is a fact of
    // the input and not of one request: all three, and each pair of them.
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "all three report members outside their sets",
            json!({"ReturnConsumedCapacity": "BOGUS_RCC", "ReturnValues": "BOGUS_RV",
                   "ReturnItemCollectionMetrics": "BOGUS_RICM"}),
            vec![
                capacity.to_string(),
                returned.to_string(),
                metrics.to_string(),
                absent_clause("key"),
            ],
        ),
        (
            "the returned-values and item-collection members",
            json!({"ReturnValues": "BOGUS_RV", "ReturnItemCollectionMetrics": "BOGUS_RICM"}),
            vec![
                returned.to_string(),
                metrics.to_string(),
                absent_clause("key"),
            ],
        ),
        (
            "the item-collection and capacity members",
            json!({"ReturnItemCollectionMetrics": "BOGUS_RICM",
                   "ReturnConsumedCapacity": "BOGUS_RCC"}),
            vec![
                capacity.to_string(),
                metrics.to_string(),
                absent_clause("key"),
            ],
        ),
    ];

    for (case, extra, clauses) in rows {
        let mut request = json!({"TableName": "RefusalTextOrdered"});
        for (member, value) in extra.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let stated = refusal(&router, case, "UpdateItem", request).await;
        let expected = validation_envelope(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}


#[tokio::test]
async fn a_batched_write_states_each_request_map_constraint_where_it_belongs() {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": "RefusalTextBatched",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the batched table", "RefusalTextBatched").await;

    // The KEY half: a key that names no table, over the ways a key can fail to name one. The
    // clause quotes the map in the request-model rendering, whichever key was refused.
    for (case, key) in [
        ("a key below the form's floor", "ab".to_string()),
        ("a key the form's pattern excludes", "bad name!".to_string()),
        (
            "a key that is an index sub-resource ARN",
            format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/RefusalTextBatched/index/by-pk"),
        ),
    ] {
        let request_items =
            json!({key.clone(): [{"PutRequest": {"Item": {"pk": {"S": "k0"}}}}]});
        let stated = refusal(
            &router,
            case,
            "BatchWriteItem",
            json!({"RequestItems": request_items.clone()}),
        )
        .await;
        let quoted = crate::coral_value_rendering::write_request_items(&request_items);
        let expected = validation_envelope(&[format!(
            "Value '{quoted}' at 'requestItems' failed to satisfy constraint: Map keys must \
             satisfy constraint: [Member must have length less than or equal to 255, Member must \
             have length greater than or equal to {MIN_NAME_LENGTH}, Member must satisfy regular \
             expression pattern: {NAME_PATTERN}]"
        )]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The VALUE half: the bound the map's value shape declares
    // (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")`
    // gives a value of `WriteRequests`, `@length` 1..25) is a constraint of the MAP MEMBER, so
    // its clause names that member and quotes the submitted map exactly as the KEY half above
    // does, and states the whole requirement set the value shape declares — both ends of the
    // bound, whichever end the list left.
    for (case, count) in [("an empty list", 0_usize), ("a list past the bound", 26_usize)] {
        let requests: Vec<Value> = (0..count)
            .map(|at| json!({"PutRequest": {"Item": {"pk": {"S": format!("k{at}")}}}}))
            .collect();
        let request_items = json!({"RefusalTextBatched": requests});
        let stated = refusal(
            &router,
            case,
            "BatchWriteItem",
            json!({"RequestItems": request_items.clone()}),
        )
        .await;
        let expected = validation_envelope(&[
            crate::coral_value_rendering::write_request_value_bound_clause(&request_items),
        ]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The control: a map whose key names the table and whose list is inside the bound is
    // served, so the rows above are about the member's own constraints.
    ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {"RefusalTextBatched":
                                [{"PutRequest": {"Item": {"pk": {"S": "k0"}}}}]}}),
    )
    .await;
}
