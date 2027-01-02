// SPDX-License-Identifier: CC0-1.0

//! How a mapping on an Amazon Kinesis data stream SETTLES a batch its function will not
//! process, end to end over the wire with Kinesis, Amazon DynamoDB, Amazon SQS and IAM mounted
//! beside Lambda on ONE engine — so the records are put where a client puts them, the shard is
//! read as the function's own execution role, and every invocation this suite counts was
//! recorded by the HANDLER itself through the AWS SDK its runtime supplies.
//!
//! The RULE asserted over the tables below: a batch a mapping cannot get processed is ATTEMPTED
//! until the mapping's `MaximumRetryAttempts` is spent on it and then DISCARDED, and the one
//! record of the discarded batch is written where its `DestinationConfig$OnFailure` points —
//! whichever way the function said it could not process the batch (an error it raised, or a
//! partial batch report that leaves no record of the batch processed) and whichever records the
//! batch still holds when the attempts run out. Two members decide which records that is:
//!
//! * "BisectBatchOnFunctionError – If the function returns an error, split the batch in two
//!   before retrying": a mapping that asks for it hands over half of the batch its function
//!   errored on next and halves again while the half is errored on too, so the record the
//!   function cannot process is attempted ALONE and the record of the discarded batch names
//!   that record and no other; a mapping that does not ask for it gives up on the whole batch.
//! * `FunctionResponseTypes` asking for `ReportBatchItemFailures` makes the mapping read its
//!   function's report of which records of the batch failed: a report naming a record of the
//!   batch leaves the records from that one on to be read again, and a report that names no
//!   record of the batch — an `itemIdentifier` that is the empty string — cannot be read as a
//!   report at all, so it leaves the WHOLE batch to be read again. Either way the records left
//!   behind are attempted until the mapping's retries are spent and are then discarded to the
//!   destination.
//!
//! Every invocation is observable because the handler appends one entry per invocation to an
//! item of an audit table before it decides anything: the entry carries the records it was
//! handed and whether it processed them, so the list is the whole delivery history in order —
//! a mapping that delivers nothing leaves it empty.
//!
//! Nothing here waits a span of its own: every wait looks again until what it waits for is
//! there or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_lambda_awsgirapiservice::state::event_source_poller::failure_destination::{
    CONDITION_RETRY_ATTEMPTS_EXHAUSTED, KINESIS_BATCH_INFO, RECORD_SCHEMA_VERSION,
};

use crate::dynamodb_stream_event_source_delivery::{dynamodb, given_table, KEY};
use crate::event_source_mapping_failure_destination::{given_queue, sqs};
use crate::event_source_mapping_role_access::{allow, given_role, logs_only, KINESIS_READS};
use crate::kinesis_event_source_delivery::{
    get_mapping, given_stream, kinesis, lambda, LOOK_AGAIN, MAPPINGS_URI,
};
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The runtime every function below is created with, and the module and attribute its package
/// exposes its handler as.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation of this handler is given, as the function's own `Timeout`: well past
/// what an interpreted run needs, because what is under test is the delivery and not how fast
/// an interpreter gets through a handler.
const FUNCTION_TIMEOUT: u64 = 30;

/// The `StartingPosition` that reads the records already sitting in the stream: "Required for
/// Amazon Kinesis and Amazon DynamoDB Stream event sources"
/// (`CreateEventSourceMappingInput$StartingPosition`).
pub(crate) const TRIM_HORIZON: &str = "TRIM_HORIZON";

/// The `StartingPosition` that reads only the records written after the mapping was created —
/// "just after the most recent record in the shard" — which a row states to have its records
/// delivered from the other end of the same member.
const LATEST: &str = "LATEST";

/// The `BatchSize` every mapping below reads with, well above any row's record count, so the
/// records sitting in the shard are read as ONE batch until a split narrows it.
const BATCH_SIZE: i64 = 10;

/// The `MaximumBatchingWindowInSeconds` every mapping below states: the stream default, which
/// asks for no wait before a batch is handed over.
pub(crate) const BATCHING_WINDOW: i64 = 0;

/// The `MaximumRetryAttempts` every mapping below states: none, so one attempt is all a batch
/// gets and the records that survive the narrowing are discarded as soon as they have had it
/// ("Discard records after the specified number of retries", `MaximumRetryAttempts`).
const RETRIES: i64 = 0;

