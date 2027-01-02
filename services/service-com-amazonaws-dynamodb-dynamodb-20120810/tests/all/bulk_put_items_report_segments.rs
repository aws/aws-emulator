// SPDX-License-Identifier: CC0-1.0

//! WHICH report segment a bulk put's per-record outcome lands in, and WHAT the row it writes
//! there says.
//!
//! RULE under test: the two output classes a bulk operation reports are DISTINCT and are
//! reported under segments of their own. `ERROR` "reports input records or input objects that
//! DynamoDB couldn't process. This includes malformed input and item validation failures, such
//! as a missing or incorrectly typed primary key attribute or an item that exceeds a DynamoDB
//! limit", while `CONDITION_CHECK_FAILURE` "reports the attempted item and, when present, the
//! existing item for a write whose condition expression evaluates to false"
//! (`OutputS3Configuration$OutputType`,
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#OutputTypeEnum")` declares
//! exactly these two). So a record whose own condition evaluates false is reported under the
//! condition-check segment — with where it was read from, the sentence this service states for
//! a condition that was not met, and both images, the attempted one and the one the key held —
//! and NEVER under the error segment: a run whose only refusals are unmet conditions writes no
//! error row at all, which is what lets a consumer read the error segment to decide whether a
//! load needs repair.
//!
//! And a row of either segment carries the service's BARE sentence for the defect: a record
//! inside an input object is no member of the request that started the operation, so the
//! `<N> validation error detected: ` envelope and the `Invalid <member>: ` opening — which
//! state where in a REQUEST a mistake is — belong to the synchronous validation of an API call
//! and not to a per-record report row.
//!
//! The rows span what the rule generalises over: WHICH condition the record states
//! (`attribute_not_exists`, `attribute_exists`, a comparison through substitution tokens),
//! whether the key the record addresses HOLDS an item (so whether the row carries an existing
//! image at all), HOW MANY records of one run are skipped and at which indices, WHY a record
//! cannot be processed (an undefined value placeholder, an undefined name alias, a key
//! attribute the item does not carry), and whether a run carries one class of outcome or both.
//!
//! Every assertion reads the objects through Amazon S3 — its listing and its reader — so what
//! is asserted is what that service really holds, and S3 is mounted beside DynamoDB exactly as
//! `core/router` assembles them. The transition the clock owes each run is observed by POLLING
//! for the condition under a generous deadline, never by sleeping a fixed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{create_bucket, emulator_with_s3, ok, ok_case, put_object, s3, POLL_INTERVAL};
use crate::table_items::create_active_table;

/// The bucket every row stages its source in and reports into.
const BUCKET: &str = "bulk-put-report-segments";

/// The table every row writes into: one string partition key.
const TABLE: &str = "BulkPutReportSegments";

/// The key prefix every run reports under.
const REPORT_PREFIX: &str = "report";

/// The segment each class of per-record outcome is reported under, below the operation's own
/// folder.
const ERROR_SEGMENT: &str = "output/errors/";
const CONDITION_CHECK_SEGMENT: &str = "output/condition-check-failures/";

/// The sentence a condition-check row states for the write it reports: this service's own
/// fixed text for a condition expression that evaluated false, whichever surface the write
/// came in on.
const CONDITION_FAILED: &str = "The conditional request failed";

/// The request-validation framing a per-record report row must NOT carry: the envelope a
/// synchronous `ValidationException` states its clauses in, and the opening that names the
/// REQUEST member a bad expression travelled in.
const VALIDATION_ENVELOPE: &str = "validation error detected: ";
const EXPRESSION_MEMBER_OPENING: &str = "Invalid ConditionExpression: ";

/// How long a poll for the clock-owed terminal status may take before the test calls it a
/// defect: generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// One staged record, in the form a conditional write states itself in: the item under the
/// `Item` member a table export writes it under, with the condition members beside it where
/// the row states a condition (`ConditionExpression` with `ExpressionAttributeNames` and
/// `ExpressionAttributeValues`, the members a single-item conditional write states its
/// condition through — `smithy_query(query="operation", operation="PutItem")`).
fn record(item: Value, condition: Option<&str>, names: Value, values: Value) -> String {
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
    staged.to_string()
}

/// One record stating a condition over no substitution tokens, the common form.
fn conditional(item: Value, condition: &str) -> String {
    record(item, Some(condition), Value::Null, Value::Null)
}

/// One record stating no condition at all, which is a write made unconditionally.
fn unconditional(item: Value) -> String {
    record(item, None, Value::Null, Value::Null)
}

/// One item of this suite's table: the partition key and one number attribute.
fn item(id: &str, number: i64) -> Value {
    json!({"pk": {"S": id}, "n": {"N": number.to_string()}})
}

/// One image of a condition-check row: the item under the `Item` member a staged record and a
/// table export both carry one under.
fn image(id: &str, number: i64) -> Value {
    json!({"Item": item(id, number)})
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
            "S3KeyPrefix": REPORT_PREFIX,
            "OutputType": ["ERROR", "CONDITION_CHECK_FAILURE"],
        },
    })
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

