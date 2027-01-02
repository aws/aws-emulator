// SPDX-License-Identifier: CC0-1.0

//! A bulk put's records state the CONDITION their write is made under, and a record whose
//! condition is not met is SKIPPED rather than failed.
//!
//! RULE under test: a staged record of a bulk put is a write request — the item, and the
//! condition that write is made under where the record states one. A record whose condition
//! the item its key holds does not satisfy writes NOTHING: that item is left exactly as it
//! was, its table's stream carries no record for the attempted write, and the record counts
//! only among the input items the operation PROCESSED — "this count includes successful
//! writes, parsing or validation failures, and condition-check failures"
//! (`BulkOperationDescription$ProcessedItemCount`) — never among its failed ones, since
//! "condition-check failures do not increase this count" (`$FailedItemCount`) and "the bulk
//! operation finished without parsing or validation errors. Condition-check failures do not
//! cause the operation to complete with errors" (`BulkOperationStatus`, COMPLETED). Only a
//! record the task could not PARSE OR VALIDATE increases that count and settles the run
//! COMPLETED_WITH_ERRORS, and it is charged to the record that caused it rather than to the
//! whole run.
//!
//! The rows span what the rule generalises over: WHICH condition the record states
//! (`attribute_not_exists`, `attribute_exists`, a comparison stated through substitution
//! tokens, none at all), whether the item its key holds SATISFIES it, HOW MANY records of one
//! run are skipped, and what the run carries beside them (nothing, a record the table's key
//! schema cannot key, a condition this service cannot read).
//!
//! Every assertion reads STORED state back: the item through `GetItem` with `ConsistentRead`,
//! the figures through `DescribeBulkOperation` — the reader a client watches an operation
//! with — and the writes through the table's own stream on the DynamoDB Streams surface,
//! which is where a consumer sees them. Amazon S3 and that surface are mounted beside
//! DynamoDB exactly as `core/router` assembles them. The transition the clock owes is
//! observed by POLLING for the condition under a generous deadline, never by sleeping a fixed
//! time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    create_bucket, drain_stream, emulator_with_s3_and_engine, ok, ok_case, put_object, records_of,
    s3, streamed_table, POLL_INTERVAL,
};

/// The bucket every row stages its source in.
const BUCKET: &str = "bulk-put-conditional-records";

/// The table every row writes into: one string partition key, publishing its changes.
const TABLE: &str = "BulkPutConditionalRecords";

/// How long a poll for the clock-owed terminal status may take before the test calls it a
/// defect: generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// One emulator holding this service, Amazon S3 and the DynamoDB Streams surface over ONE
/// shared engine: the source objects are S3's, the records a landed write publishes are read
/// through the streams surface, and both are mounted beside DynamoDB as the router mounts
/// them.
fn emulator_with_s3_and_streams() -> MultiServiceRouter {
    let (mut router, engine) = emulator_with_s3_and_engine();
    router.register_service(
        service_com_amazonaws_dynamodbstreams_dynamodbstreams_20120810::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One staged record, in the form a conditional write states itself in: the item under the
/// `Item` member a table export writes it under, with the condition members beside it where
/// the row states a condition (`ConditionExpression` with `ExpressionAttributeNames` and
/// `ExpressionAttributeValues`, the members a single-item conditional write states its
/// condition through — `smithy_query(query="operation", operation="PutItem")`).
fn record(item: Value, condition: Option<&str>, names: Value, values: Value) -> Value {
    let mut staged = json!({"Item": item});
    if let Some(condition) = condition {
        staged["ConditionExpression"] = json!(condition);
    }
    if !names.is_null() {
        staged["ExpressionAttributeNames"] = names;
    }
    if !values.is_null() {
        staged["ExpressionAttributeValues"] = values;
    }
    staged
}

/// One record stating a condition over no substitution tokens, the common form.
fn conditional(item: Value, condition: &str) -> Value {
    record(item, Some(condition), Value::Null, Value::Null)
}

/// One record stating no condition at all, which is a write made unconditionally.
fn unconditional(item: Value) -> Value {
    record(item, None, Value::Null, Value::Null)
}

/// One item of this suite's table: the partition key and one number attribute.
fn item(id: &str, number: i64) -> Value {
    json!({"pk": {"S": id}, "n": {"N": number.to_string()}})
}

/// The source object's bytes: one JSON record per line, which is what `DYNAMODB_JSON` is —
/// "`DYNAMODB_JSON` uses JSON Lines, with one JSON record per line"
/// (`InputS3Configuration$InputFormat`).
fn json_lines(records: &[Value]) -> Vec<u8> {
    records
        .iter()
        .map(|record| format!("{record}\n"))
        .collect::<String>()
        .into_bytes()
}

/// One `StartBulkPutItems` body reading the source staged under `prefix`, asking for both
/// kinds of per-record output the model declares.
fn start_body(prefix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "InputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": prefix,
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": "report",
            "OutputType": ["ERROR", "CONDITION_CHECK_FAILURE"],
        },
    })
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

