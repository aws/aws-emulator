// SPDX-License-Identifier: CC0-1.0

//! A bulk put is a LONG-RUNNING TASK: what a client watching one sees while it runs.
//!
//! The rules pinned here:
//!
//! > 1. The records a bulk put read are applied by its TASK at no more than "the maximum write
//! >    request unit rate configured for the bulk operation"
//! >    (`BulkOperationDescription$MaxWriteRequestUnits`), so while the task works the
//! >    operation reports `BulkOperationStatus` `IN_PROGRESS` — "DynamoDB is processing the
//! >    input" — with `ProcessedItemCount` and `ProcessedInputBytes` climbing towards the
//! >    staged total and no `EndTime`, which "DynamoDB omits while the operation remains in
//! >    progress". A request that configures NO rate configures no ceiling on the load, so
//! >    every record of it is applied at once.
//! > 2. A table takes ONE bulk operation at a time: a `StartBulkPutItems` naming a table a bulk
//! >    operation has not finished on is refused `ResourceInUseException` with AWS's fixed
//! >    sentence for it, writes nothing and records no operation, while the same request
//! >    against another table — or against the same table once the load has finished — is
//! >    served.
//! > 3. A `CancelBulkOperation` against a running load answers `CANCELLING` and the operation
//! >    settles `CANCELLED` with `FailureCode` `RequestCancelled`: the records applied before
//! >    the cancel stay in the table and the ones after it are never written.
//!
//! The rows span what rule 1 generalises over: the RATE the request configured (none, the
//! lowest the member admits, and one far above what the source needs) against the volume the
//! source staged, which together decide how long the load takes.
//!
//! Amazon S3 is mounted beside DynamoDB exactly as `core/router` assembles them, so the
//! objects these tests stage are the ones the operation really reads. Every wait is a bounded
//! poll for the CONDITION it waits on — never a sleep of this suite's choosing — and no
//! assertion is made about how long anything took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, create_bucket, emulator_with_s3, error_code, message, ok, put_object, s3, POLL_INTERVAL,
};
use crate::table_items::create_active_table;

/// The bucket every load reads its source from and reports into.
const BUCKET: &str = "bulk-put-asynchronous-load";

/// How long a poll for a transition the clock owes may take before the suite calls it a
/// defect: generously more than the longest load below, so a loaded host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The lowest write request unit rate the member admits
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BulkOperationMaxWriteRequestUnits")`
/// gives `@range` min 1024), which is the slowest a load can be asked to run.
const LOWEST_RATE: i64 = 1024;

/// A rate far above what any source below needs, so the load it bounds is released as fast as
/// the clock allows.
const AMPLE_RATE: i64 = 1024 * 1024;

/// How many records a load that has to be OBSERVED while it runs stages: at [`LOWEST_RATE`]
/// each of these records costs the one write unit a write of up to a kilobyte does, so the
/// task needs several seconds over that rate to retire them — room enough for a slow host to
/// still catch the load running.
const WATCHED_RECORDS: usize = 10_000;

/// One source object's bytes in the DynamoDB JSON form a table export writes: one record per
/// line, each carrying its item under the `Item` member.
fn source_bytes(prefix: &str, count: usize) -> Vec<u8> {
    let mut staged = String::with_capacity(count.saturating_mul(48));
    for index in 0..count {
        staged.push_str(&format!(
            "{}\n",
            json!({"Item": {"pk": {"S": key_at(prefix, index)}, "n": {"N": index.to_string()}}})
        ));
    }
    staged.into_bytes()
}

/// The partition key of the record staged at `index` of the source under `prefix`.
fn key_at(prefix: &str, index: usize) -> String {
    format!("{prefix}-{index}")
}

/// One `StartBulkPutItems` body reading the source staged under `prefix` into `table`, at the
/// rate the caller configured where it configures one.
fn start_body(table: &str, prefix: &str, rate: Option<i64>) -> Value {
    let mut body = json!({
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
    });
    if let Some(rate) = rate {
        body["MaxWriteRequestUnits"] = json!(rate);
    }
    body
}

/// The description `DescribeBulkOperation` reports for `arn`.
async fn described(router: &MultiServiceRouter, arn: &str) -> Value {
    ok(
        router,
        "DescribeBulkOperation",
        json!({"BulkOperationArn": arn}),
    )
    .await["BulkOperationDescription"]
        .clone()
}

/// The description once the operation has reached a terminal status: polled for the CONDITION
/// rather than waited out, so a slow host only makes the loop go round again.
async fn settled(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = described(router, arn).await;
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

/// The ARN of the operation a served call started.
fn started_arn(case: &str, answered: &Value) -> String {
    answered["BulkOperationDescription"]["BulkOperationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the call answers an ARN, got {answered}"))
        .to_string()
}

