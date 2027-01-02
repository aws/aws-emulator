// SPDX-License-Identifier: CC0-1.0

//! What a `StartBulkPutItems` is ADMITTED for: the source it stages, and the table it
//! addresses.
//!
//! The rules pinned here:
//!
//! > 1. A bulk put is admitted for whatever the staged source holds. DynamoDB states no
//! >    ceiling on how many records one bulk operation may read, so the only size this
//! >    emulator refuses is one its own object store could not have held — a source Amazon S3
//! >    really holds is one the operation reads, whatever this process would rather carry. The
//! >    modelled `LimitExceededException` is for the account's own limits and never for a
//! >    selection a client staged.
//! > 2. A table that carries a REPLICA admits no bulk operation at all: "bulk operations are
//! >    not supported on a global table replica" (the bulk-put considerations in the Amazon
//! >    DynamoDB Developer Guide), so the call is refused the validation naming the table and
//! >    nothing is written — and the same request on the same table before the replica is added
//! >    and after it is removed is served.
//! > 3. A table whose INDEX SET is still being changed admits none yet: an index operation in
//! >    flight is work already running on the resource, which AWS answers with
//! >    `ResourceInUseException` and its own fixed sentence, starting no operation at all —
//! >    `ListBulkOperations` reports none for the table — while the same request once the
//! >    index is `ACTIVE` is served and the records it wrote are served THROUGH that index.
//!
//! The rows span what the rules generalise over: HOW MANY records the source stages (one, a
//! few thousand, more than the per-import ceiling this emulator used to refuse), and WHICH
//! phase of its index set the table is in (an index being built, the index settled).
//!
//! Amazon S3 is mounted beside DynamoDB exactly as `core/router` assembles them, so the
//! objects these rows stage are the ones the operation really reads, and every wait is a
//! bounded poll for the CONDITION it waits on rather than a sleep of this suite's choosing.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, create_bucket, emulator_with_s3, error_code, message, ok, put_object, table_when,
    POLL_INTERVAL, REGION,
};
use crate::table_items::create_active_table;

/// The bucket every row stages its source in and reports into.
const BUCKET: &str = "bulk-put-admission-source";

/// How long a poll for a transition the clock owes may take before the suite calls it a
/// defect: generously more than the spans themselves, so a loaded host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// One source object's bytes in the DynamoDB JSON form a table export writes: one record per
/// line, each carrying its item under the `Item` member.
fn source_bytes(prefix: &str, count: usize) -> Vec<u8> {
    let mut staged = String::with_capacity(count.saturating_mul(48));
    for index in 0..count {
        staged.push_str(&format!(
            "{}\n",
            json!({"Item": {"pk": {"S": format!("{prefix}-{index}")}, "n": {"N": index.to_string()}}})
        ));
    }
    staged.into_bytes()
}

/// One `StartBulkPutItems` body reading the source staged under `prefix` into `table`.
fn start_body(table: &str, prefix: &str) -> Value {
    json!({
        "TableName": table,
        "InputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": prefix,
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": "outcomes/",
            "OutputType": ["ERROR"],
        },
    })
}

/// The ARN of the operation a served `StartBulkPutItems` started.
fn started_arn(case: &str, answered: &Value) -> String {
    answered["BulkOperationDescription"]["BulkOperationArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the call answers the ARN of the operation it started, got {answered}")
        })
        .to_string()
}

