// SPDX-License-Identifier: CC0-1.0

//! Ingesting one batch of records into an event stream of a tracker.
//!
//! The two event-stream puts — `PutEvents` into a tracker's item-interaction stream and
//! `PutActionInteractions` into its action-interaction stream — ingest a batch by the
//! same pass, because the rules they ingest it under are documented identically on both
//! streams' records (`Event$eventId` / `ActionInteraction$eventId` and
//! `Event$properties` / `ActionInteraction$properties`):
//!
//! * every record of the batch is validated BEFORE any of it is stored, so a batch
//!   carrying one unusable record stores none of it — the call has one status;
//! * a record whose caller omitted `eventId` is stamped with a generated one
//!   ([`super::generate_event_id`]);
//! * a record whose id the stream has already seen is ingested once, not twice: the
//!   first record with that id stands and this one is skipped.
//!
//! A stream differs from the other only in which record it holds, which `properties`
//! member a refusal names, and which claim/push pair of [`EventTracker`] it is reached
//! through — all three carried by [`EventStreamRecord`], so the pass itself exists once
//! here rather than once per operation file.
//!
//! The RETENTION a push happens under is the same rule for either stream, so it lives
//! here once too ([`push_retaining_most_recent`]): a stream states only its records, its
//! de-duplication set and its cap.

use std::collections::{BTreeSet, VecDeque};

use serde_json::Value;

use super::{
    generate_event_id, parse_properties, EventTracker, StoredActionInteraction, StoredEvent,
};

/// Append `record` to one stream of a tracker, keeping the most recent `retained`
/// records: the retention rule BOTH event streams are pushed under, stated once.
///
/// A stream is its records in ingestion order (`stream`), the set of event ids it
/// de-duplicates on (`event_ids`), how many records it retains (`retained`) and how a
/// record of it names its own event id (`event_id_of`) — nothing else about a stream
/// takes part in the rule, which is why one helper serves every stream there is.
///
/// A record that falls out of retention takes its event id with it: the set holds one
/// record per id, so the id of the dropped record is held by nothing else and the
/// de-duplication set stays the size of the stream it guards (an id that fell out of
/// retention is therefore a new event if it is sent again).
pub fn push_retaining_most_recent<Record>(
    stream: &mut VecDeque<Record>,
    event_ids: &mut BTreeSet<String>,
    retained: usize,
    event_id_of: impl Fn(&Record) -> &str,
    record: Record,
) {
    // One push adds one record, and this is the only way a stream grows, so it is at
    // most AT the cap here: one drop makes room.
    if stream.len() >= retained {
        if let Some(dropped) = stream.pop_front() {
            event_ids.remove(event_id_of(&dropped));
        }
    }
    stream.push_back(record);
}

/// The two members an event-stream record carries that the pass itself reads: the
/// caller's `eventId` (absent when the caller wants one generated) and the raw
/// `properties` string (absent when the record carries none).
///
/// Everything else about a record is the stream's own business, and reaches the stored
/// record through the builder [`ingest_event_stream_records`] is handed.
#[derive(Debug, Clone, Copy)]
pub struct SubmittedEventStreamRecord<'a> {
    pub event_id: Option<&'a str>,
    pub properties: Option<&'a str>,
}

/// One stream of an [`EventTracker`], named by the record it holds: where a record of it
/// claims its `eventId`, where it is appended, and how a refusal of its `properties`
/// names the member it arrived in.
pub trait EventStreamRecord: Sized {
    /// The `properties` member a refusal of this stream's record names, written as the
    /// model spells the shape and the member (`<Shape>.properties`).
    const PROPERTIES_MEMBER: &'static str;

    /// Claim `event_id` for this stream: `true` when it is the first record with that id
    /// (so the record is stored), `false` when the stream already holds one.
    fn claim_event_id(tracker: &mut EventTracker, event_id: &str) -> bool;

    /// Append this record to the stream it belongs to, under that stream's retention.
    fn push(self, tracker: &mut EventTracker);
}

impl EventStreamRecord for StoredEvent {
    const PROPERTIES_MEMBER: &'static str = "Event.properties";

    fn claim_event_id(tracker: &mut EventTracker, event_id: &str) -> bool {
        tracker.claim_event_id(event_id)
    }

    fn push(self, tracker: &mut EventTracker) {
        tracker.push_event(self);
    }
}

impl EventStreamRecord for StoredActionInteraction {
    const PROPERTIES_MEMBER: &'static str = "ActionInteraction.properties";

    fn claim_event_id(tracker: &mut EventTracker, event_id: &str) -> bool {
        tracker.claim_action_interaction_event_id(event_id)
    }

    fn push(self, tracker: &mut EventTracker) {
        tracker.push_action_interaction(self);
    }
}

/// Ingest one batch of `submitted` records into the stream of `tracker` that holds
/// `Stored` records, under the three rules this module documents.
///
/// `shared_members` reads the two members the pass itself needs off a submitted record,
/// and `store` builds the stored record from it once the record is validated and its
/// `eventId` is settled — so each operation states only what its own stream holds.
///
/// `generated_event_ids` is the store's counter of minted ids, which an omitted `eventId`
/// advances; it is passed in rather than reached from here because the counter is a field
/// of the store while the stream is a field of one tracker.
///
/// On failure, returns the message for the caller's `InvalidInputException` (400) and
/// stores nothing: the batch is validated whole before any of it is pushed.
pub fn ingest_event_stream_records<Submitted, Stored>(
    tracker: &mut EventTracker,
    generated_event_ids: &mut u64,
    submitted: &[Submitted],
    shared_members: impl for<'a> Fn(&'a Submitted) -> SubmittedEventStreamRecord<'a>,
    store: impl Fn(&Submitted, String, Option<Value>) -> Stored,
) -> Result<(), String>
where
    Stored: EventStreamRecord,
{
    // Validate every record BEFORE storing any of it: the call has one status, so a
    // batch carrying one unusable record ingests none of the batch.
    let mut validated = Vec::with_capacity(submitted.len());
    for record in submitted {
        let members = shared_members(record);
        let properties = match members.properties {
            Some(raw) => Some(parse_properties(Stored::PROPERTIES_MEMBER, raw, true)?),
            None => None,
        };
        validated.push((record, members.event_id.map(str::to_string), properties));
    }

    for (record, event_id, properties) in validated {
        let event_id = event_id.unwrap_or_else(|| generate_event_id(generated_event_ids));
        if !Stored::claim_event_id(tracker, &event_id) {
            // A record this stream already holds under that id: the first one stands,
            // this one is not a second record.
            continue;
        }
        store(record, event_id, properties).push(tracker);
    }
    Ok(())
}
