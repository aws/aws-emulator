// SPDX-License-Identifier: CC0-1.0

//! A producer writing to one shard BACK TO BACK — one `PutRecord` after the answer to the one
//! before it — and the shard's published write-byte rate.
//!
//! RULE: "Each shard can support writes up to 1,000 records per second, up to a maximum data
//! write total of 1 MB per second" (`PutRecords`) — so the bytes a producer offers one shard
//! back to back are metered against that per-second rate: a producer offering more bytes than
//! the rate carries has at least one of those writes refused with the modelled
//! `ProvisionedThroughputExceededException` (worded in the one sentence this service refuses a
//! per-shard rate with, naming the account, the stream and the shard), and the record of a
//! refused write is absent from the shard, while a producer offering well under the rate has
//! none refused and every record stored.
//!
//! What the rate meters is the producer's own offered bytes, so nothing of the service's own
//! per-request work may stand between the two: a shard refilling a mebibyte of write bytes
//! every second refuses nothing at all if answering a mebibyte write costs about as long as
//! that refill takes. This suite is where that shows: it offers many times one second of write
//! bytes and holds the service to refusing some of them.
//!
//! The rows differ along what the rule generalises over: the bytes each record carries, how
//! many of them the producer offers, and whether the bytes offered pass the published rate.
//!
//! What a row past the rate observes is therefore a refusal the service reaches only while it
//! answers a mebibyte write in well under the second the rate refills one in — which is the
//! regression this pins. A host so loaded that it no longer does ends the row in a FAILURE
//! naming how many writes were accepted, never in a pass: the case cannot mistake a slow
//! service for a correct quota.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses,
//! bodies and modelled errors asserted here are the ones a client sees.
//!
//! The wire harness is [`crate::stream_tags`]', and the read-back of a shard's records is
//! [`crate::shard_write_quota`]'s — reused rather than copied.

use serde_json::json;
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    rate_exceeded_message, shard_id, THROUGHPUT_EXCEEDED_ERROR_CODE,
};

use crate::shard_write_quota::{stored_records, MI_B, ONE_SHARD_KEY};
use crate::stream_tags::{error_code, error_message, poll_until_active, Emulator};

/// One row: the case (which is also its own one-shard stream's name), the bytes each record
/// carries, how many records the producer offers back to back, and whether those bytes pass
/// the shard's published write-byte rate.
struct Row {
    case: &'static str,
    record_bytes: usize,
    records: usize,
    past_the_rate: bool,
}

/// The rows the rule is checked over, each on its OWN one-shard stream so a row is judged
/// against a shard nothing else has written to.
fn rows() -> Vec<Row> {
    vec![
        // Mebibyte records: 24 of them is 24 times the write bytes one second of the rate
        // holds, so the shard cannot take them all however fast they are offered.
        Row {
            case: "back-to-back-mebibytes",
            record_bytes: MI_B,
            records: 24,
            past_the_rate: true,
        },
        // The same bytes offered as twice as many, half as large records.
        Row {
            case: "back-to-back-half-mebibytes",
            record_bytes: MI_B / 2,
            records: 48,
            past_the_rate: true,
        },
        // Well inside both published rates: 24 records of 8 KiB is 192 KiB, a fifth of one
        // second of write bytes and a fortieth of the records a second admits.
        Row {
            case: "back-to-back-kibibytes",
            record_bytes: 8 * 1024,
            records: 24,
            past_the_rate: false,
        },
    ]
}

/// A producer offering one shard more bytes than its published rate carries is refused some of
/// those writes, and one offering less than it is refused none — and either way the shard
/// holds exactly the records it took.
#[tokio::test]
async fn back_to_back_writes_are_refused_past_the_shards_byte_rate() {
    let emulator = Emulator::new();
    for row in rows() {
        emulator
            .ok(
                row.case,
                "CreateStream",
                &json!({ "StreamName": row.case, "ShardCount": 1 }),
            )
            .await;
    }
    for row in rows() {
        poll_until_active(&emulator, row.case, row.case).await;
    }

    let shard = shard_id(0);
    for row in rows() {
        let case = row.case;
        let data = aws_smithy_types::base64::encode(vec![b'x'; row.record_bytes]);
        let mut accepted: Vec<String> = Vec::new();
        let mut refused = 0usize;
        for _ in 0..row.records {
            let (status, answer) = emulator
                .call(
                    "PutRecord",
                    &json!({
                        "StreamName": case,
                        "PartitionKey": ONE_SHARD_KEY,
                        "Data": data,
                    }),
                )
                .await;
            if status == 200 {
                let sequence_number = answer["SequenceNumber"].as_str().unwrap_or_else(|| {
                    panic!("case {case}: a stored record names its sequence number, got {answer}")
                });
                accepted.push(sequence_number.to_string());
                continue;
            }
            refused += 1;
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, THROUGHPUT_EXCEEDED_ERROR_CODE),
                "case {case}: expected the modelled throughput refusal, got {status} with body \
                 {answer}"
            );
            assert_eq!(
                error_message(&answer),
                rate_exceeded_message(case, &shard),
                "case {case}: expected the sentence naming the account, the stream and the \
                 shard, got {answer}"
            );
        }
        if row.past_the_rate {
            assert!(
                refused > 0,
                "case {case}: {} back-to-back writes of {} bytes are more than the shard's \
                 published write rate; expected at least one refused, all {} were accepted",
                row.records,
                row.record_bytes,
                accepted.len()
            );
            assert!(
                !accepted.is_empty(),
                "case {case}: expected the shard to take what its rate holds, it took none of \
                 the {} writes",
                row.records
            );
        } else {
            assert_eq!(
                refused, 0, "case {case}: expected none of the writes inside the shard's \
                 published rate refused, {refused} were"
            );
            assert_eq!(
                accepted.len(),
                row.records,
                "case {case}: expected every write inside the rate stored, {} of {} were",
                accepted.len(),
                row.records
            );
        }
        // The refused writes stored NOTHING: the shard holds exactly the records it took, in
        // write order.
        let stored = stored_records(&emulator, case, case, &shard).await;
        assert_eq!(
            stored,
            accepted,
            "case {case}: expected the shard to hold exactly the {} records it accepted, it \
             holds {}",
            accepted.len(),
            stored.len()
        );
    }
}