/// The description once the operation has reached a terminal status: polled for the
/// CONDITION rather than waited out, so a slow host only makes the loop go round again.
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

/// What `GetItem` reports for one key of the table, read consistently so what it answers is
/// what the run left behind — `Value::Null` where the key holds no item.
async fn holds(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let read = ok_case(
        router,
        case,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": id}}, "ConsistentRead": true}),
    )
    .await;
    read.get("Item").cloned().unwrap_or(Value::Null)
}

/// One served row: what the table already holds, what the run stages against it, and what the
/// run then reports and leaves behind.
struct Row {
    case: &'static str,
    /// The key prefix the row's source object is staged under.
    prefix: &'static str,
    /// The items written into the table BEFORE the run, so a record's condition is read
    /// against state this row put there.
    seeded: Vec<Value>,
    /// The records the source carries, as it carries them.
    records: Vec<Value>,
    /// The `BulkOperationStatus` the run settles into.
    settles_into: &'static str,
    /// The `FailedItemCount` and `ProcessedItemCount` it reports once settled.
    failed: i64,
    processed: i64,
    /// What each key holds AFTER the run: the item, or `Value::Null` for a key that holds
    /// none.
    held: Vec<(&'static str, Value)>,
    /// The keys whose write LANDED, which are the only ones the run may have published a
    /// stream record for.
    landed: Vec<&'static str>,
}

#[tokio::test]
async fn a_record_failing_its_condition_is_skipped_and_not_counted_as_failed() {
    let router = emulator_with_s3_and_streams();
    create_bucket(&router, BUCKET).await;
    let stream_arn = streamed_table(&router, "bulk put conditional records", TABLE, "pk").await;

    let tokens = |id: &str, number: i64| {
        record(
            item(id, number),
            Some("#count < :limit"),
            json!({"#count": "n"}),
            json!({":limit": {"N": "5"}}),
        )
    };

    let rows: Vec<Row> = vec![
        Row {
            case: "a condition met on a key the table holds nothing under",
            prefix: "met/",
            seeded: Vec::new(),
            records: vec![conditional(item("met-vacant", 4), "attribute_not_exists(pk)")],
            settles_into: "COMPLETED",
            failed: 0,
            processed: 1,
            held: vec![("met-vacant", item("met-vacant", 4))],
            landed: vec!["met-vacant"],
        },
        Row {
            case: "a condition unmet on a key the table already holds",
            prefix: "unmet/",
            seeded: vec![item("unmet-taken", 1)],
            records: vec![conditional(item("unmet-taken", 9), "attribute_not_exists(pk)")],
            settles_into: "COMPLETED",
            failed: 0,
            processed: 1,
            held: vec![("unmet-taken", item("unmet-taken", 1))],
            landed: Vec::new(),
        },
        Row {
            case: "one record whose condition holds beside one whose condition does not",
            prefix: "mixed/",
            seeded: vec![item("mixed-taken", 1)],
            records: vec![
                conditional(item("mixed-vacant", 4), "attribute_not_exists(pk)"),
                conditional(item("mixed-taken", 9), "attribute_not_exists(pk)"),
            ],
            settles_into: "COMPLETED",
            failed: 0,
            processed: 2,
            held: vec![
                ("mixed-vacant", item("mixed-vacant", 4)),
                ("mixed-taken", item("mixed-taken", 1)),
            ],
            landed: vec!["mixed-vacant"],
        },
        Row {
            case: "a comparison stated through substitution tokens, met for one key only",
            prefix: "tokens/",
            seeded: vec![item("tokens-low", 1), item("tokens-high", 9)],
            records: vec![tokens("tokens-low", 7), tokens("tokens-high", 7)],
            settles_into: "COMPLETED",
            failed: 0,
            processed: 2,
            held: vec![
                ("tokens-low", item("tokens-low", 7)),
                ("tokens-high", item("tokens-high", 9)),
            ],
            landed: vec!["tokens-low"],
        },
        Row {
            case: "a condition requiring an item the key holds none of",
            prefix: "absent/",
            seeded: Vec::new(),
            records: vec![conditional(item("absent-key", 2), "attribute_exists(pk)")],
            settles_into: "COMPLETED",
            failed: 0,
            processed: 1,
            held: vec![("absent-key", Value::Null)],
            landed: Vec::new(),
        },
        Row {
            case: "a skipped record beside one the table's key schema cannot key",
            prefix: "invalid/",
            seeded: vec![item("invalid-taken", 1)],
            records: vec![
                conditional(item("invalid-taken", 9), "attribute_not_exists(pk)"),
                unconditional(json!({"note": {"S": "no partition key at all"}})),
            ],
            settles_into: "COMPLETED_WITH_ERRORS",
            failed: 1,
            processed: 2,
            held: vec![("invalid-taken", item("invalid-taken", 1))],
            landed: Vec::new(),
        },
        Row {
            case: "a condition this service cannot read",
            prefix: "unreadable/",
            seeded: Vec::new(),
            records: vec![conditional(
                item("unreadable-key", 3),
                "attribute_not_exists(",
            )],
            settles_into: "COMPLETED_WITH_ERRORS",
            failed: 1,
            processed: 1,
            held: vec![("unreadable-key", Value::Null)],
            landed: Vec::new(),
        },
        Row {
            case: "a record stating no condition at all",
            prefix: "plain/",
            seeded: vec![item("plain-taken", 1)],
            records: vec![unconditional(item("plain-taken", 9))],
            settles_into: "COMPLETED",
            failed: 0,
            processed: 1,
            held: vec![("plain-taken", item("plain-taken", 9))],
            landed: vec!["plain-taken"],
        },
    ];

    // Every row's state is seeded and its source staged first, and each run started and
    // waited for in turn: a table takes ONE bulk operation at a time, so a row's load is
    // started once the row before it has finished. Each row's keys are its own, so one run's
    // records never speak about another's.
    for row in &rows {
        for seeded in &row.seeded {
            ok_case(
                &router,
                row.case,
                "PutItem",
                json!({"TableName": TABLE, "Item": seeded}),
            )
            .await;
        }
        put_object(
            &router,
            BUCKET,
            &format!("{}source.json", row.prefix),
            json_lines(&row.records),
        )
        .await;
    }
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let answered = ok_case(
            &router,
            row.case,
            "StartBulkPutItems",
            start_body(row.prefix),
        )
        .await;
        let arn = answered["BulkOperationDescription"]["BulkOperationArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the call answers the ARN of the operation it started, got \
                     {answered}",
                    row.case
                )
            })
            .to_string();
        settled(&router, row.case, &arn).await;
        started.push((row, arn));
    }

    for (row, arn) in &started {
        let case = row.case;
        let read = settled(&router, case, arn).await;
        // THE DIVERGENCE: a record skipped for its own condition is processed, not failed, and
        // leaves the run COMPLETED.
        assert_eq!(
            (
                read["BulkOperationStatus"].clone(),
                read["FailedItemCount"].clone(),
                read["ProcessedItemCount"].clone(),
            ),
            (
                json!(row.settles_into),
                json!(row.failed),
                json!(row.processed),
            ),
            "case {case:?}: expected {} with {} failed and {} processed, got {read}",
            row.settles_into,
            row.failed,
            row.processed
        );
        // "DynamoDB returns this value only when BulkOperationStatus is FAILED or CANCELLED"
        // (`BulkOperationDescription$FailureCode`): a run that completed reports no failure,
        // however many of its records were skipped.
        assert_eq!(
            read.get("FailureCode"),
            None,
            "case {case:?}: a run that completed reports no failure code, got {read}"
        );

        // What each key HOLDS afterwards: the record that was written, or exactly what the key
        // held before for a record that was skipped.
        for (id, expected) in &row.held {
            let stored = holds(&router, case, id).await;
            assert_eq!(
                &stored, expected,
                "case {case:?}: expected the key {id:?} to hold {expected}, got {stored}"
            );
        }
    }

    // And the table's own STREAM carries a record for the writes that landed and for nothing
    // else: a skipped record modified no item, and a stream is "a time-ordered sequence of
    // item-level modifications".
    let records = drain_stream(&router, "bulk put conditional records", &stream_arn).await;
    for (row, _) in &started {
        let case = row.case;
        for (id, _) in &row.held {
            let seeded = row
                .seeded
                .iter()
                .any(|item| item["pk"] == json!({"S": id}));
            let landed = row.landed.contains(id);
            let expected = usize::from(seeded) + usize::from(landed);
            let published = records_of(&records, "pk", id);
            assert_eq!(
                published.len(),
                expected,
                "case {case:?}: expected {expected} stream record(s) for the key {id:?} (seeded: \
                 {seeded}, written by the run: {landed}), got {published:?}"
            );
            if landed {
                let last = published.last().cloned().unwrap_or(Value::Null);
                let stored = holds(&router, case, id).await;
                assert_eq!(
                    last["dynamodb"]["NewImage"], stored,
                    "case {case:?}: the record published for {id:?} carries the item the table \
                     holds, got {last}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_skipped_record_is_reported_under_the_condition_check_output() {
    let router = emulator_with_s3_and_streams();
    create_bucket(&router, BUCKET).await;
    streamed_table(&router, "condition check output", TABLE, "pk").await;
    let case = "a run that skipped one record and could not apply another";

    // The table already holds the key one record's condition forbids, so that record is
    // skipped; the record beside it carries no key the schema can use, so it is a validation
    // failure — the two kinds of per-record output, in one run that asks for both.
    ok_case(
        &router,
        case,
        "PutItem",
        json!({"TableName": TABLE, "Item": item("reported-taken", 1)}),
    )
    .await;
    put_object(
        &router,
        BUCKET,
        "reported/source.json",
        json_lines(&[
            conditional(item("reported-taken", 9), "attribute_not_exists(pk)"),
            unconditional(json!({"note": {"S": "no partition key at all"}})),
        ]),
    )
    .await;

    let answered = ok_case(&router, case, "StartBulkPutItems", start_body("reported/")).await;
    let arn = answered["BulkOperationDescription"]["BulkOperationArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let read = settled(&router, case, &arn).await;
    assert_eq!(
        (
            read["BulkOperationStatus"].clone(),
            read["FailedItemCount"].clone(),
            read["ProcessedItemCount"].clone(),
        ),
        (json!("COMPLETED_WITH_ERRORS"), json!(1), json!(2)),
        "case {case:?}: only the record that could not be validated is counted, got {read}"
    );

    // The objects the task wrote under the operation's own folder: the manifest, and one data
    // file per kind of output the request asked for that the task has records of.
    let operation_id = arn.rsplit('/').next().unwrap_or(&arn);
    let prefix = format!(
        "report/AWSDynamoDB/BulkOperation/{}:{operation_id}/",
        engine::emulator_account_id()
    );
    let listed = s3(&router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(&prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: S3 lists {prefix:?}: {error:?}"));
    let keys: Vec<String> = listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect();
    assert_eq!(
        keys.len(),
        3,
        "case {case:?}: expected the manifest and one data file per kind of output the task has \
         records of under {prefix:?}, got {keys:?}"
    );
    let condition_key = keys
        .iter()
        .find(|key| key.contains("/output/condition-check-failures/"))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a data file for the condition-check output, got {keys:?}"
            )
        });
    // ...and the ERROR segment carries the record the task could not apply, and only that one:
    // the two output classes are distinct, so a condition-check row is never reported there.
    let error_keys: Vec<&String> = keys
        .iter()
        .filter(|key| key.contains("/output/errors/"))
        .collect();
    assert_eq!(
        error_keys.len(),
        1,
        "case {case:?}: only the record the task could not process belongs under the error \
         segment, got {keys:?}"
    );

    // What that data file SAYS: "reports the attempted item and, when present, the existing
    // item for a write whose condition expression evaluates to false"
    // (`OutputS3Configuration$OutputType`), beside the record it was read from. The per-record
    // output is GZIP-compressed JSON Lines, so a consumer inflates it first.
    let compressed = s3(&router)
        .get_object()
        .bucket(BUCKET)
        .key(&condition_key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: S3 serves {condition_key:?}: {error:?}"))
        .body
        .collect()
        .await
        .expect("the object's bytes are read")
        .to_vec();
    let mut text = String::new();
    {
        use std::io::Read;

        flate2::read::GzDecoder::new(compressed.as_slice())
            .read_to_string(&mut text)
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the data file is GZIP-compressed: {error}")
            });
    }
    let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(
        lines.len(),
        1,
        "case {case:?}: expected one output record per skipped write, got {text:?}"
    );
    let reported: Value = serde_json::from_str(lines[0])
        .unwrap_or_else(|error| panic!("case {case:?}: every output record is JSON: {error}"));
    assert_eq!(
        (
            reported["itemLocation"]["inputSourceArn"].clone(),
            reported["itemLocation"]["itemIndex"].clone(),
            reported["errorMessages"].clone(),
            reported["newImage"].clone(),
            reported["oldImage"].clone(),
        ),
        (
            json!(format!("arn:aws:s3:::{BUCKET}/reported/source.json")),
            json!(0),
            json!(["The conditional request failed"]),
            json!({"Item": item("reported-taken", 9)}),
            json!({"Item": item("reported-taken", 1)}),
        ),
        "case {case:?}: expected the attempted image, the existing image, why the write was not \
         made and where the record was read from, got {reported}"
    );
}
