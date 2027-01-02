// SPDX-License-Identifier: CC0-1.0

//! How a bulk operation is GRADED: by the LEVEL at which its input defeated it.
//!
//! The rule pinned here:
//!
//! > what a bulk operation's run settles into follows WHERE the input failed. An input OBJECT
//! > the service could not read at all — its bytes do not carry the compression the request
//! > declared, so not one record of it was ever reached — is a source the run did not read: the
//! > run settles `FAILED` and reports a `FailureCode` ("a code that identifies why the bulk
//! > operation failed or was cancelled", `BulkOperationDescription$FailureCode`, returned "only
//! > when BulkOperationStatus is FAILED or CANCELLED"), none of that object's records is
//! > written, and the ERROR report holds ONE row for the object — located by the object's own
//! > ARN with no item index, because the failure is the object's and not a record's. A failure
//! > at a RECORD's level inside a readable object is the other class: the run finished, so it
//! > settles `COMPLETED_WITH_ERRORS` — "the bulk operation finished, but DynamoDB couldn't
//! > process at least one input item because of a parsing or validation error"
//! > (`BulkOperationStatus`) — with that record counted by `FailedItemCount`, no
//! > `FailureCode` at all, and every other record of the object written.
//!
//! The rows span what the rule generalises over: the LEVEL the input failed at (the object,
//! one record, nothing at all), WHICH compression the request declared for an object that does
//! not carry it (GZIP, ZSTD), WHY a record cannot be processed (a key attribute the item does
//! not carry, a record longer than any record carrying a storable item) and how many records
//! the object staged.
//!
//! Every assertion about the report reads the objects through Amazon S3 — its listing and its
//! reader — so what is asserted is what that service really holds, and S3 is mounted beside
//! DynamoDB exactly as `core/router` assembles them. The terminal status is observed by
//! POLLING for the condition under a generous deadline.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{create_bucket, emulator_with_s3, ok, put_object, s3, POLL_INTERVAL};
use crate::table_items::create_active_table;

/// The bucket every row stages its source in and reports into.
const BUCKET: &str = "bulk-put-source-level-failure";

/// The table every row writes into: one string partition key.
const TABLE: &str = "BulkPutSourceLevelFailure";

/// The key prefix every run reports under.
const REPORT_PREFIX: &str = "report";

/// The segment the records the service could not process are reported under.
const ERROR_SEGMENT: &str = "output/errors/";

/// AWS's sentence for an object whose declared compression its bytes do not carry.
const UNDECOMPRESSABLE: &str = "The S3 object could not be decompressed";

/// AWS's sentence for a record carrying more than one item may hold: "the maximum item size in
/// DynamoDB is 400 KB" ("Service, Account, and Table Quotas").
const ITEM_SIZE_EXCEEDED: &str = "Item size has exceeded the maximum allowed size";

/// How long the oversized record one row stages is: more than any record carrying a storable
/// item can be, so the reader fails it without reading it.
const OVERSIZED_RECORD_BYTES: usize = 7 * 1024 * 1024;

/// The `FailureCode` such a run reports: the validation class.
const VALIDATION_FAILURE: &str = "ValidationException";

/// How long a poll for the clock-owed terminal status may take before the suite calls it a
/// defect: generously more than the span itself, so a loaded host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// One source object's bytes: one record per line, each item under the `Item` member.
fn lines(items: &[Value]) -> Vec<u8> {
    items
        .iter()
        .map(|item| format!("{}\n", json!({"Item": item})))
        .collect::<String>()
        .into_bytes()
}

/// The same bytes GZIP-compressed, which is what a `GZIP` source object really holds.
fn gzipped(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(bytes)
        .expect("the encoder takes the source bytes");
    encoder.finish().expect("the encoder closes its frame")
}

/// One row: the compression the request declares, the bytes staged under it, and what the run
/// must then report.
struct Row {
    case: &'static str,
    /// The `InputCompressionType` the request states, where it states one.
    declared: Option<&'static str>,
    /// Whether the staged bytes really carry that compression.
    compressed: bool,
    /// The items the source stages, in the order it stages them.
    items: Vec<Value>,
    /// The `(BulkOperationStatus, FailureCode, FailedItemCount)` the settled run must report.
    settles: (&'static str, Option<&'static str>, i64),
    /// The messages the ERROR report's rows must state, one entry per row.
    report: Vec<&'static str>,
    /// The keys of the records that must be STORED once the run has settled.
    stored: Vec<&'static str>,
    /// The keys that must be stored by nothing.
    absent: Vec<&'static str>,
}

