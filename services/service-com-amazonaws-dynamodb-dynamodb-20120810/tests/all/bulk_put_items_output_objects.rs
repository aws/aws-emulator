// SPDX-License-Identifier: CC0-1.0

//! The OUTPUT objects a bulk put materializes into the destination its request named, read
//! back through Amazon S3's own listing and reader.
//!
//! RULE under test: a bulk operation that RAN writes its output objects into the location
//! `OutputS3Configuration` names — "the name of the Amazon S3 bucket where DynamoDB writes
//! output records" under "an optional key prefix under which DynamoDB writes the output
//! records" (`OutputS3Configuration$S3Bucket`, `$S3KeyPrefix`) — under the operation's own
//! folder `<S3KeyPrefix>/AWSDynamoDB/BulkOperation/<account>:<operationId>/`, so a client
//! that lists that prefix is answered one entry per object the task wrote and never an empty
//! listing: the manifest of the input it read, and one data file per kind of output the
//! request asked for that the task has records of — under the operation's own
//! `output/errors/` folder, GZIP-compressed. A task whose source could not be read at
//! all reports no output and leaves the prefix empty, and a destination the task cannot write
//! to fails the operation.
//!
//! What those objects SAY — the manifest's per-input-object coverage and the error report's
//! per-record location — is pinned by `tests/all/bulk_put_items_output_manifest.rs`.
//!
//! The rows span what the rule generalises over: WHETHER the request names an output key
//! prefix at all and in WHICH form (none, one segment, one with a trailing slash, two
//! nested), WHICH kinds of output it asks for (the error kind, both kinds, the
//! condition-check kind alone), HOW MANY input records the task could not apply (none, one,
//! several) and WHY it could not (a line that is no record at all, an item the table's key
//! schema cannot key), and whether the output goes into the bucket the source is staged in or
//! into another one.
//!
//! Every assertion reads the objects through Amazon S3 — its listing and its reader — so what
//! is asserted is what that service really holds, and S3 is mounted beside DynamoDB exactly
//! as `core/router` assembles them.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{create_bucket, emulator_with_s3, ok, put_object, s3, POLL_INTERVAL};
use crate::table_items::create_active_table;

/// The bucket every row stages its source objects in.
const SOURCE_BUCKET: &str = "bulk-put-output-source";

/// A second bucket, so one row reports into a destination that is not the one its source is
/// staged in.
const OUTPUT_BUCKET: &str = "bulk-put-output-reports";

/// The table every row writes into: one string partition key.
const TABLE: &str = "BulkPutItemsOutput";

/// The manifest a bulk operation that ran leaves in its output location — the object a
/// consumer reads to find which input objects the task consumed and how far through each.
const MANIFEST: &str = "manifest-files.json";

/// The output kind under which the records the task could not apply are reported, and the
/// one under which a failed condition expression would be
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#OutputTypeEnum")` declares
/// exactly these two).
const ERROR_OUTPUT: &str = "ERROR";
const CONDITION_CHECK_OUTPUT: &str = "CONDITION_CHECK_FAILURE";

/// How long a poll for the clock-owed terminal status may take before the test calls it a
/// defect: generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The folder a bulk operation's output objects live under, as a client scopes its listing by
/// it: the prefix the request named, the fixed path DynamoDB writes its bulk-operation output
/// under, and the account and operation the objects belong to.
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

