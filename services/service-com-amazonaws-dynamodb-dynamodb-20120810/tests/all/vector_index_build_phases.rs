// SPDX-License-Identifier: CC0-1.0

//! What a `VectorIndexUpdates` `Delete` does to a vector index in each PHASE of its build,
//! driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`).
//!
//! RULE: a delete naming an index that is still being built CANCELS that build — it is the
//! escape hatch a caller that mis-specified an index has, and the only alternative to it is an
//! index the caller can never take away — so it is SERVED from the moment the index is
//! BACKFILLING, and the index is reported `DELETING` from then on, as a global secondary index's
//! delete is in exactly the same situation. A table that is still UPDATING serves it too,
//! because it is that very update the delete stops. Nothing of the index survives the span:
//! once the removal falls due the table carries no index by that name. The ONE phase it is not
//! served in is the index's resource ALLOCATION, which AWS states in the refusal itself — "Index
//! creation is in resource allocation phase. Retry deletion during backfilling phase or when the
//! index is active" — and that phase is pinned by `vector_index_allocation_phase_delete`.
//!
//! The rows span what the rule generalises over: the phase the delete arrives in — while the
//! index is still reading the items its table already held (`Backfilling` true) and once it has
//! settled `ACTIVE` — together with whether the table holds items for the index to read at all,
//! and the index's own name and distance function.
//!
//! Sources: `UpdateTable`'s `ResourceInUseException` (the refusal this is NOT, outside the
//! allocation phase) and `VectorIndexDescription$IndexStatus`/`$Backfilling`
//! (`smithy_query(query="shape",shape="VectorIndexDescription")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok, table_when, REGION};

/// One vector index body over the `emb` attribute, with four dimensions.
fn vector_index(name: &str, distance: &str) -> Value {
    json!({
        "IndexName": name,
        "VectorAttribute": {"AttributeName": "emb"},
        "Dimensions": 4,
        "DistanceFunction": distance,
        "Projection": {"ProjectionType": "ALL"},
    })
}

/// One `UpdateTable` body adding `index` as a vector index of `table`.
fn add(table: &str, index: &str, distance: &str) -> Value {
    json!({"TableName": table, "VectorIndexUpdates": [{"Create": vector_index(index, distance)}]})
}

/// One `UpdateTable` body deleting the vector index `index` of `table`.
fn remove(table: &str, index: &str) -> Value {
    json!({"TableName": table, "VectorIndexUpdates": [{"Delete": {"IndexName": index}}]})
}

/// Create an on-demand table with a `pk` partition key, wait for it to be `ACTIVE`, and write
/// `items` items carrying the vector attribute — the items an index added later has to read.
async fn on_demand_table(router: &MultiServiceRouter, name: &str, items: usize) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
    for item in 0..items {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": name,
                "Item": {
                    "pk": {"S": format!("k{item}")},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }
}