/// The rows one data file of the report holds, as a consumer reads them: the per-record output
/// is GZIP-compressed JSON Lines, so it is inflated first and read one JSON record per line.
async fn report_rows(router: &MultiServiceRouter, case: &str, key: &str) -> Vec<Value> {
    use std::io::Read;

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

/// One expected condition-check row: where the record was read from, the image it attempted,
/// and the image the key held — `None` for a key that held none, which is the "when present"
/// of the member's own sentence.
struct Skipped {
    item_index: i64,
    new_image: Value,
    old_image: Option<Value>,
}

/// One expected error row: where the record was read from, and the sentence(s) the row states
/// for it.
struct Errored {
    item_index: i64,
    messages: Vec<&'static str>,
}

/// One served row: what the table already holds, what the run stages against it, and which
/// report rows each segment then carries.
struct Row {
    case: &'static str,
    /// The key prefix the row's source object is staged under.
    prefix: &'static str,
    /// The items written into the table BEFORE the run, so a record's condition is read
    /// against state this row put there.
    seeded: Vec<Value>,
    /// The records the source carries, as it carries them.
    records: Vec<String>,
    /// The rows the condition-check segment carries, in the order the task read them.
    skipped: Vec<Skipped>,
    /// The rows the error segment carries, in the order the task read them.
    errored: Vec<Errored>,
}

impl Row {
    /// The ARN of the source object this row staged, which every report row of it names.
    fn source_arn(&self) -> String {
        format!("arn:aws:s3:::{BUCKET}/{}source.json", self.prefix)
    }
}

/// The rows of this suite's table, spanning the classes the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an insert-only record over an item the key already holds",
            prefix: "insert-only/",
            seeded: vec![item("insert-taken", 1)],
            records: vec![conditional(
                item("insert-taken", 9),
                "attribute_not_exists(pk)",
            )],
            skipped: vec![Skipped {
                item_index: 0,
                new_image: image("insert-taken", 9),
                old_image: Some(image("insert-taken", 1)),
            }],
            errored: Vec::new(),
        },
        Row {
            case: "a record requiring an item the key holds none of",
            prefix: "requires-item/",
            seeded: Vec::new(),
            records: vec![conditional(item("absent-key", 2), "attribute_exists(pk)")],
            skipped: vec![Skipped {
                item_index: 0,
                // "when present, the existing item": the key holds none, so the row carries
                // the attempted image alone.
                new_image: image("absent-key", 2),
                old_image: None,
            }],
            errored: Vec::new(),
        },
        Row {
            case: "two records skipped in one run, beside one that lands",
            prefix: "two-skipped/",
            seeded: vec![item("both-a", 1), item("both-b", 2)],
            records: vec![
                conditional(item("both-a", 7), "attribute_not_exists(pk)"),
                unconditional(item("both-fresh", 3)),
                conditional(item("both-b", 8), "attribute_not_exists(pk)"),
            ],
            skipped: vec![
                Skipped {
                    item_index: 0,
                    new_image: image("both-a", 7),
                    old_image: Some(image("both-a", 1)),
                },
                Skipped {
                    item_index: 2,
                    new_image: image("both-b", 8),
                    old_image: Some(image("both-b", 2)),
                },
            ],
            errored: Vec::new(),
        },
        Row {
            case: "a comparison stated through substitution tokens, unmet",
            prefix: "tokens/",
            seeded: vec![item("tokens-high", 9)],
            records: vec![record(
                item("tokens-high", 7),
                Some("#count < :limit"),
                json!({"#count": "n"}),
                json!({":limit": {"N": "5"}}),
            )],
            skipped: vec![Skipped {
                item_index: 0,
                new_image: image("tokens-high", 7),
                old_image: Some(image("tokens-high", 9)),
            }],
            errored: Vec::new(),
        },
        Row {
            case: "a record whose condition names a value placeholder it never defines",
            prefix: "undefined-value/",
            seeded: Vec::new(),
            records: vec![conditional(item("undefined-value", 1), "n = :was")],
            skipped: Vec::new(),
            errored: vec![Errored {
                item_index: 0,
                messages: vec![
                    "An expression attribute value used in expression is not defined; attribute \
                     value: :was",
                ],
            }],
        },
        Row {
            case: "an undefined value placeholder on the second record of the source",
            prefix: "undefined-second/",
            seeded: Vec::new(),
            records: vec![
                unconditional(item("second-fresh", 1)),
                record(
                    item("second-broken", 2),
                    Some("n < :limit"),
                    Value::Null,
                    json!({":other": {"N": "5"}}),
                ),
            ],
            skipped: Vec::new(),
            errored: vec![Errored {
                item_index: 1,
                messages: vec![
                    "An expression attribute value used in expression is not defined; attribute \
                     value: :limit",
                ],
            }],
        },
        Row {
            case: "a record whose condition names an attribute-name alias it never defines",
            prefix: "undefined-name/",
            seeded: Vec::new(),
            records: vec![conditional(
                item("undefined-name", 1),
                "attribute_not_exists(#missing)",
            )],
            skipped: Vec::new(),
            errored: vec![Errored {
                item_index: 0,
                messages: vec![
                    "An expression attribute name used in the document path is not defined; \
                     attribute name: #missing",
                ],
            }],
        },
        Row {
            case: "a skipped record beside one the table's key schema cannot key",
            prefix: "both-classes/",
            seeded: vec![item("mixed-taken", 1)],
            records: vec![
                conditional(item("mixed-taken", 9), "attribute_not_exists(pk)"),
                unconditional(json!({"note": {"S": "no partition key at all"}})),
            ],
            skipped: vec![Skipped {
                item_index: 0,
                new_image: image("mixed-taken", 9),
                old_image: Some(image("mixed-taken", 1)),
            }],
            errored: vec![Errored {
                item_index: 1,
                messages: vec!["One or more parameter values were invalid: Missing the key pk in \
                                the item"],
            }],
        },
    ]
}

