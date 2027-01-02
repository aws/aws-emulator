// SPDX-License-Identifier: CC0-1.0

//! What a bulk put READS out of one staged record, and what the operation REPORTS for the
//! records it read.
//!
//! RULES under test, one per test below:
//!
//! * a staged source in the Amazon Ion encoding is one Ion stream per object, each top-level
//!   struct a record, and every value in it carries the attribute type its ION TYPE stands for
//!   — "DYNAMODB_JSON uses JSON Lines, with one JSON record per line. ION uses a sequence of
//!   Ion structs" (`InputS3Configuration$InputFormat`), read back as the inverse of the Ion
//!   rendering this service WRITES (`crate::state::export_ion`);
//! * a staged write record may carry only the members a write is stated through — the item and
//!   the condition it is made under — and one carrying any other top-level field ENDS the read
//!   of its object, so the records staged after it are not written, the error row for it names
//!   no item index, and the manifest marks that object `PARTIALLY_PROCESSED` while a clean
//!   object beside it is `FULLY_PROCESSED`;
//! * an item a record carries is held to the types the table DECLARES for its index key
//!   attributes, as every other write path holds one ("if you specify any attributes that are
//!   part of an index key, then the data types for those attributes must match those of the
//!   schema in the table's attribute definition" — the `PutItem$Item` doc), while an item that
//!   OMITS an index key is sparse rather than invalid and is written;
//! * the operation meters its bulk put bytes in whole kilobytes per written item, on the table
//!   and on every index that item reached, and reports the table's figure "excluding its
//!   indexes" beside the per-index breakdown and the total over both
//!   (`BulkOperationUsage$Table`, `$GlobalSecondaryIndexes`, `$BulkPutBytes`);
//! * an `OutputS3Configuration` naming an encryption the destination cannot serve at once is
//!   refused — "specify this value when `S3SseAlgorithm` is `KMS`. Don't specify it when the
//!   algorithm is `AES256`" (`$S3SseKmsKeyId`) — while every combination that CAN be served is
//!   accepted;
//! * a value outside the set the `OutputType` list's elements are declared with is reported at
//!   the LIST member, quoting the whole list the request carried, with the element's
//!   requirement nested inside the element-set wrapper.
//!
//! Every assertion reads the items back through `GetItem` and the output objects through
//! Amazon S3's own reader, so what is asserted is what those services really hold.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, create_bucket, emulator_with_s3, error_code, message, ok, put_object, s3,
    validation_envelope, POLL_INTERVAL,
};
use crate::table_items::create_active_table;

/// The bucket every test of this suite stages its source objects in and reports into.
const BUCKET: &str = "bulk-put-record-rules";

/// How long a poll for the clock-owed terminal status may take before a test calls it a
/// defect: generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The manifest a bulk operation that ran leaves in its output location.
const MANIFEST: &str = "manifest-files.json";

/// Start one bulk put over the objects under `prefix` and answer the ARN it reports.
async fn started(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    prefix: &str,
    format: &str,
) -> String {
    let answered = ok(
        router,
        "StartBulkPutItems",
        json!({
            "TableName": table,
            "InputS3Configuration": {
                "S3Bucket": BUCKET,
                "S3KeyPrefix": prefix,
                "InputFormat": format,
            },
            "OutputS3Configuration": {"S3Bucket": BUCKET, "OutputType": ["ERROR"]},
        }),
    )
    .await;
    answered["BulkOperationDescription"]["BulkOperationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the call answers an ARN, got {answered}"))
        .to_string()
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