/// What `GetItem` reports under one key of `table`, or `Value::Null` where it holds none.
async fn stored(router: &MultiServiceRouter, table: &str, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": table, "Key": {"pk": {"S": key}}, "ConsistentRead": true}),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// The `ProcessedItemCount` a description reports.
fn processed(read: &Value) -> i64 {
    read["ProcessedItemCount"].as_i64().unwrap_or(-1)
}

/// What one row expects the FIRST read after the start to report of its source.
enum AtFirstRead {
    /// Every staged record: a load no configured rate bounds is applied under the call that
    /// started it.
    WholeSource,
    /// Fewer than all of them: the rate is still releasing the rest.
    PartOfIt,
    /// Either of the two: the rate is so far above what the source needs that the clock may
    /// have released the whole of it by the time the read is made.
    AsFarAsTheRateAllows,
}

/// RULE 1: the rate the request configured is what releases the records to the task.
#[tokio::test]
async fn a_loads_progress_follows_the_rate_the_request_configured() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;

    // Each row: the case, the table it loads (one per row, since a table takes one bulk
    // operation at a time), the rate it configures, how many records it stages, and what the
    // first read of it reports of that source.
    struct Row {
        case: &'static str,
        table: &'static str,
        prefix: &'static str,
        rate: Option<i64>,
        records: usize,
        at_first_read: AtFirstRead,
    }
    let rows: [Row; 3] = [
        Row {
            case: "no rate configured at all",
            table: "BulkPutLoadUnbounded",
            prefix: "unbounded",
            rate: None,
            records: 20,
            at_first_read: AtFirstRead::WholeSource,
        },
        Row {
            case: "the lowest rate the member admits, over a source it needs a span for",
            table: "BulkPutLoadSlow",
            prefix: "slow",
            rate: Some(LOWEST_RATE),
            records: WATCHED_RECORDS,
            at_first_read: AtFirstRead::PartOfIt,
        },
        Row {
            case: "a rate far above what the source needs",
            table: "BulkPutLoadAmple",
            prefix: "ample",
            rate: Some(AMPLE_RATE),
            records: 20,
            at_first_read: AtFirstRead::AsFarAsTheRateAllows,
        },
    ];

    for row in &rows {
        create_active_table(&router, row.table, &[("pk", "HASH", "S")]).await;
        put_object(
            &router,
            BUCKET,
            &format!("{}/source.json", row.prefix),
            source_bytes(row.prefix, row.records),
        )
        .await;
    }

    for row in &rows {
        let case = row.case;
        let staged = i64::try_from(row.records).unwrap_or(i64::MAX);
        let staged_bytes =
            i64::try_from(source_bytes(row.prefix, row.records).len()).unwrap_or(i64::MAX);
        let answered = ok(
            &router,
            "StartBulkPutItems",
            start_body(row.table, &format!("{}/", row.prefix), row.rate),
        )
        .await;
        let arn = started_arn(case, &answered);
        let started = answered["BulkOperationDescription"].clone();

        // The call answers the operation it started, RUNNING: no end for work that is not
        // over, and the size of the source it read beside what it has processed of it.
        assert_eq!(
            (
                started["BulkOperationStatus"].clone(),
                started.get("EndTime").cloned(),
                started["TotalInputBytes"].clone(),
            ),
            (json!("IN_PROGRESS"), None, json!(staged_bytes)),
            "case {case:?}: a started load is reported running over the source it read, got \
             {started}"
        );

        // WHAT IT HAS PROCESSED, read back through the reader a client watches an operation
        // with: everything for a load nothing bounds, and a part of the source for one the
        // rate is still releasing.
        let first = described(&router, &arn).await;
        match row.at_first_read {
            AtFirstRead::WholeSource => assert_eq!(
                (processed(&first), first["ProcessedInputBytes"].clone()),
                (staged, json!(staged_bytes)),
                "case {case:?}: a load no rate bounds has processed its whole source, got \
                 {first}"
            ),
            AtFirstRead::PartOfIt => assert!(
                processed(&first) < staged,
                "case {case:?}: a rate-bounded load has not processed all {staged} records at \
                 once, got {first}"
            ),
            AtFirstRead::AsFarAsTheRateAllows => {}
        }
        assert!(
            (0..=staged).contains(&processed(&first)),
            "case {case:?}: a load reports no more processed than it staged, got {first}"
        );

        // ...and however fast the rate, the load SETTLES with every record processed, the
        // whole source read, and the instant it ended reported.
        let read = settled(&router, case, &arn).await;
        assert_eq!(
            (
                read["BulkOperationStatus"].clone(),
                processed(&read),
                read["ProcessedInputBytes"].clone(),
                read["TotalInputBytes"].clone(),
            ),
            (
                json!("COMPLETED"),
                staged,
                json!(staged_bytes),
                json!(staged_bytes)
            ),
            "case {case:?}: a finished load has processed the whole source, got {read}"
        );
        assert!(
            read["EndTime"].as_f64() >= read["StartTime"].as_f64(),
            "case {case:?}: a settled load ends no earlier than it began, got {read}"
        );
        // The records really landed: the first and the last of the source are read back
        // through the reader a client verifies a write with.
        for index in [0, row.records - 1] {
            let key = key_at(row.prefix, index);
            let item = stored(&router, row.table, &key).await;
            assert_eq!(
                item,
                json!({"pk": {"S": key}, "n": {"N": index.to_string()}}),
                "case {case:?}: the record staged at {index} must be stored, got {item}"
            );
        }
    }
}

