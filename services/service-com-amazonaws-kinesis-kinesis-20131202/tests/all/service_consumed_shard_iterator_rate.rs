// SPDX-License-Identifier: CC0-1.0

//! WHO the per-shard `GetShardIterator` rate is charged to, end to end over the wire:
//! `CreateStream` -> `ListShards` -> `GetShardIterator`.
//!
//! RULE: "GetShardIterator has a limit of five transactions per second per account per open
//! shard" meters the transactions an account's CLIENTS make against that shard. A read another
//! service of this process makes while consuming the stream for a client it has already served
//! elsewhere — an event source mapping polling the shard, a delivery stream reading its source
//! — goes through that service's own reader: it is served whatever the shard's allowance stands
//! at, and it spends none of it, so a client reading the same shard directly keeps its whole
//! allowance however hard such a consumer polls.
//!
//! The recorded flow this was derived from takes ONE iterator of the single shard of a
//! `PROVISIONED` stream while a Lambda event source mapping polls the same shard, and is one
//! row of the table below. The rows differ along what the rule generalises over: how many reads
//! the consuming service makes, which shard of the map it reads, and which `ShardIteratorType`
//! names the position — none of which the rate depends on.
//!
//! A service of this process is told from a client by the chain-depth extension the framework's
//! callback transport stamps on every in-process call
//! (`smithy_server_runtime::CallbackRecursionDepth`), which is a request EXTENSION no caller
//! outside the process can state for itself — so every case here drives the same awsJson1_1
//! request path (`POST /` with `X-Amz-Target: Kinesis_20131202.<Operation>` through
//! `MultiServiceRouter::dispatch`) a client drives.

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    shard_id, SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER, SHARD_ITERATOR_TYPE_LATEST,
    SHARD_ITERATOR_TYPE_TRIM_HORIZON,
};

use crate::stream_tags::{
    error_code, error_message, poll_until_active, Emulator, THROUGHPUT_EXCEEDED,
};

/// The transactions one shard admits a second: "GetShardIterator has a limit of five
/// transactions per second per account per open shard" (`GetShardIterator`), which is also the
/// capacity a shard nothing has read holds at one instant.
const PUBLISHED_RATE: usize = 5;

/// The modelled maximum length of a `ShardIterator`
/// (`smithy_query(query="operation",operation="GetShardIterator")` -> `ShardIterator`
/// len 1..512).
const MAX_SHARD_ITERATOR_LEN: usize = 512;

/// A `PROVISIONED` stream of `shard_count` shards, past the transition its create armed —
/// the capacity mode a client provisions shards in, where the per-shard rate is what a reader
/// is metered by.
async fn provisioned_stream(emulator: &Emulator, case: &str, name: &str, shard_count: i64) {
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({
                "StreamName": name,
                "ShardCount": shard_count,
                "StreamModeDetails": { "StreamMode": "PROVISIONED" },
            }),
        )
        .await;
    poll_until_active(emulator, case, name).await;
}

/// The `SequenceNumberRange.StartingSequenceNumber` the shard map publishes for `shard`, which
/// is the only sequence number a reader can name before anything is written.
async fn starting_sequence_number(
    emulator: &Emulator,
    case: &str,
    stream: &str,
    shard: &str,
) -> String {
    let listed = emulator
        .ok(case, "ListShards", &json!({ "StreamName": stream }))
        .await;
    listed["Shards"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: ListShards reported no Shards"))
        .iter()
        .find(|entry| entry["ShardId"].as_str() == Some(shard))
        .map(|entry| entry["SequenceNumberRange"]["StartingSequenceNumber"].clone())
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case}: the shard map carries no {shard}"))
}