/// The operation's own id: the last segment of the ARN the call answered.
fn operation_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The folder one operation's output objects live under.
fn output_prefix(arn: &str) -> String {
    format!(
        "AWSDynamoDB/BulkOperation/{}:{}/",
        engine::emulator_account_id(),
        operation_id(arn)
    )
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

/// The manifest entries one operation left, in the order it wrote them.
async fn manifest_entries(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Value> {
    let key = format!("{}{MANIFEST}", output_prefix(arn));
    let text = String::from_utf8(object_bytes(router, &key).await).expect("the manifest is text");
    records_of(case, &text)
}

/// The rows of the operation's `ERROR` report: the object is GZIP-compressed JSON Lines, so a
/// consumer inflates it and reads one record per line.
async fn error_rows(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Value> {
    use std::io::Read;

    let prefix = output_prefix(arn);
    let manifest_key = format!("{prefix}{MANIFEST}");
    let keys = listed_keys(router, &prefix).await;
    let mut rows: Vec<Value> = Vec::new();
    for key in keys.iter().filter(|key| **key != manifest_key) {
        let compressed = object_bytes(router, key).await;
        let mut text = String::new();
        flate2::read::GzDecoder::new(compressed.as_slice())
            .read_to_string(&mut text)
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the report {key:?} is GZIP-compressed: {error}")
            });
        rows.extend(records_of(case, &text));
    }
    rows
}

/// The item `key` holds in `table`, or `Value::Null` where it holds none.
async fn stored(router: &MultiServiceRouter, table: &str, key: Value) -> Value {
    let read = ok(
        router,
        "GetItem",
        json!({"TableName": table, "Key": key, "ConsistentRead": true}),
    )
    .await;
    read.get("Item").cloned().unwrap_or(Value::Null)
}

/// One Ion text document per record, joined into the one stream an object carries.
fn ion_stream(records: &[String]) -> Vec<u8> {
    format!("$ion_1_0 {}\n", records.join("\n")).into_bytes()
}

#[tokio::test]
async fn ion_records_land_as_the_attribute_types_their_ion_types_stand_for() {
    const TABLE: &str = "BulkPutItemsIonRecords";
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // Each row: the case, the Ion value staged under the attribute `v`, and the attribute the
    // table must hold for it. SOURCE for the mapping: the Ion rendering this service writes
    // for an export (`crate::state::export_ion`), read the other way round — one row per Ion
    // type that rendering uses, plus the two Ion types no attribute rendering writes (a symbol
    // and a timestamp).
    let rows: Vec<(&str, &str, Value)> = vec![
        ("a string", "\"text\"", json!({"S": "text"})),
        ("a symbol", "sym", json!({"S": "sym"})),
        ("an int", "7", json!({"N": "7"})),
        ("a negative int", "-7", json!({"N": "-7"})),
        ("a whole decimal", "42.", json!({"N": "42"})),
        ("a fractional decimal", "1.5", json!({"N": "1.5"})),
        ("a negative decimal", "-0.25", json!({"N": "-0.25"})),
        ("a bool", "true", json!({"BOOL": true})),
        (
            // DynamoDB has no timestamp type of its own, so the instant the value states is
            // the string it carries.
            "a timestamp",
            "2020-01-01T00:00:00Z",
            json!({"S": "2020-01-01T00:00:00+00:00"}),
        ),
        ("ion's own null", "null", json!({"NULL": true})),
        ("a blob", "{{aGk=}}", json!({"B": "aGk="})),
        (
            "a list",
            "[1., \"two\"]",
            json!({"L": [{"N": "1"}, {"S": "two"}]}),
        ),
        (
            "a struct",
            "{inner:\"x\", deeper:{flag:false}}",
            json!({"M": {"inner": {"S": "x"}, "deeper": {"M": {"flag": {"BOOL": false}}}}}),
        ),
        (
            "a string set, which Ion marks with an annotation",
            "$dynamodb_SS::[\"a\", \"b\"]",
            json!({"SS": ["a", "b"]}),
        ),
        (
            "a number set",
            "$dynamodb_NS::[1., 2.]",
            json!({"NS": ["1", "2"]}),
        ),
        (
            "a binary set",
            "$dynamodb_BS::[{{aGk=}}]",
            json!({"BS": ["aGk="]}),
        ),
    ];

    // Every row is one record of ONE object, in both the ENVELOPED form (the item under the
    // `Item` member, as an export writes it) and the BARE form (the struct is the item
    // itself), and every record is staged in both of Ion's encodings — the text one and the
    // binary one — because they are the same data model and a source in either is read the
    // same way. Each encoding writes keys of its own, so what the table holds says which
    // encoding the record was read from.
    let staged = |encoding: &str| -> Vec<String> {
        rows.iter()
            .enumerate()
            .flat_map(|(at, (_, value, _))| {
                vec![
                    format!("{{Item:{{pk:\"{encoding}-enveloped-{at}\", v:{value}}}}}"),
                    format!("{{pk:\"{encoding}-bare-{at}\", v:{value}}}"),
                ]
            })
            .collect()
    };
    put_object(&router, BUCKET, "ion/text.ion", ion_stream(&staged("text"))).await;
    let elements = ::ion_rs::Element::read_all(ion_stream(&staged("binary")).as_slice())
        .expect("the staged Ion text is one readable stream");
    let mut writer = ::ion_rs::Writer::new(::ion_rs::v1_0::Binary, Vec::new())
        .expect("a binary Ion writer opens");
    for element in &elements {
        writer
            .write(element)
            .expect("every staged value is writable as binary Ion");
    }
    let binary = writer.close().expect("the binary Ion stream closes");
    put_object(&router, BUCKET, "ion/binary.ion", binary).await;

    let arn = started(&router, "the Ion source", TABLE, "ion/", "ION").await;
    let read = settled(&router, "the Ion source", &arn).await;
    // Twice the rows per encoding, in two forms: every record is one the table holds.
    let staged_records = rows.len() as i64 * 4;
    assert_eq!(
        (
            read["BulkOperationStatus"].clone(),
            read["ProcessedItemCount"].clone(),
            read["FailedItemCount"].clone(),
        ),
        (json!("COMPLETED"), json!(staged_records), json!(0)),
        "case the Ion source: every staged Ion record is one the table holds, got {read}"
    );

    for (at, (case, value, expected)) in rows.iter().enumerate() {
        for form in ["text-enveloped", "text-bare", "binary-enveloped", "binary-bare"] {
            let key = format!("{form}-{at}");
            let held = stored(&router, TABLE, json!({"pk": {"S": key.clone()}})).await;
            assert_eq!(
                held["v"],
                *expected,
                "case {case:?} as {form}: the Ion value {value} must land as {expected}, got \
                 {held}"
            );
        }
    }
}

/// One served row of the stop-on-unknown-field rule: the object that carries the offending
/// field, and what the table must hold once its read has stopped.
struct Stopped {
    /// What the row is about.
    case: &'static str,
    /// The folder of the bucket the row stages its two objects under.
    folder: &'static str,
    /// The records of the object carrying the offending field: `Some(key)` a write, `None`
    /// the offender itself.
    records: Vec<Option<&'static str>>,
    /// The keys the table must hold afterwards.
    held: Vec<&'static str>,
}

#[tokio::test]
async fn a_record_field_outside_the_write_members_ends_the_read_of_its_object() {
    const TABLE: &str = "BulkPutItemsRecordFields";
    /// The sentence such a record earns, and the reason nothing after it was read.
    const UNEXPECTED_FIELD: &str = "Unexpected top-level field. Expected one of [Item, \
                                    ConditionExpression, ExpressionAttributeNames, \
                                    ExpressionAttributeValues]. Remainder of the file will not \
                                    be processed.";
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // Each row: the case, the folder it stages under, the records of the object that carries
    // the offending field (each `Some(key)` a write and `None` the offender), and the keys the
    // table must hold afterwards — the records BEFORE the offender, and every record of the
    // clean object beside it.
    let rows: Vec<Stopped> = vec![
        Stopped {
            case: "the offender between two writes",
            folder: "middle",
            records: vec![Some("middle-before"), None, Some("middle-after")],
            held: vec!["middle-before", "middle-clean-0", "middle-clean-1"],
        },
        Stopped {
            case: "the offender first",
            folder: "first",
            records: vec![None, Some("first-after")],
            held: vec!["first-clean-0", "first-clean-1"],
        },
        Stopped {
            case: "the offender last",
            folder: "last",
            records: vec![Some("last-before-0"), Some("last-before-1"), None],
            held: vec![
                "last-before-0",
                "last-before-1",
                "last-clean-0",
                "last-clean-1",
            ],
        },
    ];

    let mut running: Vec<(Stopped, String)> = Vec::new();
    for row in rows {
        let Stopped {
            case,
            folder,
            ref records,
            ..
        } = row;
        let lines: Vec<String> = records
            .iter()
            .map(|record| match record {
                Some(key) => json!({"Item": {"pk": {"S": key}}}).to_string(),
                // A record carrying a fifth top-level field: everything else about it is a
                // record the table could hold.
                None => json!({
                    "Item": {"pk": {"S": format!("{folder}-offender")}},
                    "NotARecordMember": "anything",
                })
                .to_string(),
            })
            .collect();
        put_object(
            &router,
            BUCKET,
            &format!("{folder}/broken.json"),
            format!("{}\n", lines.join("\n")).into_bytes(),
        )
        .await;
        // ...and a CLEAN object beside it, read whole: the stop is the offending object's.
        let clean: Vec<String> = (0..2)
            .map(|at| json!({"Item": {"pk": {"S": format!("{folder}-clean-{at}")}}}).to_string())
            .collect();
        put_object(
            &router,
            BUCKET,
            &format!("{folder}/clean.json"),
            format!("{}\n", clean.join("\n")).into_bytes(),
        )
        .await;
        let arn = started(&router, case, TABLE, &format!("{folder}/"), "DYNAMODB_JSON").await;
        // A table takes ONE bulk operation at a time, so a row's load is started once the row
        // before it has finished.
        settled(&router, case, &arn).await;
        running.push((row, arn));
    }

    for (row, arn) in running {
        let Stopped {
            case,
            folder,
            records,
            held,
        } = row;
        let read = settled(&router, case, &arn).await;

        // THE TABLE holds the records before the offender and the clean object's, and nothing
        // staged after the offender.
        for key in &held {
            let item = stored(&router, TABLE, json!({"pk": {"S": key}})).await;
            assert_eq!(
                item["pk"],
                json!({"S": key}),
                "case {case:?}: the record {key:?} is staged before the offender and must be \
                 written, got {item}"
            );
        }
        let after: Vec<&str> = records
            .iter()
            .skip_while(|record| record.is_some())
            .skip(1)
            .filter_map(|record| *record)
            .collect();
        let offender = format!("{folder}-offender");
        let unwritten: Vec<&str> = after
            .iter()
            .copied()
            .chain([offender.as_str()])
            .collect();
        for key in unwritten {
            let item = stored(&router, TABLE, json!({"pk": {"S": key}})).await;
            assert_eq!(
                item,
                Value::Null,
                "case {case:?}: nothing from the offending record on is written, got {item} \
                 for {key:?}"
            );
        }

        // THE ERROR ROW for it names no item index — no record came of the field the reader
        // stopped at — and states why the rest of the file was not processed.
        let reported_rows = error_rows(&router, case, &arn).await;
        let reported: Vec<(Value, Value)> = reported_rows
            .iter()
            .map(|row| {
                (
                    row["itemLocation"]["itemIndex"].clone(),
                    row["errorMessages"].clone(),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![(Value::Null, json!([UNEXPECTED_FIELD]))],
            "case {case:?}: the report must carry one row for the offending field, with no \
             item index, got {reported_rows:?} (the operation reports {read})"
        );

        // THE MANIFEST marks the object the read stopped inside PARTIALLY_PROCESSED, over the
        // records it did cover, and the clean object FULLY_PROCESSED — both naming the entity
        // tag of the object they describe.
        let entries = manifest_entries(&router, case, &arn).await;
        let covered = records.iter().take_while(|record| record.is_some()).count();
        let ranges = |count: usize| match count {
            0 => json!([]),
            counted => json!([[0, counted - 1]]),
        };
        let stated: Vec<(Value, Value, bool)> = entries
            .iter()
            .map(|entry| {
                (
                    entry["fileProcessingStatus"].clone(),
                    entry["processedRanges"].clone(),
                    entry["etag"].as_str().is_some_and(|tag| !tag.is_empty()),
                )
            })
            .collect();
        assert_eq!(
            stated,
            vec![
                (json!("PARTIALLY_PROCESSED"), ranges(covered), true),
                (json!("FULLY_PROCESSED"), ranges(2), true),
            ],
            "case {case:?}: expected the stopped object reported as partially processed over \
             the records it covered and the clean one as fully processed, each with its \
             entity tag, got {entries:?}"
        );
    }
}

/// Create a table with a string-keyed and a number-keyed global secondary index, and wait for
/// the transition the clock owes it.
async fn table_with_indexes(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "colour", "AttributeType": "S"},
                {"AttributeName": "size", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [
                {
                    "IndexName": "by-colour",
                    "KeySchema": [{"AttributeName": "colour", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                },
                {
                    "IndexName": "by-size",
                    "KeySchema": [{"AttributeName": "size", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                },
            ],
        }),
    )
    .await;
    crate::emulator::describe_when_active(router, name, name).await;
}

#[tokio::test]
async fn index_key_attribute_types_are_held_to_the_tables_definitions() {
    const TABLE: &str = "BulkPutItemsIndexKeyTypes";
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    table_with_indexes(&router, TABLE).await;

    // Each row: the case, the attributes the record's item carries beside its key, whether the
    // table must hold it afterwards, and the message the record earns where it earns one. The
    // rows span the two declared types (a string-keyed index and a number-keyed one), the
    // value supplied for each of them (its own type, the other type, a type neither declares,
    // none at all) and an item that carries both index keys.
    let rows: Vec<(&str, Value, bool, Option<String>)> = vec![
        ("the declared string type", json!({"colour": {"S": "red"}}), true, None),
        ("the declared number type", json!({"size": {"N": "3"}}), true, None),
        (
            "both index keys as declared",
            json!({"colour": {"S": "blue"}, "size": {"N": "4"}}),
            true,
            None,
        ),
        ("no index key at all, which is sparse", json!({"note": {"S": "none"}}), true, None),
        (
            "a number under the string-typed index key",
            json!({"colour": {"N": "7"}}),
            false,
            Some(
                "One or more parameter values were invalid: Type mismatch for Index Key colour \
                 Expected: S Actual: N IndexName: by-colour"
                    .to_string(),
            ),
        ),
        (
            "a string under the number-typed index key",
            json!({"size": {"S": "large"}}),
            false,
            Some(
                "One or more parameter values were invalid: Type mismatch for Index Key size \
                 Expected: N Actual: S IndexName: by-size"
                    .to_string(),
            ),
        ),
        (
            "a bool under the string-typed index key",
            json!({"colour": {"BOOL": true}}),
            false,
            Some(
                "One or more parameter values were invalid: Type mismatch for Index Key colour \
                 Expected: S Actual: BOOL IndexName: by-colour"
                    .to_string(),
            ),
        ),
    ];

    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(at, (_, attributes, _, _))| {
            let mut item = json!({"pk": {"S": format!("index-key-{at}")}});
            for (name, value) in attributes.as_object().expect("the row names attributes") {
                item[name] = value.clone();
            }
            json!({"Item": item}).to_string()
        })
        .collect();
    put_object(
        &router,
        BUCKET,
        "index-keys/records.json",
        format!("{}\n", lines.join("\n")).into_bytes(),
    )
    .await;

    let case = "the index-key rows";
    let arn = started(&router, case, TABLE, "index-keys/", "DYNAMODB_JSON").await;
    let read = settled(&router, case, &arn).await;
    let refused = rows.iter().filter(|(_, _, held, _)| !held).count() as i64;
    assert_eq!(
        (
            read["BulkOperationStatus"].clone(),
            read["ProcessedItemCount"].clone(),
            read["FailedItemCount"].clone(),
        ),
        (
            json!("COMPLETED_WITH_ERRORS"),
            json!(rows.len() as i64),
            json!(refused),
        ),
        "case {case:?}: a mistyped index key is a validation failure the run counts, got {read}"
    );

    let reported = error_rows(&router, case, &arn).await;
    for (at, (row, item, held, expected)) in rows.iter().enumerate() {
        let key = format!("index-key-{at}");
        let held_item = stored(&router, TABLE, json!({"pk": {"S": key.clone()}})).await;
        assert_eq!(
            held_item != Value::Null,
            *held,
            "case {row:?}: expected the item carrying {item} {}, got {held_item}",
            if *held { "written" } else { "refused" }
        );
        let Some(expected) = expected else { continue };
        let stated: Vec<Value> = reported
            .iter()
            .filter(|reported| reported["itemLocation"]["itemIndex"] == json!(at as i64))
            .map(|reported| reported["errorMessages"].clone())
            .collect();
        assert_eq!(
            stated,
            vec![json!([expected])],
            "case {row:?}: expected the type-mismatch sentence against record {at}, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn the_usage_meters_a_kilobyte_per_written_item_on_the_table_and_on_each_index_it_reached() {
    const TABLE: &str = "BulkPutItemsUsageMetering";
    /// The unit a bulk put meters one written item in.
    const UNIT: i64 = 1024;
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    table_with_indexes(&router, TABLE).await;

    // Each row: the case, the records it stages (each the index keys that record's item
    // carries) and how many of them reach each index. Every item is far under a kilobyte, so
    // what the rows span is the COUNT of items metered rather than their size.
    let rows: Vec<(&str, &str, Vec<Value>)> = vec![
        (
            "one row reaching neither index",
            "usage-sparse",
            vec![json!({})],
        ),
        (
            "four rows, two of them reaching one index",
            "usage-mixed",
            vec![
                json!({"colour": {"S": "red"}}),
                json!({"colour": {"S": "green"}}),
                json!({}),
                json!({}),
            ],
        ),
        (
            "three rows reaching both indexes",
            "usage-both",
            vec![
                json!({"colour": {"S": "red"}, "size": {"N": "1"}}),
                json!({"colour": {"S": "green"}, "size": {"N": "2"}}),
                json!({"colour": {"S": "blue"}, "size": {"N": "3"}}),
            ],
        ),
    ];

    let mut running: Vec<(&str, Vec<Value>, String)> = Vec::new();
    for (case, folder, records) in rows {
        let lines: Vec<String> = records
            .iter()
            .enumerate()
            .map(|(at, attributes)| {
                let mut item = json!({"pk": {"S": format!("{folder}-{at}")}});
                for (name, value) in attributes.as_object().expect("the row names attributes") {
                    item[name] = value.clone();
                }
                json!({"Item": item}).to_string()
            })
            .collect();
        put_object(
            &router,
            BUCKET,
            &format!("{folder}/records.json"),
            format!("{}\n", lines.join("\n")).into_bytes(),
        )
        .await;
        let arn = started(&router, case, TABLE, &format!("{folder}/"), "DYNAMODB_JSON").await;
        // A table takes ONE bulk operation at a time, so a row's load is started once the row
        // before it has finished.
        settled(&router, case, &arn).await;
        running.push((case, records, arn));
    }

    for (case, records, arn) in running {
        let read = settled(&router, case, &arn).await;
        let usage = read["BulkOperationUsage"][0].clone();
        let by_colour = records
            .iter()
            .filter(|attributes| attributes.get("colour").is_some())
            .count() as i64;
        let by_size = records
            .iter()
            .filter(|attributes| attributes.get("size").is_some())
            .count() as i64;
        let table_bytes = records.len() as i64 * UNIT;
        let indexes = usage["GlobalSecondaryIndexes"].clone();
        let mut expected = serde_json::Map::new();
        if by_colour > 0 {
            expected.insert(
                "by-colour".to_string(),
                json!({"BulkPutBytes": by_colour * UNIT}),
            );
        }
        if by_size > 0 {
            expected.insert("by-size".to_string(), json!({"BulkPutBytes": by_size * UNIT}));
        }
        let expected = if expected.is_empty() {
            Value::Null
        } else {
            Value::Object(expected)
        };
        assert_eq!(
            indexes, expected,
            "case {case:?}: expected a kilobyte per row each index holds an entry for, and no \
             entry for an index no row reached, got {usage}"
        );
        assert_eq!(
            usage["Table"]["BulkPutBytes"],
            json!(table_bytes),
            "case {case:?}: expected a kilobyte per written row on the table itself, got \
             {usage}"
        );
        assert_eq!(
            usage["BulkPutBytes"],
            json!(table_bytes + (by_colour + by_size) * UNIT),
            "case {case:?}: the total is the table's own bytes plus every index's, got {usage}"
        );
    }
}

#[tokio::test]
async fn an_output_configuration_states_one_encryption_for_the_objects_it_writes() {
    const TABLE: &str = "BulkPutItemsOutputEncryption";
    /// The key a row names where it names one: a reference of the form the member takes.
    const KEY: &str = "arn:aws:kms:us-west-2:000000000000:key/00000000-0000-0000-0000-000000000000";
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    put_object(
        &router,
        BUCKET,
        "encryption/records.json",
        format!("{}\n", json!({"Item": {"pk": {"S": "encrypted"}}})).into_bytes(),
    )
    .await;

    // Each row: the case, the encryption members the output configuration names, and the
    // message the request earns — `None` for a combination the destination can serve.
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        ("the S3-managed algorithm alone", json!({"S3SseAlgorithm": "AES256"}), None),
        ("the KMS algorithm alone", json!({"S3SseAlgorithm": "KMS"}), None),
        (
            "the KMS algorithm with the key it seals under",
            json!({"S3SseAlgorithm": "KMS", "S3SseKmsKeyId": KEY}),
            None,
        ),
        ("a key with no algorithm, which is a KMS write", json!({"S3SseKmsKeyId": KEY}), None),
        ("neither member", json!({}), None),
        (
            "a key beside the S3-managed algorithm",
            json!({"S3SseAlgorithm": "AES256", "S3SseKmsKeyId": KEY}),
            Some(
                "Invalid Request: Cannot provide OutputS3Configuration.S3SseKmsKeyId when \
                 OutputS3Configuration.S3SseAlgorithm is 'AES256'",
            ),
        ),
    ];

    for (case, encryption, expected) in rows {
        let mut output = json!({"S3Bucket": BUCKET, "OutputType": ["ERROR"]});
        for (member, value) in encryption.as_object().expect("the row names members") {
            output[member] = value.clone();
        }
        let (status, answered) = call(
            &router,
            "StartBulkPutItems",
            json!({
                "TableName": TABLE,
                "InputS3Configuration": {
                    "S3Bucket": BUCKET,
                    "S3KeyPrefix": "encryption/",
                    "InputFormat": "DYNAMODB_JSON",
                },
                "OutputS3Configuration": output,
            }),
        )
        .await;
        match expected {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: an encryption the destination can serve is accepted, got \
                     {status} with {answered}"
                );
                // A table takes ONE bulk operation at a time, so the next row waits for this
                // row's accepted load to finish.
                let arn = answered["BulkOperationDescription"]["BulkOperationArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                settled(&router, case, &arn).await;
            }
            Some(expected) => assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    message(&answered).as_str()
                ),
                (400, "ValidationException", expected),
                "case {case:?}: a contradictory encryption is refused, got {status} with \
                 {answered}"
            ),
        }
    }
}

#[tokio::test]
async fn an_output_type_outside_the_declared_set_is_reported_at_the_list_member() {
    const TABLE: &str = "BulkPutItemsOutputTypeSet";
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // The set the elements are declared with
    // (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#OutputTypeEnum")` gives
    // ERROR and CONDITION_CHECK_FAILURE), stated in the order the refusal lists it.
    const SET: &str = "Member must satisfy enum value set: [ERROR, CONDITION_CHECK_FAILURE]";

    // Each row: the case and the list the request carries. The rows span where the offending
    // element sits (alone, before a good one, after one), how many of them are outside the set
    // (one, two) and the near misses a caller sends (the right value in the wrong case, a
    // value of another surface's set).
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("one value outside the set", vec!["SKIPPED_ITEMS"]),
        ("the offending value after a declared one", vec!["ERROR", "SKIPPED_ITEMS"]),
        (
            "the offending value before a declared one",
            vec!["SKIPPED_ITEMS", "CONDITION_CHECK_FAILURE"],
        ),
        ("two values outside the set", vec!["SKIPPED_ITEMS", "SUMMARY"]),
        ("the right value in the wrong case", vec!["error"]),
    ];

    for (case, listed) in rows {
        let (status, answered) = call(
            &router,
            "StartBulkPutItems",
            json!({
                "TableName": TABLE,
                "InputS3Configuration": {
                    "S3Bucket": BUCKET,
                    "S3KeyPrefix": "output-type/",
                    "InputFormat": "DYNAMODB_JSON",
                },
                "OutputS3Configuration": {"S3Bucket": BUCKET, "OutputType": listed.clone()},
            }),
        )
        .await;
        // ONE clause, at the LIST member, quoting the whole list the request carried, with the
        // element shape's requirement nested inside the element-set wrapper.
        let expected = validation_envelope(&[format!(
            "Value '[{}]' at 'outputS3Configuration.outputType' failed to satisfy constraint: \
             Member must satisfy constraint: [{SET}]",
            listed.join(", ")
        )]);
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                message(&answered).as_str()
            ),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected one clause at the list member, got {status} with \
             {answered}"
        );
    }
}
