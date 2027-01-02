// SPDX-License-Identifier: CC0-1.0

//! What an armed notification configuration owes when MANY writes are made at once — the one
//! dimension of the delivery rule that is about the writes' CONCURRENCY rather than about their
//! keys, their event types or the calls that made them.
//!
//! RULE: a bucket whose notification configuration names a destination for an event class
//! publishes one notification for EVERY object event of that class whose key the
//! configuration's key-name `Filter` admits — "Amazon S3 event notifications are designed to be
//! delivered at least once" (Amazon S3 User Guide, *Event notifications*) — so what a consumer
//! receives is decided by the writes alone and not by how many other writes were being
//! published at the same instant. A write made while this process is already carrying out as
//! many fan-outs as it runs at once takes its turn behind them; it does not lose the
//! notification it is owed.
//!
//! The rows differ along what the rule generalises over: how many writes are in flight together
//! against the ceiling this process runs fan-outs at
//! ([`MAX_IN_FLIGHT_DELIVERY_TASKS`]) — one, exactly the ceiling, one past it, several times it
//! — and whether the writes of a row are made concurrently or one after another. The sequential
//! rows are the control: they can never reach the ceiling, so a row that delivers everything
//! sequentially and loses a notification concurrently names the concurrency as the cause.
//!
//! Which keys a filter admits, which event values a configuration covers and what one delivered
//! record carries are the sibling suites' ([`super::object_event_notifications`],
//! [`super::notification_filter_delivery`]); this one varies only the number of fan-outs alive
//! at one instant, and reads the deliveries through `ReceiveMessage` so what is pinned is what a
//! consumer receives.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_s3_amazons3::state::notifications::MAX_IN_FLIGHT_DELIVERY_TASKS;

use super::object_event_notifications::{
    queue_arn, Destination, Emulator, LOOK_INTERVAL, MAX_MESSAGES_PER_RECEIVE,
};

/// The event class every row subscribes to: the whole-type wildcard, which stands for every way
/// an object is created, so nothing but the write itself decides the delivery.
const CREATED: &str = "s3:ObjectCreated:*";

/// How long a row waits for the deliveries its writes owe. A bound on the WAIT and not a span
/// the behaviour depends on: every delivery is made on a task of its own as soon as the write
/// is answered, so this is many fan-outs' worth of slack, and a row that has them all stops
/// looking at once.
const DELIVERY_BUDGET: Duration = Duration::from_secs(30);

/// One row: how many writes it makes, and whether it makes them all at once.
struct Row {
    case: &'static str,
    writes: usize,
    /// Whether the row's writes are all in flight together. `false` is the control: one write
    /// at a time can never find the fan-out ceiling reached.
    at_once: bool,
}

/// The table, spanning the count against [`MAX_IN_FLIGHT_DELIVERY_TASKS`] and the two ways the
/// writes of one row are made.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single write",
            writes: 1,
            at_once: true,
        },
        Row {
            case: "as many writes at once as this process runs fan-outs",
            writes: MAX_IN_FLIGHT_DELIVERY_TASKS,
            at_once: true,
        },
        Row {
            case: "one write at once more than this process runs fan-outs",
            writes: MAX_IN_FLIGHT_DELIVERY_TASKS + 1,
            at_once: true,
        },
        Row {
            case: "several times as many writes at once as this process runs fan-outs",
            writes: MAX_IN_FLIGHT_DELIVERY_TASKS * 4,
            at_once: true,
        },
        Row {
            case: "the same count made one write after another",
            writes: MAX_IN_FLIGHT_DELIVERY_TASKS * 4,
            at_once: false,
        },
    ]
}

/// The key the `index`th write of a row writes.
fn key_of(index: usize) -> String {
    format!("at-once/object-{index:04}.txt")
}

/// The object key one delivered message names.
fn delivered_key(message: &serde_json::Value) -> Option<String> {
    message["Records"]
        .as_array()
        .and_then(|records| records.first())
        .and_then(|record| record["s3"]["object"]["key"].as_str())
        .map(str::to_string)
}

/// Make the row's writes, either all in flight together or one after another, and answer the
/// keys written.
async fn make_writes(emulator: &Arc<Emulator>, bucket: &str, row: &Row) -> BTreeSet<String> {
    let keys: Vec<String> = (0..row.writes).map(key_of).collect();
    if row.at_once {
        // Every write is handed to the runtime before any of them is answered, so the fan-outs
        // they owe are alive together — which is the state this row is about.
        let mut writing = Vec::with_capacity(keys.len());
        for key in &keys {
            let emulator = Arc::clone(emulator);
            let bucket = bucket.to_string();
            let key = key.clone();
            writing.push(tokio::spawn(async move {
                emulator.put_object(&bucket, &key, b"row").await;
            }));
        }
        for written in writing {
            written.await.expect("a write of this row must not panic");
        }
    } else {
        for key in &keys {
            emulator.put_object(bucket, key, b"row").await;
        }
    }
    keys.into_iter().collect()
}

/// RULE: every object event an armed configuration admits is published, however many fan-outs
/// this process is already carrying out when the write is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_write_made_at_once_is_published_to_the_destination() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Arc::new(Emulator::new());
        let bucket = format!("notification-at-once-bucket-{index}");
        let queue = format!("notification-at-once-queue-{index}");
        emulator.create_bucket(&bucket).await;
        let queue_url = emulator.create_queue(&queue).await;
        let arn = queue_arn(&queue);
        // The put takes the `s3:TestEvent` the destination validation publishes, so what is
        // collected below is this row's own deliveries.
        emulator
            .put_notification(&bucket, &Destination::queue(&arn), &[CREATED], &[], false)
            .await;

        let expected = make_writes(&emulator, &bucket, &row).await;

        // Collected by LOOKING until every write's notification is in hand rather than by
        // waiting a span of this suite's own: a received message stays received, so each look
        // hands over deliveries this has not seen yet and they are accumulated.
        let deadline = Instant::now() + DELIVERY_BUDGET;
        let mut received: BTreeSet<String> = BTreeSet::new();
        while received.len() < expected.len() {
            for message in emulator
                .received_up_to(&queue_url, MAX_MESSAGES_PER_RECEIVE)
                .await
            {
                if let Some(key) = delivered_key(&message) {
                    received.insert(key);
                }
            }
            if received.len() >= expected.len() || Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(LOOK_INTERVAL).await;
        }

        let missing: Vec<&String> = expected.difference(&received).collect();
        assert!(
            missing.is_empty(),
            "case {:?}: every one of the {} writes owes a notification, but {} of them were \
             never delivered (missing {missing:?}; {} arrived)",
            row.case,
            row.writes,
            missing.len(),
            received.len()
        );
        let unexpected: Vec<&String> = received.difference(&expected).collect();
        assert!(
            unexpected.is_empty(),
            "case {:?}: only the keys this row wrote may be delivered, got {unexpected:?} as \
             well",
            row.case
        );
    }
}