/// The operation's own id: the last segment of the ARN the call answered, which is what names
/// the folder its output is written under.
fn operation_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// One `StartBulkPutItems` body for `row`.
fn start_body(row: &Row) -> Value {
    let mut output = json!({
        "S3Bucket": row.output_bucket,
        "OutputType": row.output_types,
    });
    if let Some(prefix) = row.output_prefix {
        output["S3KeyPrefix"] = json!(prefix);
    }
    json!({
        "TableName": TABLE,
        "InputS3Configuration": {
            "S3Bucket": SOURCE_BUCKET,
            "S3KeyPrefix": row.source_prefix,
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": output,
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

/// What Amazon S3's own listing answers for one prefix of one bucket: the entries, in the
/// order it lists them, and the count it reports beside them.
async fn listing(
    router: &MultiServiceRouter,
    bucket: &str,
    prefix: &str,
) -> aws_sdk_s3::operation::list_objects_v2::ListObjectsV2Output {
    s3(router)
        .list_objects_v2()
        .bucket(bucket)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("S3 lists {prefix:?} of {bucket:?}: {error:?}"))
}

/// The keys one listing reports, in the order it reports them.
fn listed_keys(listed: &aws_sdk_s3::operation::list_objects_v2::ListObjectsV2Output) -> Vec<String> {
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// The bytes Amazon S3 serves for one key.
async fn object_bytes(router: &MultiServiceRouter, bucket: &str, key: &str) -> Vec<u8> {
    let read = s3(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("S3 serves {key:?} of {bucket:?}: {error:?}"));
    read.body
        .collect()
        .await
        .expect("the object's bytes are read")
        .to_vec()
}

/// The text Amazon S3 serves for one key, as a consumer of the output reads it: the manifest
/// is stored as it is read.
async fn object_text(router: &MultiServiceRouter, bucket: &str, key: &str) -> String {
    String::from_utf8(object_bytes(router, bucket, key).await).expect("the manifest is text")
}

/// The text of a data file beside it: the per-record output is GZIP-compressed JSON Lines, so
/// a consumer inflates it first.
async fn data_text(router: &MultiServiceRouter, case: &str, bucket: &str, key: &str) -> String {
    use std::io::Read;

    let compressed = object_bytes(router, bucket, key).await;
    let mut text = String::new();
    flate2::read::GzDecoder::new(compressed.as_slice())
        .read_to_string(&mut text)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the data file {key:?} is GZIP-compressed: {error}")
        });
    text
}

/// One served row: the source it reads, the destination it reports into, and what its task
/// cannot apply.
struct Row {
    case: &'static str,
    /// The key prefix the source object is staged under.
    source_prefix: &'static str,
    /// The LINES the source object carries, as staged — a row stages one that is no record at
    /// all, which is a record the task reads and cannot decode.
    lines: Vec<String>,
    /// The bucket the operation reports into.
    output_bucket: &'static str,
    /// The key prefix it reports under, where the row names one.
    output_prefix: Option<&'static str>,
    /// The kinds of output the request asks for.
    output_types: Vec<&'static str>,
    /// How many input records the task cannot apply, which is how many output records the
    /// error data file holds.
    dropped: usize,
}

impl Row {
    /// The key the source object of this row is staged under.
    fn source_key(&self) -> String {
        format!("{}data.json", self.source_prefix)
    }

    /// Whether the request asks for the kind of output this task has records of.
    fn reports_dropped_records(&self) -> bool {
        self.dropped > 0 && self.output_types.contains(&ERROR_OUTPUT)
    }
}

/// One source line carrying an item, in the DynamoDB JSON form a table export writes.
fn record(key: &str) -> String {
    json!({"Item": {"pk": {"S": key}, "note": {"S": "held"}}}).to_string()
}

/// One source line carrying an item the table's key schema cannot key: it declares `pk` as
/// its partition key, so a record without that attribute is one no write could store.
fn keyless_record() -> String {
    json!({"Item": {"note": {"S": "no key"}}}).to_string()
}

#[tokio::test]
async fn a_bulk_put_writes_its_output_objects_where_the_request_names() {
    let router = emulator_with_s3();
    create_bucket(&router, SOURCE_BUCKET).await;
    create_bucket(&router, OUTPUT_BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "every record lands, reported under one prefix segment",
            source_prefix: "landed/",
            lines: vec![record("landed-0"), record("landed-1")],
            output_bucket: SOURCE_BUCKET,
            output_prefix: Some("outcome"),
            output_types: vec![ERROR_OUTPUT],
            dropped: 0,
        },
        Row {
            case: "one record the table cannot key, reported under a trailing slash",
            source_prefix: "unkeyed/",
            lines: vec![record("unkeyed-0"), keyless_record(), record("unkeyed-1")],
            output_bucket: SOURCE_BUCKET,
            output_prefix: Some("outcome/"),
            output_types: vec![ERROR_OUTPUT],
            dropped: 1,
        },
        Row {
            case: "a line that is no record at all, reported under no prefix",
            source_prefix: "undecodable/",
            lines: vec![record("undecodable-0"), "not a record".to_string()],
            output_bucket: SOURCE_BUCKET,
            output_prefix: None,
            output_types: vec![ERROR_OUTPUT],
            dropped: 1,
        },
        Row {
            case: "several records the task cannot apply, both kinds of output asked for",
            source_prefix: "mixed/",
            lines: vec![
                keyless_record(),
                record("mixed-0"),
                "{".to_string(),
                keyless_record(),
            ],
            output_bucket: SOURCE_BUCKET,
            output_prefix: Some("reports/nested/"),
            output_types: vec![ERROR_OUTPUT, CONDITION_CHECK_OUTPUT],
            dropped: 3,
        },
        Row {
            case: "only the condition-check kind asked for, which this task has no record of",
            source_prefix: "conditions/",
            lines: vec![record("conditions-0"), keyless_record()],
            output_bucket: SOURCE_BUCKET,
            output_prefix: Some("outcome"),
            output_types: vec![CONDITION_CHECK_OUTPUT],
            dropped: 1,
        },
        Row {
            case: "reported into a bucket that is not the one the source is staged in",
            source_prefix: "elsewhere/",
            lines: vec![record("elsewhere-0"), keyless_record()],
            output_bucket: OUTPUT_BUCKET,
            output_prefix: Some("outcome"),
            output_types: vec![ERROR_OUTPUT],
            dropped: 1,
        },
    ];

    // Every row's source is staged and its operation started and waited for in turn: a table
    // takes ONE bulk operation at a time, so a row's load is started once the row before it
    // has finished.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        put_object(
            &router,
            SOURCE_BUCKET,
            &row.source_key(),
            format!("{}\n", row.lines.join("\n")).into_bytes(),
        )
        .await;
        let answered = ok(&router, "StartBulkPutItems", start_body(row)).await;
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
        let manifest_key = format!("{prefix}{MANIFEST}");

        // THE DIVERGENCE: the listing of the operation's output prefix counts what the task
        // wrote there, and never nothing.
        let listed = listing(&router, row.output_bucket, &prefix).await;
        let keys = listed_keys(&listed);
        assert_eq!(
            listed.key_count().unwrap_or_default(),
            i32::try_from(keys.len()).unwrap_or(i32::MAX),
            "case {case:?}: the listing counts the keys it returned, got {:?} for {keys:?}",
            listed.key_count()
        );
        // The manifest, and one data file for the kind of output the task has records of and
        // the request asked for.
        let expected = if row.reports_dropped_records() { 2 } else { 1 };
        assert_eq!(
            keys.len(),
            expected,
            "case {case:?}: expected {expected} output object(s) under {prefix:?}, got {keys:?} \
             (the operation reports {read})"
        );
        assert!(
            keys.contains(&manifest_key),
            "case {case:?}: expected the manifest {manifest_key:?} among the output objects, \
             got {keys:?}"
        );

        // The members the listing reports for an object written whole with no class and no
        // checksum algorithm of its own: "the default storage class … is STANDARD"
        // (`PutObjectRequest$StorageClass`) and the default checksum Amazon S3 "added to the
        // uploaded object", which is always a full-object one
        // (`PutObjectOutput$ChecksumCRC64NVME`, `PutObjectRequest$ChecksumType`).
        let entry = listed
            .contents()
            .iter()
            .find(|object| object.key() == Some(manifest_key.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the manifest is one of the entries"));
        assert_eq!(
            entry.storage_class().map(|class| class.as_str()),
            Some("STANDARD"),
            "case {case:?}: expected the default storage class, got {:?}",
            entry.storage_class()
        );
        let algorithms: Vec<&str> = entry
            .checksum_algorithm()
            .iter()
            .map(aws_sdk_s3::types::ChecksumAlgorithm::as_str)
            .collect();
        assert_eq!(
            algorithms,
            vec!["CRC64NVME"],
            "case {case:?}: expected the default checksum algorithm, got {algorithms:?}"
        );
        assert_eq!(
            entry.checksum_type().map(|kind| kind.as_str()),
            Some("FULL_OBJECT"),
            "case {case:?}: expected the default checksum's type, got {:?}",
            entry.checksum_type()
        );
        assert!(
            entry.e_tag().is_some() && entry.last_modified().is_some(),
            "case {case:?}: a listed object carries its entity tag and the instant it was \
             written, got {entry:?}"
        );

        // The manifest carries the one input object this row staged, and the data file the
        // task wrote beside it holds one record per input record it could not apply, each
        // locating that record inside the object it was read from.
        let manifest = object_text(&router, row.output_bucket, &manifest_key).await;
        let lines: Vec<&str> = manifest.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(
            lines.len(),
            1,
            "case {case:?}: the manifest carries one entry per input object the task read, got \
             {manifest:?}"
        );
        let entry: Value = serde_json::from_str(lines[0]).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: every manifest line is one JSON record, got {:?}: {error}",
                lines[0]
            )
        });
        assert_eq!(
            (
                entry["inputSourceArn"].clone(),
                entry["fileProcessingStatus"].clone(),
                entry["processedRanges"].clone(),
            ),
            (
                json!(format!("arn:aws:s3:::{SOURCE_BUCKET}/{}", row.source_key())),
                json!("FULLY_PROCESSED"),
                json!([[0, row.lines.len() - 1]]),
            ),
            "case {case:?}: the manifest names the input object it read and the record indices \
             it covered, got {entry}"
        );

        for data_key in keys.iter().filter(|key| **key != manifest_key) {
            // The data file lies under the operation's own error-output folder, compressed.
            assert!(
                data_key.starts_with(&format!("{prefix}output/errors/")) && data_key.ends_with(".gz"),
                "case {case:?}: the per-record output belongs under {prefix:?}output/errors/ as \
                 a compressed object, got {data_key:?}"
            );
            // The data file holds ONE record per input record the task could not apply, each
            // naming where it was read from and why it was dropped.
            let data = data_text(&router, case, row.output_bucket, data_key).await;
            let records: Vec<&str> = data.lines().filter(|line| !line.is_empty()).collect();
            assert_eq!(
                records.len(),
                row.dropped,
                "case {case:?}: expected {} output record(s), got {data:?}",
                row.dropped
            );
            for record in records {
                let reported: Value = serde_json::from_str(record).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: every output record is one JSON record, got {record:?}: \
                         {error}"
                    )
                });
                assert_eq!(
                    reported["itemLocation"]["inputSourceArn"],
                    json!(format!("arn:aws:s3:::{SOURCE_BUCKET}/{}", row.source_key())),
                    "case {case:?}: an output record names the source object it was read from, \
                     got {reported}"
                );
                assert!(
                    reported["itemLocation"]["itemIndex"].as_i64().is_some(),
                    "case {case:?}: an output record names the record's index inside that \
                     object, got {reported}"
                );
                assert!(
                    reported["errorMessages"].as_array().is_some_and(|messages| {
                        messages.iter().any(|message| {
                            message.as_str().is_some_and(|text| !text.is_empty())
                        })
                    }),
                    "case {case:?}: an output record says why the input record was dropped, got \
                     {reported}"
                );
            }
        }

        // And the figures the operation reports agree with the output it wrote: the records
        // the data file holds are the ones `FailedItemCount` counts.
        assert_eq!(
            read["FailedItemCount"],
            json!(row.dropped),
            "case {case:?}: the operation counts the records it could not apply, got {read}"
        );
    }
}

