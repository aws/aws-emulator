// SPDX-License-Identifier: CC0-1.0

//! WHAT a `ValidationException` of this service states BESIDE its lead-in: what a refused
//! pagination token carries, the collection a duplicate-member refusal renders, WHICH
//! violations one refusal aggregates, and the member list a fixed sentence names.
//!
//! Five rules, each over a TABLE spanning what it generalises over rather than one request:
//!
//! 1. a refusal of an `ExclusiveStartKey` that is no key of the schema being paged states the
//!    fixed invalid-token verdict with the phrase for its defect class behind it, naming
//!    nothing of the
//!    token;
//! 2. the collection a duplicate-member refusal names is rendered by the SURFACE that admitted
//!    the set: the batched write names a string collection's members BARE, every other surface
//!    double-quotes them, and the binary wording is the same on both;
//! 3. a value outside the legacy COMBINING member's set outranks the other value sets of the
//!    same request: a `Query` carrying it states that member's clause ALONE, naming the member
//!    and the rejected value, outside the counting envelope;
//! 4. the service's own resolution of a table-naming member states EVERY rule of the
//!    3..=255 `[a-zA-Z0-9_.-]` form the submitted name breaks — not the first alone — with the
//!    expression's clause before the length floor's;
//! 5. the sentence an `UpdateTable` that asks for nothing states names the alternatives the
//!    service documents for it, `MultiRegionConsistency` among them even though a request
//!    cannot ask for a change through that member.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table the paging and item rows address: a composite primary key and a global secondary
/// index with a key space of its own, so a token can be read through two schemas.
const TABLE: &str = "RefusalDetail";

/// That index: `gpk` (S) HASH, `gsk` (N) RANGE.
const INDEX: &str = "ByGpk";

/// The invalid-token verdict every refusal of an unusable resume token opens with — and the
/// WHOLE message a token that is no key of the schema being paged earns.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// The clause the key schema states for a key that is not the one it declares, which a
/// `Key`-shaped member earns and which the invalid-token verdict above does NOT state.
const NOT_THE_SCHEMA: &str = "The provided key element does not match the schema";

/// The clause every refusal of a parameter value opens with.
const INVALID_PARAMETER: &str = "One or more parameter values were invalid";

/// The envelope that counts one clause.
const ONE_CLAUSE: &str = "1 validation error detected: ";

/// An emulator holding that table, ACTIVE, with one stored item.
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
                {"AttributeName": "gsk", "AttributeType": "N"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [
                    {"AttributeName": "gpk", "KeyType": "HASH"},
                    {"AttributeName": "gsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the refusal-detail table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "one"}, "sk": {"N": "1"},
                     "gpk": {"S": "g"}, "gsk": {"N": "2"}},
        }),
    )
    .await;
    router
}

/// The message `request` is refused with, asserted a 400 `ValidationException` first so any
/// other answer is reported as itself.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected a 400 ValidationException, got {status} with \
         {body}"
    );
    message(&body)
}

/// RULE 1: the fixed invalid-token sentence is the whole refusal of
/// a token that is no key of the
/// schema being paged, whichever read carries it.
#[tokio::test]
async fn a_refused_resume_token_states_the_fixed_message() {
    let router = seeded().await;

    // The rows span HOW the token fails to be a key of the schema being paged — an attribute
    // the schema declares no key for, a spare attribute beside the key, a declared key
    // attribute left out, a key attribute carrying another type, no attribute at all — and
    // WHICH schema is being paged (the table's own and the index's). Every one of them earns
    // the one fixed sentence.
    let tokens: Vec<(&str, Option<&str>, Value, &str)> = vec![
        (
            "an attribute the schema declares no key for",
            None,
            json!({"nope": {"S": "x"}}),
            START_KEY_INVALID,
        ),
        (
            "a spare attribute beside the key",
            None,
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            START_KEY_INVALID,
        ),
        (
            "a declared key attribute left out",
            None,
            json!({"pk": {"S": "one"}}),
            START_KEY_INVALID,
        ),
        (
            "a key attribute carrying another type",
            None,
            json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
            START_KEY_INVALID,
        ),
        ("no attribute at all", None, json!({}), START_KEY_INVALID),
        (
            "an index cursor missing the table's half",
            Some(INDEX),
            json!({"gpk": {"S": "g"}, "gsk": {"N": "2"}}),
            START_KEY_INVALID,
        ),
        (
            "an index cursor carrying an attribute neither schema declares",
            Some(INDEX),
            json!({"gpk": {"S": "g"}, "gsk": {"N": "2"}, "pk": {"S": "one"},
                   "sk": {"N": "1"}, "spare": {"S": "x"}}),
            START_KEY_INVALID,
        ),
    ];

    for (case, index, token, stated_for_it) in tokens {
        for operation in ["Query", "Scan"] {
            let expected = stated_for_it;
            let case = format!("{case} on {operation}");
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
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains(NOT_THE_SCHEMA),
                "case {case:?}: the clause {NOT_THE_SCHEMA:?} does not stand behind a refused \
                 token's verdict, got {stated:?}"
            );
        }
    }

    // The CONTROL: the token a page itself reported resumes the read, so the rows above are
    // about the token's shape and not about paging.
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
        "case \"the reported token\": it resumes after the only item, got {resumed}"
    );
}

