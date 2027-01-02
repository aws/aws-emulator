// SPDX-License-Identifier: CC0-1.0

//! What a mapping whose `BisectBatchOnFunctionError` asks for a split does with the batch its
//! function errored on, end to end over the wire with Kinesis, Amazon DynamoDB and IAM mounted
//! beside Lambda on ONE engine — so the records are put where a client puts them, the shard is
//! read as the function's own execution role, and every invocation this suite counts was
//! recorded by the HANDLER itself through the AWS SDK its runtime supplies.
//!
//! The RULE asserted over the table below: "BisectBatchOnFunctionError – If the function returns
//! an error, split the batch in two before retrying" divides the batch the error was answered
//! for, and BOTH halves stay that mapping's work — so
//!
//! * every batch attempted after a split holds at most half the records of the batch that
//!   errored: the batch carrying the record the function cannot process never GROWS, whatever
//!   `BatchSize` the mapping reads its shard at;
//! * the narrowest batch the function errors on is that record ALONE;
//! * every other record of the failing batch is processed EXACTLY once, and the batches the
//!   function processed concatenate to the shard's own order with only that record missing —
//!   because a half that got through is checkpointed and never handed over again.
//!
//! Every invocation is observable because the handler appends one entry per invocation to an
//! item of an audit table before it decides anything ([`given_function`]): the entry carries the
//! records it was handed and whether it processed them, so the list is the whole delivery
//! history in order.
//!
//! Nothing here waits a span of its own: every wait looks again until what it waits for is there
//! or a generous deadline passes.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{allow, given_role, logs_only, KINESIS_READS};
use crate::kinesis_event_source_delivery::{
    get_mapping, given_stream, lambda, LOOK_AGAIN, MAPPINGS_URI,
};
use crate::kinesis_event_source_failing_batch_settles::{
    emulator, given_audit_table, given_function, put_records, recorded_invocations,
    BATCHING_WINDOW, BUDGET, MODE_RAISE, POISON, TRIM_HORIZON,
};

/// The `BatchSize` every mapping below reads with: well above every row's record count, so the
/// records sitting in the shard are read as ONE batch and every narrower batch the rows see is a
/// batch a SPLIT made.
const BATCH_SIZE: i64 = 10;

/// What one invocation of the row's handler was handed and whether it processed it.
type Handed = (Vec<String>, bool);

/// One row: the records put on the stream, which of them the handler will not process, and how
/// many retries the mapping allows one batch.
struct Row {
    case: &'static str,
    /// A name no other row uses, short enough for `FunctionName` and `RoleName`.
    name: &'static str,
    /// The data of each record put on the stream before the mapping exists, in shard order.
    batch: &'static [&'static str],
    /// The `MaximumRetryAttempts` the mapping states: "Discard records after the specified
    /// number of retries", so the record the function cannot process is given up on once the
    /// batch holding it alone has had its first attempt and that many more.
    retries: i64,
}

impl Row {
    /// The data of the one record the handler will not process, which is the one carrying
    /// [`POISON`].
    fn refused(&self) -> &'static str {
        self.batch
            .iter()
            .copied()
            .find(|data| data.contains(POISON))
            .unwrap_or_else(|| panic!("case {:?}: a row must hold a refused record", self.case))
    }

    /// The records the function CAN process, in shard order: every batch it processed has to
    /// concatenate to exactly these.
    fn processable(&self) -> Vec<String> {
        self.batch
            .iter()
            .filter(|data| !data.contains(POISON))
            .map(|data| (*data).to_string())
            .collect()
    }
}

