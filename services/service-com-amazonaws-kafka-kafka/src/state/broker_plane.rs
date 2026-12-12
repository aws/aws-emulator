// SPDX-License-Identifier: CC0-1.0

//! The cluster's DATA plane: the address a Kafka client reaches its brokers at, and
//! the log those brokers keep.
//!
//! `GetBootstrapBrokers` announces where a client's producer, consumer and admin
//! client connect, and the contract of every string it answers is that the
//! `host:port` in it is an address THIS emulator accepts an Apache Kafka wire
//! connection on. So the address is a socket the core owns
//! ([`::emulator_server::Listeners::tcp_plaintext`], bound on the emulator's own
//! interface — loopback unless the operator says otherwise — with the core owning the
//! port, the connection caps and their lifetime), and this module holds the handle its
//! lifetime hangs off ([`ClusterEndpoint`]) together with the state the protocol
//! answers from.
//!
//! ONE socket per ACCESS METHOD a cluster enables, shared by every broker node of the cluster:
//! Amazon MSK publishes one PORT per method and tells its nodes apart by the HOST each of them
//! carries, and so does this plane. That per-node name is the cluster's own — its `b-<id>` label
//! on the one cluster DNS name every node shares ([`addressing`]), which is what `ListNodes`
//! reports, what the DNS of the cluster's client VPC answers and what every pair of a bootstrap
//! string and of a `Metadata` answer carries, since that is the address a client dials. A
//! Kafka request frame begins with its length, so its first byte is never the `0x16` a TLS
//! record opens with: the connection's first byte says whether the client dialled the
//! encrypted half or the plaintext one ([`::service_common::in_band_tls`]), which is how
//! one socket serves a method whichever of them its scheme is. What a connection may do
//! once it is open is the cluster's own client-authentication configuration ([`wire`] and
//! [`sasl`]) and, for a connection authenticated with IAM, the policies of the principal
//! that signed it ([`iam_access`]).
//!
//! That same broker answers at BOTH ends of the announced address: the socket the core
//! accepts a client's connections on, and the connections a client running in THIS process
//! opens to the address the control plane published
//! ([`::service_common::dialable_data_planes`]). "Amazon MSK brokers are only accessible from
//! within the cluster's VPC", so the client that reads a bootstrap string and dials it is
//! often code this emulator itself runs — the code of a Lambda function attached to that VPC,
//! which opens no host socket — and an address the control plane publishes has to be one such
//! a client can reach.
//!
//! The log itself is this state's: a produced record is kept here and handed back to a
//! fetch from the offset it was written at, and a record older than the topic's
//! `retention.ms` is dropped — the clock owes that removal at the instant the record
//! aged out, whether or not anybody fetched ([`PartitionLog::expire`]).

use std::collections::{BTreeMap, VecDeque};

use super::*;

pub mod acls;
pub mod addressing;
pub mod broker_config;
pub mod codecs;
pub mod consumer_protocol;
pub mod groups;
pub mod iam_access;
pub mod legacy_frames;
pub mod legacy_topic_admin;
pub mod records;
pub mod sasl;
pub mod topic_config;
pub mod topics;
pub mod transactions;
pub mod wire;

/// The broker node id a cluster with no broker nodes of its own reports itself under in
/// `Metadata`: an Amazon MSK Serverless cluster publishes no brokers, so the one endpoint
/// its clients reach is one broker to them. It is also the node a group's coordinator is
/// reported as.
pub const BROKER_NODE_ID: i32 = 1;

/// The service that opened the endpoint's socket, as the register of the planes this
/// emulator serves in process names it: this service's own SigV4 signing name
/// (`sigv4Name` `kafka`, `smithy_query(query="service_info")`), which is what a diagnosis
/// of a connection to the published address has to say.
pub const SIGNING_NAME: &str = "kafka";

/// The most bytes one request frame on a broker connection may carry. Apache Kafka's
/// own `socket.request.max.bytes` default (100 MiB) is far above what an emulator
/// needs to buffer per connection, so this is the ceiling the handler enforces on a
/// frame before it reads one: a client cannot make the process hold more than this per
/// connection.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// The most records one partition's log keeps, and the most BYTES of record key and
/// value it retains. CHOSEN as process-safety bounds, not Apache Kafka settings: the
/// log is in memory, so without a ceiling on both a producer would size it — a count
/// alone leaves the product of the count and the record size unbounded. The oldest
/// record is dropped first until both hold, exactly as a retention sweep drops it, so
/// the log stays the newest window of the partition.
pub const MAX_RECORDS_PER_PARTITION: usize = 4096;
/// See [`MAX_RECORDS_PER_PARTITION`].
pub const MAX_LOG_BYTES_PER_PARTITION: usize = 8 * 1024 * 1024;

/// The most transactions one partition holds OPEN at once, and the most aborted ones it
/// keeps the record of. CHOSEN as process-safety bounds, not Apache Kafka settings: a
/// client opens a transaction per producer it starts, so without a ceiling one client
/// would size both stores. Sized far above the producers one partition of this emulator
/// is driven with, and the oldest record of an abort goes first — the same end of the log
/// retention drops.
pub const MAX_OPEN_TRANSACTIONS_PER_PARTITION: usize = 64;
/// See [`MAX_OPEN_TRANSACTIONS_PER_PARTITION`].
pub const MAX_ABORTED_TRANSACTIONS_PER_PARTITION: usize = 256;

/// The most bytes of record one produce may carry when nothing narrows it: the BROKER's
/// own `message.max.bytes` ([`BROKER_CONFIG_DEFAULTS`]), which is Apache Kafka's
/// documented default (1048588) and also the default of a topic's own
/// `max.message.bytes` — so a batch this endpoint refuses is one a broker with the
/// documented configuration refuses too.
pub const MAX_RECORD_BYTES: usize = 1_048_588;

/// The topic configuration key that says how large a record batch the topic takes:
/// "The largest record batch size allowed by Kafka" ("Topic-Level Configs", Apache Kafka
/// documentation: `max.message.bytes`).
pub const MAX_MESSAGE_BYTES_CONFIG: &str = "max.message.bytes";

/// Apache Kafka's documented topic-level configuration defaults, as
/// `DescribeConfigs` reports them for a topic whose `Configs` does not set them
/// ("Topic-Level Configs", Apache Kafka documentation). A value the topic sets
/// overrides the entry here, and an entry a client did not ask about is not reported.
pub const TOPIC_CONFIG_DEFAULTS: &[(&str, &str)] = &[
    ("cleanup.policy", "delete"),
    ("compression.type", "producer"),
    ("delete.retention.ms", "86400000"),
    ("file.delete.delay.ms", "60000"),
    ("flush.messages", "9223372036854775807"),
    ("max.message.bytes", "1048588"),
    ("message.timestamp.type", "CreateTime"),
    ("min.insync.replicas", "1"),
    ("retention.bytes", "-1"),
    ("retention.ms", "604800000"),
    ("segment.bytes", "1073741824"),
    ("segment.ms", "604800000"),
];

/// The broker-level configuration this endpoint reports for its own node, as
/// `DescribeConfigs` on a `BROKER` resource answers it: Apache Kafka's documented
/// default for the retention sweep's period ("log.retention.check.interval.ms",
/// Apache Kafka broker configs) and the ones a client reads beside it. Every value is
/// either that documented default or a fact about this endpoint.
pub const BROKER_CONFIG_DEFAULTS: &[(&str, &str)] = &[
    ("log.retention.check.interval.ms", "300000"),
    ("log.retention.hours", "168"),
    ("log.segment.bytes", "1073741824"),
    ("message.max.bytes", "1048588"),
    ("min.insync.replicas", "1"),
    ("num.partitions", "1"),
];

/// The topic configuration key that says how long a record is kept.
pub const RETENTION_MS_CONFIG: &str = "retention.ms";

/// The two topic configuration keys that say when the log CLOSES a segment, which is
/// what makes the records in it sweepable at all ("Topic-Level Configs", Apache Kafka
/// documentation: `segment.ms` forces the roll after a period, `segment.bytes` after a
/// size).
pub const SEGMENT_MS_CONFIG: &str = "segment.ms";
/// See [`SEGMENT_MS_CONFIG`].
pub const SEGMENT_BYTES_CONFIG: &str = "segment.bytes";

/// The topic configuration key that says WHOSE clock a record's timestamp is, and the
/// value of it that makes the timestamp the broker's own ("Topic-Level Configs", Apache
/// Kafka documentation: `message.timestamp.type`, `CreateTime` or `LogAppendTime`).
pub const MESSAGE_TIMESTAMP_TYPE_CONFIG: &str = "message.timestamp.type";
/// See [`MESSAGE_TIMESTAMP_TYPE_CONFIG`].
pub const LOG_APPEND_TIME: &str = "LogAppendTime";

/// The topic configuration key that says which codec the broker keeps the topic's
/// records in.
pub const COMPRESSION_TYPE_CONFIG: &str = "compression.type";

/// The `AclOperation` a produce needs on a topic, and the one a fetch needs (Apache
/// Kafka's `AclOperation` enum).
pub const OPERATION_WRITE: i8 = 4;
/// See [`OPERATION_WRITE`].
pub const OPERATION_READ: i8 = 3;
/// The `AclOperation` creating a topic needs, and the one deleting it needs (the same
/// enum).
pub const OPERATION_CREATE: i8 = 5;
/// See [`OPERATION_CREATE`].
pub const OPERATION_DELETE: i8 = 6;
/// The `AclOperation` CHANGING a topic needs — raising its partition count, for one (the
/// same enum).
pub const OPERATION_ALTER: i8 = 7;

/// The most partitions of one topic this endpoint reports and serves.
///
/// CHOSEN as a process-safety bound, not an Apache Kafka or Amazon MSK limit:
/// `CreateTopic`'s `PartitionCount` is modelled `__integerMin1` with no upper bound, and
/// the metadata a client reads renders one entry per partition, so without a ceiling one
/// topic would size every `Metadata` answer about it. Sized far above the partition
/// counts a cluster of this emulator is driven with.
pub const MAX_PARTITIONS_PER_TOPIC: i32 = 1024;

/// One record's headers, in the order the producer wrote them: a sequence of
/// `(key, value)` pairs where the key may REPEAT and the value may be absent, which is
/// what a Kafka record header is (KIP-82). Order and bytes are part of the record, so
/// they are kept as submitted rather than folded into a map.
pub type RecordHeaders = Vec<(String, Option<Vec<u8>>)>;

/// One record a `Produce` submitted, as the log appends it.
#[derive(Debug, Clone, Default)]
pub struct SubmittedRecord {
    /// The producer's timestamp in epoch milliseconds, negative when it set none — in
    /// which case the broker stamps the record itself.
    pub timestamp_ms: i64,
    /// The record key, absent for a record produced without one.
    pub key: Option<Vec<u8>>,
    /// The record value, absent for a tombstone.
    pub value: Option<Vec<u8>>,
    /// The record's headers, as the producer wrote them.
    pub headers: RecordHeaders,
    /// The codec the batch this record arrived in was compressed with.
    pub codec: RecordCodec,
    /// The producer that wrote the batch this record arrived in, and `None` for a batch
    /// no idempotent or transactional producer owns ([`RecordProducer`]).
    pub producer: Option<RecordProducer>,
}