/// The one value `FunctionResponseType` has
/// (`smithy_query(query="shape", shape="FunctionResponseType")`), which is what makes a mapping
/// read its function's report of which records of a batch failed.
const REPORT_BATCH_ITEM_FAILURES: &str = "ReportBatchItemFailures";

/// The key the audit item is held under, and the attribute the handler appends its entries to.
/// Neither is read by this emulator: both are the handler's own, passed to it through its
/// environment.
const AUDIT_KEY: &str = "log";
/// See [`AUDIT_KEY`].
const ENTRIES_ATTRIBUTE: &str = "entries";

/// The marker a record carries to be one the handler will not process. Nothing in the emulator
/// reads it: it is read by the handler, out of the record's own data.
pub(crate) const POISON: &str = "poison";

/// What the handler does with a batch holding [`POISON`], passed to it through its environment:
/// raise, report the empty identifier, or report the sequence number of the record itself.
const REFUSAL_MODE: &str = "REFUSAL_MODE";
/// See [`REFUSAL_MODE`]: the handler raises, which is a function error.
pub(crate) const MODE_RAISE: &str = "raise";
/// See [`REFUSAL_MODE`]: the handler answers one `batchItemFailures` entry whose
/// `itemIdentifier` is the empty string.
const MODE_BLANK: &str = "blank";
/// See [`REFUSAL_MODE`]: the handler answers one `batchItemFailures` entry per record it will
/// not process, each naming that record's own sequence number.
const MODE_NAMED: &str = "named";

/// How long a row waits for work the clock owes — a stream and a table settling, a mapping
/// settling, every attempt at a batch being spent, the batch being discarded and its record
/// reaching the destination.
///
/// A ceiling on PATIENCE, never a span anything counts on: every wait looks again until what it
/// waits for is there or this deadline passes.
pub(crate) const BUDGET: Duration = Duration::from_secs(90);

/// Lambda, Kinesis, DynamoDB, Amazon SQS and IAM over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them: the records are put where a client puts them, the role
/// Lambda reads the stream and writes the destination as is the one IAM holds, and the handler's
/// own SDK call is dispatched back into this same router — so the audit item this suite reads is
/// the item the handler wrote.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One DynamoDB call that must be served. The credential this harness signs with is the
/// account's own, so these are the audit table OWNER's reads and writes rather than the
/// function's.
async fn dynamodb_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = dynamodb(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DynamoDB {operation} answered {status} {answered}"
    );
    answered
}

/// The audit table the handler appends its entries to, seeded with the one item it updates and
/// an empty list in it; answers the ARN DynamoDB persisted for the table.
pub(crate) async fn given_audit_table(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    given_table(router, case, name, None).await;
    let described = dynamodb_ok(router, case, "DescribeTable", &json!({ "TableName": name })).await;
    let arn = described["Table"]["TableArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no TableArn in {described}"))
        .to_string();
    dynamodb_ok(
        router,
        case,
        "PutItem",
        &json!({
            "TableName": name,
            "Item": { KEY: { "S": AUDIT_KEY }, ENTRIES_ATTRIBUTE: { "L": [] } },
        }),
    )
    .await;
    arn
}

/// The handler every row runs: for each invocation it reads the data of every record of the
/// batch it was handed, appends ONE entry naming those records and whether it processed them to
/// the audit item through the SDK the runtime supplies, and only then says it will not process a
/// batch holding the marker — the way its own [`REFUSAL_MODE`] says — so an invocation is
/// recorded whatever it then answers.
fn handler_source() -> String {
    format!(
        r#"
import base64
import json
import os

import boto3

TABLE = os.environ["AUDIT_TABLE"]
LOG_KEY = os.environ["AUDIT_KEY"]
MARKER = os.environ["POISON_MARKER"]
MODE = os.environ["{REFUSAL_MODE}"]
CLIENT = boto3.client("dynamodb")


def lambda_handler(event, context):
    handed = []
    failed = []
    for record in event["Records"]:
        if record["eventSource"] != "aws:kinesis":
            raise ValueError("eventSource is " + repr(record["eventSource"]))
        text = base64.b64decode(record["kinesis"]["data"]).decode()
        handed.append({{"S": text}})
        if MARKER in text:
            failed.append(record["kinesis"]["sequenceNumber"])
    entry = {{"M": {{"batch": {{"L": handed}}, "ok": {{"BOOL": not failed}}}}}}
    CLIENT.update_item(
        TableName=TABLE,
        Key={{"{KEY}": {{"S": LOG_KEY}}}},
        UpdateExpression="SET {ENTRIES_ATTRIBUTE} = list_append({ENTRIES_ATTRIBUTE}, :entry)",
        ExpressionAttributeValues={{":entry": {{"L": [entry]}}}},
    )
    if not failed:
        return {{"processed": len(handed)}}
    if MODE == "{MODE_RAISE}":
        raise RuntimeError("the handler cannot process " + json.dumps(handed))
    if MODE == "{MODE_BLANK}":
        return {{"batchItemFailures": [{{"itemIdentifier": ""}}]}}
    return {{"batchItemFailures": [{{"itemIdentifier": held}} for held in failed]}}
"#
    )
}