/// The sentence a request past a rate the shard is metered at is refused with. Written out
/// here rather than borrowed from the crate, so the wording itself is what the case pins; its
/// variable parts are the shard, the stream and the account of the call.
fn rate_exceeded(stream: &str, shard: &str) -> String {
    format!(
        "Rate exceeded for shard {shard} in stream {stream} under account {}.",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Assert `response` carries an iterator a client can use, and answer it.
fn answered_iterator(case: &str, what: &str, status: u16, response: &Value) -> String {
    assert_eq!(
        status, 200,
        "case {case}: expected {what} to answer 200, got {status} with body {response}"
    );
    let iterator = response["ShardIterator"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: {what} reported no ShardIterator: {response}"))
        .to_string();
    assert!(
        !iterator.is_empty() && iterator.len() <= MAX_SHARD_ITERATOR_LEN,
        "case {case}: a ShardIterator is 1..{MAX_SHARD_ITERATOR_LEN} characters, got {} \
         characters",
        iterator.len()
    );
    iterator
}

/// RULE: the published per-shard rate meters a CLIENT's transactions — a read another service
/// of this process makes while consuming the shard is served however many it makes, spends
/// none of the client's allowance, and is still served while the client has spent that
/// allowance whole.
///
/// The rows differ along what the rule generalises over: how many reads the consuming service
/// makes, which shard of the map it reads, and which `ShardIteratorType` names the position.
#[tokio::test]
async fn a_service_consuming_a_shard_is_not_charged_the_clients_iterator_rate() {
    let emulator = Emulator::new();
    let stream = "iterator-rate-service-reads";
    provisioned_stream(&emulator, "service reads", stream, 3).await;

    // (case, the shard both readers address, how many reads the consuming service makes, the
    // iterator type that names the position; `AT_SEQUENCE_NUMBER` reads the published starting
    // sequence number of that shard)
    let rows: Vec<(&str, String, usize, &str)> = vec![
        (
            "a mapping polling the first shard from the horizon",
            shard_id(0),
            30,
            SHARD_ITERATOR_TYPE_TRIM_HORIZON,
        ),
        (
            "a mapping polling the second shard at the tip",
            shard_id(1),
            12,
            SHARD_ITERATOR_TYPE_LATEST,
        ),
        (
            "a mapping polling the third shard at a sequence number",
            shard_id(2),
            7,
            SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER,
        ),
    ];

    for (case, shard, service_reads, iterator_type) in &rows {
        let mut body = json!({
            "StreamName": stream,
            "ShardId": shard,
            "ShardIteratorType": iterator_type,
        });
        if *iterator_type == SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER {
            let published = starting_sequence_number(&emulator, case, stream, shard).await;
            body["StartingSequenceNumber"] = json!(published);
        }

        // The consuming service's reads, far past the published rate for the larger rows, are
        // served whole: its polling is not metered against the account's allowance.
        for read in 0..*service_reads {
            let (status, response) = emulator
                .call_as_another_service("GetShardIterator", &body)
                .await;
            answered_iterator(
                case,
                &format!("read {read} of {service_reads} by the consuming service"),
                status,
                &response,
            );
        }

        // And the client's own allowance is untouched by them: the shard still admits the
        // whole published capacity to a client.
        for transaction in 0..PUBLISHED_RATE {
            let (status, response) = emulator.call("GetShardIterator", &body).await;
            answered_iterator(
                case,
                &format!("the client's transaction {transaction} of {PUBLISHED_RATE}"),
                status,
                &response,
            );
        }

        // The client IS metered: a burst past the capacity is partly refused, with the modelled
        // throttling error and the sentence that class carries.
        let mut refused = 0usize;
        for _ in 0..(PUBLISHED_RATE * 4) {
            let (status, response) = emulator.call("GetShardIterator", &body).await;
            if status == 200 {
                continue;
            }
            refused += 1;
            assert_eq!(
                status, 400,
                "case {case}: expected the published rate's refusal at HTTP 400, got {status} \
                 with body {response}"
            );
            assert_eq!(
                error_code(&response),
                THROUGHPUT_EXCEEDED,
                "case {case}: expected {THROUGHPUT_EXCEEDED}, got {response}"
            );
            let says = rate_exceeded(stream, shard);
            assert_eq!(
                error_message(&response),
                says,
                "case {case}: expected the refusal to state {says:?}, got {response}"
            );
        }
        assert!(
            refused > 0,
            "case {case}: expected a client burst of {} on one shard to be partly refused, got \
             none refused",
            PUBLISHED_RATE * 4
        );

        // While the client has spent its allowance whole, the consuming service is served all
        // the same: it reads through its own reader, so it can never be locked out by a client
        // — nor the client by it.
        let (status, response) = emulator
            .call_as_another_service("GetShardIterator", &body)
            .await;
        answered_iterator(
            case,
            "the consuming service's read while the client's allowance is spent",
            status,
            &response,
        );
    }
}