/// RULE 2: a table takes one bulk operation at a time.
#[tokio::test]
async fn a_table_with_a_load_running_refuses_a_second_one() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    let table = "BulkPutOneLoadAtATime";
    let other = "BulkPutOneLoadElsewhere";
    create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, other, &[("pk", "HASH", "S")]).await;
    for prefix in ["running", "second", "elsewhere"] {
        let records = if prefix == "running" {
            WATCHED_RECORDS
        } else {
            3
        };
        put_object(
            &router,
            BUCKET,
            &format!("{prefix}/source.json"),
            source_bytes(prefix, records),
        )
        .await;
    }

    // A load the lowest rate is still releasing: it is running while the calls below are made.
    let first = ok(
        &router,
        "StartBulkPutItems",
        start_body(table, "running/", Some(LOWEST_RATE)),
    )
    .await;
    let arn = started_arn("the load already running", &first);

    // THE DIVERGENCE: a second load naming the same table is refused, in AWS's fixed sentence
    // for it, and writes nothing.
    let (status, refused) = call(
        &router,
        "StartBulkPutItems",
        start_body(table, "second/", Some(LOWEST_RATE)),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (
            400,
            "ResourceInUseException".to_string(),
            "Table has ongoing bulk operations, please wait and try again".to_string()
        ),
        "a second load on a table one is running on is refused, got {status} with {refused}"
    );
    let unwritten = stored(&router, table, &key_at("second", 0)).await;
    assert_eq!(
        unwritten,
        Value::Null,
        "a refused start writes none of the source it named, got {unwritten}"
    );
    let listed = ok(&router, "ListBulkOperations", json!({})).await;
    let arns: Vec<String> = listed["BulkOperationsSummaryList"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|summary| summary["BulkOperationArn"].as_str())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        arns,
        vec![arn.clone()],
        "a refused start records no operation, got {listed}"
    );

    // The guard is the TABLE's: the same request against another table is served.
    let elsewhere = ok(
        &router,
        "StartBulkPutItems",
        start_body(other, "elsewhere/", Some(LOWEST_RATE)),
    )
    .await;
    let elsewhere_arn = started_arn("another table", &elsewhere);
    assert_ne!(
        elsewhere_arn, arn,
        "a load on another table is one of its own, got {elsewhere}"
    );

    // ...and once the load in flight is over, the table takes the next one.
    ok(
        &router,
        "CancelBulkOperation",
        json!({"BulkOperationArn": arn}),
    )
    .await;
    settled(&router, "the load the test stopped", &arn).await;
    let again = ok(
        &router,
        "StartBulkPutItems",
        start_body(table, "second/", Some(AMPLE_RATE)),
    )
    .await;
    let again_arn = started_arn("after the first load finished", &again);
    let read = settled(&router, "after the first load finished", &again_arn).await;
    assert_eq!(
        read["BulkOperationStatus"],
        json!("COMPLETED"),
        "a load started once the table was free runs to its end, got {read}"
    );
    let written = stored(&router, table, &key_at("second", 0)).await;
    assert_eq!(
        written,
        json!({"pk": {"S": key_at("second", 0)}, "n": {"N": "0"}}),
        "the load the freed table took writes its source, got {written}"
    );
}