/// One record in a partition's log, as a fetch hands it back.
#[derive(Debug, Clone, Default)]
pub struct StoredRecord {
    /// The offset this record was written at; a fetch reads from an offset.
    pub offset: i64,
    /// The record's timestamp in epoch milliseconds — the producer's when it sent one,
    /// otherwise the instant the broker appended it. What retention ages out.
    pub timestamp_ms: i64,
    /// Whether that timestamp is the instant the BROKER appended the record rather than
    /// the one the producer stated: the topic's `message.timestamp.type`, which a fetch
    /// reports as the batch's timestamp type so a consumer reads back the kind of
    /// timestamp the topic keeps.
    pub log_append_time: bool,
    /// The record key, absent for a record produced without one.
    pub key: Option<Vec<u8>>,
    /// The record value, absent for a tombstone.
    pub value: Option<Vec<u8>>,
    /// The record's headers, byte for byte as the producer wrote them.
    pub headers: RecordHeaders,
    /// The codec the batch this record arrived in was compressed with, which is the
    /// codec a fetch answers with for a topic whose `compression.type` is `producer`.
    pub codec: RecordCodec,
    /// The producer that wrote the batch this record belongs to, and `None` for a batch
    /// no idempotent or transactional producer owns ([`RecordProducer`]). A fetch hands
    /// the record back in a batch carrying it, because a read_committed consumer tells an
    /// aborted record from a committed one by the producer of the batch it is in.
    pub producer: Option<RecordProducer>,
}

/// The PRODUCER of one record batch, as the batch carries it: the id and epoch the
/// broker assigned that producer ([`transactions`]), whether the batch was written
/// inside a TRANSACTION, and whether the batch is one of the CONTROL batches a
/// transaction coordinator writes to end one.
///
/// Kept with the record because a fetch has to hand it back: the batch a
/// read_committed consumer reads carries the producer id it decides visibility by, and a
/// control batch is the marker that tells such a consumer the transaction ended. A record
/// a plain producer wrote carries none of this, which is the `None` the record holds
/// instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordProducer {
    /// The producer id the broker assigned (`InitProducerId`).
    pub id: i64,
    /// The epoch that id is at, which rises when the id is taken over by another
    /// producer of the same transactional id.
    pub epoch: i16,
    /// Whether the batch was written inside a transaction (the batch's transactional
    /// bit), rather than by an idempotent producer running outside one.
    pub transactional: bool,
    /// Whether the batch is a transaction CONTROL batch — a `COMMIT` or `ABORT` marker —
    /// rather than one carrying a client's records.
    pub control: bool,
}

/// The compression codec a record batch travels in: the codecs Apache Kafka's record
/// batch attributes name, which are also the values a topic's `compression.type` may
/// take beside `producer` and `uncompressed` ("Topic-Level Configs", Apache Kafka
/// documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordCodec {
    /// The batch carries its records uncompressed.
    #[default]
    None,
    /// gzip (`compression.type=gzip`).
    Gzip,
    /// snappy (`compression.type=snappy`).
    Snappy,
    /// LZ4 (`compression.type=lz4`).
    Lz4,
    /// Zstandard (`compression.type=zstd`).
    Zstd,
}

impl RecordCodec {
    /// The codec a topic's `compression.type` puts in force, or `None` for the two
    /// values that name no codec of their own: `producer` keeps the codec the producer
    /// chose, and `uncompressed` is the absence of one — which is [`Self::None`], not
    /// the absence of an answer.
    #[must_use]
    pub fn of_topic_config(value: &str) -> Option<Self> {
        match value.trim() {
            "gzip" => Some(Self::Gzip),
            "snappy" => Some(Self::Snappy),
            "lz4" => Some(Self::Lz4),
            "zstd" => Some(Self::Zstd),
            "uncompressed" => Some(Self::None),
            _ => None,
        }
    }
}

/// One partition's log: the records it holds, where the log starts and the offset the
/// next produced record takes.
#[derive(Debug, Default)]
pub struct PartitionLog {
    /// The records held, in offset order.
    pub records: VecDeque<StoredRecord>,
    /// The offset the next appended record takes — the partition's high watermark.
    pub next_offset: i64,
    /// The first offset a fetch can still read: the offset of the oldest record the
    /// log holds, which rises as records age out.
    pub log_start_offset: i64,
    /// The bytes of record key and value the log currently retains, kept with the
    /// records so the byte ceiling costs no walk of the log.
    retained_bytes: usize,
    /// The offset of the first record of the log's ACTIVE SEGMENT — the segment the log
    /// is appending to.
    ///
    /// Apache Kafka keeps a partition's log in SEGMENTS and deletes a whole segment at a
    /// time: "the active segment is never deleted", however old the records in it are, and
    /// a segment is only closed once a record is appended past the topic's `segment.ms` or
    /// `segment.bytes` ([`Self::rolls_at`]). So this is the boundary the retention sweep
    /// stops at ([`Self::expire`]): a client that produced a record and reads it back is
    /// answered that record whatever timestamp it carries, which is what a broker does,
    /// while the records of a CLOSED segment age out.
    segment_base_offset: i64,
    /// The timestamp the active segment's first record carries, which is what the roll is
    /// measured from (Apache Kafka rolls on the largest timestamp of the segment against
    /// its first), and the bytes it holds.
    segment_first_timestamp_ms: i64,
    /// See [`Self::segment_first_timestamp_ms`].
    segment_bytes: usize,
    /// The transactions still OPEN in this partition: the producer id of each, and the
    /// first offset that producer wrote inside the transaction.
    ///
    /// What the LAST STABLE OFFSET is read from ([`Self::last_stable_offset`]): a
    /// read_committed consumer reads no further than the first offset of the oldest
    /// transaction nothing has committed or aborted yet, because whether those records
    /// become visible is not decided. Emptied as each transaction ends
    /// ([`Self::end_transaction`]).
    open_transactions: BTreeMap<i64, i64>,
    /// The transactions ABORTED in this partition, oldest first: a fetch reports them so
    /// a read_committed consumer can drop the records of each, which is how the Apache
    /// Kafka protocol hides an aborted record from such a consumer — the records are in
    /// the log, and the client filters them by the producer the batch names.
    ///
    /// Bounded with the log itself: an entry whose marker has aged out of the log is one
    /// no fetch can read the records of, so it goes with them.
    aborted_transactions: VecDeque<AbortedTransaction>,
}

/// One ABORTED transaction of a partition, as a fetch reports it: the producer whose
/// records were aborted, the first offset it wrote in that transaction, and the offset of
/// the `ABORT` control batch that ended it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbortedTransaction {
    /// The producer id whose records the abort discarded.
    pub producer_id: i64,
    /// The first offset that producer wrote inside the aborted transaction, which is
    /// where a consumer starts dropping its records.
    pub first_offset: i64,
    /// The offset the `ABORT` control batch took, which is where that dropping stops.
    pub marker_offset: i64,
}

/// What closes a segment: the topic's own `segment.ms` and `segment.bytes`, as the
/// effective topic configuration states them.
#[derive(Debug, Clone, Copy)]
pub struct Segmenting {
    /// `segment.ms` — "this configuration controls the period of time after which Kafka
    /// will force the log to roll even if the segment file isn't full" ("Topic-Level
    /// Configs", Apache Kafka documentation).
    pub segment_ms: i64,
    /// `segment.bytes` — "this configuration controls the segment file size for the log"
    /// (same source).
    pub segment_bytes: usize,
}

impl Default for Segmenting {
    /// Apache Kafka's documented defaults for both keys: a week, and one gibibyte.
    fn default() -> Self {
        Self {
            segment_ms: 604_800_000,
            segment_bytes: 1_073_741_824,
        }
    }
}

impl PartitionLog {
    /// Append one record, handing back the offset it took.
    ///
    /// `segmenting` is what closes the log's active segment: a record appended past the
    /// topic's `segment.ms` or `segment.bytes` starts a new one, which is what makes the
    /// records before it sweepable at all ([`Self::expire`]).
    ///
    /// Bounded by [`MAX_RECORDS_PER_PARTITION`] and
    /// [`MAX_LOG_BYTES_PER_PARTITION`]: the oldest records go until both hold, which
    /// raises the log's start offset exactly as a retention sweep does.
    pub fn append(&mut self, record: StoredRecord, segmenting: Segmenting) -> i64 {
        let offset = self.next_offset;
        let bytes = record_bytes(&record);
        if self.rolls_at(&record, bytes, segmenting) {
            self.segment_base_offset = offset;
            self.segment_first_timestamp_ms = record.timestamp_ms;
            self.segment_bytes = 0;
        }
        if self.records.is_empty() && self.segment_bytes == 0 {
            self.segment_base_offset = offset;
            self.segment_first_timestamp_ms = record.timestamp_ms;
        }
        self.segment_bytes += bytes;
        self.retained_bytes += bytes;
        self.records.push_back(StoredRecord { offset, ..record });
        self.next_offset += 1;
        while self.records.len() > MAX_RECORDS_PER_PARTITION
            || (self.retained_bytes > MAX_LOG_BYTES_PER_PARTITION && self.records.len() > 1)
        {
            self.drop_oldest();
        }
        self.restate_log_start();
        offset
    }

    /// Whether appending `record` CLOSES the active segment and starts a new one: the
    /// record sits further than the topic's `segment.ms` past the timestamp the segment
    /// opened at, or it would take the segment past `segment.bytes`.
    ///
    /// A segment that holds nothing is not closed by the first record appended to it.
    fn rolls_at(&self, record: &StoredRecord, bytes: usize, segmenting: Segmenting) -> bool {
        if self.segment_bytes == 0 {
            return false;
        }
        record
            .timestamp_ms
            .saturating_sub(self.segment_first_timestamp_ms)
            > segmenting.segment_ms
            || self.segment_bytes.saturating_add(bytes) > segmenting.segment_bytes
    }

    /// Drop the oldest record the log holds, keeping the retained byte count with it.
    fn drop_oldest(&mut self) {
        if let Some(dropped) = self.records.pop_front() {
            self.retained_bytes = self.retained_bytes.saturating_sub(record_bytes(&dropped));
        }
    }

    /// The first offset a fetch can still read, after records have left the log.
    fn restate_log_start(&mut self) {
        self.log_start_offset = self
            .records
            .front()
            .map(|record| record.offset)
            .unwrap_or(self.next_offset);
    }

    /// Drop every record the topic's retention has aged out at `now_ms`: one older
    /// than `retention_ms` milliseconds whose SEGMENT the log has closed. `None` — or a
    /// negative value, which Apache Kafka documents as "no limit" — keeps every record.
    ///
    /// The removal was owed at the instant each such record aged out, whether or not
    /// anybody fetched, so materialising it on a read reports the log the clock
    /// already left behind rather than changing what a later caller sees.
    ///
    /// The records of the ACTIVE segment are never removed: Apache Kafka deletes a whole
    /// segment at a time and never the one it is appending to, so a record a producer has
    /// just written stays readable whatever timestamp it carries, and what ages out is the
    /// segments the log has closed behind it ([`Self::segment_base_offset`]).
    pub fn expire(&mut self, now_ms: i64, retention_ms: Option<i64>) {
        let Some(retention_ms) = retention_ms.filter(|retention| *retention >= 0) else {
            return;
        };
        let cutoff = now_ms.saturating_sub(retention_ms);
        while self.records.front().is_some_and(|record| {
            record.timestamp_ms < cutoff && record.offset < self.segment_base_offset
        }) {
            self.drop_oldest();
        }
        self.restate_log_start();
    }

    /// The offset a READ_COMMITTED consumer reads up to: the first offset of the oldest
    /// transaction still open in this partition, and the end of the log when none is.
    ///
    /// Apache Kafka's last stable offset — "the offset such that all records below it are
    /// decided": the records of an open transaction are in the log and may yet be
    /// aborted, so a consumer reading only committed records stops before the first of
    /// them.
    #[must_use]
    pub fn last_stable_offset(&self) -> i64 {
        self.open_transactions
            .values()
            .copied()
            .min()
            .unwrap_or(self.next_offset)
    }

