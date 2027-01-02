// SPDX-License-Identifier: CC0-1.0

//! The two HALVES of a data-plane refusal sentence: the fixed text of the class, verbatim and
//! whole, and the variable part filled from the request — nothing else.
//!
//! THE RULE, over the two classes this suite drives:
//!
//! 1. an `ExclusiveStartKey` that is no key of the schema being paged is refused with the
//!    fixed invalid-token verdict alone ("The provided
//!    starting key is invalid"): that is the
//!    whole message however the token differs from that
//!    schema — one that states NO key element
//!    at all, an INDEX cursor SHORT of an element either schema declares, an attribute the
//!    schema declares no key for, a spare attribute beside the key, a declared element left out,
//!    and one in another type — and nothing of the token, the key schema or the index is named;
//! 2. a text an `N` carries that denotes no number is refused with that class's fixed text
//!    ("The parameter cannot be converted to a numeric value"), with the text the request sent
//!    named behind it as `: <text>` — the separator belongs to that fixed text, so a request
//!    that sent no characters at all is named behind it as the nothing it is.
//!
//! The rows span what each rule generalises over: for rule 1, HOW the token fails to be that
//! key (an attribute the schema declares no key for, a declared key attribute left out, a
//! spare attribute beside the key, a key attribute carrying another type, no attribute at
//! all), WHICH schema is being paged (a table's own key schema, a global secondary index's and
//! a local one's) and the paged read that carries it (`Query` and `Scan`); for rule 2, the FORM
//! the unreadable text takes (no characters, whitespace, a word, a sign, two decimal points, a
//! hexadecimal spelling, an exponent with no mantissa, a thousands separator, a not-a-number
//! word) and the POSITION it arrives in (a read's key, a write's key, an item attribute, a
//! condition's substituted value, a key condition's substituted value) — the envelope each
//! position states its clause in being that position's own.
//!
//! Both rules carry a control that is SERVED rather than refused, so neither passes by
//! refusing everything, and rule 1 reads back the two sibling sentences it must not borrow.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, validation_envelope,
};

/// AWS's whole refusal of a resume token that is no key of the schema being paged, written out
/// here as a literal so the WORDING is what these rows are held to: the fixed invalid-token
/// verdict, whole.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// The clause a `Key` MEMBER that is not the table's primary key earns, which a refused
/// resume token does NOT state: one key schema, two members read through it, each refused in the
/// terms it is stated in — the ENVELOPE around it
/// belonging to the member that carried the key.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The sibling sentence a token that IS that key but falls outside the query's own sort-key
/// comparison earns, read back so rule 1 does not collapse the two classes into one.
const OUTSIDE_THE_PREDICATE: &str = "The provided starting key does not match the range key \
                                     predicate";

/// The fixed text of the numeric-conversion class, which the text the request sent follows
/// behind a `: ` separator — the separator belonging to the SENTENCE, so a request that sent no
/// text at all is named behind it as the nothing it is, the sentence keeping its separator.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// The table rule 1 pages WITHOUT an index: `pk` (S) HASH, `sk` (N) RANGE.
const PAGED: &str = "RefusalHalvesPaged";

/// The table rule 1 pages THROUGH an index, with a global secondary index of its own key space
/// and a local one over the table's partition key.
const INDEXED: &str = "RefusalHalvesIndexed";

/// That global index: `gpk` (S) HASH, `gsk` (N) RANGE.
const GLOBAL_INDEX: &str = "ByGpk";

/// That local index: the table's `pk` (S) HASH, `lsk` (N) RANGE.
const LOCAL_INDEX: &str = "ByLsk";

/// The table rule 2 drives: the same shape as [`PAGED`], so a number arrives as a key as well
/// as as an attribute.
const NUMBERS: &str = "RefusalHalvesNumbers";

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

/// An emulator holding the un-indexed table, with two items in one partition so a page has
/// somewhere to resume from.
async fn paged_table() -> MultiServiceRouter {
    let router = emulator();
    crate::table_items::create_active_table(
        &router,
        PAGED,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    for sort in ["1", "2"] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": PAGED, "Item": {"pk": {"S": "one"}, "sk": {"N": sort}}}),
        )
        .await;
    }
    router
}

/// An emulator holding the indexed table, with one item carrying every key attribute of both
/// schemas.
async fn indexed_table() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": INDEXED,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "N"},
                {"AttributeName": "lsk", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": GLOBAL_INDEX,
                "KeySchema": [
                    {"AttributeName": "gpk", "KeyType": "HASH"},
                    {"AttributeName": "gsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "LocalSecondaryIndexes": [{
                "IndexName": LOCAL_INDEX,
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "lsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the indexed table", INDEXED).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": INDEXED,
               "Item": {"pk": {"S": "one"}, "sk": {"N": "1"},
                        "gpk": {"S": "g"}, "gsk": {"N": "2"}, "lsk": {"N": "3"}}}),
    )
    .await;
    router
}