/// The description once the operation has reached a terminal status: polled for the CONDITION
/// rather than waited out, so a slow host only makes the loop go round again.
async fn settled(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = ok(
            router,
            "DescribeBulkOperation",
            json!({"BulkOperationArn": arn}),
        )
        .await["BulkOperationDescription"]
            .clone();
        let status = read["BulkOperationStatus"].as_str().unwrap_or_default();
        if status != "IN_PROGRESS" && status != "CANCELLING" {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the operation to settle, last {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The item `GetItem` reports under `key`, or `Value::Null` where the table holds none.
async fn stored(router: &MultiServiceRouter, table: &str, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": table, "Key": {"pk": {"S": key}}}),
    )
    .await["Item"]
        .clone()
}

/// RULE 1: whatever the staged source holds, the bulk put is admitted and its records land.
#[tokio::test]
async fn a_bulk_put_is_admitted_however_many_records_the_source_stages() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;

    // The rows differ along the one thing the rule generalises over: HOW MANY records one
    // source stages. The last of them is past the per-import ceiling this emulator used to
    // refuse with `LimitExceededException` (100,000 records), which is the selection a client
    // stages for a load it means to watch — and which DynamoDB itself imposes no limit on.
    let rows: [(&str, &str, usize); 3] = [
        ("a source of one record", "BulkPutAdmittedOne", 1),
        (
            "a source of a few thousand records",
            "BulkPutAdmittedThousands",
            2_500,
        ),
        (
            "a source of more records than this emulator used to read",
            "BulkPutAdmittedBeyond",
            100_001,
        ),
    ];

    // Every row's source is staged into a table of its OWN and every run started before any of
    // them is waited for, so the spans the clock owes them run together rather than one after
    // another — a table takes one bulk operation at a time, so one table could not carry three
    // of them at once.
    for (case, table, count) in rows {
        create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
        put_object(
            &router,
            BUCKET,
            &format!("{case}/source.json"),
            source_bytes(case, count),
        )
        .await;
    }
    let mut started: Vec<(&str, &str, usize, String)> = Vec::new();
    for (case, table, count) in rows {
        let answered = ok(
            &router,
            "StartBulkPutItems",
            start_body(table, &format!("{case}/")),
        )
        .await;
        started.push((case, table, count, started_arn(case, &answered)));
    }

    for (case, table, count, arn) in &started {
        let read = settled(&router, case, arn).await;
        assert_eq!(
            (
                read["BulkOperationStatus"].clone(),
                read["ProcessedItemCount"].clone(),
                read["FailedItemCount"].clone(),
            ),
            (
                json!("COMPLETED"),
                json!(*count),
                json!(0),
            ),
            "case {case:?}: every staged record must be processed and none fail, got {read}"
        );
        // ...and the records really landed: the first and the last of the source are read back
        // through the reader a client verifies a write with.
        for index in [0, count - 1] {
            let key = format!("{case}-{index}");
            let item = stored(&router, table, &key).await;
            assert_eq!(
                item,
                json!({"pk": {"S": key}, "n": {"N": index.to_string()}}),
                "case {case:?}: the record staged at {index} must be stored, got {item}"
            );
        }
    }
}

/// RULE 2: a table that carries a replica admits no bulk operation, and the same table admits
/// one before the replica is added and after it is removed.
#[tokio::test]
async fn a_bulk_put_is_refused_on_a_table_that_carries_a_replica() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    let table = "BulkPutReplicatedTable";
    create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
    put_object(
        &router,
        BUCKET,
        "replicated/source.json",
        source_bytes("replicated", 3),
    )
    .await;

    // Before the replica: the same request the rows below send is served.
    let before = ok(
        &router,
        "StartBulkPutItems",
        start_body(table, "replicated/"),
    )
    .await;
    let read = settled(
        &router,
        "before the replica",
        &started_arn("before the replica", &before),
    )
    .await;
    assert_eq!(
        read["BulkOperationStatus"],
        json!("COMPLETED"),
        "case before the replica: the load must run on the standalone table, got {read}"
    );

    // The replica, waited out through the bounded poll for the group settling.
    ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "ReplicaUpdates": [{"Create": {"RegionName": "us-west-2"}}],
        }),
    )
    .await;
    table_when(&router, "the replicated table", REGION, table, |described| {
        described["Replicas"].as_array().is_some_and(|replicas| {
            replicas
                .iter()
                .all(|replica| replica["ReplicaStatus"] == json!("ACTIVE"))
        })
    })
    .await;

    // THE DIVERGENCE: the load is refused the validation that names the table, and no
    // operation is started for it.
    let listed_before = ok(&router, "ListBulkOperations", json!({"TableName": table})).await;
    let (status, refused) = call(
        &router,
        "StartBulkPutItems",
        start_body(table, "replicated/"),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str(), message(&refused)),
        (
            400,
            "ValidationException",
            format!("Bulk operations are not supported for global table replica: {table}")
        ),
        "case the replicated table: expected the bulk-operation restriction, got {status} with \
         {refused}"
    );
    let listed_after = ok(&router, "ListBulkOperations", json!({"TableName": table})).await;
    assert_eq!(
        listed_after["BulkOperationSummaries"], listed_before["BulkOperationSummaries"],
        "case the replicated table: a refused call starts no operation, got {listed_after}"
    );

    // ...and once the replica is gone the same request is served again.
    ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "ReplicaUpdates": [{"Delete": {"RegionName": "us-west-2"}}],
        }),
    )
    .await;
    table_when(&router, "the single-Region table", REGION, table, |described| {
        described["Replicas"]
            .as_array()
            .is_none_or(|replicas| replicas.is_empty())
    })
    .await;
    let after = ok(
        &router,
        "StartBulkPutItems",
        start_body(table, "replicated/"),
    )
    .await;
    let read = settled(
        &router,
        "after the replica",
        &started_arn("after the replica", &after),
    )
    .await;
    assert_eq!(
        read["BulkOperationStatus"],
        json!("COMPLETED"),
        "case after the replica: the load must run once the table is single-Region again, got \
         {read}"
    );
}