/// The mapping of `function` onto `stream_arn`, asking for a batch its function errors on to be
/// SPLIT and allowing `retries` retries at one batch; answers its UUID.
///
/// The settings it was created with are read back, because a mapping that reported them
/// differently would be splitting by something other than what the row asked for.
async fn given_bisecting_mapping(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    stream_arn: &str,
    retries: i64,
) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        MAPPINGS_URI,
        &json!({
            "FunctionName": function,
            "EventSourceArn": stream_arn,
            "StartingPosition": TRIM_HORIZON,
            "BatchSize": BATCH_SIZE,
            "MaximumBatchingWindowInSeconds": BATCHING_WINDOW,
            "BisectBatchOnFunctionError": true,
            "MaximumRetryAttempts": retries,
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
    let read = get_mapping(router, case, &uuid).await;
    for (member, expected) in [
        ("BisectBatchOnFunctionError", json!(true)),
        ("MaximumRetryAttempts", json!(retries)),
        ("BatchSize", json!(BATCH_SIZE)),
        ("StartingPosition", json!(TRIM_HORIZON)),
    ] {
        assert_eq!(
            read[member], expected,
            "case {case:?}: expected {member} {expected}, got {read}"
        );
    }
    uuid
}

/// Wait until the mapping has both got every record the handler CAN process through — the
/// entries the handler recorded as processed concatenate to `processable` — and narrowed the
/// batch it errors on down to `refused` alone, answering the whole delivery history in order.
async fn awaited_isolation(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    processable: &[String],
    refused: &str,
) -> Vec<Handed> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let recorded = recorded_invocations(router, case, table).await;
        let processed: Vec<String> = recorded
            .iter()
            .filter(|(_, processed)| *processed)
            .flat_map(|(handed, _)| handed.iter().cloned())
            .collect();
        let narrowest = recorded
            .iter()
            .filter(|(_, processed)| !processed)
            .map(|(handed, _)| handed.as_slice())
            .next_back();
        if processed == processable && narrowest == Some(&[refused.to_string()][..]) {
            return recorded;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every record the handler can process delivered once, in \
             shard order ({processable:?}), and {refused:?} errored on alone, got the history \
             {recorded:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Drive one row: stand the pipeline up, put its records before the mapping exists, and answer
/// the delivery history the handler recorded.
async fn delivery_history(row: &Row) -> Vec<Handed> {
    let case = row.case;
    let router = emulator();
    let stream = format!("bisect-stream-{}", row.name);
    let table = format!("bisect-audit-{}", row.name);
    let function = format!("bisect-fn-{}", row.name);

    let stream_arn = given_stream(&router, case, &stream, 1).await;
    let table_arn = given_audit_table(&router, case, &table).await;
    // Lambda reads the stream acting as the function's execution role and the handler appends
    // its entries as itself: the role carries each of those grants and nothing wider.
    let role = given_role(
        &router,
        case,
        &format!("bisect-role-{}", row.name),
        Some(json!([
            logs_only(),
            allow("kinesis", &KINESIS_READS, &stream_arn),
            allow("dynamodb", &["UpdateItem"], &table_arn),
        ])),
    )
    .await;
    given_function(&router, case, &function, &role, &table, MODE_RAISE).await;
    // The records are committed BEFORE the mapping exists, so the mapping's first read takes
    // all of them as one batch and every narrower batch after it is one a split made.
    put_records(&router, case, &stream, row.batch).await;
    given_bisecting_mapping(&router, case, &function, &stream_arn, row.retries).await;
    awaited_isolation(&router, case, &table, &row.processable(), row.refused()).await
}

/// RULE: a split divides the batch the function errored on and keeps BOTH halves, so the batch
/// carrying the record the function cannot process never grows — each batch it errors on holds
/// at most half the records of the one before it, down to that record alone — and every other
/// record is processed exactly once, the processed batches concatenating to shard order with
/// only the refused record missing.
#[tokio::test]
async fn a_split_narrows_the_failing_batch_and_delivers_every_other_record_once() {
    // The rows differ along what the rule generalises over: how many records the batch holds
    // (even and odd), where in it the record the function errors on sits (inside the first half,
    // and its last record, so the narrowing walks a different way down), and how many retries
    // the mapping allows one batch.
    let rows = [
        Row {
            case: "an even batch, the refused record inside its first half",
            name: "even",
            batch: &["n0", "n1", "n2", "n3-poison", "n4", "n5", "n6", "n7"],
            retries: 4,
        },
        Row {
            case: "an odd batch, its last record refused",
            name: "odd",
            batch: &["m0", "m1", "m2", "m3", "m4-poison"],
            retries: 0,
        },
    ];
    for row in &rows {
        let case = row.case;
        let history = delivery_history(row).await;
        let refused = row.refused().to_string();

        // The batches the function errored on, in the order it was handed them.
        let failing: Vec<&Vec<String>> = history
            .iter()
            .filter(|(_, processed)| !processed)
            .map(|(handed, _)| handed)
            .collect();
        assert!(
            failing.iter().all(|handed| handed.contains(&refused)),
            "case {case:?}: only a batch holding {refused:?} can be errored on, got {history:?}"
        );
        let sizes: Vec<usize> = failing.iter().map(|handed| handed.len()).collect();
        for window in sizes.windows(2) {
            let (before, after) = (window[0], window[1]);
            assert!(
                after <= before.div_ceil(2),
                "case {case:?}: a split attempts at most half of the batch that errored, so \
                 {after} must be at most {}, got the sizes {sizes:?} over the history {history:?}",
                before.div_ceil(2)
            );
        }
        assert_eq!(
            failing.last().map(|handed| handed.as_slice()),
            Some(&[refused.clone()][..]),
            "case {case:?}: the narrowest batch the function errors on must be {refused:?} alone, \
             got the history {history:?}"
        );

        // Every record the function can process is delivered ONCE, and the batches it processed
        // concatenate to the shard's order with only the refused record missing — which is what
        // [`awaited_isolation`] waited for, asserted here as the rule rather than as a wait.
        let processed: Vec<String> = history
            .iter()
            .filter(|(_, processed)| *processed)
            .flat_map(|(handed, _)| handed.iter().cloned())
            .collect();
        assert_eq!(
            processed,
            row.processable(),
            "case {case:?}: expected every other record processed exactly once in shard order, \
             got the history {history:?}"
        );
    }
}