/// RULE 2: the surface that admitted the set renders the collection the refusal names.
#[tokio::test]
async fn a_duplicate_collection_is_rendered_by_the_surface_that_admitted_it() {
    let router = seeded().await;

    // (case, the set, the collection the batched write names, the collection every other
    // surface names). The rows span the member count before the repeat, the members' texts
    // (including the empty string and a multi-byte one) and the three set types.
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a string set repeating its only member",
            json!({"SS": ["a", "a"]}),
            "[a, a] ",
            "[\"a\", \"a\"] ",
        ),
        (
            "a string set whose repeat sits behind an out-of-order member",
            json!({"SS": ["z", "a", "a"]}),
            "[a, z, a] ",
            "[\"a\", \"z\", \"a\"] ",
        ),
        (
            "a string set of two empty members",
            json!({"SS": ["", ""]}),
            "[, ] ",
            "[\"\", \"\"] ",
        ),
        (
            "a string set repeating a multi-byte member",
            json!({"SS": ["é", "é"]}),
            "[é, é] ",
            "[\"é\", \"é\"] ",
        ),
        (
            // The binary wording renders its base64 members one way on every surface, and the
            // number wording names no member at all.
            "a binary set repeating a member",
            json!({"BS": ["YWJj", "YWJj"]}),
            "[\"YWJj\",\"YWJj\"]of type BS ",
            "[\"YWJj\",\"YWJj\"]of type BS ",
        ),
        (
            "a number set repeating a member spelled two ways",
            json!({"NS": ["1", "1.0"]}),
            "",
            "",
        ),
    ];

    for (case, value, batched, quoted) in rows {
        let stated = refusal(
            &router,
            case,
            "BatchWriteItem",
            json!({"RequestItems": {TABLE: [{"PutRequest": {"Item": {
                "pk": {"S": "two"}, "sk": {"N": "2"}, "v": value.clone(),
            }}}]}}),
        )
        .await;
        let expected = format!("{INVALID_PARAMETER}: Input collection {batched}contains duplicates.");
        assert_eq!(
            stated, expected,
            "case {case:?} (a batched write): expected {expected:?}, got {stated:?}"
        );

        for (surface, operation, request) in [
            (
                "a single-item write",
                "PutItem",
                json!({"TableName": TABLE, "Item": {"pk": {"S": "two"}, "sk": {"N": "2"},
                                                    "v": value.clone()}}),
            ),
            (
                "a transactional write",
                "TransactWriteItems",
                json!({"TransactItems": [{"Put": {"TableName": TABLE, "Item": {
                    "pk": {"S": "two"}, "sk": {"N": "2"}, "v": value.clone(),
                }}}]}),
            ),
            (
                "a read's filter operand",
                "Scan",
                json!({"TableName": TABLE, "FilterExpression": "v = :v",
                       "ExpressionAttributeValues": {":v": value.clone()}}),
            ),
        ] {
            let case = format!("{case} on {surface}");
            let stated = refusal(&router, &case, operation, request).await;
            let expected =
                format!("{INVALID_PARAMETER}: Input collection {quoted}contains duplicates.");
            assert!(
                stated.ends_with(&expected),
                "case {case:?}: expected the message to end in {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE 3: the combining member's clause is the whole refusal, bare, naming member and value.
#[tokio::test]
async fn the_combining_member_outranks_the_other_value_sets_of_a_query() {
    let router = seeded().await;

    // The rows span the FORM of the rejected value and WHAT ELSE the same request states a
    // value outside its own set for — another enumerated member of the input, the member that
    // names the index, and nothing at all — because the combining member's own check answers
    // for the request either way.
    let rows: Vec<(&str, &str, Value)> = vec![
        ("the combining member alone", "XOR", json!({})),
        (
            "beside a projection mode outside its set",
            "XOR",
            json!({"Select": "BOGUS_SELECT"}),
        ),
        (
            "beside a capacity report outside its set",
            "XOR",
            json!({"ReturnConsumedCapacity": "BOGUS_RCC"}),
        ),
        (
            "a declared value in the wrong case, beside a projection mode",
            "and",
            json!({"Select": "BOGUS_SELECT"}),
        ),
        (
            "a value of another enum, beside two other members",
            "ALL_OLD",
            json!({"Select": "BOGUS_SELECT", "ReturnConsumedCapacity": "BOGUS_RCC"}),
        ),
    ];

    for (case, operator, extra) in rows {
        let mut request = json!({
            "TableName": TABLE,
            "ConditionalOperator": operator,
            "KeyConditions": {"pk": {"ComparisonOperator": "EQ",
                                     "AttributeValueList": [{"S": "one"}]}},
            "QueryFilter": {
                "a": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "x"}]},
                "b": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "y"}]},
            },
        });
        for (member, value) in extra.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let stated = refusal(&router, case, "Query", request).await;
        // The set is the one the service's own check of this member states: the member's own
        // enum
        // (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")`
        // gives `AND OR`), in that declaration order.
        let expected = format!(
            "Value '{operator}' at 'conditionalOperator' failed to satisfy constraint: Member \
             must satisfy enum value set: [AND, OR]"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The CONTROL: a projection mode outside its set, with the combining member inside its own,
    // IS reported — so the rows above are about the precedence and not about a clause that is
    // never stated.
    let stated = refusal(
        &router,
        "a projection mode outside its set, alone",
        "Query",
        json!({"TableName": TABLE, "Select": "BOGUS_SELECT",
               "KeyConditionExpression": "pk = :p",
               "ExpressionAttributeValues": {":p": {"S": "one"}}}),
    )
    .await;
    assert!(
        stated.starts_with(ONE_CLAUSE) && stated.contains("at 'select'"),
        "case \"a projection mode outside its set, alone\": expected its own clause, got \
         {stated:?}"
    );

    // The OTHER READER of the same member, and the other set it states: where the refusal is
    // the VALIDATOR's — because the same request also states no value for a member its input
    // requires, which is not a value-set finding at all — the clause is counted in the
    // envelope beside that absence and the admissible set is stated as the validator's own
    // clause about this member states it — the model's member names, in the validator's own
    // order — which is not the order the service's own check states them in ([AND, OR] above).
    for (case, operator) in [
        ("a value of no enum", "XOR"),
        ("a declared value in the wrong case", "and"),
    ] {
        let stated = refusal(
            &router,
            case,
            "UpdateItem",
            json!({"TableName": TABLE, "ConditionalOperator": operator,
                   "Expected": {"a": {"Exists": false}, "b": {"Exists": false}}}),
        )
        .await;
        let expected = format!(
            "2 validation errors detected: Value '{operator}' at 'conditionalOperator' failed \
             to satisfy constraint: Member must satisfy enum value set: [OR, AND]; Value null \
             at 'key' failed to satisfy constraint: Member must not be null"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}, reported by the validator: expected {expected:?}, got {stated:?}"
        );
    }
}

