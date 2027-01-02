// SPDX-License-Identifier: CC0-1.0

//! WHY a bulk operation stopped, as its readers report it.
//!
//! RULE under test: a bulk operation reports a `FailureCode` and a `FailureMessage` for
//! exactly the two statuses the model declares them for — "DynamoDB returns this value only
//! when `BulkOperationStatus` is `FAILED` or `CANCELLED`"
//! (`BulkOperationDescription$FailureCode`, and `$FailureMessage` is documented the same
//! way) — and what the pair states is the reason RECORDED on the operation when it stopped:
//! the fault its task ran into for one that failed, and the request that asked for it for one
//! a caller cancelled, reported from then on by every reader and unchanged by a later call.
//!
//! The rows span what the rule generalises over: WHICH terminal status the operation reached
//! (a completion, a completion with errors, a failure, a cancellation) and therefore whether
//! the pair is reported at all.
//!
//! The status a cancel owes is observed by POLLING for the condition under a generous
//! deadline, never by sleeping a fixed time.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::ops::types::{
    InputS3Configuration, OutputS3Configuration,
};
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::{self, BulkOperation, ImportFailure};
use service_com_amazonaws_dynamodb_dynamodb_20120810::ComAmazonawsDynamodbDynamodb20120810State;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, emulator_and_engine, error_code, message, ok, POLL_INTERVAL, REGION,
};
use crate::table_items::create_active_table;

/// The table every seeded operation acts on.
const TABLE: &str = "BulkOperationFailureReason";

/// The table's own id as the seeded records carry it.
const TABLE_ID: &str = "00000000-0000-4000-8000-000000000002";

/// How long a poll for the clock-owed transition may take before the test calls it a defect:
/// generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The `FailureCode` a task that could not read its source recorded, as the import surface
/// next door words the same condition.
const SOURCE_FAILURE_CODE: &str = "S3NoSuchBucket";

