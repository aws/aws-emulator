// SPDX-License-Identifier: CC0-1.0

//! What a paged read tells a caller about its `ExclusiveStartKey`: the WORDING of the refusal
//! when the token is no key of the schema being paged, and the PAGE a token the read can place
//! is answered with.
//!
//! TWO RULES, one per half of this suite.
//!
//! 1. A token that is no key of the schema being paged is refused
//!    `ValidationException` (400) whose message is AWS's fixed invalid-token verdict — "The
//!    provided starting key is invalid" — and NOTHING else: no clause about a key schema, no
//!    attribute, no type, no index. A caller does not compose a resume token (it reads one back
//!    from the previous page's `LastEvaluatedKey`), so what it is told is the class of the
//!    fault, which is why the message carries no variable part at all. The phrase the key
//!    schema states for a key that is not the one it declares belongs to the members that
//!    ADDRESS an item (`Key`), and is read back here beside the verdict so the two classes stay
//!    apart.
//!
//! 2. A `Query` whose condition pins every key attribute of a SECONDARY INDEX is still
//!    restartable: an index entry is addressed by the index's key TOGETHER WITH the table's, so
//!    as many entries as carry the pinned index key share it, and a cursor that index's order
//!    places among them positions the walk — the read answers the page that FOLLOWS the cursor,
//!    an empty one (`Count` 0, `Items` [], `ScannedCount` 0, no `LastEvaluatedKey`) where no
//!    entry follows it. The table's own key names one item ("the primary key uniquely
//!    identifies each item in the table"), so a condition pinning every element of THAT key has
//!    no page for a token and answers the query's own shape instead, which is the boundary of
//!    the rule and is read back beside it.
//!
//! Rule 1's rows span HOW the token fails to be that key (an attribute the schema declares no
//! key for, a declared element left out, a spare attribute beside the key, an element in
//! another type than the `AttributeDefinitions` declare, no attribute at all), the schema being
//! paged (the table's own composite key and a composite global secondary index) and the read
//! carrying it. Rule 2's rows span WHERE among the entries sharing one index key the cursor
//! sits (the first, a middle one, the last) and the direction the read walks, so what is
//! asserted is a page positioned against the index rather than a constant.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// AWS's whole refusal of a token that is no key of the schema being paged, written out here as
/// a literal rather than read off the crate under test so the WORDING is what these rows are
/// held to.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// The clause the key schema states for a key that is not the one it declares: what a `Key`
/// MEMBER earns, and what the verdict above must NOT carry.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// AWS's fixed sentence for a `Query` whose condition pins every element of the TABLE's own
/// primary key: that query evaluates at most one item, so it has no page a token could resume.
const AT_MOST_ONE_ROW: &str = "The query can return at most one row and cannot be restarted";

/// The table every row addresses: a composite primary key and a composite global secondary
/// index, so a cursor is read through one schema or through two.
const TABLE: &str = "CursorVerdicts";

/// That index: `gpk` (S) HASH, `gsk` (N) RANGE.
const INDEX: &str = "ByGpkGsk";

/// The partition and sort keys of the three stored items, which all carry the SAME index key —
/// an index key addresses as many entries as carry it, which is what rule 2 is about.
const STORED: [(&str, &str); 3] = [("a", "1"), ("b", "2"), ("c", "3")];

/// The index key those three entries share.
const SHARED_GPK: &str = "g";
const SHARED_GSK: &str = "7";

/// An emulator holding [`TABLE`], ACTIVE, with those three items stored.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"},
                              {"AttributeName": "gsk", "KeyType": "RANGE"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the cursor table", TABLE).await;
    for (partition, sort) in STORED {
        ok(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": {
                "pk": {"S": partition}, "sk": {"N": sort},
                "gpk": {"S": SHARED_GPK}, "gsk": {"N": SHARED_GSK},
            }}),
        )
        .await;
    }
    router
}