    /// The transactions aborted in this partition that a fetch from `fetch_offset`
    /// reports: the ones whose marker the fetch can still reach, so a consumer is told
    /// about every abort that covers a record it may read.
    #[must_use]
    pub fn aborted_transactions(&self, fetch_offset: i64) -> Vec<AbortedTransaction> {
        self.aborted_transactions
            .iter()
            .filter(|aborted| aborted.marker_offset >= fetch_offset)
            .copied()
            .collect()
    }

    /// Note that the producer `producer_id` has written inside a transaction at `offset`,
    /// which is what makes the records from there on undecided until the transaction ends.
    ///
    /// Idempotent per transaction: the FIRST offset the producer wrote in it is the one
    /// kept, since that is where a read_committed consumer stops.
    fn begin_transaction(&mut self, producer_id: i64, offset: i64) {
        if self.open_transactions.len() >= MAX_OPEN_TRANSACTIONS_PER_PARTITION
            && !self.open_transactions.contains_key(&producer_id)
        {
            return;
        }
        self.open_transactions.entry(producer_id).or_insert(offset);
    }

    /// End the transaction the producer `producer_id` holds in this partition, appending
    /// the control batch that marks it — which takes an offset of its own, exactly as
    /// Apache Kafka's commit and abort markers do — and answering that offset.
    ///
    /// An ABORTED transaction is recorded so a fetch can report it: the records stay in
    /// the log, and a read_committed consumer drops them by the producer the batch names.
    pub fn end_transaction(
        &mut self,
        marker: StoredRecord,
        producer_id: i64,
        committed: bool,
        segmenting: Segmenting,
    ) -> i64 {
        let first_offset = self.open_transactions.remove(&producer_id);
        let marker_offset = self.append(marker, segmenting);
        if let Some(first_offset) = first_offset.filter(|_| !committed) {
            self.aborted_transactions.push_back(AbortedTransaction {
                producer_id,
                first_offset,
                marker_offset,
            });
        }
        self.forget_unreachable_aborts();
        marker_offset
    }

    /// Drop the record of every abort whose marker has left the log: the records it
    /// discarded are gone with it, so no fetch can read one.
    ///
    /// Bounded past that by [`MAX_ABORTED_TRANSACTIONS_PER_PARTITION`], which drops the
    /// oldest entry first — the same end of the log retention drops.
    fn forget_unreachable_aborts(&mut self) {
        let start = self.log_start_offset;
        while self
            .aborted_transactions
            .front()
            .is_some_and(|aborted| aborted.marker_offset < start)
            || self.aborted_transactions.len() > MAX_ABORTED_TRANSACTIONS_PER_PARTITION
        {
            self.aborted_transactions.pop_front();
        }
    }
}

/// The bytes one record's key, value and headers retain.
fn record_bytes(record: &StoredRecord) -> usize {
    record.key.as_ref().map_or(0, Vec::len)
        + record.value.as_ref().map_or(0, Vec::len)
        + header_bytes(&record.headers)
}

/// The bytes one record's headers retain: every key and every value of them, which are
/// part of the record a producer sent and of the one a fetch hands back.
pub fn header_bytes(headers: &RecordHeaders) -> usize {
    headers
        .iter()
        .map(|(key, value)| key.len() + value.as_ref().map_or(0, Vec::len))
        .sum()
}

/// How large a record batch a topic running `configuration` takes: its own
/// `max.message.bytes` ([`MAX_MESSAGE_BYTES_CONFIG`], "The largest record batch size
/// allowed by Kafka").
///
/// The TOPIC's value stands as it is written: the broker's `message.max.bytes` is
/// documented as the default that setting overrides ("This can be set per topic with the
/// topic level max.message.bytes config"), so a topic that raises its own limit takes a
/// batch the broker default alone would have refused, and one that narrows it refuses a
/// batch the default would have taken. A configuration that states no number leaves the
/// broker's own default standing ([`MAX_RECORD_BYTES`]).
///
/// The one ceiling over that is this endpoint's own: a batch is carried in a request
/// frame, and no frame past [`MAX_FRAME_BYTES`] is read at all — a CHOSEN process-safety
/// bound, not an Apache Kafka setting.
#[must_use]
pub fn max_message_bytes(configuration: &BTreeMap<String, String>) -> usize {
    configuration
        .get(MAX_MESSAGE_BYTES_CONFIG)
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(MAX_RECORD_BYTES)
        .min(MAX_FRAME_BYTES)
}

/// One ACCESS METHOD a cluster's brokers are reached over: the connection scheme a
/// client picks, over the network it arrives on — the cluster's own brokers, their
/// public (service-provided EIP) siblings, or their multi-VPC ones.
///
/// Amazon MSK publishes ONE PORT per access method, shared by every broker node of the
/// cluster ([`super::PORT_PLAINTEXT`], [`super::PORT_TLS`], [`super::PORT_SASL_SCRAM`],
/// [`super::PORT_SASL_IAM`] and their public and multi-VPC siblings), and tells its nodes
/// apart by the host each of them carries — so the port a client dials names the METHOD,
/// which is what every security-group rule, endpoint policy and firewall template written
/// per port depends on, and a sibling endpoint derived by swapping one method's port for
/// another's is an address the cluster really answers at. Published the same way here: one
/// socket per method, shared by every broker node of the cluster, and the pair published
/// for a node carries the HOST THIS EMULATOR ACCEPTS that method's connections at
/// ([`addressing::published_broker_host`]) on the method's one port — the node's own name
/// ([`addressing::broker_endpoint_host`]) is what `ListNodes` reports and what the DNS of the
/// cluster's client VPC answers, never a host a client is sent to dial. What a method
/// requires of
/// a client is its scheme's: the plaintext one encrypts nothing, the TLS one encrypts
/// and authenticates no client, and each SASL one requires the exchange its mechanism
/// defines before anything else is served. The PORT a client dials is the core's, not
/// MSK's: the core owns the socket and assigns its port, and the control plane
/// publishes the one it assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessPath {
    /// Unencrypted, unauthenticated access.
    Plaintext,
    /// TLS, with no SASL exchange.
    Tls,
    /// TLS plus SASL/SCRAM.
    SaslScram,
    /// TLS plus Amazon MSK's IAM access control exchange.
    SaslIam,
    /// The TLS scheme over the cluster's PUBLIC connectivity.
    PublicTls,
    /// The SASL/SCRAM scheme over the cluster's public connectivity.
    PublicSaslScram,
    /// The SASL/IAM scheme over the cluster's public connectivity.
    PublicSaslIam,
    /// The TLS scheme over the cluster's MULTI-VPC connectivity.
    VpcTls,
    /// The SASL/SCRAM scheme over the cluster's multi-VPC connectivity.
    VpcSaslScram,
    /// The SASL/IAM scheme over the cluster's multi-VPC connectivity.
    VpcSaslIam,
}

impl AccessPath {
    /// The SASL mechanisms a client of this method authenticates with — none for a
    /// scheme that authenticates no client, and for an IAM one both the exchange a Java
    /// client speaks and the `OAUTHBEARER` one every other client does.
    ///
    /// A method's mechanisms are its SCHEME's, whichever network it is reached over: the
    /// public and multi-VPC siblings of a scheme are the same brokers requiring the same
    /// exchange of a client.
    #[must_use]
    pub fn mechanisms(self) -> &'static [sasl::Mechanism] {
        match self {
            Self::Plaintext | Self::Tls | Self::PublicTls | Self::VpcTls => &[],
            Self::SaslScram | Self::PublicSaslScram | Self::VpcSaslScram => {
                &[sasl::Mechanism::ScramSha512]
            }
            Self::SaslIam | Self::PublicSaslIam | Self::VpcSaslIam => {
                &[sasl::Mechanism::AwsMskIam, sasl::Mechanism::OAuthBearer]
            }
        }
    }
}

/// The socket a cluster's BROKERS answer one ACCESS METHOD's connections on, and the
/// addresses the cluster's broker nodes are published at over it.
///
/// ONE socket per ACCESS METHOD, shared by every broker node of the cluster: a PORT is a
/// property of the METHOD, not of a node — which is what every security-group rule,
/// listener-to-mechanism mapping and client configuration written per port depends on.
/// Every pair published for the method carries the HOST THIS EMULATOR ANSWERS IT AT
/// ([`addressing::published_broker_host`]), because a published address is DIALLED as given
/// by a client that resolves nothing of this emulator's own naming: the socket the core
/// bound accepts connections at that host and at no other.
///
/// A node's own `b-<id>` label on the cluster's shared DNS name
/// ([`addressing::broker_endpoint_host`]) stays the node's IDENTITY — what `ListNodes`
/// reports, what the DNS of the cluster's client VPC answers
/// ([`crate::state::vpc_broker_names`]) and what the register of the planes this emulator
/// serves in process holds a record for ([`broker_of_node`]), for the in-process client that
/// resolves those names — and is never handed out as an address to dial. The socket answers
/// as the cluster's LEADING node, because a connection to a port carries no name to tell one
/// node of the method from another by.
///
/// The store OWNS the listener: dropping it closes its port and severs every
/// connection on it, so it must outlive every bootstrap string handed out — which is
/// as long as the cluster is in the registry.
pub struct ClusterEndpoint {
    /// The host this socket is dialled at — the one this emulator accepts the method's
    /// connections at, read through the shared reading of a listener's published address
    /// ([`addressing::published_broker_host`]). Every pair this endpoint publishes carries it,
    /// and it is kept with the socket, so every later read of the cluster's endpoints answers
    /// the address a client was already given.
    host: String,
    /// The ONE port this access method is published on — the port the core assigned its
    /// socket — shared by every broker node of the cluster.
    port: u16,
    /// Held only to keep the port open; the core owns the socket and its lifetime.
    _listener: ::emulator_server::ResourceListener,
    /// One entry per broker node this method publishes a pair for, in the order they were
    /// recorded.
    nodes: Vec<ServedNode>,
}

/// One broker node as an access method serves it: the node it is, the address of its
/// interface in the client VPC, and the records that make it reachable in process.
struct ServedNode {
    /// The broker node's id — the id it reports itself under in `Metadata`.
    id: i32,
    /// The address of the interface Amazon EC2 created for the node, where that interface
    /// was placed when the records below were made, and `None` while the node held none.
    address: Option<String>,
    /// The records that make this node reachable at the addresses it is published and named
    /// at by a client running in THIS process (`service_common::dialable_data_planes`) — the
    /// code of a Lambda function attached to the cluster's VPC, which is the one vantage
    /// point a VPC-only bootstrap address is reachable from. The node's own name and the
    /// address of its interface in the client VPC both answer as THIS node; dropped with the
    /// endpoint, so nothing resolves to a port that is closed.
    _dialable: Vec<::service_common::dialable_data_planes::OpenedPlanes>,
}

/// Written by hand rather than derived: a [`::emulator_server::ResourceListener`] is a
/// live socket and carries no `Debug`. What is diagnosable about the endpoint is the
/// addresses it announced.
impl std::fmt::Debug for ClusterEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ClusterEndpoint")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("nodes", &self.authorities())
            .finish()
    }
}

impl ClusterEndpoint {
    /// How many sockets this endpoint holds open: ONE, the access method's own, however many
    /// broker nodes it publishes over it.
    #[must_use]
    pub fn sockets(&self) -> usize {
        1
    }

