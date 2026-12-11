// SPDX-License-Identifier: CC0-1.0

//! What a refusal of the batched WRITE's `RequestItems` map ECHOES back, over both constraints
//! of that member and over the datatypes its write requests can carry.
//!
//! ONE RULE, driven over tables of inputs rather than one recorded request: every clause this
//! service states about that member quotes the map the request submitted in the OBJECT
//! rendering of its write requests — `{<key>=[WriteRequest(putRequest=PutRequest(item={<attribute>=
//! AttributeValue(<frame>)}, workloadProfileName=null), deleteRequest=null), …]}`, the entries in
//! name order and each entry's requests in the order the request listed them — at the lowerCamel
//! member path the request validator builds for it, `requestItems`. The rendering is a fact of
//! the MEMBER rather than of the constraint, so the form its KEYS must take (`Map keys must
//! satisfy constraint: [ … ]`) and the bound declared on its VALUES (`Map value must satisfy
//! constraint: [ … ]`) quote one and the same rendering of one submitted map. The batched READ's
//! map of the same name carries a different value shape and is echoed as the JSON the request
//! carried, which is the contrast the last test reads back side by side.
//!
//! The bound on the values comes from the model: `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")` gives a value target of
//! `WriteRequests`, `@length{min:1,max:25}`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#WriteRequest")` gives the two members `PutRequest DeleteRequest`
//! the rendering writes in that order. The requirement set a refused KEY earns is the
//! table-name rule this service holds such a key to, which its clause states as 3..255
//! characters of `[a-zA-Z0-9_.-]`.
//!
//! The rows differ along what the rule generalises over: which end of the key rule was broken and
//! by how much (one and two characters below the floor, one past the ceiling), which character the
//! pattern refused, how many requests one entry carries and in what order, how many entries the
//! map has, whether a put or a delete carried the item, and which DATATYPE each attribute of that
//! item is — every one an `AttributeValue` declares (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#AttributeValue")` gives `S N B SS NS BS M L NULL BOOL`),
//! including maps and lists nested inside one another. A key INSIDE the rule breaks none of it, so
//! such a request is answered about the table it addresses instead, and a refused batch — for
//! either constraint — leaves the store exactly as it was.

use serde_json::{json, Value};

use crate::coral_value_rendering::value_map;
use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table the rows that address a real one name.
const TABLE: &str = "EchoedWrites";

/// The member path the request validator builds for the map, which every clause about it names.
const MEMBER: &str = "requestItems";

/// The bound the model declares on the map's VALUES (the shape named in the module doc).
const LEAST_REQUESTS: usize = 1;
const MOST_REQUESTS: usize = 25;

/// The ends of the table-name rule a `RequestItems` KEY is held to, as the clause about a refused
/// key states them.
const SHORTEST_KEY: usize = 3;
const LONGEST_KEY: usize = 255;

/// Which constraint of the member a row breaks, and so which sentence its clause states around
/// the one rendering both of them quote.
#[derive(Clone, Copy, Debug)]
enum Broken {
    /// The form the map's KEYS must take.
    KeyForm,
    /// The bound declared on the map's VALUES.
    ValueBound,
}

impl Broken {
    /// The WHOLE message a map that broke this constraint earns, quoting `rendered`.
    fn message(self, rendered: &str) -> String {
        match self {
            Self::KeyForm => map_key_refusal(rendered),
            Self::ValueBound => map_value_refusal(rendered),
        }
    }
}

/// The whole message a key that names no table earns: the clause at the map member, quoting the
/// map, stating the table-name rule as the requirement set its keys must satisfy.
fn map_key_refusal(rendered: &str) -> String {
    format!(
        "1 validation error detected: Value '{rendered}' at '{MEMBER}' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {LONGEST_KEY}, Member must have length greater than or equal to {SHORTEST_KEY}, \
         Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]"
    )
}

/// The whole message a value outside the declared bound earns: the clause at the same member,
/// quoting the same rendering, stating the value shape's whole set, maximum first.
fn map_value_refusal(rendered: &str) -> String {
    format!(
        "1 validation error detected: Value '{rendered}' at '{MEMBER}' failed to satisfy \
         constraint: Map value must satisfy constraint: [Member must have length less than or \
         equal to {MOST_REQUESTS}, Member must have length greater than or equal to \
         {LEAST_REQUESTS}]"
    )
}

/// One put of `item`, as the JSON the request carries.
fn put(item: Value) -> Value {
    json!({"PutRequest": {"Item": item}})
}

/// One delete of `key`, as the JSON the request carries.
fn delete(key: Value) -> Value {
    json!({"DeleteRequest": {"Key": key}})
}

/// `count` puts of distinct items, each carrying a string, a number and a nested map — so the
/// rendering of a value-bound clause is driven over more than one datatype.
fn puts_past_the_bound(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| {
            put(json!({
                "pk": {"S": format!("over-{at:02}")},
                "rank": {"N": at.to_string()},
                "note": {"M": {"of": {"S": "many"}}},
            }))
        })
        .collect()
}