/// The request one row sends: the read, the schema it pages and the token it carries.
fn paged_read(operation: &str, index: Option<&str>, token: &Value) -> Value {
    let mut request = json!({"TableName": TABLE, "ExclusiveStartKey": token.clone()});
    if let Some(index) = index {
        request["IndexName"] = json!(index);
    }
    if operation == "Query" {
        let (attribute, value) = match index {
            Some(_) => ("gpk", json!({"S": SHARED_GPK})),
            None => ("pk", json!({"S": STORED[0].0})),
        };
        request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
        request["ExpressionAttributeValues"] = json!({":p": value});
    }
    request
}

#[tokio::test]
async fn a_cursor_that_is_no_key_of_the_paged_schema_states_the_verdict_alone() {
    let router = seeded().await;

    // Each row: HOW the token fails to be a key of the schema being paged, the schema it is
    // read through, and the reads that carry it. A mistyped element of an INDEX cursor is the
    // one defect a table WALK tells further (it names the index key and the two types), so that
    // row is driven through `Query` alone; every other row is driven through both reads.
    let rows: Vec<(&str, Option<&str>, Value, &[&str])> = vec![
        (
            "an attribute the table's key schema declares no key for",
            None,
            json!({"nope": {"S": "x"}}),
            &["Query", "Scan"],
        ),
        (
            "the partition key alone, short of the declared sort key",
            None,
            json!({"pk": {"S": "a"}}),
            &["Query", "Scan"],
        ),
        (
            "a spare attribute beside the table's whole key",
            None,
            json!({"pk": {"S": "a"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            &["Query", "Scan"],
        ),
        (
            "the sort key in another type than the AttributeDefinitions declare",
            None,
            json!({"pk": {"S": "a"}, "sk": {"S": "1"}}),
            &["Query", "Scan"],
        ),
        (
            "no attribute at all",
            None,
            json!({}),
            &["Query", "Scan"],
        ),
        (
            "an index cursor short of the table's half",
            Some(INDEX),
            json!({"gpk": {"S": SHARED_GPK}, "gsk": {"N": SHARED_GSK}}),
            &["Query", "Scan"],
        ),
        (
            "an index cursor carrying an attribute neither schema declares",
            Some(INDEX),
            json!({"gpk": {"S": SHARED_GPK}, "gsk": {"N": SHARED_GSK},
                   "pk": {"S": "a"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            &["Query", "Scan"],
        ),
        (
            "an index cursor whose index sort key carries another type",
            Some(INDEX),
            json!({"gpk": {"S": SHARED_GPK}, "gsk": {"S": SHARED_GSK},
                   "pk": {"S": "a"}, "sk": {"N": "1"}}),
            &["Query"],
        ),
    ];

    for (case, index, token, reads) in rows {
        for operation in reads {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, paged_read(operation, index, &token))
                .await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str(), stated.as_str()),
                (400, "ValidationException", START_KEY_INVALID),
                "case {case:?}: expected exactly {START_KEY_INVALID:?}, got {status} with {body}"
            );
            assert!(
                !stated.contains(KEY_SCHEMA_MISMATCH),
                "case {case:?}: the key-schema phrase does not stand behind the verdict, got \
                 {stated:?}"
            );
            for named in ["pk", "sk", "gpk", "gsk", "spare", "nope", INDEX, TABLE] {
                assert!(
                    !stated.contains(named),
                    "case {case:?}: the refusal must not name {named:?}, got {stated:?}"
                );
            }
        }
    }

    // THE OTHER CLASS: a `Key` MEMBER that is not this table's primary key is told the key
    // schema's own mismatch, ALONE — the two members are refused in the terms each is stated in,
    // so the verdict above has not swallowed this phrase either.
    let (status, body) = call(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"nope": {"S": "x"}}}),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (400, "ValidationException", KEY_SCHEMA_MISMATCH),
        "case a Key member that is not this table's key: expected {KEY_SCHEMA_MISMATCH:?}, got \
         {status} with {body}"
    );

    // THE CONTROL: the token a page itself reported resumes the read, so the rows above are
    // about the token and not about paging at all.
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
        json!(2),
        "case the token the page reported: it resumes after the first item, got {resumed}"
    );
}

