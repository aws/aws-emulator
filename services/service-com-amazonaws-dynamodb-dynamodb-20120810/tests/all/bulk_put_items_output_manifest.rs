// SPDX-License-Identifier: CC0-1.0

//! WHAT a bulk operation's output objects SAY: the manifest's coverage of the input, and the
//! error report's location of each record the task could not apply.
//!
//! RULE under test: a bulk operation that RAN reports, in the location
//! `OutputS3Configuration` names, the INPUT it consumed and the records it could not apply —
//! its `manifest-files.json` carries one newline-delimited entry per input object the task
//! read, each naming that object by its own Amazon S3 ARN (`inputSourceArn`), the status it
//! was processed to (`fileProcessingStatus`) and the record-index ranges the task covered
//! inside it (`processedRanges`, counted from 0); and its `ERROR` report — a GZIP-compressed
//! object under the operation's own `output/errors/` folder — carries one line per
//! input record the task could not apply, each locating that record by the same object ARN and
//! its own 0-based index inside it (`itemLocation`) beside the messages the service stated for
//! it (`errorMessages`). So a client reconciling a load reads which objects were consumed and
//! how far, and can re-stage exactly the records that failed.
//!
//! The rows span what the rule generalises over: HOW MANY input objects one operation reads
//! (one, two, three), HOW MANY records each of them carries (one, two, three, four), WHERE in
//! its object a failing record sits (none, the first, the middle, the last, every one of
//! them), WHY it failed (a line that is no record at all, an item the table's key schema
//! cannot key) and WHICH form of output key prefix the request names.
//!
//! Every assertion reads the objects back through Amazon S3's own reader and listing, so what
//! is asserted is what that service really holds.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{create_bucket, emulator_with_s3, ok, put_object, s3, POLL_INTERVAL};
use crate::table_items::create_active_table;

/// The bucket every row stages its source objects in and reports into.
const BUCKET: &str = "bulk-put-manifest-bucket";

/// The table every row writes into: one string partition key.
const TABLE: &str = "BulkPutItemsManifest";

/// The manifest a bulk operation that ran leaves in its output location.
const MANIFEST: &str = "manifest-files.json";

/// The status the manifest reports for an input object the task read through.
const FULLY_PROCESSED: &str = "FULLY_PROCESSED";

/// How long a poll for the clock-owed terminal status may take before the test calls it a
/// defect: generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// One record of a source object, and what the task makes of it.
#[derive(Clone, Copy)]
enum Record {
    /// An item the table holds.
    Landing,
    /// An item the table's key schema cannot key: it declares `pk`, and this record carries
    /// no such attribute.
    Unkeyed,
    /// A line that is no record at all.
    Unreadable,
}

impl Record {
    /// The line a source object carries for this record.
    fn line(self, at: usize) -> String {
        match self {
            Self::Landing => json!({"Item": {"pk": {"S": format!("item-{at}")}}}).to_string(),
            Self::Unkeyed => json!({"Item": {"note": {"S": "no key"}}}).to_string(),
            Self::Unreadable => "not a record".to_string(),
        }
    }

    /// Whether the task can apply it.
    fn lands(self) -> bool {
        matches!(self, Self::Landing)
    }
}

/// One served row: the objects it stages, and where it reports.
struct Row {
    case: &'static str,
    /// The key prefix the request names for its output, in the form it names it.
    output_prefix: Option<&'static str>,
    /// The source objects, each a key under the row's own folder and the records it carries.
    objects: Vec<(&'static str, Vec<Record>)>,
}

/// The ARN Amazon S3 names one object of `BUCKET` by.
fn source_arn(key: &str) -> String {
    format!("arn:aws:s3:::{BUCKET}/{key}")
}

/// The folder a bulk operation's output objects live under, as a client scopes its listing
/// by it.
fn output_prefix(named: Option<&str>, operation_id: &str) -> String {
    let folder = format!(
        "AWSDynamoDB/BulkOperation/{}:{operation_id}/",
        engine::emulator_account_id()
    );
    match named.map(|prefix| prefix.trim_matches('/')) {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}/{folder}"),
        _ => folder,
    }
}