/// An item carrying one attribute of EVERY datatype an `AttributeValue` declares, with a map and
/// a list nested inside one another, so the rendering of each is driven rather than the one
/// datatype a recorded request happened to send.
fn every_datatype_item() -> Value {
    json!({
        "pk": {"S": "every"},
        "number": {"N": "-0.5"},
        "blob": {"B": "AQID"},
        "texts": {"SS": ["y", "x"]},
        "numbers": {"NS": ["2", "1"]},
        "blobs": {"BS": ["AQ==", "Ag=="]},
        "map": {"M": {"inner": {"S": "deep"}, "also": {"N": "7"}}},
        "list": {"L": [{"S": "first"}, {"NULL": true}, {"M": {"nested": {"BOOL": false}}}]},
        "nothing": {"NULL": true},
        "flag": {"BOOL": false},
    })
}

/// One write request as a clause about the map quotes it: both members the model declares, in
/// that order, the one the request carried rendered and the other unset, each request structure
/// carrying the workload-profile field the service's own request objects have. The item or key
/// inside it is written by the one renderer every suite of this crate quotes a refused structure
/// value with ([`crate::coral_value_rendering`]), so no suite carries a second copy of the frame.
fn rendered_write_request(request: &Value) -> String {
    let put = match request.get("PutRequest") {
        Some(carried) => format!(
            "PutRequest(item={}, workloadProfileName=null)",
            value_map(&carried["Item"])
        ),
        None => "null".to_string(),
    };
    let delete = match request.get("DeleteRequest") {
        Some(carried) => format!(
            "DeleteRequest(key={}, workloadProfileName=null)",
            value_map(&carried["Key"])
        ),
        None => "null".to_string(),
    };
    format!("WriteRequest(putRequest={put}, deleteRequest={delete})")
}

/// The whole submitted map as a clause quotes it: the entries in NAME order, because the map a
/// request sent does not keep the order it wrote them in, and each entry's requests in the order
/// the request listed them.
fn rendered_request_items(request_items: &Value) -> String {
    let mut entries: Vec<(&String, &Value)> = request_items
        .as_object()
        .unwrap_or_else(|| panic!("a RequestItems map is an object, got {request_items}"))
        .iter()
        .collect();
    entries.sort_by(|one, two| one.0.cmp(two.0));
    let rendered: Vec<String> = entries
        .into_iter()
        .map(|(table, requests)| {
            let written: Vec<String> = requests
                .as_array()
                .unwrap_or_else(|| panic!("an entry carries a list, got {requests}"))
                .iter()
                .map(rendered_write_request)
                .collect();
            format!("{table}=[{}]", written.join(", "))
        })
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// A table with one string partition key, polled until the create has settled.
async fn active_table(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// Send `request_items` as a batched write that must be refused, answering the message it earned.
async fn refused(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    request_items: &Value,
) -> String {
    let (status, body) = call(
        router,
        "BatchWriteItem",
        json!({"RequestItems": request_items.clone()}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {body}"
    );
    stated
}

#[tokio::test]
async fn a_refused_request_map_key_quotes_the_map_in_the_object_rendering() {
    let router = emulator();
    active_table(&router, TABLE).await;
    let past_the_ceiling = "k".repeat(LONGEST_KEY + 1);

    // Each row: the case and the map the request sends. Every one of them earns the clause about
    // the map member, quoting the whole submitted map in the object rendering — whichever end of
    // the key rule the key broke, whatever the entry it keyed carries.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a key one character below the floor, keying an item with no attribute",
            json!({"ab": [put(json!({}))]}),
        ),
        (
            "a key two characters below the floor, keying a put",
            json!({"a": [put(json!({"pk": {"S": "one"}}))]}),
        ),
        (
            "a key below the floor, keying a delete",
            json!({"xy": [delete(json!({"pk": {"S": "gone"}}))]}),
        ),
        (
            "a key the pattern admits no space in",
            json!({"bad key": [put(json!({"pk": {"S": "spaced"}}))]}),
        ),
        (
            "a key the pattern admits no percent sign in",
            json!({"ta%ble": [delete(json!({"pk": {"S": "percent"}}))]}),
        ),
        (
            "a key one character past the ceiling",
            json!({past_the_ceiling.clone(): [put(json!({"pk": {"S": "long"}}))]}),
        ),
        (
            "a key below the floor whose entry carries several requests",
            json!({"ab": [
                put(json!({"pk": {"S": "first"}})),
                delete(json!({"pk": {"S": "second"}})),
                put(json!({"pk": {"S": "third"}})),
            ]}),
        ),
        (
            "a key below the floor whose item carries every datatype",
            json!({"ab": [put(every_datatype_item())]}),
        ),
        (
            "a key below the floor whose delete addresses a key of every datatype",
            json!({"ab": [delete(every_datatype_item())]}),
        ),
        (
            "a key that names no table beside a key that names one",
            json!({
                TABLE: [put(json!({"pk": {"S": "kept"}}))],
                "ab": [delete(json!({"pk": {"S": "dropped"}}))],
            }),
        ),
    ];

    for (case, request_items) in rows {
        let stated = refused(&router, case, &request_items).await;
        let expected = map_key_refusal(&rendered_request_items(&request_items));
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }

    // A key INSIDE the rule breaks none of it, at either end: such a request is answered about
    // the table it addresses instead, so the rows above are about the key's FORM and not about
    // every key the store has no table for.
    for (case, key) in [
        ("a key at the floor naming no table", "abc".to_string()),
        (
            "a key at the ceiling naming no table",
            "k".repeat(LONGEST_KEY),
        ),
    ] {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": {key: [put(json!({"pk": {"S": "inside"}}))]}}),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                message(&body).as_str()
            ),
            (400, "ResourceNotFoundException", "Requested resource not found"),
            "case {case:?}: expected the missing table reported, got {status} with {body}"
        );
    }

    // And the control: a key that names the table is served.
    let answered = ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {TABLE: [put(json!({"pk": {"S": "served"}}))]}}),
    )
    .await;
    assert_eq!(
        answered["UnprocessedItems"],
        json!({}),
        "case a key that names the table: the write lands whole, got {answered}"
    );
}