#[tokio::test]
async fn a_cursor_of_a_fully_pinned_index_key_is_positioned_rather_than_refused() {
    let router = seeded().await;

    // The condition pins BOTH key attributes of the index, and all three stored items carry
    // that one index key: the read walks the entries sharing it, ordered by the index key and
    // then by the table's own, so a cursor among them has a page after it — empty only at the
    // end of that order.
    //
    // Each row: WHICH of the entries the cursor names, the direction the read walks, and the
    // `Count` the page that follows it carries.
    let rows: Vec<(&str, (&str, &str), bool, u64)> = vec![
        ("the first entry of the index order, read forward", STORED[0], true, 2),
        ("a middle entry of the index order, read forward", STORED[1], true, 1),
        ("the last entry of the index order, read forward", STORED[2], true, 0),
        ("the last entry of the index order, read backward", STORED[2], false, 2),
        ("the first entry of the index order, read backward", STORED[0], false, 0),
    ];

    for (case, (partition, sort), forward, expected) in rows {
        let page = ok(
            &router,
            "Query",
            json!({"TableName": TABLE, "IndexName": INDEX,
                   "KeyConditionExpression": "gpk = :g AND gsk = :s",
                   "ExpressionAttributeValues": {":g": {"S": SHARED_GPK},
                                                 ":s": {"N": SHARED_GSK}},
                   "ScanIndexForward": forward,
                   "ExclusiveStartKey": {"gpk": {"S": SHARED_GPK}, "gsk": {"N": SHARED_GSK},
                                         "pk": {"S": partition}, "sk": {"N": sort}}}),
        )
        .await;
        assert_eq!(
            (page["Count"].clone(), page["ScannedCount"].clone()),
            (json!(expected), json!(expected)),
            "case {case:?}: the page after the cursor carries {expected} entries, got {page}"
        );
        assert_eq!(
            page["Items"].as_array().map(Vec::len),
            Some(usize::try_from(expected).unwrap_or(0)),
            "case {case:?}: Items carries the entries it counted, got {page}"
        );
        // A page that ran out of entries with no `Limit` asked for reports no stop key: that is
        // how a paging client learns the walk is done rather than being refused mid-loop.
        if expected == 0 {
            assert_eq!(
                page.get("LastEvaluatedKey"),
                None,
                "case {case:?}: the terminal page reports no LastEvaluatedKey, got {page}"
            );
        }
    }

    // THE BOUNDARY of the rule: the same shape of condition over the TABLE's own key, whose key
    // names ONE item — such a query has no page for a token, so it answers the query's own shape
    // rather than an empty page.
    let (status, body) = call(
        &router,
        "Query",
        json!({"TableName": TABLE,
               "KeyConditionExpression": "pk = :p AND sk = :s",
               "ExpressionAttributeValues": {":p": {"S": STORED[0].0},
                                             ":s": {"N": STORED[0].1}},
               "ExclusiveStartKey": {"pk": {"S": STORED[0].0}, "sk": {"N": STORED[0].1}}}),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (400, "ValidationException", AT_MOST_ONE_ROW),
        "case the table's own key pinned whole: expected {AT_MOST_ONE_ROW:?}, got {status} with \
         {body}"
    );

    // And the index read WITHOUT a token still answers every entry sharing that index key, so
    // the empty pages above are the cursor's doing and not an index read that finds nothing.
    let all = ok(
        &router,
        "Query",
        json!({"TableName": TABLE, "IndexName": INDEX,
               "KeyConditionExpression": "gpk = :g AND gsk = :s",
               "ExpressionAttributeValues": {":g": {"S": SHARED_GPK},
                                             ":s": {"N": SHARED_GSK}}}),
    )
    .await;
    assert_eq!(
        all["Count"],
        json!(STORED.len()),
        "case the same index read with no token: it answers every entry sharing the index key, \
         got {all}"
    );
}