/// The item of this suite's table under `key`, with one attribute beside it.
fn item(key: &str) -> Value {
    json!({"pk": {"S": key}, "n": {"N": "1"}})
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an object that is not GZIP under a GZIP declaration",
            declared: Some("GZIP"),
            compressed: false,
            items: vec![item("plain-gzip-0"), item("plain-gzip-1")],
            settles: (
                "FAILED",
                Some(VALIDATION_FAILURE),
                // The failure is the OBJECT's, so it is one of them whatever the object
                // staged: nothing inside it was reached.
                1,
            ),
            report: vec![UNDECOMPRESSABLE],
            stored: Vec::new(),
            absent: vec!["plain-gzip-0", "plain-gzip-1"],
        },
        Row {
            case: "an object that is not ZSTD under a ZSTD declaration",
            declared: Some("ZSTD"),
            compressed: false,
            items: vec![item("plain-zstd-0")],
            settles: ("FAILED", Some(VALIDATION_FAILURE), 1),
            report: vec![UNDECOMPRESSABLE],
            stored: Vec::new(),
            absent: vec!["plain-zstd-0"],
        },
        Row {
            case: "an object that really is GZIP under a GZIP declaration",
            declared: Some("GZIP"),
            compressed: true,
            items: vec![item("real-gzip-0"), item("real-gzip-1")],
            settles: ("COMPLETED", None, 0),
            report: Vec::new(),
            stored: vec!["real-gzip-0", "real-gzip-1"],
            absent: Vec::new(),
        },
        Row {
            case: "a readable object carrying a record longer than any storable item",
            declared: None,
            compressed: false,
            // The first record is longer than any record carrying an item a write could
            // store, so it is a record the service cannot process — a failure at the
            // RECORD's level, which leaves the record beside it written.
            items: vec![
                json!({"pk": {"S": "x".repeat(OVERSIZED_RECORD_BYTES)}}),
                item("oversized-record-1"),
            ],
            settles: ("COMPLETED_WITH_ERRORS", None, 1),
            report: vec![ITEM_SIZE_EXCEEDED],
            stored: vec!["oversized-record-1"],
            absent: Vec::new(),
        },
        Row {
            case: "a readable object carrying one record the table cannot hold",
            declared: None,
            compressed: false,
            // The second record carries no partition key at all, so it is a record the
            // service cannot process — a failure at the RECORD's level.
            items: vec![item("record-level-0"), json!({"other": {"S": "no key"}})],
            settles: ("COMPLETED_WITH_ERRORS", None, 1),
            report: vec!["One or more parameter values were invalid: Missing the key pk in the item"],
            stored: vec!["record-level-0"],
            absent: Vec::new(),
        },
    ]
}

/// One `StartBulkPutItems` body reading the source staged under `prefix`.
fn start_body(prefix: &str, declared: Option<&str>) -> Value {
    let mut body = json!({
        "TableName": TABLE,
        "InputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": prefix,
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": REPORT_PREFIX,
            "OutputType": ["ERROR"],
        },
    });
    if let Some(declared) = declared {
        body["InputS3Configuration"]["InputCompressionType"] = json!(declared);
    }
    body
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

/// The keys the operation's own output folder holds, as Amazon S3 lists them.
async fn output_keys(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let operation_id = arn.rsplit('/').next().unwrap_or(arn);
    let prefix = format!(
        "{REPORT_PREFIX}/AWSDynamoDB/BulkOperation/{}:{operation_id}/",
        engine::emulator_account_id()
    );
    let listed = s3(router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(&prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: S3 lists {prefix:?}: {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// The rows one data file of the report holds, as a consumer reads them: the per-record
/// output is GZIP-compressed JSON Lines, so it is inflated first.
async fn report_rows(router: &MultiServiceRouter, case: &str, key: &str) -> Vec<Value> {
    let compressed = s3(router)
        .get_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: S3 serves {key:?}: {error:?}"))
        .body
        .collect()
        .await
        .expect("the object's bytes are read")
        .to_vec();
    let mut text = String::new();
    flate2::read::GzDecoder::new(compressed.as_slice())
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("case {case:?}: {key:?} is GZIP-compressed: {error}"));
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("case {case:?}: every row of {key:?} is one JSON record: {error}")
            })
        })
        .collect()
}