/// Record one bulk operation in the store, reaching the same catalogue `StartBulkPutItems`
/// writes into: `ends_at` an instant ahead of now leaves it running, one behind now leaves it
/// in the status it settled into.
fn seed_operation(
    engine: &Arc<engine::InMemoryEngine>,
    ends_at: SystemTime,
    settles_into: &str,
    failure: Option<ImportFailure>,
) -> String {
    let began = SystemTime::now() - Duration::from_secs(1);
    let arn = state::new_bulk_operation_arn(REGION, began);
    let operation = BulkOperation {
        arn: arn.clone(),
        region: REGION.to_string(),
        table_name: TABLE.to_string(),
        table_id: TABLE_ID.to_string(),
        client_token: None,
        input_s3_configuration: InputS3Configuration {
            s3_bucket: "bulk-operation-failure-source".to_string(),
            input_format: "DYNAMODB_JSON".to_string(),
            ..InputS3Configuration::default()
        },
        output_s3_configuration: OutputS3Configuration {
            s3_bucket: Some("bulk-operation-failure-outcomes".to_string()),
            output_type: vec!["ERROR".to_string()],
            ..OutputS3Configuration::default()
        },
        max_write_request_units: None,
        performance_tier: None,
        processed_item_count: 5,
        written_item_count: 5,
        failed_item_count: 0,
        processed_input_bytes: 256,
        total_input_bytes: 256,
        bulk_put_bytes: 224,
        global_index_bytes: Default::default(),
        local_index_bytes: Default::default(),
        failure,
        started_at: began,
        ended_at: ends_at,
        cancelled_at: None,
        status: settles_into.to_string(),
    };
    engine
        .state::<ComAmazonawsDynamodbDynamodb20120810State>()
        .lock()
        .insert_bulk_operation(operation);
    arn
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

/// The description once the operation reports `expected`: polled for the CONDITION rather
/// than waited out, so a slow host only makes the loop go round again.
async fn settled(router: &MultiServiceRouter, case: &str, arn: &str, expected: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = described(router, arn).await;
        if read["BulkOperationStatus"] == json!(expected) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the operation to reach {expected}, last {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `(FailureCode, FailureMessage)` pair a description reports, as a pair of options.
fn reason(read: &Value) -> (Option<String>, Option<String>) {
    (
        read.get("FailureCode")
            .and_then(Value::as_str)
            .map(str::to_string),
        read.get("FailureMessage")
            .and_then(Value::as_str)
            .map(str::to_string),
    )
}

#[tokio::test]
async fn only_a_failed_or_cancelled_operation_reports_why_it_stopped() {
    let (router, engine) = emulator_and_engine();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    let over = SystemTime::now() - Duration::from_secs(30);

    // Each row: the terminal status a settled operation reached, the reason recorded on it,
    // and the code its readers must report — none at all for a status the member is not
    // returned for.
    let rows: [(&str, &str, Option<ImportFailure>, Option<&str>); 3] = [
        (
            "a completion",
            state::BULK_OPERATION_STATUS_COMPLETED,
            None,
            None,
        ),
        (
            "a completion with errors",
            state::BULK_OPERATION_STATUS_COMPLETED_WITH_ERRORS,
            None,
            None,
        ),
        (
            "a failure",
            state::BULK_OPERATION_STATUS_FAILED,
            Some(ImportFailure {
                code: SOURCE_FAILURE_CODE.to_string(),
                message: "The specified bucket does not exist".to_string(),
            }),
            Some(SOURCE_FAILURE_CODE),
        ),
    ];

    for (case, status, recorded, expected) in rows {
        let stated_message = recorded.as_ref().map(|failure| failure.message.clone());
        let arn = seed_operation(&engine, over, status, recorded);
        let read = described(&router, &arn).await;
        assert_eq!(
            read["BulkOperationStatus"],
            json!(status),
            "case {case:?}: the seeded operation reports the status it settled into, got {read}"
        );
        assert_eq!(
            reason(&read),
            (
                expected.map(str::to_string),
                expected.and(stated_message.clone()),
            ),
            "case {case:?}: expected the reason {expected:?} and nothing else, got {read}"
        );
    }
}

#[tokio::test]
async fn an_operation_a_caller_cancelled_settles_with_the_cancellation_as_its_reason() {
    let (router, engine) = emulator_and_engine();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    // One operation still doing its work, which is the one state a cancel acts on.
    let arn = seed_operation(
        &engine,
        SystemTime::now() + SETTLE_DEADLINE,
        state::BULK_OPERATION_STATUS_COMPLETED,
        None,
    );

    // While it runs it has not stopped, so it reports no reason for stopping.
    let running = described(&router, &arn).await;
    assert_eq!(
        reason(&running),
        (None, None),
        "case running: work that has not stopped reports no reason, got {running}"
    );

    let accepted = ok(
        &router,
        "CancelBulkOperation",
        json!({"BulkOperationArn": &arn}),
    )
    .await;
    assert_eq!(
        (
            accepted["BulkOperationArn"].clone(),
            accepted["BulkOperationStatus"].clone(),
        ),
        (
            json!(arn),
            json!(state::BULK_OPERATION_STATUS_CANCELLING),
        ),
        "case the accepted cancel: expected the same operation stopping, got {accepted}"
    );

    // THE DIVERGENCE: the operation settles CANCELLED with the cancellation as its recorded
    // reason, beside the members a settled description carries.
    let read = settled(
        &router,
        "the cancelled operation",
        &arn,
        state::BULK_OPERATION_STATUS_CANCELLED,
    )
    .await;
    assert_eq!(
        reason(&read).0,
        Some(state::BULK_OPERATION_FAILURE_REQUEST_CANCELLED.to_string()),
        "case the cancelled operation: expected the caller's own cancellation as the reason, \
         got {read}"
    );
    assert!(
        reason(&read).1.is_some_and(|stated| !stated.is_empty()),
        "case the cancelled operation: the reason is stated in words too, got {read}"
    );
    assert!(
        read["EndTime"].as_f64() >= read["StartTime"].as_f64(),
        "case the cancelled operation: it ends no earlier than it began, got {read}"
    );
    assert_eq!(
        (
            read["TableDetails"][0]["TableName"].clone(),
            read["FailedItemCount"].clone(),
        ),
        (json!(TABLE), json!(0)),
        "case the cancelled operation: it names the table it acted on and the records it \
         could not write, got {read}"
    );

    // A SECOND cancel of work that is over is refused, and the refusal leaves the status, the
    // reason and the end instant exactly as they were.
    let (status, refused) = call(
        &router,
        "CancelBulkOperation",
        json!({"BulkOperationArn": &arn}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case the second cancel: expected a refusal, got {status} with {refused}"
    );
    let expected = format!(
        "Invalid Request: Operation already in terminal state: {}",
        state::BULK_OPERATION_STATUS_CANCELLED
    );
    let stated = message(&refused);
    assert_eq!(
        stated, expected,
        "case the second cancel: expected the message {expected:?}, got {stated:?}"
    );
    let after = described(&router, &arn).await;
    assert_eq!(
        (
            after["BulkOperationStatus"].clone(),
            after["EndTime"].clone(),
            reason(&after),
        ),
        (
            read["BulkOperationStatus"].clone(),
            read["EndTime"].clone(),
            reason(&read),
        ),
        "case the second cancel: a refused cancel changes nothing, got {after} after {read}"
    );
}