/// The request one paged read states for `token`, with the key condition a `Query` needs over
/// the partition key of the schema it pages.
fn paged_request(table: &str, index: Option<&str>, operation: &str, token: &Value) -> Value {
    let mut request = json!({"TableName": table, "ExclusiveStartKey": token.clone()});
    if let Some(index) = index {
        request["IndexName"] = json!(index);
    }
    if operation == "Query" {
        let (attribute, value) = match index {
            Some(GLOBAL_INDEX) => ("gpk", json!({"S": "g"})),
            _ => ("pk", json!({"S": "one"})),
        };
        request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
        request["ExpressionAttributeValues"] = json!({":p": value});
    }
    request
}

/// Rule 1 over the table's OWN key schema, which has no index for any sentence to name.
#[tokio::test]
async fn a_cursor_that_is_no_key_of_the_table_states_the_fixed_message() {
    let router = paged_table().await;

    // Each row: HOW the token fails to be a key of this schema. Every one of them earns the
    // one fixed sentence, whichever read carries it.
    let tokens: Vec<(&str, Value, &str)> = vec![
        (
            "an attribute the schema declares no key for",
            json!({"nope": {"S": "x"}}),
            START_KEY_INVALID,
        ),
        (
            "a declared key attribute left out",
            json!({"pk": {"S": "one"}}),
            START_KEY_INVALID,
        ),
        (
            "a spare attribute beside the key",
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            START_KEY_INVALID,
        ),
        (
            "the sort key carrying the partition key's type",
            json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
            START_KEY_INVALID,
        ),
        (
            "the partition key carrying the sort key's type",
            json!({"pk": {"N": "1"}, "sk": {"N": "1"}}),
            START_KEY_INVALID,
        ),
        ("no attribute at all", json!({}), START_KEY_INVALID),
    ];

    for (case, token, stated_for_it) in tokens {
        for operation in ["Query", "Scan"] {
            let expected = stated_for_it;
            let case = format!("{case} on {operation}");
            let request = paged_request(PAGED, None, operation, &token);
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected exactly {expected:?}, got {stated:?}"
            );
            for borrowed in ["pk", "sk", "spare", "nope"] {
                assert!(
                    !stated.contains(borrowed),
                    "case {case:?}: the sentence must not carry {borrowed:?}, got {stated:?}"
                );
            }
        }
    }

    // The sibling class, read back: a token that IS this schema's key but sits outside the
    // sort-key comparison states its own sentence, so rule 1 did not collapse the two.
    let outside = refusal(
        &router,
        "a token outside the sort-key comparison",
        "Query",
        json!({"TableName": PAGED,
               "KeyConditionExpression": "pk = :p AND sk > :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "5"}},
               "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        outside, OUTSIDE_THE_PREDICATE,
        "case a token outside the sort-key comparison: expected {OUTSIDE_THE_PREDICATE:?}, got \
         {outside:?}"
    );

    // The `Key` MEMBER of a keyed call keeps its own clause for the same mismatch: each member
    // is refused in the terms it is stated in.
    let keyed = refusal(
        &router,
        "a Key member that is not this table's key",
        "GetItem",
        json!({"TableName": PAGED, "Key": {"nope": {"S": "x"}}}),
    )
    .await;
    assert_eq!(
        keyed, KEY_SCHEMA_MISMATCH,
        "case a Key member that is not this table's key: expected {KEY_SCHEMA_MISMATCH:?}, got \
         {keyed:?}"
    );

    // The control: the token a page itself reported resumes the read, so the rows above are
    // about the token and not about paging.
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
        json!(1),
        "case resuming from the reported token: the page past it holds the remaining item, got \
         {resumed}"
    );
}