/// One operation that reaches the service's own resolution of a table-naming member: its
/// name, and how a request of it carrying `name` is built.
type NamedOperation = (&'static str, fn(&str) -> Value);

/// RULE 4: the service's own resolution of a table-naming member states every rule the name
/// breaks, the expression's clause first.
#[tokio::test]
async fn a_table_name_is_refused_by_every_rule_of_its_form_it_breaks() {
    let router = seeded().await;

    /// The clause one broken rule earns, over the name the request sent.
    fn clause(name: &str, requirement: &str) -> String {
        format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
    }

    // The form's own rules, as the service words them: 3..=255 characters of
    // `[a-zA-Z0-9_.-]` (the `CreateTable$TableName` doc's own length and pattern; the model
    // declares neither on the member, which admits a table's ARN —
    // `smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableArn")` gives @length
    // 1..1024).
    let too_short = "Member must have length greater than or equal to 3";
    let outside_the_pattern = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";

    // (case, the submitted name, the clauses the refusal states IN ORDER). The rows span how
    // many rules the one value breaks, which rule it breaks when it breaks one, and where the
    // excluded character sits.
    let names: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "one rule: a name below the floor",
            "ab",
            vec![clause("ab", too_short)],
        ),
        (
            "one rule: a character the form excludes, at an admitted length",
            "bad name!",
            vec![clause("bad name!", outside_the_pattern)],
        ),
        (
            "both rules: below the floor and spelt with an excluded character",
            "x!",
            vec![
                clause("x!", outside_the_pattern),
                clause("x!", too_short),
            ],
        ),
        (
            "both rules again, with the excluded character leading",
            "!x",
            vec![
                clause("!x", outside_the_pattern),
                clause("!x", too_short),
            ],
        ),
    ];

    // The operations that reach that resolution with a request whose only defect is the name:
    // the keyed write, the single-item write and the keyed read all address the items of the
    // table their name selects.
    let operations: Vec<NamedOperation> = vec![
        ("UpdateItem", |name| {
            json!({"TableName": name, "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}},
                   "UpdateExpression": "SET v = :v",
                   "ExpressionAttributeValues": {":v": {"S": "x"}}})
        }),
        ("PutItem", |name| {
            json!({"TableName": name, "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}}})
        }),
        ("DeleteItem", |name| {
            json!({"TableName": name, "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}}})
        }),
    ];

    for (case, name, clauses) in &names {
        for (operation, request) in &operations {
            let case = format!("{case} on {operation}");
            let stated = refusal(&router, &case, operation, request(name)).await;
            let plural = if clauses.len() == 1 { "error" } else { "errors" };
            let expected = format!(
                "{} validation {plural} detected: {}",
                clauses.len(),
                clauses.join("; ")
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE 5: the no-update sentence names the members a request may ask a change through.
#[tokio::test]
async fn an_update_table_that_asks_for_nothing_names_the_members_it_accepts() {
    let router = seeded().await;

    // Fixed text in full: the list and its order ARE the requirement, and
    // `MultiRegionConsistency` is in it even though a request cannot ask for a change through
    // that member.
    const EXPECTED: &str = "At least one of ProvisionedThroughput, BillingMode, \
                            UpdateStreamEnabled, GlobalSecondaryIndexUpdates, SSESpecification, \
                            ReplicaUpdates, MultiAccountReplicaReady, ReplicaTransitRoleArn, \
                            MultiRegionConsistency, DeletionProtectionEnabled, \
                            OnDemandThroughput, WarmThroughput or TableClass is required";

    // The rows differ in what the request carries BESIDES the table name, none of which asks
    // for a change: nothing, a declaration that changes nothing on its own, a list that asks
    // for no entry, and both together.
    let rows: Vec<(&str, Value)> = vec![
        ("the table name alone", json!({})),
        (
            "attribute definitions only",
            json!({"AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}]}),
        ),
        (
            "an empty index update list",
            json!({"GlobalSecondaryIndexUpdates": []}),
        ),
        (
            "an empty index update list and a declaration together",
            json!({"GlobalSecondaryIndexUpdates": [],
                   "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}]}),
        ),
    ];

    for (case, extra) in rows {
        let mut request = json!({"TableName": TABLE});
        for (member, value) in extra.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let stated = refusal(&router, case, "UpdateTable", request).await;
        assert_eq!(
            stated, EXPECTED,
            "case {case:?}: expected {EXPECTED:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("GlobalTableWitnessUpdates"),
            "case {case:?}: the sentence names no member the list leaves out, got {stated:?}"
        );
    }
}