/// RULE 3: a cancel stops the work and keeps what it had already written.
#[tokio::test]
async fn a_cancel_stops_the_load_and_keeps_what_it_had_written() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    let table = "BulkPutCancelledLoad";
    create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
    put_object(
        &router,
        BUCKET,
        "cancelled/source.json",
        source_bytes("cancelled", WATCHED_RECORDS),
    )
    .await;
    let case = "a load stopped while it was running";

    let answered = ok(
        &router,
        "StartBulkPutItems",
        start_body(table, "cancelled/", Some(LOWEST_RATE)),
    )
    .await;
    let arn = started_arn(case, &answered);

    // The load is RUNNING and advancing: polled for the condition — a count that has moved —
    // under a deadline generous enough that a slow host only goes round the loop again.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let advanced = loop {
        let read = described(&router, &arn).await;
        assert_eq!(
            read["BulkOperationStatus"],
            json!("IN_PROGRESS"),
            "case {case:?}: the load is still running while it is being watched, got {read}"
        );
        if processed(&read) > 0 {
            break read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the load to report progress, last {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let reached = processed(&advanced);
    assert!(
        reached < i64::try_from(WATCHED_RECORDS).unwrap_or(i64::MAX),
        "case {case:?}: the load reports a part of its source processed, got {advanced}"
    );
    // The record at the head of the source is one the task has already applied, so the table
    // holds it while the load is still running.
    let written = stored(&router, table, &key_at("cancelled", 0)).await;
    assert_eq!(
        written,
        json!({"pk": {"S": key_at("cancelled", 0)}, "n": {"N": "0"}}),
        "case {case:?}: the records a running load has applied are in the table, got {written}"
    );

    // THE CANCEL: accepted while the work is in flight, answering the status of an operation
    // that is stopping.
    let cancelled = ok(
        &router,
        "CancelBulkOperation",
        json!({"BulkOperationArn": arn}),
    )
    .await;
    assert_eq!(
        (
            cancelled["BulkOperationArn"].clone(),
            cancelled["BulkOperationStatus"].clone()
        ),
        (json!(arn), json!("CANCELLING")),
        "case {case:?}: a cancel of running work answers the operation stopping, got {cancelled}"
    );

    // ...and it SETTLES stopped, reporting the request that stopped it as the reason.
    let read = settled(&router, case, &arn).await;
    assert_eq!(
        (
            read["BulkOperationStatus"].clone(),
            read["FailureCode"].clone()
        ),
        (json!("CANCELLED"), json!("RequestCancelled")),
        "case {case:?}: a stopped operation reports why it stopped, got {read}"
    );
    assert!(
        read["FailureMessage"].is_string() && read["EndTime"].is_number(),
        "case {case:?}: a stopped operation states its reason in words and reports its end, got \
         {read}"
    );

    // WHAT IT WROTE stays written, and what it had not reached is never written: the count it
    // stopped at is short of the staged total and the table holds the head of the source and
    // not its tail.
    assert!(
        (reached..i64::try_from(WATCHED_RECORDS).unwrap_or(i64::MAX))
            .contains(&processed(&read)),
        "case {case:?}: a stopped load processed no more than the source and no less than it \
         had, got {read}"
    );
    let kept = stored(&router, table, &key_at("cancelled", 0)).await;
    assert_eq!(
        kept,
        json!({"pk": {"S": key_at("cancelled", 0)}, "n": {"N": "0"}}),
        "case {case:?}: a cancel keeps the records written before it, got {kept}"
    );
    let never = stored(&router, table, &key_at("cancelled", WATCHED_RECORDS - 1)).await;
    assert_eq!(
        never,
        Value::Null,
        "case {case:?}: the records the stopped load never reached are unwritten, got {never}"
    );

    // WHAT THE TASK REPORTED: the manifest covers the records of the input object the task
    // PROCESSED and no more, so what a consumer reconciles the input against is the part of it
    // the load really got through.
    let operation_id = arn.rsplit('/').next().unwrap_or(arn.as_str());
    let manifest_key = format!(
        "outcomes/AWSDynamoDB/BulkOperation/{}:{operation_id}/manifest-files.json",
        engine::emulator_account_id()
    );
    let manifest = s3(&router)
        .get_object()
        .bucket(BUCKET)
        .key(&manifest_key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: S3 serves {manifest_key:?}: {error:?}"))
        .body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the manifest is readable: {error:?}"))
        .to_vec();
    let entry: Value = serde_json::from_slice(
        manifest
            .split(|byte| *byte == b'\n')
            .find(|line| !line.is_empty())
            .unwrap_or_default(),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the manifest carries JSON lines: {error:?}"));
    let covered: i64 = entry["processedRanges"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|range| {
            let low = range[0].as_i64().unwrap_or(0);
            let high = range[1].as_i64().unwrap_or(-1);
            high - low + 1
        })
        .sum();
    assert_eq!(
        (covered, entry["fileProcessingStatus"].clone()),
        (processed(&read), json!("PARTIALLY_PROCESSED")),
        "case {case:?}: the manifest covers what the stopped task processed and reports the \
         object as one it got part of the way through, got {entry}"
    );
}