/// A function whose package RUNS [`handler_source`], running as `role_arn` and told through its
/// environment which item to append its entries to and how to say it will not process a batch,
/// waited out to `Active`.
pub(crate) async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    table: &str,
    mode: &str,
) {
    let (status, created) = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Environment": {
                "Variables": {
                    "AUDIT_TABLE": table,
                    "AUDIT_KEY": AUDIT_KEY,
                    "POISON_MARKER": POISON,
                    REFUSAL_MODE: mode,
                },
            },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&handler_source())),
            },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFunction answered {status} {created}"
    );
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, read) = lambda(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetFunctionConfiguration answered {status} {read}"
        );
        if read["State"] == json!("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function never became Active: {read}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Put one record per entry of `data` on the stream `stream` names, as ONE `PutRecords` call,
/// and answer the sequence number the stream reported for each of them, in the order they were
/// written — which is what the record of a discarded batch has to bound that batch by.
pub(crate) async fn put_records(
    router: &MultiServiceRouter,
    case: &str,
    stream: &str,
    data: &[&str],
) -> Vec<String> {
    let records: Vec<Value> = data
        .iter()
        .map(|text| {
            json!({
                "Data": base64::engine::general_purpose::STANDARD.encode(text.as_bytes()),
                "PartitionKey": *text,
            })
        })
        .collect();
    let (status, written) = kinesis(
        router,
        "PutRecords",
        &json!({ "StreamName": stream, "Records": records }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRecords answered {status} {written}"
    );
    assert_eq!(
        written["FailedRecordCount"],
        json!(0),
        "case {case:?}: every record must be placed, got {written}"
    );
    let placed = written["Records"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        placed.len(),
        data.len(),
        "case {case:?}: expected one answer per record, got {written}"
    );
    placed
        .iter()
        .map(|record| {
            record["SequenceNumber"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no SequenceNumber in {record}"))
                .to_string()
        })
        .collect()
}

/// What one mapping below is created with beside the stream, the function and the destination:
/// whether it asks for a batch its function errored on to be split, whether it reads its
/// function's report of which records of the batch failed, and where in the shard it starts.
struct Settings {
    /// The `BisectBatchOnFunctionError` the mapping states.
    bisects: bool,
    /// Whether the mapping's `FunctionResponseTypes` asks for the report to be read.
    reports_item_failures: bool,
    /// The `StartingPosition` the mapping reads its shards from: the oldest record the shard
    /// retains, or the records written after the mapping was created — in which case the row
    /// puts its records once the mapping reports `Enabled`.
    position: &'static str,
}

impl Settings {
    /// Whether the row's records go in only once the mapping is reading, which is what a
    /// mapping reading from [`LATEST`] has to be given to read anything at all.
    fn puts_once_reading(&self) -> bool {
        self.position == LATEST
    }
}

/// The mapping of `function` onto `stream_arn`, with the queue `destination` names as where a
/// discarded batch is recorded; answers its UUID and the `FunctionArn` it reports.
async fn given_mapping(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    stream_arn: &str,
    destination: &str,
    settings: &Settings,
) -> (String, String) {
    let response_types: Vec<&str> = if settings.reports_item_failures {
        vec![REPORT_BATCH_ITEM_FAILURES]
    } else {
        Vec::new()
    };
    let (status, created) = lambda(
        router,
        "POST",
        MAPPINGS_URI,
        &json!({
            "FunctionName": function,
            "EventSourceArn": stream_arn,
            "StartingPosition": settings.position,
            "BatchSize": BATCH_SIZE,
            "MaximumBatchingWindowInSeconds": BATCHING_WINDOW,
            "BisectBatchOnFunctionError": settings.bisects,
            "MaximumRetryAttempts": RETRIES,
            "FunctionResponseTypes": response_types,
            "DestinationConfig": { "OnFailure": { "Destination": destination } },
            "Enabled": true,
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: CreateEventSourceMapping answered {status} {created}"
    );
    let uuid = created["UUID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no UUID in {created}"))
        .to_string();
    let function_arn = created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FunctionArn in {created}"))
        .to_string();
    // The settings the mapping was created with are the settings it reports: a mapping that read
    // them back differently would be settling its batches by something other than what the row
    // asked for.
    let read = get_mapping(router, case, &uuid).await;
    for (member, expected) in [
        ("StartingPosition", json!(settings.position)),
        ("BisectBatchOnFunctionError", json!(settings.bisects)),
        ("MaximumRetryAttempts", json!(RETRIES)),
        ("BatchSize", json!(BATCH_SIZE)),
        ("FunctionResponseTypes", json!(response_types)),
    ] {
        assert_eq!(
            read[member], expected,
            "case {case:?}: expected {member} {expected}, got {read}"
        );
    }
    assert_eq!(
        read["DestinationConfig"]["OnFailure"]["Destination"],
        json!(destination),
        "case {case:?}: expected the mapping to report its failure destination, got {read}"
    );
    (uuid, function_arn)
}

/// The entries the handler has appended to the audit item so far, in order: the records one
/// invocation was handed, and whether that invocation processed them.
pub(crate) async fn recorded_invocations(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
) -> Vec<(Vec<String>, bool)> {
    let read = dynamodb_ok(
        router,
        case,
        "GetItem",
        &json!({
            "TableName": table,
            "Key": { KEY: { "S": AUDIT_KEY } },
            "ConsistentRead": true,
        }),
    )
    .await;
    read["Item"][ENTRIES_ATTRIBUTE]["L"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let handed: Vec<String> = entry["M"]["batch"]["L"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|value| value["S"].as_str().map(str::to_string))
                .collect();
            let processed = entry["M"]["ok"]["BOOL"].as_bool().unwrap_or(false);
            (handed, processed)
        })
        .collect()
}

/// Every message visible on the queue `url` addresses right now, removed from it so a later look
/// sees only what arrived after this one.
async fn drained(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let (status, received) = sqs(
        router,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {received}"
    );
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    for message in &messages {
        let handle = message["ReceiptHandle"].as_str().unwrap_or_default();
        let (status, deleted) = sqs(
            router,
            "DeleteMessage",
            &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteMessage answered {status} {deleted}"
        );
    }
    messages
}

/// Wait until the record of a discarded batch has arrived on the queue `url` addresses,
/// answering everything that was on it; `table` is read only to say what the handler had been
/// handed when the wait ran out.
async fn awaited_discard(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    table: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let messages = drained(router, case, url).await;
        if !messages.is_empty() {
            return messages;
        }
        let recorded = recorded_invocations(router, case, table).await;
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the record of the discarded batch on the destination, got \
             nothing after the invocations {recorded:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until the mapping reports the state its `Enabled` setting asked for, which is the state
/// it polls its stream in: the move is owed by the CLOCK, so this looks again rather than
/// waiting out a span of its own.
async fn await_enabled(router: &MultiServiceRouter, case: &str, uuid: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = get_mapping(router, case, uuid).await;
        if read["State"] == json!("Enabled") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the mapping never reported Enabled: {read}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until the handler has recorded at least `wanted` invocations, answering everything it
/// has recorded.
async fn awaited_invocations(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    wanted: usize,
    waiting_for: &str,
) -> Vec<(Vec<String>, bool)> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let recorded = recorded_invocations(router, case, table).await;
        if recorded.len() >= wanted {
            return recorded;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {waiting_for} ({wanted} recorded invocations), got \
             {recorded:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The record of the ONE discarded batch on `url`, with everything it reports about that batch
/// read back: its condition, the function it names, and the window and count of the records it
/// covered.
async fn discarded_batch(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    table: &str,
    function_arn: &str,
    stream_arn: &str,
) -> (Value, String) {
    let messages = awaited_discard(router, case, url, table).await;
    assert_eq!(
        messages.len(),
        1,
        "case {case:?}: exactly one record must be written per discarded batch, got {messages:?}"
    );
    let body = messages[0]["Body"].as_str().unwrap_or_default().to_string();
    let record: Value = serde_json::from_str(&body)
        .unwrap_or_else(|_| panic!("case {case:?}: the record must be a document: {body}"));
    assert_eq!(
        record["version"],
        json!(RECORD_SCHEMA_VERSION),
        "case {case:?}: the record must carry its schema version, got {record}"
    );
    assert_eq!(
        record["requestContext"]["functionArn"],
        json!(function_arn),
        "case {case:?}: the record must name the function the batch was handed to, got {record}"
    );
    assert_eq!(
        record["requestContext"]["condition"],
        json!(CONDITION_RETRY_ATTEMPTS_EXHAUSTED),
        "case {case:?}: the record must say the retries are what ran out, got {record}"
    );
    assert_eq!(
        record[KINESIS_BATCH_INFO]["streamArn"],
        json!(stream_arn),
        "case {case:?}: the batch must name the stream it was read from, got {record}"
    );
    (record, body)
}

/// Assert that the record of the discarded batch covers exactly the records `expected` names, by
/// the sequence numbers `placed` holds for the row's records in shard order.
fn assert_covers(case: &str, record: &Value, placed: &[String], expected: &[usize]) {
    let info = &record[KINESIS_BATCH_INFO];
    assert_eq!(
        info["batchSize"],
        json!(expected.len()),
        "case {case:?}: the discarded batch must report how many records it held, got {record}"
    );
    let first = expected
        .first()
        .and_then(|index| placed.get(*index))
        .cloned()
        .unwrap_or_default();
    let last = expected
        .last()
        .and_then(|index| placed.get(*index))
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        info["startSequenceNumber"],
        json!(first),
        "case {case:?}: the window must start at the sequence number of the discarded batch's \
         first record, got {record}"
    );
    assert_eq!(
        info["endSequenceNumber"],
        json!(last),
        "case {case:?}: the window must end at the sequence number of the discarded batch's last \
         record, got {record}"
    );
}

/// One row of either table: a name no other row uses, the records put on the stream and which of
/// them the discarded batch must cover.
struct Row {
    case: &'static str,
    /// A name no other row uses, short enough for `FunctionName` and `RoleName`.
    name: &'static str,
    /// The data of each record put on the stream BEFORE the mapping is created, in order: one of
    /// them carries [`POISON`], which is what the handler will not process.
    batch: &'static [&'static str],
    /// The records the discarded batch must cover, as indices into [`Row::batch`].
    discarded: &'static [usize],
    /// How the mapping is created ([`Settings`]).
    settings: Settings,
    /// How the handler says it will not process a batch ([`REFUSAL_MODE`]).
    mode: &'static str,
    /// The batch the handler must have been handed at some point — the narrowing the row's
    /// settings ask for, read out of the delivery history.
    handed_alone: Option<&'static str>,
}

/// Drive one row: stand the pipeline up, put the records, and answer the record of the batch the
/// mapping gave up on beside the sequence numbers the stream gave the row's records and the
/// delivery history the handler recorded.
async fn settled(row: &Row) -> (Value, String, Vec<String>, Vec<(Vec<String>, bool)>) {
    let case = row.case;
    let router = emulator();
    let stream = format!("settle-stream-{}", row.name);
    let table = format!("settle-audit-{}", row.name);
    let function = format!("settle-fn-{}", row.name);

    let stream_arn = given_stream(&router, case, &stream, 1).await;
    let table_arn = given_audit_table(&router, case, &table).await;
    let (queue_url, queue_arn) =
        given_queue(&router, case, &format!("settle-sink-{}", row.name)).await;
    // Lambda reads the stream and writes the failure destination acting as the function's
    // execution role, and the handler appends its entries as itself: the role carries each of
    // those grants and nothing wider, as a client that wires this pipeline gives it.
    let role = given_role(
        &router,
        case,
        &format!("settle-role-{}", row.name),
        Some(json!([
            logs_only(),
            allow("kinesis", &KINESIS_READS, &stream_arn),
            allow("dynamodb", &["UpdateItem"], &table_arn),
            allow("sqs", &["SendMessage"], &queue_arn),
        ])),
    )
    .await;
    given_function(&router, case, &function, &role, &table, row.mode).await;

    // A mapping reading the records the shard already holds is given them BEFORE it exists, so
    // its first read takes exactly these records as one batch; a mapping reading from the other
    // end of `StartingPosition` is given them once it reports the state it reads in, so they are
    // records written after it was created.
    let placed = if row.settings.puts_once_reading() {
        None
    } else {
        Some(put_records(&router, case, &stream, row.batch).await)
    };
    let (uuid, function_arn) = given_mapping(
        &router,
        case,
        &function,
        &stream_arn,
        &queue_arn,
        &row.settings,
    )
    .await;
    let placed = match placed {
        Some(placed) => placed,
        None => {
            await_enabled(&router, case, &uuid).await;
            put_records(&router, case, &stream, row.batch).await
        }
    };

    let (record, body) = discarded_batch(
        &router,
        case,
        &queue_url,
        &table,
        &function_arn,
        &stream_arn,
    )
    .await;
    let history = recorded_invocations(&router, case, &table).await;
    (record, body, placed, history)
}

/// RULE: a mapping whose `BisectBatchOnFunctionError` asks for it splits the batch its function
/// errored on, narrowing it until the record the function cannot process is attempted ALONE —
/// so the one record written to its `DestinationConfig$OnFailure` names that record and no
/// other, while a mapping that does not ask for the split gives up on the whole batch at once.
#[tokio::test]
async fn a_bisecting_mapping_narrows_the_discard_to_the_record_its_function_errors_on() {
    // The rows differ along what the rule generalises over: whether the mapping asks for the
    // split, where in the batch the record the handler errors on sits — so the narrowing has to
    // walk a different way down for each — and which end of `StartingPosition` the mapping reads
    // its shard from, since the records the split narrows are the records the mapping read
    // whichever way it came by them.
    let rows = [
        Row {
            case: "the split narrows a batch to its middle record",
            name: "mid",
            batch: &["mid-ok-1", "mid-poison", "mid-ok-2"],
            discarded: &[1],
            settings: Settings {
                bisects: true,
                reports_item_failures: false,
                position: TRIM_HORIZON,
            },
            mode: MODE_RAISE,
            handed_alone: Some("mid-poison"),
        },
        Row {
            case: "the split narrows a batch to its last record",
            name: "tail",
            batch: &["tail-ok", "tail-poison"],
            discarded: &[1],
            settings: Settings {
                bisects: true,
                reports_item_failures: false,
                position: LATEST,
            },
            mode: MODE_RAISE,
            handed_alone: Some("tail-poison"),
        },
        Row {
            case: "a mapping that asks for no split gives the whole batch up",
            name: "whole",
            batch: &["whole-ok-1", "whole-poison", "whole-ok-2"],
            discarded: &[0, 1, 2],
            settings: Settings {
                bisects: false,
                reports_item_failures: false,
                position: TRIM_HORIZON,
            },
            mode: MODE_RAISE,
            handed_alone: None,
        },
    ];
    for row in &rows {
        let case = row.case;
        let (record, body, placed, history) = settled(row).await;
        assert_covers(case, &record, &placed, row.discarded);
        for data in row.batch {
            assert!(
                !body.contains(data),
                "case {case:?}: the record must describe the batch and carry no record payload, \
                 but it holds {data:?}: {body}"
            );
        }
        let alone: Vec<&(Vec<String>, bool)> = history
            .iter()
            .filter(|(handed, _)| handed.len() == 1)
            .collect();
        match row.handed_alone {
            Some(expected) => assert!(
                alone
                    .iter()
                    .any(|(handed, _)| handed.first().map(String::as_str) == Some(expected)),
                "case {case:?}: the split must hand {expected:?} over on its own, got {history:?}"
            ),
            None => assert!(
                !alone
                    .iter()
                    .any(|(handed, _)| handed.first().is_some_and(|data| data.contains(POISON))),
                "case {case:?}: a mapping asking for no split must never hand the refused record \
                 over alone, got {history:?}"
            ),
        }
    }
}

/// RULE: a mapping whose `FunctionResponseTypes` asks for `ReportBatchItemFailures` reads its
/// function's report of which records of the batch failed — the records a readable report names
/// are the ones left to be read again, and a report that names no record of the batch leaves the
/// whole batch to be read again — and either way the records it is left with are attempted until
/// the mapping's retries are spent and then recorded at its failure destination.
#[tokio::test]
async fn a_partial_batch_report_settles_the_records_it_names_at_the_failure_destination() {
    // The rows differ along what the report says: an `itemIdentifier` naming the record the
    // handler will not process, and the empty identifier, which is no record of the batch at all;
    // and along the end of `StartingPosition` each mapping reads its shard from.
    let rows = [
        Row {
            case: "a report naming a record of the batch",
            name: "named",
            batch: &["named-ok", "named-poison"],
            discarded: &[1],
            settings: Settings {
                bisects: false,
                reports_item_failures: true,
                position: LATEST,
            },
            mode: MODE_NAMED,
            handed_alone: Some("named-poison"),
        },
        Row {
            case: "a report whose identifier names no record of the batch",
            name: "blank",
            batch: &["blank-ok", "blank-poison"],
            discarded: &[0, 1],
            settings: Settings {
                bisects: false,
                reports_item_failures: true,
                position: TRIM_HORIZON,
            },
            mode: MODE_BLANK,
            handed_alone: None,
        },
    ];
    for row in &rows {
        let case = row.case;
        let (record, _, placed, history) = settled(row).await;
        assert_covers(case, &record, &placed, row.discarded);
        if let Some(expected) = row.handed_alone {
            assert!(
                history
                    .iter()
                    .any(|(handed, _)| handed.as_slice() == [expected.to_string()]),
                "case {case:?}: the records the report named must be read again on their own, got \
                 {history:?}"
            );
        }
        // Every invocation of these rows was handed the marker, so none of them processed its
        // batch whole: a row whose handler had reported everything processed would prove nothing
        // about the report being read.
        assert!(
            history.iter().all(|(_, processed)| !processed),
            "case {case:?}: every invocation must have refused its batch, got {history:?}"
        );
    }
}

/// The delivery history is the handler's own account of what it was handed, so a row that
/// recorded nothing at all means the mapping never invoked the function: that is asserted here
/// once, over the one pipeline both tables share, so a failure says which half of the rule
/// broke.
#[tokio::test]
async fn a_failing_batch_reaches_the_function_before_it_is_settled() {
    let row = Row {
        case: "a bisecting mapping invokes its function",
        name: "reach",
        batch: &["reach-ok", "reach-poison"],
        discarded: &[1],
        settings: Settings {
            bisects: true,
            reports_item_failures: true,
            position: TRIM_HORIZON,
        },
        mode: MODE_RAISE,
        handed_alone: Some("reach-poison"),
    };
    let case = row.case;
    let router = emulator();
    let stream = format!("settle-stream-{}", row.name);
    let table = format!("settle-audit-{}", row.name);
    let function = format!("settle-fn-{}", row.name);
    let stream_arn = given_stream(&router, case, &stream, 1).await;
    let table_arn = given_audit_table(&router, case, &table).await;
    let (_, queue_arn) = given_queue(&router, case, &format!("settle-sink-{}", row.name)).await;
    let role = given_role(
        &router,
        case,
        &format!("settle-role-{}", row.name),
        Some(json!([
            logs_only(),
            allow("kinesis", &KINESIS_READS, &stream_arn),
            allow("dynamodb", &["UpdateItem"], &table_arn),
            allow("sqs", &["SendMessage"], &queue_arn),
        ])),
    )
    .await;
    given_function(&router, case, &function, &role, &table, row.mode).await;
    put_records(&router, case, &stream, row.batch).await;
    given_mapping(
        &router,
        case,
        &function,
        &stream_arn,
        &queue_arn,
        &row.settings,
    )
    .await;
    let history = awaited_invocations(
        &router,
        case,
        &table,
        1,
        "the mapping to invoke its function with the batch it read",
    )
    .await;
    assert_eq!(
        history.first().map(|(handed, _)| handed.clone()),
        Some(
            row.batch
                .iter()
                .map(|data| (*data).to_string())
                .collect::<Vec<String>>()
        ),
        "case {case:?}: the first invocation must be handed the records sitting in the shard, got \
         {history:?}"
    );
}