/// The description a table reports for one of its vector indexes, or `Value::Null` where it
/// carries no index by that name.
fn vector_index_entry(description: &Value, index: &str) -> Value {
    description["VectorIndexes"]
        .as_array()
        .and_then(|indexes| {
            indexes
                .iter()
                .find(|reported| reported["IndexName"] == json!(index))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// RULE: a delete arriving once the index has left its allocation phase cancels the build,
/// whether the table holds items the index would read or none at all.
#[tokio::test]
async fn a_delete_after_the_allocation_phase_cancels_the_build() {
    let router = emulator();
    // Rows differ in whether the table holds items for the index to read — so in whether the
    // build has a backfill ahead of it at all — and in the names and distance function the
    // request carries.
    for (case, table, index, distance, items) in [
        (
            "an index over pre-existing items",
            "VecPhaseFilled",
            "late-euc",
            "EUCLIDEAN",
            2usize,
        ),
        (
            "an index over no items at all",
            "VecPhaseEmpty",
            "early-cos",
            "COSINE",
            0,
        ),
    ] {
        on_demand_table(&router, table, items).await;
        let created = ok(&router, "UpdateTable", add(table, index, distance)).await;
        assert_eq!(
            vector_index_entry(&created["TableDescription"], index)["IndexStatus"],
            json!("CREATING"),
            "case {case:?}: the created index must report CREATING for this test to be about \
             that, got {created}"
        );
        // The delete is served from the BACKFILLING phase on, which the table's own update
        // settling is what starts: the CONDITION is polled rather than waited out.
        table_when(&router, case, REGION, table, |described| {
            described["TableStatus"] == json!("ACTIVE")
        })
        .await;

        let answered = ok(&router, "UpdateTable", remove(table, index)).await;
        assert_eq!(
            vector_index_entry(&answered["TableDescription"], index)["IndexStatus"],
            json!("DELETING"),
            "case {case:?}: the cancelled build must be reported on its way out, got {answered}"
        );

        // And nothing of it survives: once the removal falls due the table carries no index by
        // that name. The CONDITION is polled rather than waited out.
        let settled = table_when(&router, case, REGION, table, |described| {
            vector_index_entry(described, index) == Value::Null
        })
        .await;
        assert_eq!(
            vector_index_entry(&settled, index),
            Value::Null,
            "case {case:?}: the cancelled index is gone once the removal falls due, got {settled}"
        );
    }
}

/// RULE, over the later phases: an index still READING the items its table held is cancelled by
/// the same delete, and so is a settled one — and a settled index's description carries no
/// `Backfilling` member at all.
#[tokio::test]
async fn a_delete_in_the_later_phases_of_the_build_is_served_too() {
    let router = emulator();

    // An index over pre-existing items: the table settles while the index keeps reading them,
    // which is the backfilling phase.
    let table = "VecPhaseBackfilling";
    let index = "backfilling-idx";
    on_demand_table(&router, table, 2).await;
    ok(&router, "UpdateTable", add(table, index, "COSINE")).await;
    describe_when_active(&router, table, table).await;
    let described = ok(&router, "DescribeTable", json!({"TableName": table})).await;
    let entry = vector_index_entry(&described["Table"], index);
    assert_eq!(
        (entry["IndexStatus"].clone(), entry["Backfilling"].clone()),
        (json!("CREATING"), json!(true)),
        "case \"an index reading the items the table held\": expected it still building and \
         backfilling, got {described}"
    );
    let answered = ok(&router, "UpdateTable", remove(table, index)).await;
    assert_eq!(
        vector_index_entry(&answered["TableDescription"], index)["IndexStatus"],
        json!("DELETING"),
        "case \"an index reading the items the table held\": the cancelled build must be \
         reported on its way out, got {answered}"
    );

    // And an index with nothing to read, deleted once it has settled: such an index is built
    // one span of its own after the table's update settles, and a settled index reports no
    // `Backfilling` at all, "after all items have been processed". The CONDITION is polled.
    let table = "VecPhaseSettled";
    let index = "settled-idx";
    on_demand_table(&router, table, 0).await;
    ok(&router, "UpdateTable", add(table, index, "EUCLIDEAN")).await;
    let described = table_when(&router, "an index with nothing to read", REGION, table, |d| {
        vector_index_entry(d, index)["IndexStatus"] == json!("ACTIVE")
    })
    .await;
    let entry = vector_index_entry(&described, index);
    assert_eq!(
        entry["IndexStatus"],
        json!("ACTIVE"),
        "case \"an index with nothing to read\": expected it settled, got {described}"
    );
    assert!(
        entry.get("Backfilling").is_none(),
        "case \"an index with nothing to read\": a settled index reports no Backfilling, got \
         {described}"
    );
    let answered = ok(&router, "UpdateTable", remove(table, index)).await;
    assert_eq!(
        vector_index_entry(&answered["TableDescription"], index)["IndexStatus"],
        json!("DELETING"),
        "case \"an index with nothing to read\": a settled index is deletable, got {answered}"
    );
}