/// The `(FailureCode, FailedItemCount)` and status a description reports.
fn graded(read: &Value) -> (String, Option<String>, i64) {
    (
        read["BulkOperationStatus"]
            .as_str()
            .unwrap_or("<no status>")
            .to_string(),
        read.get("FailureCode")
            .and_then(Value::as_str)
            .map(str::to_string),
        read["FailedItemCount"].as_i64().unwrap_or(-1),
    )
}

#[tokio::test]
async fn a_run_is_graded_by_the_level_at_which_its_input_failed() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    let rows = rows();
    // Every row's source is staged first, and each run is started once the row before it has
    // finished: a table takes ONE bulk operation at a time, so one table could not carry two
    // of them at once.
    for (index, row) in rows.iter().enumerate() {
        let staged = lines(&row.items);
        let body = if row.compressed {
            gzipped(&staged)
        } else {
            staged
        };
        put_object(&router, BUCKET, &format!("row-{index}/source.json"), body).await;
    }
    let mut started: Vec<(&Row, usize, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let answered = ok(
            &router,
            "StartBulkPutItems",
            start_body(&format!("row-{index}/"), row.declared),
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
        started.push((row, index, arn));
    }

    for (row, index, arn) in &started {
        let case = row.case;
        let read = settled(&router, case, arn).await;

        // THE DIVERGENCE: the status and the reason follow the LEVEL the input failed at.
        let (status, code, failed) = row.settles;
        assert_eq!(
            graded(&read),
            (status.to_string(), code.map(str::to_string), failed),
            "case {case:?}: expected the run graded ({status}, {code:?}, {failed}), got {read}"
        );

        // The ERROR report holds exactly the rows of the class the run had, each naming where
        // the failure was — the OBJECT itself for a source-level one, which carries no item
        // index because no record of it was reached.
        let keys = output_keys(&router, case, arn).await;
        let source_arn = format!("arn:aws:s3:::{BUCKET}/row-{index}/source.json");
        let under: Vec<&String> = keys
            .iter()
            .filter(|key| key.contains(ERROR_SEGMENT))
            .collect();
        assert_eq!(
            under.len(),
            usize::from(!row.report.is_empty()),
            "case {case:?}: expected {} error data file(s), got {keys:?}",
            usize::from(!row.report.is_empty())
        );
        if let Some(key) = under.first() {
            let rows_read = report_rows(&router, case, key).await;
            assert_eq!(
                rows_read.len(),
                row.report.len(),
                "case {case:?}: expected {} error row(s), got {rows_read:?}",
                row.report.len()
            );
            for (position, (reported, expected)) in
                rows_read.iter().zip(&row.report).enumerate()
            {
                assert_eq!(
                    reported["errorMessages"],
                    json!([expected]),
                    "case {case:?} row {position}: expected the sentence {expected:?}, got \
                     {reported}"
                );
                assert_eq!(
                    reported["itemLocation"]["inputSourceArn"],
                    json!(source_arn),
                    "case {case:?} row {position}: the row names the object it was read from, \
                     got {reported}"
                );
            }
        }
        // A source-level failure names no record, because none was read; a record-level one
        // names the record's own index inside the object.
        if let (Some(key), true) = (under.first(), row.settles.0 == "FAILED") {
            let rows_read = report_rows(&router, case, key).await;
            for reported in &rows_read {
                assert!(
                    reported["itemLocation"].get("itemIndex").is_none(),
                    "case {case:?}: an object-level failure names no record, got {reported}"
                );
            }
        }

        // ...and what the run wrote follows the same level: a source it could not read wrote
        // nothing of that object, while a readable one wrote every record but the failing one.
        for key in &row.stored {
            let held = ok(
                &router,
                "GetItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": key}}}),
            )
            .await["Item"]
                .clone();
            assert_eq!(
                held,
                item(key),
                "case {case:?}: the record {key:?} must be stored, got {held}"
            );
        }
        for key in &row.absent {
            let held = ok(
                &router,
                "GetItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": key}}}),
            )
            .await["Item"]
                .clone();
            assert_eq!(
                held,
                Value::Null,
                "case {case:?}: nothing of an unreadable object may be stored, got {held}"
            );
        }
    }
}