    /// The `host:port` this endpoint is PUBLISHED at: the address this emulator ACCEPTS the
    /// method's connections at, on the one port the method is answered on.
    ///
    /// The only pair there is to hand out, for every node this endpoint publishes. A node's
    /// own name is its IDENTITY, not an address: resolving it needs the DNS of the cluster's
    /// client VPC or the register of the planes this emulator serves in process, and a client
    /// outside both resolves it nowhere — so no published pair carries it (the node keeps its
    /// own name in [`crate::state::BrokerNode::endpoint_host`], which `ListNodes` reports).
    #[must_use]
    pub fn published_authority(&self) -> String {
        ::service_common::data_plane_addressing::host_port_authority(&self.host, self.port)
    }

    /// The `host:port` the broker node `id` answers this access method on, or `None` for a
    /// node this endpoint publishes nothing for.
    #[must_use]
    pub fn authority_of(&self, id: i32) -> Option<String> {
        self.nodes
            .iter()
            .any(|node| node.id == id)
            .then(|| self.published_authority())
    }

    /// Every `host:port` this endpoint publishes, by the node each of them stands for, in
    /// node-id order: one per broker node, all of them the one address this method is
    /// answered at.
    #[must_use]
    pub fn authorities(&self) -> Vec<(i32, String)> {
        let published = self.published_authority();
        let mut ids: Vec<i32> = self.nodes.iter().map(|node| node.id).collect();
        ids.sort_unstable();
        ids.into_iter().map(|id| (id, published.clone())).collect()
    }

    /// The `host:port` a client that reads ONE address for this method dials: the pair of
    /// the first broker node it publishes, or — while it publishes none — the address the
    /// method is answered at, which is the same pair.
    #[must_use]
    pub fn authority(&self) -> String {
        self.authorities()
            .first()
            .map(|(_id, authority)| authority.clone())
            .unwrap_or_else(|| self.published_authority())
    }

    /// Whether this endpoint already publishes the broker node `id` at the interface
    /// address `address` it holds in the client VPC — so a node the cluster grew into, and a
    /// node whose interface was placed after the method's socket was opened, is the one that
    /// is given what it is missing ([`ensure_method_endpoint`]).
    fn covers(&self, id: i32, address: Option<&str>) -> bool {
        self.nodes
            .iter()
            .any(|node| node.id == id && node.address.as_deref() == address)
    }
}

/// The `host:port` pairs the cluster `cluster_arn` names answers `path` connections on:
/// ONE PAIR PER BROKER NODE of the cluster, every one of them the address this emulator
/// accepts that access method's connections at.
///
/// A bootstrap string "contains one or more hostname:port pairs" and "doesn't necessarily
/// include all of the brokers in the cluster" (`GetBootstrapBrokers`) — what a client
/// takes from it is WHERE TO BOOTSTRAP, so every pair of it has to lead to a broker this
/// emulator really answers the Apache Kafka wire protocol as, and there are as many entries as
/// the cluster holds broker nodes, which is what a client that sizes its connection pool, pins
/// a replication factor or fans out per broker counts. The PORT is the ACCESS METHOD's, shared
/// by every entry, and so is the HOST this emulator answers that method at
/// ([`ComAmazonawsKafkaKafkaState::broker_authorities`]): a client dials a pair as given, and
/// the socket the core bound accepts connections at that address and at no other.
///
/// The method's socket is opened on the first read of the cluster's endpoints and kept, so
/// every later read answers the address a client was already given — and a cluster that GREW
/// since that read, or whose nodes were given their interfaces later, is brought up to its own
/// node set on the next read ([`ensure_method_endpoint`]), so a node added later is published
/// at a pair of its own too.
///
/// `None` when no socket could be opened — the caller then answers with a modelled
/// error rather than announcing a broker list with an address nothing serves in it.
pub async fn ensure_cluster_endpoints<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    cluster_arn: &str,
    path: AccessPath,
) -> Option<Vec<String>> {
    let state = super::service_state(engine)?;
    // A socket is bound for a cluster this endpoint HOLDS, and for no other ARN: the key
    // comes from the request, so binding on a name nothing resolves would let one caller
    // grow the process's port and descriptor use without end. Read under ONE guard, taken
    // and dropped before the awaits below: a lock held across an await would make this
    // future non-`Send`.
    let admitted = state.lock().cluster_in(region, cluster_arn).is_some();
    if !admitted {
        return None;
    }
    ensure_method_endpoint(
        engine,
        ctx,
        ServedMethod {
            region,
            cluster_arn,
            path,
        },
        &state,
    )
    .await;
    // Read with the socket already open, so the addresses answered are ones already being
    // served when the caller publishes them: one pair per broker node the cluster holds.
    let announced = state
        .lock()
        .broker_authorities(region, cluster_arn, path)
        .filter(|published| !published.is_empty())
        .map(|published| published.into_iter().map(|(_node, pair)| pair).collect());
    announced
}

/// One broker node as it is PUBLISHED: its id, the name it answers at, and the address its
/// interface holds in the client VPC where Amazon EC2 assigned one
/// ([`ComAmazonawsKafkaKafkaState::published_nodes`]).
struct PublishedNode {
    /// The broker node's id, which is the node a connection to its name is answered as.
    id: i32,
    /// The node's own name ([`crate::state::BrokerNode::endpoint_host`]).
    host: String,
    /// The address of the interface this service placed for it, and `None` for a node holding
    /// none — such a node is recorded under its NAME alone, because there is no address of the
    /// account's network to record it at.
    address: Option<String>,
}

/// WHICH cluster's access method a record is being made for: the three values that pick one
/// endpoint out of the registry, passed together so the readings below take one subject rather
/// than three loose arguments.
#[derive(Debug, Clone, Copy)]
struct ServedMethod<'a> {
    /// The Region the cluster lives in.
    region: &'a str,
    /// The cluster's own ARN.
    cluster_arn: &'a str,
    /// The access method the record is for.
    path: AccessPath,
}

/// Every address ONE broker node of an endpoint is reachable at, all of them on `port`, the
/// one port its access method is published on: the node's OWN name, the address its interface
/// holds in the client VPC where Amazon EC2 assigned one, and — for the node the method's
/// socket answers as — the address the method is published at.
///
/// A node's own name first: that is the node's identity, answered as this node by the DNS of
/// the cluster's client VPC and by the register of the planes this emulator serves in process,
/// so an in-process client that resolves it reaches this node. The address inside the client
/// VPC is one Amazon EC2 assigned the interface this service created for the node, so it is
/// listed only where EC2 really answered with one: a client that resolves the node's name in
/// the VPC is told that address, and dialling it has to reach this node.
///
/// The address the method is PUBLISHED at is one of them for the LEADING node alone — the node
/// that socket answers as — since one address cannot stand for two nodes, and it is the only
/// address a cluster holding no broker node of its own (which has no per-node name) is
/// reachable at.
fn node_authorities(
    node: &PublishedNode,
    served_host: &str,
    port: u16,
    leading: bool,
) -> Vec<String> {
    let pair = |host: &str| ::service_common::data_plane_addressing::host_port_authority(host, port);
    let mut authorities = Vec::new();
    if !node.host.is_empty() {
        authorities.push(pair(&node.host));
    }
    if leading || node.host.is_empty() {
        authorities.push(pair(served_host));
    }
    if let Some(address) = node.address.as_deref() {
        authorities.push(pair(address));
    }
    authorities
}

/// Record ONE broker node as a plane an in-process client may open a connection to, under each
/// of the `authorities` it is reachable at ([`node_authorities`]).
///
/// "Amazon MSK brokers are only accessible from within the cluster's VPC", so the client that
/// reads a bootstrap address out of the control plane and dials it is often code this emulator
/// itself runs. The plane negotiates its encryption in band itself ([`wire::ClusterBroker`]),
/// reading byte 0 the way it does on the socket, so the record carries no upgrader of its own.
fn record_node_in_process<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    served_method: ServedMethod<'_>,
    state: &::engine::ServiceState<ComAmazonawsKafkaKafkaState>,
    planes: &::service_common::dialable_data_planes::DialablePlanes,
    node_id: i32,
    authorities: Vec<String>,
) -> ::service_common::dialable_data_planes::OpenedPlanes {
    let served = broker_of_node(
        engine,
        ctx,
        served_method.region,
        served_method.cluster_arn,
        served_method.path,
        node_id,
        state,
    );
    let plane = ::service_common::dialable_data_planes::served_in_process(served, None);
    planes.opening(authorities, SIGNING_NAME, &plane)
}

/// Give the access method `path` of the cluster `cluster_arn` the socket it is published on,
/// publish every broker node of the cluster over that one port, record a node whose interface
/// address has moved since at the address it holds now, and touch nothing else.
///
/// The method's socket is opened once and kept, so the port a client was handed never moves
/// under it — and the nodes published over it are the ones the cluster holds: a node the
/// cluster grew into ([`crate::state::Cluster::apply_broker_count_change`]) would otherwise
/// have no pair of its own at all, and a node whose interface was placed on a later read
/// ([`crate::state::broker_interfaces`]) would be resolved in the VPC to an address nothing in
/// this process answers as that node. This brings the endpoint level with the cluster's own
/// node set and does nothing for a node already published at the address it holds.
async fn ensure_method_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    served_method: ServedMethod<'_>,
    state: &::engine::ServiceState<ComAmazonawsKafkaKafkaState>,
) {
    let ServedMethod {
        region,
        cluster_arn,
        path,
    } = served_method;
    let key = (cluster_arn.to_string(), path);
    // The nodes this method publishes a pair for, read under ONE guard: the cluster's own
    // broker nodes, or — for a cluster that holds none, as MSK Serverless does, since it
    // provisions its brokers itself — the one node its single endpoint is to a client.
    let wanted: Vec<PublishedNode> = {
        let store = state.lock();
        let held = store.published_nodes(region, cluster_arn);
        match held.is_empty() {
            false => held,
            true => vec![PublishedNode {
                id: BROKER_NODE_ID,
                host: String::new(),
                address: None,
            }],
        }
    };
    // The node the method's own SOCKET answers as: the cluster's leading node, because a
    // connection to a port carries no name to tell one node of the method from another by.
    // Every node's own name is answered as that node in the register of the planes this
    // emulator serves in process, which is where a name can be told apart.
    let leading = wanted
        .iter()
        .map(|node| node.id)
        .min()
        .unwrap_or(BROKER_NODE_ID);
    // One socket per ACCESS METHOD, opened on the first read and kept: every broker node of
    // the cluster is published on its port.
    let open = state.lock().cluster_endpoints.contains_key(&key);
    if !open {
        open_method_socket(engine, ctx, served_method, state, leading).await;
    }
    for node in &wanted {
        // What this endpoint already publishes for the node, read under ONE guard taken and
        // dropped before the record below.
        let covered = state
            .lock()
            .cluster_endpoints
            .get(&key)
            .is_some_and(|held| held.covers(node.id, node.address.as_deref()));
        if covered {
            continue;
        }
        publish_node(engine, ctx, served_method, state, node, node.id == leading);
    }
}