#[tokio::test]
async fn a_source_that_could_not_be_read_reports_no_output_at_all() {
    let router = emulator_with_s3();
    create_bucket(&router, SOURCE_BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // A source bucket the object store holds none of: the task reads no record, so it has no
    // per-record outcome to report and leaves the output prefix as it was.
    let mut body = start_body(&Row {
        case: "unreadable source",
        source_prefix: "nowhere/",
        lines: Vec::new(),
        output_bucket: SOURCE_BUCKET,
        output_prefix: Some("outcome"),
        output_types: vec![ERROR_OUTPUT],
        dropped: 0,
    });
    body["InputS3Configuration"]["S3Bucket"] = json!("bulk-put-output-absent-source");
    let answered = ok(&router, "StartBulkPutItems", body).await;
    let arn = answered["BulkOperationDescription"]["BulkOperationArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let read = settled(&router, "unreadable source", &arn).await;
    assert_eq!(
        read["BulkOperationStatus"],
        json!("FAILED"),
        "a source the object store holds none of fails the operation, got {read}"
    );
    let prefix = output_prefix(Some("outcome"), operation_id(&arn));
    let listed = listing(&router, SOURCE_BUCKET, &prefix).await;
    let keys = listed_keys(&listed);
    assert!(
        keys.is_empty(),
        "a task that read no record reports nothing under {prefix:?}, got {keys:?}"
    );
}

#[tokio::test]
async fn a_destination_nothing_holds_fails_the_operation_with_the_s3_reason() {
    let router = emulator_with_s3();
    create_bucket(&router, SOURCE_BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    let row = Row {
        case: "a destination bucket nothing holds",
        source_prefix: "undeliverable/",
        lines: vec![record("undeliverable-0")],
        output_bucket: "bulk-put-output-absent-destination",
        output_prefix: Some("outcome"),
        output_types: vec![ERROR_OUTPUT],
        dropped: 0,
    };
    put_object(
        &router,
        SOURCE_BUCKET,
        &row.source_key(),
        format!("{}\n", row.lines.join("\n")).into_bytes(),
    )
    .await;

    let answered = ok(&router, "StartBulkPutItems", start_body(&row)).await;
    let arn = answered["BulkOperationDescription"]["BulkOperationArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let read = settled(&router, row.case, &arn).await;
    // The output IS the task's work, so a destination it cannot report into is the task
    // failing — under the code and the sentence Amazon S3 states for a bucket that is not
    // there, which is the reason every reader of the operation then reports.
    assert_eq!(
        (
            read["BulkOperationStatus"].clone(),
            read["FailureCode"].clone(),
            read["FailureMessage"].clone(),
        ),
        (
            json!("FAILED"),
            json!("S3NoSuchBucket"),
            json!("The specified bucket does not exist"),
        ),
        "case {:?}: a destination nothing holds fails the operation with S3's own reason, got \
         {read}",
        row.case
    );
}