/// The operation's own id: the last segment of the ARN the call answered.
fn operation_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The description once the operation has reached a terminal status: polled for the
/// CONDITION rather than waited out, so a slow host only makes the loop go round again.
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

/// The keys Amazon S3 lists under one prefix of the bucket.
async fn listed_keys(router: &MultiServiceRouter, prefix: &str) -> Vec<String> {
    s3(router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("S3 lists {prefix:?}: {error:?}"))
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// The bytes Amazon S3 serves for one key.
async fn object_bytes(router: &MultiServiceRouter, key: &str) -> Vec<u8> {
    let read = s3(router)
        .get_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("S3 serves {key:?}: {error:?}"));
    read.body
        .collect()
        .await
        .expect("the object's bytes are read")
        .to_vec()
}

/// The text Amazon S3 serves for one key: the manifest is stored as it is read.
async fn object_text(router: &MultiServiceRouter, key: &str) -> String {
    String::from_utf8(object_bytes(router, key).await).expect("the manifest is text")
}

/// The text of the ERROR report: the object is GZIP-compressed JSON Lines, so a consumer
/// inflates it before reading one JSON record per line.
async fn report_text(router: &MultiServiceRouter, case: &str, key: &str) -> String {
    use std::io::Read;

    let compressed = object_bytes(router, key).await;
    let mut text = String::new();
    flate2::read::GzDecoder::new(compressed.as_slice())
        .read_to_string(&mut text)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the error report {key:?} is GZIP-compressed: {error}")
        });
    text
}

/// Every non-empty line of one output object, parsed as the JSON record it is.
fn records_of(case: &str, text: &str) -> Vec<Value> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("case {case:?}: every output line is one JSON record, got {line:?}: {error}")
            })
        })
        .collect()
}

