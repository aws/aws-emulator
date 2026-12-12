// SPDX-License-Identifier: CC0-1.0

//! That a PROVISIONED table's write quota is enforced on EVERY write surface, and that the size
//! of the draw never buys a write past it — driven end to end over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`).
//!
//! RULE: "provisioned throughput is the maximum amount of capacity that an application can
//! consume from a table" per second (DynamoDB Developer Guide, "Read/write capacity mode"), and
//! what went unused stands behind the next request up to the documented burst ("DynamoDB
//! currently retains up to 300 seconds (5 minutes) of unused read and write capacity"). So a run
//! of writes against a table provisioned for one write unit ENDS on a refusal, whatever each
//! write's own draw comes to, and from then on every write surface alike is refused
//! `ProvisionedThroughputExceededException` (HTTP 400, a modelled error of each of them:
//! `smithy_query(query="operation",operation="PutItem")`), carrying the fixed sentence of that
//! quota and one `ThrottlingReasons` entry whose `reason` is
//! `TableWriteProvisionedThroughputExceeded` and whose `resource` is that table's ARN
//! (`smithy_query(query="shape",shape="ThrottlingReason")`). A write the quota turns down leaves
//! state untouched, and reads are still served because they draw on read capacity.
//!
//! The rows span what the rule generalises over: the SURFACE the refused write arrives on (the
//! item API's put and its delete, a transaction, a PartiQL transaction, a PartiQL statement) and
//! the SIZE of the items the run is made of — one well inside what the burst window's worth
//! could cover, and one past what it could ever cover — because the quota is a property of the
//! TABLE and not of the surface or of the size that meets it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// The fixed sentence a request past the throughput its table is provisioned for is refused
/// with, as the Developer Guide states it for that quota.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your provisioning \
                                   level with the UpdateTable API.";

/// The `ThrottlingReason$reason` the write ceiling of a PROVISIONED table bounds with: "the
/// request rate is exceeding the provisioned throughput capacity ... configured for a table".
const TABLE_WRITE_PROVISIONED: &str = "TableWriteProvisionedThroughputExceeded";

/// The write units every table here is provisioned for, so a run of writes of more than a
/// kilobyte each meets the quota within a few requests.
const WRITE_UNITS: i64 = 1;

/// The ample READ capacity beside it: what the rows measure is the WRITE quota, so the reads
/// that check the stored item must not meet a ceiling of their own.
const READ_UNITS: i64 = 4000;

/// The bytes one write capacity unit covers: "one write request unit represents one write for an
/// item up to 1 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;

/// How many seconds of its rate a provisioned table's credit can ever hold ("DynamoDB currently
/// retains up to 300 seconds (5 minutes) of unused read and write capacity").
const BURST_SECONDS: usize = 300;

/// A payload well INSIDE what this rate's burst window could hold.
const INSIDE_THE_WINDOW: usize = 40 * WRITE_UNIT_BYTES;

/// A payload PAST what it could ever hold, so the draw is one no amount of waiting would cover.
const PAST_THE_WINDOW: usize = (BURST_SECONDS + 70) * WRITE_UNIT_BYTES;

/// How many writes a run makes before it gives up waiting for the quota's refusal: generous,
/// because what is under test is that the run ENDS on that refusal and not how many writes the
/// table's own credit and lending cover first.
const RUN_ATTEMPTS: usize = 20;

/// The ARN a throttling reason names the table it bound on by.
fn arn_of(table: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}"))
}

/// The write a row drives once the run has met the quota: the operation and the body.
type Write = fn(&str) -> (&'static str, Value);

/// A `PutItem` of one more item, under its own key.
fn put(table: &str) -> (&'static str, Value) {
    (
        "PutItem",
        json!({"TableName": table,
               "Item": {"pk": {"S": "next"}, "payload": {"S": "y".repeat(INSIDE_THE_WINDOW)}}}),
    )
}

/// A `DeleteItem` of the item the run stored first, which is charged on the item the key HOLDS.
fn delete(table: &str) -> (&'static str, Value) {
    (
        "DeleteItem",
        json!({"TableName": table, "Key": {"pk": {"S": "k0"}}}),
    )
}

/// A transactional write of one more item.
fn transaction(table: &str) -> (&'static str, Value) {
    (
        "TransactWriteItems",
        json!({"TransactItems": [{"Put": {
            "TableName": table,
            "Item": {"pk": {"S": "next"}, "payload": {"S": "y".repeat(INSIDE_THE_WINDOW)}},
        }}]}),
    )
}

/// A PartiQL transaction writing one more item.
fn statement_transaction(table: &str) -> (&'static str, Value) {
    (
        "ExecuteTransaction",
        json!({"TransactStatements": [{
            "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'payload': ?}}"),
            "Parameters": [{"S": "next"}, {"S": "y".repeat(INSIDE_THE_WINDOW)}],
        }]}),
    )
}

/// A PartiQL `INSERT` of one more item.
fn statement(table: &str) -> (&'static str, Value) {
    (
        "ExecuteStatement",
        json!({"Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'payload': ?}}"),
               "Parameters": [{"S": "next"}, {"S": "y".repeat(INSIDE_THE_WINDOW)}]}),
    )
}