/// Publish the broker node `node` over the socket its access method is answered on: under the
/// node's own name, and at the address its interface holds in the client VPC NOW, remembering
/// that address as the one it is recorded under.
///
/// `leading` says whether this is the node the method's socket itself answers as, which is the
/// node the address the core bound that socket at is recorded as too ([`node_authorities`]).
///
/// Does nothing for a method whose socket is not open: a node is published at an address this
/// process accepts connections at, or not published at all.
fn publish_node<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    served_method: ServedMethod<'_>,
    state: &::engine::ServiceState<ComAmazonawsKafkaKafkaState>,
    node: &PublishedNode,
    leading: bool,
) {
    let key = (served_method.cluster_arn.to_string(), served_method.path);
    // Where the method is answered, read under ONE guard taken and dropped before the record
    // below is made, as the one its socket was opened with was.
    let Some((served_host, port)) = ({
        let store = state.lock();
        store
            .cluster_endpoints
            .get(&key)
            .map(|endpoint| (endpoint.host.clone(), endpoint.port))
    }) else {
        return;
    };
    // The SAME broker answers that node's addresses for a client running in THIS process,
    // which is the one vantage point a VPC-only bootstrap address is reachable from: a record
    // under the node's OWN name — the host of the pair published for it — and under the
    // address its interface holds in the client VPC, so a client that took that node's pair,
    // or resolved its name through the DNS of the VPC, reaches that node rather than another.
    // The planes negotiate their encryption in band themselves ([`wire::ClusterBroker`]),
    // reading byte 0 the way they do on the socket, so the records carry no upgrader of their
    // own.
    let recorded = ::service_common::dialable_data_planes::DialablePlanes::of(engine).map(
        |planes| {
            record_node_in_process(
                engine,
                ctx,
                served_method,
                state,
                &planes,
                node.id,
                node_authorities(node, &served_host, port, leading),
            )
        },
    );
    let mut store = state.lock();
    let Some(endpoint) = store.cluster_endpoints.get_mut(&key) else {
        return;
    };
    match endpoint.nodes.iter_mut().find(|held| held.id == node.id) {
        // The node is published already and only the address its interface holds in the
        // client VPC has moved, so it is RECORDED at that address and keeps its pair: an
        // address a client was already handed never moves. A record the node was covered by
        // before is kept, because the register replaces an authority's record rather than
        // removing it, and dropping the older handle would withdraw nothing.
        Some(held) => {
            held.address = node.address.clone();
            held._dialable.extend(recorded);
        }
        None => endpoint.nodes.push(ServedNode {
            id: node.id,
            address: node.address.clone(),
            _dialable: recorded.into_iter().collect(),
        }),
    }
}