#[tokio::test]
async fn both_constraints_of_the_member_quote_one_rendering_of_the_submitted_map() {
    let router = emulator();
    active_table(&router, TABLE).await;

    // Each row: the case, the map the request sends, and which constraint of the member it broke.
    // The sentence follows the constraint; the rendering quoted inside it does not.
    let rows: Vec<(&str, Value, Broken)> = vec![
        (
            "one entry one request past the maximum, its items of three datatypes",
            json!({TABLE: puts_past_the_bound(MOST_REQUESTS + 1)}),
            Broken::ValueBound,
        ),
        (
            "one entry past the maximum with deletes addressing numeric keys",
            json!({TABLE: (0..MOST_REQUESTS + 1)
                .map(|at| delete(json!({"pk": {"N": at.to_string()}})))
                .collect::<Vec<Value>>()}),
            Broken::ValueBound,
        ),
        (
            "a key that names no table, its one item of three datatypes",
            json!({"ab": puts_past_the_bound(1)}),
            Broken::KeyForm,
        ),
        (
            "a key that names no table, its one item of every datatype",
            json!({"ab": [put(every_datatype_item())]}),
            Broken::KeyForm,
        ),
    ];

    for (case, request_items, broken) in rows {
        let stated = refused(&router, case, &request_items).await;
        let expected = broken.message(&rendered_request_items(&request_items));
        assert_eq!(
            stated, expected,
            "case {case:?} ({broken:?}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_batched_read_echoes_json_where_the_write_echoes_its_requests_and_neither_writes() {
    let router = emulator();
    active_table(&router, TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "seeded"}}}),
    )
    .await;

    // The batched READ's map of the same name, refused for the same key, is echoed as the JSON
    // the request carried: the value shape decides the rendering, not the constraint.
    let (status, body) = call(
        &router,
        "BatchGetItem",
        json!({"RequestItems": {"ab": {"Keys": [{"pk": {"S": "a"}}]}}}),
    )
    .await;
    let read_expected = map_key_refusal(r#"{"ab":{"Keys":[{"pk":{"S":"a"}}]}}"#);
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (400, "ValidationException", read_expected.as_str()),
        "case a batched read refused for its key: expected {read_expected:?}, got {status} with \
         {body}"
    );

    // The batched WRITE under the same key quotes its own write requests instead.
    let written = json!({"ab": [put(json!({"pk": {"S": "a"}}))]});
    let stated = refused(&router, "a batched write refused for its key", &written).await;
    let write_expected = map_key_refusal(&rendered_request_items(&written));
    assert_eq!(
        stated, write_expected,
        "case a batched write refused for its key: expected {write_expected:?}, got {stated:?}"
    );
    assert_ne!(
        stated, read_expected,
        "case the two batched operations: one submitted key, two value shapes, two renderings"
    );

    // And a refused batch writes nothing, whichever constraint refused it: the map that broke the
    // value bound addresses the real table, so its writes would have landed had it been served.
    let past_the_bound = json!({TABLE: puts_past_the_bound(MOST_REQUESTS + 1)});
    let stated = refused(&router, "a batch past the value bound", &past_the_bound).await;
    let bound_expected = map_value_refusal(&rendered_request_items(&past_the_bound));
    assert_eq!(
        stated, bound_expected,
        "case a batch past the value bound: expected {bound_expected:?}, got {stated:?}"
    );
    let scanned = ok(
        &router,
        "Scan",
        json!({"TableName": TABLE, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        scanned["Items"],
        json!([{"pk": {"S": "seeded"}}]),
        "case after both refusals: a refused batch writes nothing, got {scanned}"
    );
}
