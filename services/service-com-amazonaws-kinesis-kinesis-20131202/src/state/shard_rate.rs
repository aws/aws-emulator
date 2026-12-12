// SPDX-License-Identifier: CC0-1.0

//! The per-shard REQUEST RATE a reader is metered at, and the one sentence this service
//! refuses a rate past a shard's with.
//!
//! "GetShardIterator has a limit of five transactions per second per account per open shard"
//! (`GetShardIterator`) — a rate PER SHARD, like the write rate a producer is metered by
//! ([`super::WriteQuota`]), so it is accounted on the shard the request addresses rather than
//! on the stream. A request past it is refused with the error the model
//! declares for "the request rate for the stream is too high"
//! (`ProvisionedThroughputExceededException`), and the identical request is served again once
//! the rate has refilled — nothing here sleeps or polls.
//!
//! What the rate meters is the TRANSACTIONS AN ACCOUNT'S CLIENTS make against the shard; a
//! read another service of this process performs through a reader of its own, while consuming
//! the shard for a client it has already served elsewhere, spends none of it
//! ([`charges_shard_iterator_rate`]).
//!
//! The accounting is the tree's one token bucket ([`::service_common::token_bucket`]), read
//! on the MONOTONIC clock a rate has to be read on, and a request the shard does not admit
//! spends nothing.

use ::std::time::Instant;

use ::service_common::token_bucket::{Bucket, Limits};

/// The `GetShardIterator` transactions one shard admits per second: "GetShardIterator has a
/// limit of five transactions per second per account per open shard".
pub const SHARD_ITERATOR_REQUESTS_PER_SECOND: f64 = 5.0;

/// The iterator-handout bucket's rate and burst: the published rate, with one second of it as
/// the capacity, so a shard nobody has read holds a second's worth of transactions at once.
const ITERATOR_LIMITS: Limits = Limits {
    rate: SHARD_ITERATOR_REQUESTS_PER_SECOND,
    burst: SHARD_ITERATOR_REQUESTS_PER_SECOND,
};

/// What one shard has left of the rate it hands out shard iterators at.
#[derive(Debug, Clone, Copy)]
pub struct IteratorRateQuota {
    /// The transaction budget, charged one transaction per request that reaches the shard.
    requests: Bucket,
}

impl IteratorRateQuota {
    /// A shard's iterator rate as of `at`: the whole capacity, which is what a shard nothing
    /// has asked for an iterator on admits.
    #[must_use]
    pub fn fresh(at: Instant) -> Self {
        Self {
            requests: Bucket::full(ITERATOR_LIMITS, at),
        }
    }

    /// Whether the shard admits one more iterator request at `at`, charging the rate for it
    /// when it does. A request it does not admit spends nothing, so a reader hammering a
    /// saturated shard cannot push its own recovery further away.
    pub fn admits(&mut self, at: Instant) -> bool {
        self.requests.admits(ITERATOR_LIMITS, at)
    }
}

/// Whether the transaction this request makes is CHARGED to the account's per-shard
/// `GetShardIterator` allowance.
///
/// The published rate meters the transactions an account's CLIENTS make against one open
/// shard. A call another service of this process makes into this one is no such transaction:
/// that service reads the shard through a reader of its own, while consuming the stream for a
/// client it has already served elsewhere, so it spends nothing of the allowance a client is
/// refused past — and a client reading the same shard directly is served whatever that service
/// is doing to it. Such a call is told apart by the stamp only this process can put on a
/// request ([`super::is_in_process_call`]), which no caller outside it can state for itself.
#[must_use]
pub fn charges_shard_iterator_rate(ctx: &::smithy_server_runtime::OperationContext<'_>) -> bool {
    !super::is_in_process_call(ctx)
}

/// How a data-plane call states that the shard it addressed is past a rate it is metered at:
/// the error class "The request rate for the stream is too high, or the requested data is too
/// large for the available throughput" (`ProvisionedThroughputExceededException`), worded with
/// the three values AWS puts in it — "an error message that includes the account ID, stream
/// name, and shard ID" (`PutRecordsResultEntry$ErrorMessage`).
///
/// ONE sentence for the whole class, whichever rate of the shard the call passed: built FROM
/// the request and the store — the shard addressed, the stream it belongs to, and the account
/// serving the call.
#[must_use]
pub fn rate_exceeded_message(stream_name: &str, shard_id: &str) -> String {
    format!(
        "Rate exceeded for shard {shard_id} in stream {stream_name} under account {}.",
        ::engine::emulator_account_id()
    )
}

/// The same sentence for a rate metered on the STREAM rather than on one of its shards — the
/// control-plane calls one stream admits over a window.
///
/// Built FROM the request and the store the same way: the stream addressed, by the name it is
/// stored under, and the account serving the call.
#[must_use]
pub fn stream_rate_exceeded_message(stream_name: &str) -> String {
    format!(
        "Rate exceeded for stream {stream_name} under account {}.",
        ::engine::emulator_account_id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a shard admits its published capacity of iterator requests at one instant and no
    /// more, a refused request spends nothing, and the rate refills the capacity.
    #[test]
    fn a_shard_admits_five_iterator_requests_a_second_and_no_more() {
        // The published rate, as [`SHARD_ITERATOR_REQUESTS_PER_SECOND`] states it in the
        // f64 the bucket reads a rate in: five transactions per second per shard.
        const PUBLISHED: usize = 5;
        let start = Instant::now();
        let mut quota = IteratorRateQuota::fresh(start);
        // Every request below is asked at the SAME instant, so nothing refills between them
        // and the count is the capacity rather than a function of how fast the host runs.
        let mut admitted_at_once = 0usize;
        for _ in 0..(PUBLISHED * 3) {
            if quota.admits(start) {
                admitted_at_once += 1;
            }
        }
        assert_eq!(
            admitted_at_once, PUBLISHED,
            "case a burst at one instant: expected {PUBLISHED} admitted, got \
             {admitted_at_once}"
        );
        assert!(
            !quota.admits(start + ::std::time::Duration::from_millis(100)),
            "case a tenth of a second later: expected the rate to admit nothing yet"
        );
        let mut after_a_second = 0usize;
        let later = start + ::std::time::Duration::from_secs(1);
        for _ in 0..(PUBLISHED * 2) {
            if quota.admits(later) {
                after_a_second += 1;
            }
        }
        assert_eq!(
            after_a_second, PUBLISHED,
            "case once the rate refilled: expected {PUBLISHED} admitted again, got \
             {after_a_second}"
        );
    }
}