#[tokio::test]
async fn each_per_record_outcome_is_reported_under_the_segment_of_its_own_class() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    let rows = rows();
    // Every row's state is seeded and its source staged first, and every run started, so the
    // spans the clock owes them run together rather than one after another. Each row's keys are
    // its own, so one run's records never speak about another's.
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
            row.records
                .iter()
                .map(|record| format!("{record}\n"))
                .collect::<String>()
                .into_bytes(),
        )
        .await;
    }
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let answered = ok_case(&router, row.case, "StartBulkPutItems", start_body(row.prefix)).await;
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
        // A table takes ONE bulk operation at a time, so a row's load is started once the row
        // before it has finished.
        settled(&router, row.case, &arn).await;
        started.push((row, arn));
    }

    for (row, arn) in &started {
        let case = row.case;
        settled(&router, case, arn).await;
        let operation_id = arn.rsplit('/').next().unwrap_or(arn);
        let prefix = format!(
            "{REPORT_PREFIX}/AWSDynamoDB/BulkOperation/{}:{operation_id}/",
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

        // THE DIVERGENCE: each class of outcome lies under the segment of its own class, and a
        // segment whose class the run has no record of carries no object at all.
        for (segment, expected) in [
            (CONDITION_CHECK_SEGMENT, row.skipped.len()),
            (ERROR_SEGMENT, row.errored.len()),
        ] {
            let under: Vec<&String> = keys
                .iter()
                .filter(|key| key.starts_with(&format!("{prefix}{segment}")))
                .collect();
            assert_eq!(
                under.len(),
                usize::from(expected > 0),
                "case {case:?}: expected {} data file(s) under {segment:?} for {expected} \
                 row(s) of that class, got {keys:?}",
                usize::from(expected > 0)
            );
            let Some(key) = under.first() else {
                continue;
            };
            let rows_read = report_rows(&router, case, key).await;
            assert_eq!(
                rows_read.len(),
                expected,
                "case {case:?}: expected {expected} row(s) under {segment:?}, got {rows_read:?}"
            );
        }

        // What a CONDITION-CHECK row says: where the record was read from, the fixed sentence
        // for the class, and both images.
        if let Some(key) = keys
            .iter()
            .find(|key| key.starts_with(&format!("{prefix}{CONDITION_CHECK_SEGMENT}")))
        {
            for (read, expected) in report_rows(&router, case, key).await.iter().zip(&row.skipped) {
                let mut want = json!({
                    "itemLocation": {
                        "inputSourceArn": row.source_arn(),
                        "itemIndex": expected.item_index,
                    },
                    "errorMessages": [CONDITION_FAILED],
                    "newImage": expected.new_image.clone(),
                });
                if let Some(old_image) = expected.old_image.as_ref() {
                    want["oldImage"] = old_image.clone();
                }
                assert_eq!(
                    read, &want,
                    "case {case:?}: expected the condition-check row {want}, got {read}"
                );
            }
        }

        // ...and what an ERROR row says: the bare service sentence, with no request-validation
        // framing around it.
        if let Some(key) = keys
            .iter()
            .find(|key| key.starts_with(&format!("{prefix}{ERROR_SEGMENT}")))
        {
            for (read, expected) in report_rows(&router, case, key).await.iter().zip(&row.errored) {
                assert_eq!(
                    read,
                    &json!({
                        "itemLocation": {
                            "inputSourceArn": row.source_arn(),
                            "itemIndex": expected.item_index,
                        },
                        "errorMessages": &expected.messages,
                    }),
                    "case {case:?}: expected the error row to carry the bare sentence at index \
                     {}, got {read}",
                    expected.item_index
                );
                for message in &expected.messages {
                    assert!(
                        !message.contains(VALIDATION_ENVELOPE)
                            && !message.contains(EXPRESSION_MEMBER_OPENING),
                        "case {case:?}: a per-record report row states no request-validation \
                         framing, got {message:?}"
                    );
                }
            }
        }
    }
}