/// The index every row of the build rule adds, and the attribute it is keyed on.
const ADDED_INDEX: &str = "by-shelf";
const ADDED_INDEX_KEY: &str = "shelf";

/// RULE 3: a table with an index operation in flight admits no bulk operation, and admits one
/// once the index is `ACTIVE`.
#[tokio::test]
async fn a_bulk_put_is_refused_while_an_index_of_the_table_is_being_built() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    let table = "BulkPutIndexedTable";
    create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
    let staged = ["indexed-0", "indexed-1", "indexed-2"];
    let source: Vec<u8> = staged
        .iter()
        .map(|key| {
            format!(
                "{}\n",
                json!({"Item": {
                    "pk": {"S": key},
                    ADDED_INDEX_KEY: {"S": "aisle-3"},
                }})
            )
        })
        .collect::<String>()
        .into_bytes();
    put_object(&router, BUCKET, "indexed/source.json", source).await;
    // One item of its own, so the index added below has the table's data to read.
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": table,
            "Item": {"pk": {"S": "already-there"}, ADDED_INDEX_KEY: {"S": "aisle-3"}},
        }),
    )
    .await;

    // The index, asked for and still being built when the load arrives.
    let accepted = ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": ADDED_INDEX_KEY, "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexUpdates": [{"Create": {
                "IndexName": ADDED_INDEX,
                "KeySchema": [{"AttributeName": ADDED_INDEX_KEY, "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }}],
        }),
    )
    .await;
    assert_eq!(
        accepted["TableDescription"]["GlobalSecondaryIndexes"][0]["IndexStatus"],
        json!("CREATING"),
        "case the index being built: the update must report the index it was given CREATING, \
         got {accepted}"
    );

    // THE DIVERGENCE: the load is refused the in-use class with its own fixed sentence, and
    // starts no operation at all.
    let (status, refused) = call(&router, "StartBulkPutItems", start_body(table, "indexed/")).await;
    assert_eq!(
        (status, error_code(&refused).as_str(), message(&refused)),
        (
            400,
            "ResourceInUseException",
            "Table has ongoing index operations, please wait and try again".to_string()
        ),
        "case the index being built: expected the index-operation refusal, got {status} with \
         {refused}"
    );
    let listed = ok(&router, "ListBulkOperations", json!({"TableName": table})).await;
    assert_eq!(
        listed["BulkOperationSummaries"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        0,
        "case the index being built: the refused call lists no operation, got {listed}"
    );
    // ...and nothing of the source was written.
    let item = stored(&router, table, staged[0]).await;
    assert_eq!(
        item,
        Value::Null,
        "case the index being built: the refused call writes nothing, got {item}"
    );

    // Once the clock has settled the build, the same request is served.
    table_when(&router, "the settled index", REGION, table, |described| {
        described["GlobalSecondaryIndexes"]
            .as_array()
            .is_some_and(|indexes| {
                indexes
                    .iter()
                    .all(|index| index["IndexStatus"] == json!("ACTIVE"))
            })
    })
    .await;
    let answered = ok(&router, "StartBulkPutItems", start_body(table, "indexed/")).await;
    let read = settled(
        &router,
        "the settled index",
        &started_arn("the settled index", &answered),
    )
    .await;
    assert_eq!(
        (
            read["BulkOperationStatus"].clone(),
            read["ProcessedItemCount"].clone(),
        ),
        (json!("COMPLETED"), json!(staged.len())),
        "case the settled index: the load must run once the index is ACTIVE, got {read}"
    );

    // ...and the records it wrote are served THROUGH that index.
    let queried = ok(
        &router,
        "Query",
        json!({
            "TableName": table,
            "IndexName": ADDED_INDEX,
            "KeyConditionExpression": "#k = :v",
            "ExpressionAttributeNames": {"#k": ADDED_INDEX_KEY},
            "ExpressionAttributeValues": {":v": {"S": "aisle-3"}},
        }),
    )
    .await;
    assert_eq!(
        queried["Count"],
        json!(staged.len() + 1),
        "case the settled index: the built index serves the records the load wrote beside the \
         item the table already held, got {queried}"
    );
}