/// Rule 1 over the two SECONDARY index schemas, whose cursors carry both schemas' key
/// attributes.
#[tokio::test]
async fn a_cursor_that_is_no_key_of_an_index_states_the_fixed_message() {
    let router = indexed_table().await;

    // Each row: the index being paged and a token that is no cursor of it — the table's half
    // missing, the index's own half missing, a spare attribute beside both halves, and no
    // attribute at all. Every one of them earns the one fixed sentence.
    let tokens: Vec<(&str, &str, Value)> = vec![
        (
            "a global cursor missing the table's half",
            GLOBAL_INDEX,
            json!({"gpk": {"S": "g"}, "gsk": {"N": "2"}}),
        ),
        (
            "a global cursor missing the index's sort key",
            GLOBAL_INDEX,
            json!({"gpk": {"S": "g"}, "pk": {"S": "one"}, "sk": {"N": "1"}}),
        ),
        (
            "a global cursor carrying an attribute neither schema declares",
            GLOBAL_INDEX,
            json!({"gpk": {"S": "g"}, "gsk": {"N": "2"}, "pk": {"S": "one"},
                   "sk": {"N": "1"}, "spare": {"S": "x"}}),
        ),
        (
            "a local cursor missing the index's sort key",
            LOCAL_INDEX,
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}}),
        ),
        (
            "a local cursor carrying an attribute neither schema declares",
            LOCAL_INDEX,
            json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "lsk": {"N": "3"},
                   "spare": {"S": "x"}}),
        ),
        ("a cursor of no attribute at all", GLOBAL_INDEX, json!({})),
    ];

    for (case, index, token) in tokens {
        for operation in ["Query", "Scan"] {
            let case = format!("{case} on {operation}");
            let request = paged_request(INDEXED, Some(index), operation, &token);
            let stated = refusal(&router, &case, operation, request).await;
            // Every way a cursor can fail to be a key of the order being paged — an attribute
            // NEITHER schema declares a key for, and a cursor SHORT of an element — earns the
            // one sentence, on either read.
            let expected = START_KEY_INVALID;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected exactly {expected:?}, got {stated:?}"
            );
            for borrowed in [GLOBAL_INDEX, LOCAL_INDEX, "gpk", "lsk"] {
                assert!(
                    !stated.contains(borrowed),
                    "case {case:?}: the sentence must not carry {borrowed:?}, got {stated:?}"
                );
            }
            assert!(
                !stated.contains(KEY_SCHEMA_MISMATCH),
                "case {case:?}: the mismatch phrase does not stand behind the verdict, got \
                 {stated:?}"
            );
        }
    }

    // The control: the cursor the index's own page reported resumes that index's read.
    let page = ok(
        &router,
        "Query",
        json!({"TableName": INDEXED, "IndexName": GLOBAL_INDEX, "Limit": 1,
               "KeyConditionExpression": "gpk = :p",
               "ExpressionAttributeValues": {":p": {"S": "g"}}}),
    )
    .await;
    assert_eq!(
        page["Count"],
        json!(1),
        "case the index's own first page: it holds the stored item, got {page}"
    );
    let resumed = ok(
        &router,
        "Query",
        json!({"TableName": INDEXED, "IndexName": GLOBAL_INDEX,
               "KeyConditionExpression": "gpk = :p",
               "ExpressionAttributeValues": {":p": {"S": "g"}},
               "ExclusiveStartKey": page["LastEvaluatedKey"].clone()}),
    )
    .await;
    assert_eq!(
        resumed["Count"],
        json!(0),
        "case resuming from the index's own token: the page past the one item is empty, got \
         {resumed}"
    );
}

/// The positions an `N` text arrives in, each with the whole message `clause` earns there: a
/// read states a clause about a value it was handed on its own, a write states it inside the
/// envelope that counts clauses.
fn positions(text: &str, clause: &str) -> Vec<(&'static str, &'static str, Value, String)> {
    let enveloped = validation_envelope(std::slice::from_ref(&clause.to_string()));
    vec![
        (
            "a key of a keyed read",
            "GetItem",
            json!({"TableName": NUMBERS, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
            clause.to_string(),
        ),
        (
            "a key condition's substituted value",
            "Query",
            json!({"TableName": NUMBERS,
                   "KeyConditionExpression": "pk = :p AND sk = :s",
                   "ExpressionAttributeValues": {":p": {"S": "a"}, ":s": {"N": text}}}),
            clause.to_string(),
        ),
        (
            "a key of a keyed write",
            "DeleteItem",
            json!({"TableName": NUMBERS, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
            enveloped.clone(),
        ),
        (
            "an attribute of an item a write stores",
            "PutItem",
            json!({"TableName": NUMBERS,
                   "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": text}}}),
            enveloped.clone(),
        ),
        (
            "a condition's substituted value",
            "PutItem",
            json!({"TableName": NUMBERS,
                   "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                   "ConditionExpression": "attribute_not_exists(v) OR v = :cond",
                   "ExpressionAttributeValues": {":cond": {"N": text}}}),
            enveloped,
        ),
    ]
}

/// Rule 2: the text the request sent follows the separator wherever it arrives — a request that
/// sent no characters at all being named behind that separator as the nothing it is.
#[tokio::test]
async fn a_text_that_is_no_number_follows_the_separator_wherever_it_arrives() {
    let router = emulator();
    crate::table_items::create_active_table(
        &router,
        NUMBERS,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;

    // The forms a text that denotes no number takes, the empty text among them: it is the one
    // that shows the separator belongs to the SENTENCE rather than to the text behind it.
    for text in ["", " ", "abc", "-", "1.2.3", "0x10", "e2", "1,000", "NaN"] {
        let clause = format!("{NOT_NUMERIC}: {text}");
        for (position, operation, request, expected) in positions(text, &clause) {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The control: a text that IS a number is served in every one of those positions, so the
    // refusals above are about the text and not about the request around it.
    for (position, operation, request, _) in positions("1", "unused") {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case a number as {position} ({operation}): it is served, got {status} with {body}"
        );
    }
}