#[tokio::test]
async fn a_bulk_put_reports_the_input_it_consumed_and_where_each_failed_record_came_from() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "one object whose every record lands, reported under no prefix",
            output_prefix: None,
            objects: vec![("single/part-0.json", vec![Record::Landing, Record::Landing])],
        },
        Row {
            case: "two objects whose every record lands, reported under one segment",
            output_prefix: Some("reports"),
            objects: vec![
                ("two/part-a.json", vec![Record::Landing, Record::Landing]),
                ("two/part-b.json", vec![Record::Landing]),
            ],
        },
        Row {
            case: "three objects, the middle record of the second one unkeyed",
            output_prefix: Some("nested/reports/"),
            objects: vec![
                ("three/part-a.json", vec![Record::Landing]),
                (
                    "three/part-b.json",
                    vec![Record::Landing, Record::Unkeyed, Record::Landing],
                ),
                ("three/part-c.json", vec![Record::Landing, Record::Landing]),
            ],
        },
        Row {
            case: "the first and the last record of one object unreadable",
            output_prefix: Some("edge-reports/"),
            objects: vec![(
                "edges/part-0.json",
                vec![
                    Record::Unreadable,
                    Record::Landing,
                    Record::Landing,
                    Record::Unreadable,
                ],
            )],
        },
        Row {
            case: "an object every record of which the table cannot key",
            output_prefix: Some("rejected-reports"),
            objects: vec![("rejected/part-0.json", vec![Record::Unkeyed])],
        },
    ];

    // Every row's source is staged and its operation started first, so the spans the clock
    // owes them run together rather than one after another.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let folder = row.objects[0]
            .0
            .split('/')
            .next()
            .expect("every source key names a folder")
            .to_string();
        for (key, records) in &row.objects {
            let lines: Vec<String> = records
                .iter()
                .enumerate()
                .map(|(at, record)| record.line(at))
                .collect();
            put_object(
                &router,
                BUCKET,
                key,
                format!("{}\n", lines.join("\n")).into_bytes(),
            )
            .await;
        }
        let mut output = json!({"S3Bucket": BUCKET, "OutputType": ["ERROR"]});
        if let Some(prefix) = row.output_prefix {
            output["S3KeyPrefix"] = json!(prefix);
        }
        let answered = ok(
            &router,
            "StartBulkPutItems",
            json!({
                "TableName": TABLE,
                "InputS3Configuration": {
                    "S3Bucket": BUCKET,
                    "S3KeyPrefix": format!("{folder}/"),
                    "InputFormat": "DYNAMODB_JSON",
                },
                "OutputS3Configuration": output,
            }),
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

    for (row, arn) in started {
        let case = row.case;
        let read = settled(&router, case, &arn).await;
        let prefix = output_prefix(row.output_prefix, operation_id(&arn));
        let keys = listed_keys(&router, &prefix).await;

        // THE MANIFEST: one entry per input object the task read, in the order it read them,
        // naming that object and the record indices it covered.
        let manifest_key = format!("{prefix}{MANIFEST}");
        let manifest = records_of(case, &object_text(&router, &manifest_key).await);
        let reported: Vec<(String, String, Value)> = manifest
            .iter()
            .map(|entry| {
                (
                    entry["inputSourceArn"].as_str().unwrap_or_default().to_string(),
                    entry["fileProcessingStatus"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    entry["processedRanges"].clone(),
                )
            })
            .collect();
        let expected: Vec<(String, String, Value)> = row
            .objects
            .iter()
            .map(|(key, records)| {
                (
                    source_arn(key),
                    FULLY_PROCESSED.to_string(),
                    json!([[0, records.len() - 1]]),
                )
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: the manifest must carry one entry per input object with the \
             record indices it covered, got {manifest:?} (the operation reports {read})"
        );

        // THE ERROR REPORT: one line per input record the task could not apply, each located
        // by its object's ARN and its own 0-based index inside that object.
        let mut want: Vec<(String, Value, bool)> = Vec::new();
        for (key, records) in &row.objects {
            for (at, record) in records.iter().enumerate() {
                if !record.lands() {
                    want.push((source_arn(key), json!(at), true));
                }
            }
        }
        want.sort_by(|left, right| {
            (&left.0, left.1.as_i64()).cmp(&(&right.0, right.1.as_i64()))
        });
        let report_keys: Vec<&String> = keys
            .iter()
            .filter(|key| **key != manifest_key)
            .collect();
        if want.is_empty() {
            assert!(
                report_keys.is_empty(),
                "case {case:?}: a task that applied every record it read writes no error \
                 report, got {keys:?}"
            );
            continue;
        }
        assert_eq!(
            report_keys.len(),
            1,
            "case {case:?}: expected one error report beside the manifest, got {keys:?}"
        );
        // It lies under the operation's own error-output folder and carries the extension of
        // the compression it is stored with, so a consumer finds and inflates it.
        let report_key = report_keys[0];
        assert!(
            report_key.starts_with(&format!("{prefix}output/errors/")) && report_key.ends_with(".gz"),
            "case {case:?}: the error report belongs under {prefix:?}output/errors/ as a \
             compressed object, got {report_key:?}"
        );
        let report = records_of(case, &report_text(&router, case, report_key).await);
        let mut got: Vec<(String, Value, bool)> = report
            .iter()
            .map(|line| {
                (
                    line["itemLocation"]["inputSourceArn"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    line["itemLocation"]["itemIndex"].clone(),
                    line["errorMessages"]
                        .as_array()
                        .is_some_and(|messages| {
                            !messages.is_empty()
                                && messages.iter().all(|message| {
                                    message.as_str().is_some_and(|text| !text.is_empty())
                                })
                        }),
                )
            })
            .collect();
        got.sort_by(|left, right| {
            (&left.0, left.1.as_i64()).cmp(&(&right.0, right.1.as_i64()))
        });
        assert_eq!(
            got, want,
            "case {case:?}: the error report must locate every record the task could not \
             apply by its object and its 0-based index, with the messages it earned, got \
             {report:?}"
        );
        // ...and what it reports is what the operation counts as failed.
        assert_eq!(
            read["FailedItemCount"],
            json!(want.len()),
            "case {case:?}: the operation counts the records the error report holds, got {read}"
        );
    }
}