/// Open the ONE socket the brokers of the cluster `cluster_arn` answer `path` connections on,
/// answering as the node `leading`.
///
/// `None` when this service was mounted on an engine with no listener surface, when this
/// emulator already holds [`MAX_BROKER_SOCKETS`] broker sockets, or when the core could not
/// bind — the caller then publishes nothing for the method rather than an address nothing
/// serves.
///
/// Idempotent: the first socket opened for a method is kept, so every later
/// `GetBootstrapBrokers` answers the same port for it and a client may key a connection on
/// that pair. It is released when the cluster leaves the registry
/// ([`ComAmazonawsKafkaKafkaState::unregister_cluster`]), which closes the port.
async fn open_method_socket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    served_method: ServedMethod<'_>,
    state: &::engine::ServiceState<ComAmazonawsKafkaKafkaState>,
    leading: i32,
) -> Option<()> {
    let ServedMethod {
        region,
        cluster_arn,
        path,
    } = served_method;
    let key = (cluster_arn.to_string(), path);
    // Past the process's ceiling nothing more is opened: the methods already answered keep
    // their ports, and a cluster that publishes no string for a method is TRACED, so a client
    // holding none is not left with a silence to explain.
    let sockets_held = state.lock().broker_sockets_held();
    if sockets_held >= MAX_BROKER_SOCKETS {
        ::tracing::warn!(
            %cluster_arn,
            ?path,
            sockets_held,
            ceiling = MAX_BROKER_SOCKETS,
            "this emulator holds its ceiling of Apache Kafka broker sockets, so this \
             cluster's access method is published at no address at all"
        );
        return None;
    }
    let listeners = (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()?
        .listeners();
    // WHICH broker node answers here: the cluster's leading node, since a connection to this
    // port carries no name to tell one node of the method from another by — the id the socket
    // reports itself under in `Metadata` and as the coordinator of a group it holds. Every
    // node of a cluster here reads and writes the same log, so the node a connection lands on
    // decides the identity it is answered with.
    let served = broker_of_node(engine, ctx, region, cluster_arn, path, leading, state);
    let listener = listeners
        .tcp_plaintext(::service_common::dialable_data_planes::SharedHandler(
            ::std::sync::Arc::clone(&served),
        ))
        .await
        .ok()?;
    let authority = ::service_common::data_plane_addressing::listener_authority(&listener);
    let port = listener.port();
    // The host this method is PUBLISHED at: the address the socket the core just bound accepts
    // connections at, through the one shared reading of a listener's published address
    // ([`addressing::published_broker_host`]) — the caller dials a published pair as given, so
    // it carries the address this emulator answers and never a name only this process resolves.
    let host = addressing::published_broker_host(&listener, ctx);

    let mut store = state.lock();
    // Another call may have opened one for this method while this was binding; keep the first,
    // so an announced address never moves under a client. Dropping the loser closes its port.
    if store.cluster_endpoints.contains_key(&key) {
        return Some(());
    }
    // The ceiling is re-read under the write lock, so concurrent calls cannot carry the
    // process past it between the check above and this insert.
    if store.broker_sockets_held() >= MAX_BROKER_SOCKETS {
        return None;
    }
    store.cluster_endpoints.insert(
        key,
        ClusterEndpoint {
            host,
            port,
            _listener: listener,
            nodes: Vec::new(),
        },
    );
    ::tracing::info!(
        %cluster_arn,
        %authority,
        ?path,
        leading,
        port,
        "opened a cluster's Apache Kafka endpoint for an access method"
    );
    Some(())
}

/// The broker a cluster's access method answers as, over this service's own
/// store.
///
/// The same broker answers at BOTH ends of a published address: the socket the core
/// accepts a client's connections on, and the connections an IN-PROCESS client of this
/// emulator opens to the address `GetBootstrapBrokers` publishes
/// (`service_common::dialable_data_planes`). A bootstrap address of a cluster in a VPC is
/// reachable only from inside that VPC, so the client that reads it out of the control
/// plane and dials it is code this emulator itself runs — a function attached to that VPC
/// — and both ends are the same broker over the same log.
fn broker_of_node<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    cluster_arn: &str,
    path: AccessPath,
    node_id: i32,
    state: &::engine::ServiceState<ComAmazonawsKafkaKafkaState>,
) -> ::std::sync::Arc<wire::ClusterBroker> {
    let upgrader = (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .and_then(|engine| engine.listeners().tls_upgrader().ok());
    ::std::sync::Arc::new(wire::ClusterBroker::new(
        wire::ServedNode {
            cluster_arn: cluster_arn.to_string(),
            region: region.to_string(),
            path,
            // WHICH broker node of the cluster answers here, which is the node a client
            // reaching this address is talking to: the id it reports itself under in
            // `Metadata` and as the coordinator of a group it holds. Each node of a method
            // owns a socket of its own, so this is the node that socket is published for.
            node_id,
        },
        state.clone(),
        // The core's own TLS server, for a client that dialled one of the
        // encrypted paths. A core that cannot prepare one leaves this `None`, and
        // such a client is then dropped at its first byte rather than answered in
        // the clear.
        upgrader,
        ctx.callback().clone(),
        // Where a connection's IAM permissions are read from: the stores
        // themselves, so a policy written after this socket was opened is in force
        // on the next connection ([`iam_access`]).
        iam_access::PolicySource::of_engine(engine),
    ))
}

/// The most Apache Kafka broker sockets this emulator holds open at once, across every
/// cluster and access method.
///
/// CHOSEN as a process-safety bound, not an Amazon MSK limit: each socket holds its file
/// descriptor for as long as its cluster is in the registry, and how many clusters a caller
/// creates — and how many access methods it gives each of them — is the caller's choice. One
/// socket is opened per ACCESS METHOD a cluster enables, whatever its broker count, so a
/// cluster of the shape an emulator is driven with (one or two methods) holds a couple, while
/// a cluster enabling every method the model admits holds ten. Past the ceiling nothing more
/// is opened: the methods already answered keep the addresses they were published at, the
/// method that was skipped is traced, and the cluster publishes the methods that are served —
/// which is the bound doing its job. A process-wide descriptor budget is commonly
/// 1024 in total, so a higher ceiling here would spend the host's descriptors rather than
/// this emulator's own.
pub const MAX_BROKER_SOCKETS: usize = 512;

impl ComAmazonawsKafkaKafkaState {
    /// Every broker node the cluster `cluster_arn` PUBLISHES, in the order the record holds
    /// them: its id, its own name and the address of the interface this service placed for it
    /// in the client VPC, where Amazon EC2 assigned one.
    ///
    /// The ONE reading the in-process records of an endpoint are made from
    /// ([`record_node_in_process`]), so a node is recorded under the very name the bootstrap
    /// string carries for it.
    fn published_nodes(&self, region: &str, cluster_arn: &str) -> Vec<PublishedNode> {
        self.cluster_in(region, cluster_arn)
            .map(|cluster| {
                cluster
                    .brokers
                    .iter()
                    .map(|broker| PublishedNode {
                        id: broker.id,
                        host: broker.endpoint_host.clone(),
                        address: broker
                            .interface_in_client_vpc()
                            .then(|| broker.client_vpc_ip_address.clone()),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The broker node ids the cluster `cluster_arn` reports to a client, in id order:
    /// its own broker nodes, and the one node a cluster that publishes none stands
    /// behind ([`BROKER_NODE_ID`]).
    pub fn broker_node_ids(&self, region: &str, cluster_arn: &str) -> Vec<i32> {
        let mut held: Vec<i32> = self
            .cluster_in(region, cluster_arn)
            .map(|cluster| cluster.brokers.iter().map(|broker| broker.id).collect())
            .unwrap_or_default();
        held.sort_unstable();
        match held.is_empty() {
            true => vec![BROKER_NODE_ID],
            false => held,
        }
    }

    /// How many Apache Kafka broker sockets this emulator is holding open: one per access
    /// method of every cluster in the registry, which is what the process's ceiling is read
    /// against ([`MAX_BROKER_SOCKETS`]).
    fn broker_sockets_held(&self) -> usize {
        self.cluster_endpoints.values().map(ClusterEndpoint::sockets).sum()
    }

    /// The `host:port` the brokers of the cluster `cluster_arn` are published at for
    /// `path`: ONE pair per broker node the cluster holds, in node-id order, every one of them
    /// the address this emulator ACCEPTS that access method's connections at, on the ONE port
    /// the method is answered on.
    ///
    /// Amazon MSK publishes a cluster's nodes by NAME — each node's own `b-<id>` label on the
    /// one cluster DNS name every node shares ([`crate::state::BrokerNode::endpoint_host`]),
    /// which is what `ListNodes` reports and what the DNS of the cluster's client VPC answers
    /// ([`crate::state::vpc_broker_names`]) — and shares one port per method across them. This
    /// emulator keeps those names as the nodes' IDENTITY and publishes the ADDRESS it answers
    /// at: a published pair is dialled exactly as given, by a client that may resolve no name
    /// of this emulator's own, and the socket the core bound for the method accepts connections
    /// at that one address — so a pair carrying a name nothing outside this process resolves
    /// would reach no broker at all. A port still names the ACCESS METHOD, which is what a
    /// security-group rule or a client configuration written per port reads off it.
    ///
    /// A cluster that holds no broker node of its OWN — MSK Serverless provisions them itself —
    /// stands behind one endpoint with no per-node name, published at the address the core
    /// bound its socket at ([`ClusterEndpoint::authority`]).
    ///
    /// A node not published yet is left out rather than published at an address nothing
    /// serves: a bootstrap string "doesn't necessarily include all of the brokers in
    /// the cluster" (`GetBootstrapBrokers`).
    ///
    /// Empty — rather than `None` — for a cluster whose method has no socket open yet: the
    /// cluster is in the registry, it simply publishes nothing so far.
    ///
    /// `None` for a cluster this Region holds no record of: there is no address to report
    /// for an ARN it does not hold, even while the socket of a cluster of that name
    /// elsewhere is open.
    #[must_use]
    pub fn broker_authorities(
        &self,
        region: &str,
        cluster_arn: &str,
        path: AccessPath,
    ) -> Option<Vec<(i32, String)>> {
        // Asked of the cluster this Region holds, so an ARN it does not hold reports nothing.
        let cluster = self.cluster_in(region, cluster_arn)?;
        let Some(endpoint) = self.cluster_endpoints.get(&(cluster_arn.to_string(), path)) else {
            return Some(Vec::new());
        };
        // One pair per broker node the cluster holds, in node-id order: the address this
        // emulator answers the method at, on the method's one port.
        let mut published: Vec<(i32, String)> = cluster
            .brokers
            .iter()
            .filter_map(|broker| {
                endpoint
                    .authority_of(broker.id)
                    .map(|authority| (broker.id, authority))
            })
            .collect();
        published.sort_by_key(|(node_id, _)| *node_id);
        if published.is_empty() {
            // The one node a cluster that holds none of its own stands behind
            // ([`Self::broker_node_ids`]): there is no per-node socket for it, so what it
            // publishes is the address the endpoint is answered at.
            published.push((BROKER_NODE_ID, endpoint.authority()));
        }
        Some(published)
    }

    /// The `host:port` the broker node `node_id` of the cluster `cluster_arn` is published at
    /// for `path` — the address this emulator answers that method at
    /// ([`Self::broker_authorities`]), which is what a client that is sent to THAT node dials;
    /// the node it reaches there is the one the connection is answered as.
    ///
    /// `None` for a cluster this Region holds no record of, or a node the method publishes
    /// nothing for: there is no address to report for either.
    #[must_use]
    pub fn broker_authority_of_node(
        &self,
        region: &str,
        cluster_arn: &str,
        path: AccessPath,
        node_id: i32,
    ) -> Option<String> {
        self.cluster_in(region, cluster_arn)?;
        self.cluster_endpoints
            .get(&(cluster_arn.to_string(), path))
            .and_then(|endpoint| endpoint.authority_of(node_id))
    }

    /// The `host:port` a client BOOTSTRAPS the access method `path` of the cluster
    /// `cluster_arn` at: the pair the cluster's FIRST broker node is published at for that
    /// method ([`Self::broker_authorities`]), which is the one a client that reads a single
    /// pair dials.
    ///
    /// One of the cluster's own published pairs rather than any other address, because that is
    /// what a client is told to dial: a reader that hands back a single address for a method
    /// hands back one of the addresses the bootstrap string for that method carries. A cluster
    /// that holds no broker node of its own publishes the address the core bound its socket at,
    /// which is then the one address there is to report.
    ///
    /// `None` for a cluster this Region holds no record of, or an access method whose socket
    /// is not open — there is no address to report for either.
    #[must_use]
    pub fn broker_authority(
        &self,
        region: &str,
        cluster_arn: &str,
        path: AccessPath,
    ) -> Option<String> {
        let published = self.broker_authorities(region, cluster_arn, path)?;
        published
            .first()
            .map(|(_node_id, pair)| pair.clone())
            .or_else(|| {
                self.cluster_endpoints
                    .get(&(cluster_arn.to_string(), path))
                    .map(ClusterEndpoint::authority)
            })
    }
}

/// A topic's configuration as the data plane reads it: the entries the topic SETS, and
/// the effective values those entries make over Apache Kafka's documented defaults.
///
/// Both halves, because a client that asks a broker for a topic's configuration is
/// told which values the topic carries and which are the broker's defaults.
#[derive(Debug, Clone, Default)]
pub struct DataPlaneTopicConfiguration {
    /// Every entry in force, whether the topic set it or it is a default.
    pub effective: BTreeMap<String, String>,
    /// Only the entries the topic's own `Configs` set.
    pub set: BTreeMap<String, String>,
}

/// The topic-level configuration a topic runs with: the entries its `Configs` sets,
/// over Apache Kafka's documented defaults ([`TOPIC_CONFIG_DEFAULTS`]).
///
/// `Configs` is "a Base64 topic configuration string" (`DescribeTopic$Configs`), and
/// what that string carries is a topic configuration: a JSON object of entries, or the
/// `name=value` lines a Kafka configuration file is written in. Both are read, so a
/// client's configuration is reported back whichever form it sent.
pub fn topic_configuration(configs: Option<&str>) -> DataPlaneTopicConfiguration {
    let set = submitted_topic_configuration(configs);
    let mut effective: BTreeMap<String, String> = TOPIC_CONFIG_DEFAULTS
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    effective.extend(set.clone());
    DataPlaneTopicConfiguration { effective, set }
}

/// Only the entries a topic's `Configs` SET, with no default under them — what a
/// reader that has to tell a configured value from a default reads.
pub fn submitted_topic_configuration(configs: Option<&str>) -> BTreeMap<String, String> {
    let Some(encoded) = configs else {
        return BTreeMap::new();
    };
    let Ok(decoded) = ::aws_smithy_types::base64::decode(encoded) else {
        return BTreeMap::new();
    };
    // A JSON object of entries, the form a client that sets topic configuration
    // through this API sends.
    if let Ok(::serde_json::Value::Object(object)) =
        ::serde_json::from_slice::<::serde_json::Value>(&decoded)
    {
        return object
            .into_iter()
            .map(|(name, value)| {
                let rendered = match value {
                    ::serde_json::Value::String(text) => text,
                    other => other.to_string(),
                };
                (name, rendered)
            })
            .collect();
    }
    // Otherwise the `name=value` lines of a Kafka configuration file, read by the
    // same reader this service reads a configuration's `server.properties` with.
    ::java_properties::read(decoded.as_slice())
        .map(|read| read.into_iter().collect())
        .unwrap_or_default()
}

/// How long the topic keeps a record, from its configuration: `retention.ms` as a
/// number of milliseconds. `None` when the configuration does not set a readable
/// one, and a negative value is Apache Kafka's "no limit".
pub fn retention_ms(configuration: &BTreeMap<String, String>) -> Option<i64> {
    configuration
        .get(RETENTION_MS_CONFIG)
        .and_then(|value| value.trim().parse::<i64>().ok())
}

/// What closes a partition's active segment for a topic running `configuration`: its own
/// `segment.ms` and `segment.bytes`, each falling back to Apache Kafka's documented
/// default when the topic does not set a readable one ([`Segmenting::default`]).
pub fn segmenting_of(configuration: &BTreeMap<String, String>) -> Segmenting {
    let defaults = Segmenting::default();
    Segmenting {
        segment_ms: configuration
            .get(SEGMENT_MS_CONFIG)
            .and_then(|value| value.trim().parse::<i64>().ok())
            .filter(|stated| *stated >= 0)
            .unwrap_or(defaults.segment_ms),
        segment_bytes: configuration
            .get(SEGMENT_BYTES_CONFIG)
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(defaults.segment_bytes),
    }
}

/// Epoch milliseconds at `now`, the unit a Kafka record's timestamp is in.
pub fn epoch_millis(now: SystemTime) -> i64 {
    now.duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// What a partition read or write could not be served for: the Apache Kafka error
/// code the response carries for it.
///
/// The codes are the protocol's own
/// ([`::kafka_protocol::ResponseError`]): a client branches on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionRefusal {
    /// The cluster holds no such topic, or the topic has no such partition:
    /// `UNKNOWN_TOPIC_OR_PARTITION`.
    UnknownTopicOrPartition,
    /// The record is larger than the topic's `max.message.bytes`:
    /// `MESSAGE_TOO_LARGE`.
    MessageTooLarge,
    /// The fetch asked for an offset outside the log: `OFFSET_OUT_OF_RANGE`.
    OffsetOutOfRange,
    /// The batch was written by a transactional producer another has taken its
    /// transactional id over from, so the epoch it wrote under is not the one in force:
    /// `INVALID_PRODUCER_EPOCH`.
    InvalidProducerEpoch,
}

impl PartitionRefusal {
    /// The protocol error code a response reports this refusal under.
    #[must_use]
    pub fn code(self) -> i16 {
        match self {
            Self::UnknownTopicOrPartition => {
                ::kafka_protocol::ResponseError::UnknownTopicOrPartition.code()
            }
            Self::MessageTooLarge => ::kafka_protocol::ResponseError::MessageTooLarge.code(),
            Self::OffsetOutOfRange => ::kafka_protocol::ResponseError::OffsetOutOfRange.code(),
            Self::InvalidProducerEpoch => {
                ::kafka_protocol::ResponseError::InvalidProducerEpoch.code()
            }
        }
    }
}

/// One topic of a cluster as the data plane reports it: its name, the partitions this
/// endpoint serves for it, and how many brokers each of those partitions is placed on.
#[derive(Debug, Clone)]
pub struct DataPlaneTopic {
    /// The topic's name.
    pub name: String,
    /// How many partitions it has.
    pub partitions: i32,
    /// How many replicas each partition is placed on: the topic's replication factor,
    /// which is what a client reads back as the partition's replica set.
    pub replication_factor: i32,
}

/// Where an in-process CONSUMER of this cluster has got to in one partition, as it commits
/// that position ([`ComAmazonawsKafkaKafkaState::data_plane_commit_offset`]): the group it
/// consumes as and the member it is of that group, the partition it read, and the offset it
/// reads FROM next — which is what a committed offset is.
#[derive(Debug, Clone, Copy)]
pub struct CommittedPosition<'a> {
    /// The group the position belongs to: `GroupId` as a client of that group names it.
    pub group_id: &'a str,
    /// The member of that group the commit speaks for, and `""` for a client that stores
    /// offsets in the group without joining it.
    pub member_id: &'a str,
    /// The topic and partition the position is in.
    pub topic: &'a str,
    /// See [`Self::topic`].
    pub partition: i32,
    /// The offset the group reads from next.
    pub next_offset: i64,
}

/// What an accepted produce of one partition answers: where the records landed, and the
/// instant the BROKER stamped them at for a topic that stamps its records itself.
#[derive(Debug, Clone, Copy)]
pub struct Appended {
    /// The offset the first appended record took.
    pub base_offset: i64,
    /// The instant the broker stamped the batch at, for a topic whose
    /// `message.timestamp.type` is [`LOG_APPEND_TIME`] — and `None` for a topic that
    /// keeps the producer's own timestamps, which is what the acknowledgement of a
    /// produce to such a topic carries no append time for.
    pub log_append_time_ms: Option<i64>,
}

/// What a fetch of one partition answers: the records it read and where the log
/// begins and ends.
#[derive(Debug, Clone)]
pub struct FetchedPartition {
    /// The records from the requested offset on, oldest first.
    pub records: Vec<StoredRecord>,
    /// The offset the next produced record will take, which is the partition's high
    /// watermark.
    pub high_watermark: i64,
    /// The offset every record below which is DECIDED: the first offset of the oldest
    /// transaction nothing has committed or aborted yet, and the high watermark when
    /// there is none ([`PartitionLog::last_stable_offset`]).
    pub last_stable_offset: i64,
    /// The transactions aborted in this partition that this read covers, which is what a
    /// read_committed consumer drops the records of.
    pub aborted: Vec<AbortedTransaction>,
    /// The offset through which this read's LEADING records are ones no consumer is
    /// given — a transaction control batch, or a record an abort discarded — and `None`
    /// where the read begins with a record it surfaces.
    ///
    /// Filled in for a consumer of THIS process, which keeps its own position and is
    /// handed the records a client library would surface ([`ComAmazonawsKafkaKafkaState::data_plane_fetch`]):
    /// such a reader must move past a window made of records nobody is given, exactly as a
    /// client library moves its position past a control batch, rather than reading the
    /// same window again without end. A protocol client does its own filtering and is
    /// answered every record, so nothing is withheld from it and this is `None`.
    pub undelivered_through: Option<i64>,
    /// The first offset still readable.
    pub log_start_offset: i64,
    /// The codec the topic keeps its records in, from its own `compression.type`:
    /// `None` for a topic that keeps the codec the PRODUCER chose, which is that
    /// setting's default value (`producer`).
    pub codec: Option<RecordCodec>,
}

impl FetchedPartition {
    /// The records of this read a COMMITTED reader is given: the ones no aborted
    /// transaction discarded, with the transaction control batches left out.
    ///
    /// What a client library surfaces to its caller under `read_committed`: a control
    /// batch is the protocol's own marker and no record of the topic, and a record
    /// written inside a transaction an `ABORT` marker ended is one the transaction threw
    /// away — recognised, as a client recognises it, by the PRODUCER the batch names and
    /// the span the abort covers.
    #[must_use]
    pub fn committed_records(&self) -> Vec<StoredRecord> {
        self.records
            .iter()
            .filter(|record| self.surfaced(record))
            .cloned()
            .collect()
    }

    /// The offset through which the records at the HEAD of this read are ones no consumer
    /// is given, and `None` where the first record of it is surfaced
    /// ([`Self::undelivered_through`]).
    #[must_use]
    pub fn undelivered_prefix(&self) -> Option<i64> {
        self.records
            .iter()
            .take_while(|record| !self.surfaced(record))
            .map(|record| record.offset)
            .last()
    }

    /// Whether one record of this read is one a committed reader is GIVEN: a control
    /// batch is the protocol's own marker and no record of the topic, and a record
    /// written inside a transaction an `ABORT` marker ended is one the transaction threw
    /// away — recognised, as a client recognises it, by the PRODUCER the batch names and
    /// the span the abort covers.
    fn surfaced(&self, record: &StoredRecord) -> bool {
        let Some(producer) = record.producer else {
            return true;
        };
        !producer.control
            && !self.aborted.iter().any(|aborted| {
                aborted.producer_id == producer.id
                    && (aborted.first_offset..aborted.marker_offset).contains(&record.offset)
            })
    }
}

/// What one read of a partition ASKS FOR: where it starts, how many records at most, and
/// the isolation level it reads at. One value rather than three parameters, so what a read
/// wants travels as a whole.
#[derive(Debug, Clone, Copy)]
pub struct PartitionRead {
    /// The offset the read starts at.
    pub fetch_offset: i64,
    /// The most records it answers.
    pub max_records: usize,
    /// The isolation level it reads at.
    pub isolation: Isolation,
}

/// The ISOLATION LEVEL a read is made at (Apache Kafka's `Fetch` and `ListOffsets`): a
/// `read_uncommitted` reader is given every record in the log, and a `read_committed` one
/// only what is DECIDED — nothing from a transaction that has neither committed nor
/// aborted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Isolation {
    /// Every record the log holds, whatever transaction wrote it: the level the protocol
    /// states as `0`, and what a client that asks for none reads.
    #[default]
    ReadUncommitted,
    /// Only the records below the partition's last stable offset: the level the protocol
    /// states as `1`.
    ReadCommitted,
}

impl Isolation {
    /// The level a request's `IsolationLevel` names (Apache Kafka: `0` is
    /// read_uncommitted and `1` read_committed; a version that carries none reads as the
    /// default, which is read_uncommitted).
    #[must_use]
    pub fn of_request(isolation_level: i8) -> Self {
        match isolation_level {
            ISOLATION_LEVEL_READ_COMMITTED => Self::ReadCommitted,
            _ => Self::ReadUncommitted,
        }
    }
}

/// The value a request states to read only COMMITTED records with (Apache Kafka
/// protocol, `IsolationLevel`).
const ISOLATION_LEVEL_READ_COMMITTED: i8 = 1;

impl ComAmazonawsKafkaKafkaState {
    /// The topic `topic` of the cluster `cluster_arn`, as a reader at `now` sees it —
    /// the one derivation every topic reader of this service answers from, so the data
    /// plane and `DescribeTopic` cannot disagree about which topics a cluster has.
    fn data_plane_topic(&mut self, cluster_arn: &str, topic: &str, now: SystemTime) -> Option<Topic> {
        self.observable_topic_in(cluster_arn, topic, now)
    }

    /// The topics of the cluster `cluster_arn` a client's `Metadata` reports, each with
    /// the number of partitions this endpoint serves for it — the topic's own count,
    /// bounded by [`MAX_PARTITIONS_PER_TOPIC`] so one topic cannot size the answer — and
    /// the number of replicas each of those partitions is placed on, which is the
    /// topic's own replication factor.
    pub fn data_plane_topics(
        &mut self,
        cluster_arn: &str,
        now: SystemTime,
    ) -> Vec<DataPlaneTopic> {
        self.observable_topics_in(cluster_arn, now)
            .into_iter()
            .map(|(name, topic)| DataPlaneTopic {
                name,
                partitions: topic.partition_count.clamp(1, MAX_PARTITIONS_PER_TOPIC),
                replication_factor: topic.replication_factor.max(1),
            })
            .collect()
    }

    /// The configuration the topic `topic` runs with, over Apache Kafka's defaults, or
    /// `None` when the cluster holds no such topic.
    pub fn data_plane_topic_configuration(
        &mut self,
        cluster_arn: &str,
        topic: &str,
        now: SystemTime,
    ) -> Option<DataPlaneTopicConfiguration> {
        let topic = self.data_plane_topic(cluster_arn, topic, now)?;
        Some(topic_configuration(topic.configs.as_deref()))
    }

    /// Append `records` to one partition of one topic, handing back the offset the
    /// first of them took and the instant the broker stamped them at, for a topic that
    /// stamps its records itself ([`LOG_APPEND_TIME`]) — which is what a producer is
    /// acknowledged with, since on such a topic the timestamp it sent is not the one the
    /// record carries.
    ///
    /// Refused for a topic the cluster does not hold, a partition the topic does not
    /// have, and a batch past the topic's `max.message.bytes`
    /// ([`max_message_bytes`]) — the same conditions a broker refuses a produce for.
    pub fn data_plane_produce(
        &mut self,
        cluster_arn: &str,
        topic: &str,
        partition: i32,
        records: Vec<SubmittedRecord>,
        now: SystemTime,
    ) -> Result<Appended, PartitionRefusal> {
        let configuration = self
            .data_plane_topic_configuration(cluster_arn, topic, now)
            .ok_or(PartitionRefusal::UnknownTopicOrPartition)?
            .effective;
        let held = self
            .data_plane_topic(cluster_arn, topic, now)
            .ok_or(PartitionRefusal::UnknownTopicOrPartition)?;
        if partition < 0 || partition >= held.partition_count.clamp(1, MAX_PARTITIONS_PER_TOPIC) {
            return Err(PartitionRefusal::UnknownTopicOrPartition);
        }
        // How large a batch this TOPIC takes, which is what the produce is measured
        // against: the records of one produce travel as one record batch, so the bytes of
        // the whole batch are compared with the limit — a single record past it carries the
        // batch past it on its own. What is counted is the bytes the records THEMSELVES
        // carry (key, value and headers), since that is what this endpoint holds; the
        // batch's own framing adds tens of bytes on top of them, so a batch admitted here
        // within a few dozen bytes of the limit is one Apache Kafka's own count could put
        // just past it.
        let limit = max_message_bytes(&configuration);
        let mut batch = 0usize;
        for record in &records {
            batch = batch.saturating_add(
                record.key.as_ref().map_or(0, Vec::len)
                    + record.value.as_ref().map_or(0, Vec::len)
                    + header_bytes(&record.headers),
            );
            if batch > limit {
                return Err(PartitionRefusal::MessageTooLarge);
            }
        }
        // Whose clock stamps the record: the topic's `message.timestamp.type`. A topic
        // that keeps `LogAppendTime` replaces every producer timestamp with the instant
        // the broker appended the record, and reports the record as carrying that kind
        // of timestamp ("Topic-Level Configs", Apache Kafka documentation).
        let log_append_time = configuration
            .get(MESSAGE_TIMESTAMP_TYPE_CONFIG)
            .is_some_and(|value| value.trim() == LOG_APPEND_TIME);
        let now_ms = epoch_millis(now);
        // What closes the log's active segment, which is what makes the records before it
        // sweepable: the topic's own `segment.ms` and `segment.bytes`.
        let segmenting = segmenting_of(&configuration);
        // The TRANSACTION a transactional batch is part of: its records are in the log
        // from here on, and whether they ever become visible to a read_committed consumer
        // is not decided until the transaction ends ([`PartitionLog::last_stable_offset`]).
        let transactional = records
            .first()
            .and_then(|record| record.producer)
            .filter(|producer| producer.transactional);
        // A producer whose transactional id another producer has taken over writes under
        // an epoch that is no longer in force, and a broker appends nothing for it: the
        // records of the producer now holding that id are the ones the transaction's
        // marker decides ([`transactions`]).
        if transactional.is_some_and(|producer| transactions::fenced(self, cluster_arn, producer)) {
            return Err(PartitionRefusal::InvalidProducerEpoch);
        }
        let log = self
            .partition_logs
            .entry((cluster_arn.to_string(), topic.to_string(), partition))
            .or_default();
        let base = log.next_offset;
        if let Some(producer) = transactional {
            log.begin_transaction(producer.id, base);
        }
        for record in records {
            let stamped = match log_append_time || record.timestamp_ms <= 0 {
                // A producer that sends no timestamp has the broker stamp the record
                // with the instant it was appended, which is also what a topic keeping
                // `LogAppendTime` does to every record. A message in a format that
                // carries no timestamp states `-1` for it, and a value at or before the
                // epoch is no instant a producer set either, so both are the broker's to
                // stamp.
                true => now_ms,
                false => record.timestamp_ms,
            };
            log.append(
                StoredRecord {
                    offset: 0,
                    timestamp_ms: stamped,
                    log_append_time,
                    key: record.key,
                    value: record.value,
                    headers: record.headers,
                    codec: record.codec,
                    producer: record.producer,
                },
                segmenting,
            );
        }
        Ok(Appended {
            base_offset: base,
            log_append_time_ms: log_append_time.then_some(now_ms),
        })
    }

    /// Read one partition from `at.fetch_offset` on, with the records the topic's
    /// retention has aged out already gone, as an in-process CONSUMER of this cluster
    /// reads it — an event source mapping of the Lambda emulator.
    ///
    /// Such a consumer is handed the records a client library would surface to it, so
    /// what it reads is what a READ_COMMITTED client reads once its own filtering has
    /// run: the transaction control batches the protocol carries are not records of
    /// anybody's topic, and an aborted record is one no committed reader is given
    /// ([`FetchedPartition::committed_records`]).
    ///
    /// The read also reports how far it got PAST the records it surfaced none of
    /// ([`FetchedPartition::undelivered_through`]), because a consumer of this plane
    /// keeps its own position: a client library moves past a control batch and an
    /// aborted record, so a reader handed an empty batch out of a window made of them
    /// must be able to move past that window instead of reading it again without end.
    pub fn data_plane_fetch(
        &mut self,
        cluster_arn: &str,
        topic: &str,
        partition: i32,
        fetch_offset: i64,
        max_records: usize,
        now: SystemTime,
    ) -> Result<FetchedPartition, PartitionRefusal> {
        let mut read = self.data_plane_fetch_isolated(
            cluster_arn,
            topic,
            partition,
            PartitionRead {
                fetch_offset,
                max_records,
                isolation: Isolation::ReadCommitted,
            },
            now,
        )?;
        let through = read.undelivered_prefix();
        read.undelivered_through = through;
        read.records = read.committed_records();
        Ok(read)
    }

    /// The same read as the protocol's own `Fetch` makes it, under the ISOLATION LEVEL
    /// the request states: a read_committed one stops at the last stable offset, because
    /// the records of a transaction nothing has decided yet may still be aborted.
    ///
    /// The records of an ABORTED transaction are answered either way, with the aborted
    /// transactions beside them: that is how the Apache Kafka protocol hides them from a
    /// read_committed consumer — the records stay in the log and the client drops the ones
    /// the producers it is told about wrote.
    pub fn data_plane_fetch_isolated(
        &mut self,
        cluster_arn: &str,
        topic: &str,
        partition: i32,
        at: PartitionRead,
        now: SystemTime,
    ) -> Result<FetchedPartition, PartitionRefusal> {
        let configuration = self
            .data_plane_topic_configuration(cluster_arn, topic, now)
            .ok_or(PartitionRefusal::UnknownTopicOrPartition)?
            .effective;
        let held = self
            .data_plane_topic(cluster_arn, topic, now)
            .ok_or(PartitionRefusal::UnknownTopicOrPartition)?;
        if partition < 0 || partition >= held.partition_count.clamp(1, MAX_PARTITIONS_PER_TOPIC) {
            return Err(PartitionRefusal::UnknownTopicOrPartition);
        }
        let now_ms = epoch_millis(now);
        let retention = retention_ms(&configuration);
        let codec = configuration
            .get(COMPRESSION_TYPE_CONFIG)
            .and_then(|value| RecordCodec::of_topic_config(value));
        // A partition nothing has been produced to has no log to read or to sweep, and
        // reading it writes none: it is empty, which is what a fetch at its first
        // offset is answered.
        let Some(log) = self
            .partition_logs
            .get_mut(&(cluster_arn.to_string(), topic.to_string(), partition))
        else {
            return Ok(FetchedPartition {
                records: Vec::new(),
                high_watermark: 0,
                last_stable_offset: 0,
                aborted: Vec::new(),
                undelivered_through: None,
                log_start_offset: 0,
                codec,
            });
        };
        log.expire(now_ms, retention);
        if at.fetch_offset > log.next_offset {
            return Err(PartitionRefusal::OffsetOutOfRange);
        }
        let last_stable_offset = log.last_stable_offset();
        // What the read may REACH: the whole log for a read_uncommitted consumer, and
        // only the decided part of it for a read_committed one.
        let reachable = match at.isolation {
            Isolation::ReadUncommitted => log.next_offset,
            Isolation::ReadCommitted => last_stable_offset,
        };
        let records = log
            .records
            .iter()
            .filter(|record| record.offset >= at.fetch_offset && record.offset < reachable)
            .take(at.max_records)
            .cloned()
            .collect();
        Ok(FetchedPartition {
            records,
            high_watermark: log.next_offset,
            last_stable_offset,
            // The aborted transactions are reported to a READ_COMMITTED reader, which is
            // the reader that decides anything by them: an uncommitted one is given every
            // record in the log whatever transaction wrote it.
            aborted: match at.isolation {
                Isolation::ReadUncommitted => Vec::new(),
                Isolation::ReadCommitted => log.aborted_transactions(at.fetch_offset),
            },
            // Nothing is withheld from the records answered here: a protocol client does
            // its own filtering, and this is the reading that gives it everything it needs
            // to ([`data_plane_fetch`] fills this in for a consumer of this process).
            undelivered_through: None,
            log_start_offset: log.log_start_offset,
            codec,
        })
    }

    /// Where one partition's log begins and ends at `now`, with aged-out records
    /// already gone: `(log start offset, end offset)`, where the end is the partition's
    /// high watermark for a read_uncommitted reader and its LAST STABLE OFFSET for a
    /// read_committed one — which is what `ListOffsets` answers each of them with.
    pub fn data_plane_offsets(
        &mut self,
        cluster_arn: &str,
        topic: &str,
        partition: i32,
        isolation: Isolation,
        now: SystemTime,
    ) -> Result<(i64, i64), PartitionRefusal> {
        let fetched = self.data_plane_fetch_isolated(
            cluster_arn,
            topic,
            partition,
            PartitionRead {
                fetch_offset: 0,
                max_records: 0,
                isolation,
            },
            now,
        )?;
        let end = match isolation {
            Isolation::ReadUncommitted => fetched.high_watermark,
            Isolation::ReadCommitted => fetched.last_stable_offset,
        };
        Ok((fetched.log_start_offset, end))
    }

    /// End a transaction in ONE partition: append the `COMMIT` or `ABORT` marker the
    /// coordinator writes for it, which takes an offset of its own, and answer that
    /// offset.
    ///
    /// `None` where there is nothing to mark: a topic the cluster no longer holds (a
    /// transaction that touched one which has since been deleted lost the records it wrote
    /// with it), a partition index the topic does not have — read exactly as the produce
    /// and fetch paths read it, so a marker cannot name a partition no produce could have
    /// written to — and a partition whose log holds nothing, which has no record of this
    /// producer's to decide and is not brought into being by marking it.
    pub fn data_plane_end_transaction(
        &mut self,
        cluster_arn: &str,
        topic: &str,
        partition: i32,
        producer: RecordProducer,
        committed: bool,
        now: SystemTime,
    ) -> Option<i64> {
        let configuration = self
            .data_plane_topic_configuration(cluster_arn, topic, now)?
            .effective;
        let held = self.data_plane_topic(cluster_arn, topic, now)?;
        if partition < 0 || partition >= held.partition_count.clamp(1, MAX_PARTITIONS_PER_TOPIC) {
            return None;
        }
        let segmenting = segmenting_of(&configuration);
        let marker = transactions::marker_record(producer, committed, epoch_millis(now));
        let log = self
            .partition_logs
            .get_mut(&(cluster_arn.to_string(), topic.to_string(), partition))?;
        Some(log.end_transaction(marker, producer.id, committed, segmenting))
    }

    /// Store one position a COMMITTED transaction carried as the committed offset of the
    /// consumer group it named, answering whether the group took it.
    ///
    /// What makes a read-process-write loop exactly-once: the offsets the producer sent
    /// to the transaction become the group's own only when the transaction commits, and
    /// what fences the write is the PRODUCER's epoch rather than the group's membership —
    /// the commit speaks for the transaction, not for a member of the group.
    pub fn data_plane_commit_transactional_offset(
        &mut self,
        cluster_arn: &str,
        group_id: &str,
        topic: &str,
        partition: i32,
        offset: i64,
    ) -> bool {
        self.consumer_group_in(cluster_arn, group_id)
            .is_some_and(|group| group.commit_transactional_offset(topic, partition, offset))
    }

    /// Store the position `at` states as the one the consumer group it names on the cluster
    /// `cluster_arn` has committed in one partition, answering whether the group took it.
    ///
    /// The commit an in-process CONSUMER of this cluster makes — a Lambda event source
    /// mapping reading this cluster's topic — into the same group state a client's own
    /// `OffsetCommit` writes and `OffsetFetch` reads, so what such a consumer has handled
    /// is what every reader of that group is told.
    ///
    /// Refused — answering `false`, storing nothing — for a group id past
    /// [`groups::MAX_GROUP_ID_BYTES`], for a cluster already holding
    /// [`groups::MAX_GROUPS_PER_CLUSTER`] groups when the id names none of them, and for a
    /// commit the group's own membership fences out: one speaking for a member it does not
    /// hold, and one quoting no member at all while members hold the group
    /// ([`groups::ConsumerGroup::commit_offset`]) — the bounds and the fencing the wire's own
    /// commit is held to.
    pub fn data_plane_commit_offset(
        &mut self,
        cluster_arn: &str,
        at: &CommittedPosition<'_>,
        now: SystemTime,
    ) -> bool {
        self.consumer_group_in(cluster_arn, at.group_id)
            .is_some_and(|group| {
                group.commit_offset(at.member_id, at.topic, at.partition, at.next_offset, now)
            })
    }

    /// Admit an in-process CONSUMER of this cluster into the group `group_id` names, holding
    /// the partitions `assigned` names of the topics it subscribed to, and answer the member
    /// id the coordinator gave it.
    ///
    /// The join an event source mapping of the Lambda emulator makes to consume this
    /// cluster's topic: such a consumer is a member of the group it reads as, so every reader
    /// of that group — `DescribeGroups`, `ListGroups`, `OffsetFetch` — is told about it
    /// exactly as it is told about a member that joined over the wire
    /// ([`groups::ConsumerGroup::admit_consumer`]). Repeating the call renews that member's
    /// session, which is what each pass of the consumer does.
    ///
    /// `None` — joining nothing — for a group id past [`groups::MAX_GROUP_ID_BYTES`], for a
    /// cluster already holding [`groups::MAX_GROUPS_PER_CLUSTER`] groups when the id names
    /// none of them, for a group already holding [`groups::MAX_MEMBERS_PER_GROUP`] members and
    /// for one running another protocol type. A group other members already hold admits this
    /// consumer beside them: a consumer group holds many members, each committing its own
    /// position.
    pub fn data_plane_join_group(
        &mut self,
        cluster_arn: &str,
        group_id: &str,
        client_id: &str,
        topics: &[String],
        assigned: &[(String, Vec<i32>)],
        now: SystemTime,
    ) -> Option<String> {
        self.consumer_group_in(cluster_arn, group_id)?
            .admit_consumer(client_id, topics, assigned, now)
    }

    /// Take the in-process consumer `member_id` names out of the group `group_id` names, as a
    /// consumer that stands down does ([`groups::ConsumerGroup::release_consumer`]).
    pub fn data_plane_leave_group(
        &mut self,
        cluster_arn: &str,
        group_id: &str,
        member_id: &str,
        now: SystemTime,
    ) {
        let key = (cluster_arn.to_string(), group_id.to_string());
        if let Some(group) = self.consumer_groups.get_mut(&key) {
            group.release_consumer(member_id, now);
        }
    }

    /// The group `group_id` names on the cluster `cluster_arn`, registering it when this
    /// endpoint holds none of that name — the same lookup the wire's own group calls make,
    /// held to the same two bounds: a group id past [`groups::MAX_GROUP_ID_BYTES`], and a
    /// cluster already coordinating [`groups::MAX_GROUPS_PER_CLUSTER`] groups, register
    /// nothing.
    fn consumer_group_in(
        &mut self,
        cluster_arn: &str,
        group_id: &str,
    ) -> Option<&mut groups::ConsumerGroup> {
        if group_id.is_empty() || group_id.len() > groups::MAX_GROUP_ID_BYTES {
            return None;
        }
        let key = (cluster_arn.to_string(), group_id.to_string());
        if !self.consumer_groups.contains_key(&key) {
            // The ceiling is THIS cluster's: the store is keyed by (cluster, group), so the
            // groups of one cluster are the ones counted against it.
            let held_here = self
                .consumer_groups
                .keys()
                .filter(|(cluster, _)| cluster == cluster_arn)
                .count();
            if held_here >= groups::MAX_GROUPS_PER_CLUSTER {
                return None;
            }
            self.consumer_groups.insert(key.clone(), Default::default());
        }
        self.consumer_groups.get_mut(&key)
    }
}
