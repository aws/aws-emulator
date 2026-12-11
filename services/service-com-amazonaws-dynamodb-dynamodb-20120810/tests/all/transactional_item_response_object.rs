// SPDX-License-Identifier: CC0-1.0

//! That the TWO readers which answer in the `ItemResponse` envelope both answer on the one slot
//! rule that envelope keeps, driven end to end over the wire.
//!
//! RULE under test: `smithy_query(query="shape", shape="ItemResponse")` is one OPTIONAL `Item`
//! member and nothing else, and which reads answer with that member is the same rule on both
//! readers: each answers with it wherever its read came to at least one PAIR, so an item whose
//! projection named no location of it and a key that held no item alike are the object with no
//! member in it. The two readers therefore
//! agree on the pairs, on the found-but-unprojected read, and on the key that holds nothing.
//!
//! Each reader's own axis is driven by a suite of its own — every reason a get comes to no
//! pair and the position of such a get among its neighbours by
//! `transactional_item_response_presence`, the PartiQL rows by `item_response_projected_pairs`
//! — and what a reader whose answer IS the projected map does instead (`GetItem`,
//! `BatchGetItem` and the list elements of `Query` and `Scan`) by
//! `projected_item_member_absence`. What is pinned HERE is only which object each envelope
//! reader answers with, over rows that differ in how many of the named attributes the item
//! holds (none, one of two, all) and in whether the key addressed holds an item at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table both readers below address: one string partition key, named in lower case so a
/// PartiQL statement can address it unquoted.
const TABLE: &str = "envelopereaders";

/// The item the projections are applied to.
fn stored_item() -> Value {
    json!({"pk": {"S": "seed"}, "note": {"S": "hello"}, "tally": {"N": "3"}})
}

/// The emulator holding that table and that item.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": stored_item()}),
    )
    .await;
    router
}

/// One row: the case, the attributes both readers are asked for, the partition they address,
/// and the whole `ItemResponse` object each must report — one object, because both slot rules are
/// the same one.
struct Row {
    case: &'static str,
    attributes: &'static str,
    partition: &'static str,
    envelope: Value,
}

/// The rows, over how many of the named attributes the addressed item holds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "none of the named attributes",
            attributes: "absent",
            partition: "seed",
            envelope: json!({}),
        },
        Row {
            case: "none of two named attributes",
            attributes: "absent, vanished",
            partition: "seed",
            envelope: json!({}),
        },
        Row {
            case: "an attribute of a key that holds no item",
            attributes: "note",
            partition: "nothing",
            envelope: json!({}),
        },
        Row {
            case: "one of two named attributes",
            attributes: "note, absent",
            partition: "seed",
            envelope: json!({"Item": {"note": {"S": "hello"}}}),
        },
        Row {
            case: "both named attributes",
            attributes: "note, tally",
            partition: "seed",
            envelope: json!({"Item": {"note": {"S": "hello"}, "tally": {"N": "3"}}}),
        },
    ]
}

#[tokio::test]
async fn each_reader_of_the_item_response_envelope_reports_the_same_object() {
    let router = seeded().await;

    for row in rows() {
        let got = ok(
            &router,
            "TransactGetItems",
            json!({"TransactItems": [{"Get": {
                "TableName": TABLE,
                "Key": {"pk": {"S": row.partition}},
                "ProjectionExpression": row.attributes,
            }}]}),
        )
        .await;
        let selected = ok(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [{"Statement": format!(
                "SELECT {} FROM {TABLE} WHERE pk = '{}'",
                row.attributes, row.partition
            )}]}),
        )
        .await;
        for (reader, answered, expected) in [
            ("TransactGetItems", &got, row.envelope.clone()),
            ("ExecuteTransaction", &selected, row.envelope.clone()),
        ] {
            assert_eq!(
                answered["Responses"],
                json!([expected.clone()]),
                "case {:?} ({reader}): expected the responses [{expected}], got {answered}",
                row.case,
            );
        }
    }

    // Neither reader narrows what the store holds, so the item the unprojected reads above were
    // read from is still whole.
    let whole = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}}}),
    )
    .await;
    assert_eq!(
        whole["Item"],
        stored_item(),
        "the projected reads must leave the stored item whole, got {whole}"
    );
}