/// Every surface the refused write arrives on.
const SURFACES: &[(&str, Write)] = &[
    ("the item API's put", put),
    ("the item API's delete", delete),
    ("a transaction", transaction),
    ("a PartiQL transaction", statement_transaction),
    ("a PartiQL statement", statement),
];

/// The size of the items a run is made of, on both sides of what the burst window could cover.
const RUNS: &[(&str, usize)] = &[
    ("items well inside the burst window's worth", INSIDE_THE_WINDOW),
    ("items past what that window could ever hold", PAST_THE_WINDOW),
];

/// Create a table provisioned for [`WRITE_UNITS`] write units and poll out the `CREATING` span
/// the clock owes it.
async fn one_unit_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": READ_UNITS,
                                      "WriteCapacityUnits": WRITE_UNITS},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The response a strongly consistent `GetItem` of `key` answers.
async fn read(router: &MultiServiceRouter, table: &str, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": table, "Key": {"pk": {"S": key}}, "ConsistentRead": true}),
    )
    .await
}

/// Write items of `payload` bytes until the quota refuses one, reporting how many were served
/// and the refusal that ended the run.
async fn run_until_refused(
    router: &MultiServiceRouter,
    table: &str,
    payload: usize,
) -> (usize, Option<(u16, String, String)>) {
    let mut served = 0_usize;
    for slot in 0..RUN_ATTEMPTS {
        let (status, body) = call(
            router,
            "PutItem",
            json!({"TableName": table,
                   "Item": {"pk": {"S": format!("k{slot}")},
                            "payload": {"S": "x".repeat(payload)}}}),
        )
        .await;
        if status == 200 {
            served += 1;
            continue;
        }
        return (
            served,
            Some((status, error_code(&body), message(&body))),
        );
    }
    (served, None)
}

#[tokio::test]
async fn a_run_of_writes_on_a_one_unit_table_ends_on_the_quotas_refusal() {
    for (at, (run_case, payload)) in RUNS.iter().enumerate() {
        let router = emulator();
        let table = format!("WriteQuotaRun{at}");
        one_unit_table(&router, &table).await;

        let (served, refusal) = run_until_refused(&router, &table, *payload).await;
        assert!(
            served >= 1,
            "case {run_case:?}: a table provisioned for {WRITE_UNITS} write unit still serves \
             the writes its credit stands behind, got {served} served"
        );
        assert_eq!(
            refusal,
            Some((
                400,
                "ProvisionedThroughputExceededException".to_string(),
                THROUGHPUT_EXCEEDED.to_string()
            )),
            "case {run_case:?}: the run must end on the quota's refusal within {RUN_ATTEMPTS} \
             writes, got {served} served and {refusal:?}"
        );
        // Every write the run DID get through is stored, and the keys past the refusal hold
        // nothing — a refused write did no work.
        let stored = read(&router, &table, "k0").await;
        assert!(
            stored.get("Item").is_some(),
            "case {run_case:?}: the first served write is stored, got {stored}"
        );
        let past = read(&router, &table, &format!("k{served}")).await;
        assert_eq!(
            past.get("Item"),
            None,
            "case {run_case:?}: the refused write stored nothing, got {past}"
        );
    }
}

#[tokio::test]
async fn every_write_surface_is_refused_once_the_quota_is_met() {
    for (at, (run_case, payload)) in RUNS.iter().enumerate() {
        for (surface_at, (case, write)) in SURFACES.iter().enumerate() {
            let router = emulator();
            let table = format!("WriteQuota{at}x{surface_at}");
            one_unit_table(&router, &table).await;

            let (served, refusal) = run_until_refused(&router, &table, *payload).await;
            assert!(
                refusal.is_some(),
                "case {run_case:?} / {case:?}: the run must meet the quota before the surface \
                 under test is driven, got {served} served"
            );
            let stored = read(&router, &table, "k0").await;
            let before = stored["Item"].clone();

            // The surface's own write, on a table whose quota the run has met: refused with the
            // quota's sentence and the ceiling that bound named beside this table's ARN.
            let (operation, request) = write(&table);
            let (status, refused) = call(&router, operation, request).await;
            assert_eq!(
                (status, error_code(&refused), message(&refused)),
                (
                    400,
                    "ProvisionedThroughputExceededException".to_string(),
                    THROUGHPUT_EXCEEDED.to_string()
                ),
                "case {run_case:?} / {case:?}: the write is throttled with the provisioning \
                 sentence, got {status} with {refused}"
            );
            assert_eq!(
                refused["ThrottlingReasons"],
                json!([{"reason": TABLE_WRITE_PROVISIONED, "resource": arn_of(&table)}]),
                "case {run_case:?} / {case:?}: the refusal names the table's provisioned write \
                 ceiling and the table it bound on, got {refused}"
            );

            // The refused write did nothing: the item the run stored is still there, whole —
            // which the read capacity beside the one write unit serves — and the key the
            // refused write would have written holds nothing.
            let after = read(&router, &table, "k0").await;
            assert_eq!(
                after["Item"], before,
                "case {run_case:?} / {case:?}: the refused write must leave the stored item \
                 untouched, got {after}"
            );
            let next = read(&router, &table, "next").await;
            assert_eq!(
                next.get("Item"),
                None,
                "case {run_case:?} / {case:?}: the refused write must store nothing, got {next}"
            );
        }
    }
}
