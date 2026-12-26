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
//! * a record's `properties` are the columns of the interaction dataset the stream feeds,
//!   written in another spelling ("The keys use camel case names that match the fields in
//!   the Item interactions dataset's schema" on `Event$properties`, and the same sentence
//!   about the Action interactions schema on `ActionInteraction$properties`), so every
//!   record is checked against those columns ([`validate_properties`]) exactly as a
//!   metadata record is checked against its own dataset's
//!   ([`super::put_metadata_records`]);
//! * a record whose caller omitted `eventId` is stamped with a generated one
//!   ([`super::generate_event_id`]);
//! * every record the call carried is INGESTED, and an id the stream has already seen
//!   costs its record only its place in model training: "Amazon Personalize uses the
//!   event ID to distinguish unique events. Any subsequent events after the first with
//!   the same event ID are not used in model training"
//!   (`smithy_query(query="doc", shape="Event", member="eventId")`, word for word the
//!   same on `ActionInteraction$eventId`). So a repeated id is recorded on the stored
//!   record ([`IngestedEventId::used_in_model_training`]) and nothing is dropped: a
//!   reader of the stream that is not model training — a dataset export, the inference
//!   plane's recorded interactions — still sees what the caller sent.
//!
//! A stream differs from the other only in which record it holds, which `properties`
//! member a refusal names, which dataset of the tracker's group its records are records
//! OF, which columns of that dataset the record states outside its properties, and which
//! lookup/push pair of [`EventTracker`] it is reached through — all of them carried by
//! [`EventStreamRecord`], so the pass itself exists once here rather than once per
//! operation file.
//!
//! The RETENTION a push happens under is the same rule for either stream, so it lives
//! here once too ([`push_retaining_most_recent`]): a stream states only its records, the
//! event ids it holds them under and its cap.

use std::collections::{BTreeMap, VecDeque};

use serde_json::Value;

use super::{
    columns_filled_outside_properties, dataset_group_schema_columns, generate_event_id,
    parse_properties, validate_properties, Dataset, DatasetType, EventTracker,
    StoredActionInteraction, StoredEvent, RESERVED_PROPERTY_KEYS,
};

/// How many records of one stream are held under each `eventId` it has ingested.
///
/// A COUNT per id rather than a set of ids, because a stream holds every record it
/// ingested: one id can name several records of it (the first, plus the subsequent ones
/// model training does not use), and what the pass asks of this is whether the stream
/// already holds a record under an id — which stays true while any of them is still
/// retained and becomes false once retention has dropped the last of them.
#[derive(Debug, Default, Clone)]
pub struct EventIdCounts(BTreeMap<String, usize>);

impl EventIdCounts {
    /// How many DISTINCT event ids the stream currently holds records under — never more
    /// than the number of records it retains.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the stream holds no record at all.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the stream already holds a record under `event_id`.
    pub fn holds(&self, event_id: &str) -> bool {
        self.records_under(event_id) > 0
    }

    /// How many records of the stream are held under `event_id`.
    pub fn records_under(&self, event_id: &str) -> usize {
        self.0.get(event_id).copied().unwrap_or(0)
    }

    /// Note one more record held under `event_id`.
    fn hold_one(&mut self, event_id: &str) {
        *self.0.entry(event_id.to_string()).or_default() += 1;
    }

    /// Note that one record held under `event_id` is gone, forgetting the id once the
    /// stream holds no record under it any more.
    fn forget_one(&mut self, event_id: &str) {
        if let Some(held) = self.0.get_mut(event_id) {
            *held -= 1;
            if *held == 0 {
                self.0.remove(event_id);
            }
        }
    }
}

/// Append `record` to one stream of a tracker, keeping the most recent `retained`
/// records: the retention rule BOTH event streams are pushed under, stated once.
///
/// A stream is its records in ingestion order (`stream`), the event ids it holds them
/// under ([`EventIdCounts`]), how many records it retains (`retained`) and how a record
/// of it names its own event id (`event_id_of`) — nothing else about a stream takes part
/// in the rule, which is why one helper serves every stream there is.
///
/// A record that falls out of retention takes its own hold on its event id with it, so
/// the counts stay a description of the records the stream actually retains (an id whose
/// last record fell out of retention is therefore unseen again, and the next record sent
/// under it is the first with that id).
///
/// Which is why the record is BUILT here rather than handed over ready-made: whether the
/// arriving record is the first the stream holds under `event_id` is a fact about the
/// stream as this push LEAVES it, and this push's own eviction can be what drops the last
/// record the stream held under that id. So the eviction is applied first, the ids the
/// stream still holds are asked afterwards, and `build_record` is handed that answer —
/// there is no moment at which a caller could read the hold too early.
pub fn push_retaining_most_recent<Record>(
    stream: &mut VecDeque<Record>,
    event_ids: &mut EventIdCounts,
    retained: usize,
    event_id_of: impl Fn(&Record) -> &str,
    event_id: &str,
    build_record: impl FnOnce(bool) -> Record,
) {
    // One push adds one record, and this is the only way a stream grows, so it is at
    // most AT the cap here: one drop makes room.
    if stream.len() >= retained {
        if let Some(dropped) = stream.pop_front() {
            event_ids.forget_one(event_id_of(&dropped));
        }
    }
    let first_under_its_id = !event_ids.holds(event_id);
    let record = build_record(first_under_its_id);
    debug_assert_eq!(
        event_id_of(&record),
        event_id,
        "a record is retained under the very event id its hold was decided for"
    );
    event_ids.hold_one(event_id);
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

/// The `eventId` a record is ingested under once the pass has settled it, and what the
/// stream's history of that id makes of the record.
#[derive(Debug, Clone)]
pub struct IngestedEventId {
    /// The caller's `eventId`, or the one [`super::generate_event_id`] minted for a
    /// record that omitted it.
    pub event_id: String,
    /// Whether model training uses this record: true for the first record the stream
    /// holds under this id, false for a subsequent one ("Any subsequent events after the
    /// first with the same event ID are not used in model training"). Either way the
    /// record is ingested.
    pub used_in_model_training: bool,
}

/// One stream of an [`EventTracker`], named by the record it holds: where a record of it
/// is looked up by its `eventId`, where it is appended, and how a refusal of its
/// `properties` names the member it arrived in.
pub trait EventStreamRecord: Sized {
    /// The `properties` member a refusal of this stream's record names, written as the
    /// model spells the shape and the member (`<Shape>.properties`).
    const PROPERTIES_MEMBER: &'static str;

    /// The type of dataset this stream's records are records OF: the Item interactions
    /// dataset for the item-interaction stream, the Action interactions dataset for the
    /// action-interaction stream. A record's `properties` are that dataset's columns in
    /// another spelling, so it is that dataset's schema a record is validated against.
    const INTERACTION_DATASET_TYPE: DatasetType;

    /// The columns of that dataset this stream's records state OUTSIDE their `properties`
    /// map — each written as a properties key would spell the column, which is the form
    /// [`super::names_same_field`] matches a schema field by.
    ///
    /// Amazon Personalize fills these from the members the record and the call that
    /// carried it write them in, so no properties map is asked for them
    /// ([`validate_properties`]); every other column of the dataset can only come from the
    /// properties map. They are the six keywords `Event$properties` /
    /// `ActionInteraction$properties` reserve ([`super::RESERVED_PROPERTY_KEYS`], reserved
    /// precisely because the record carries those fields as its own members) plus the
    /// remaining members of the record's own shape — where a member carries a member of
    /// its own rather than a column value, the NESTED member is the column the record
    /// states, since that is the value the service fills a column from.
    ///
    /// Each stream states only that second part and composes the list with
    /// [`super::columns_filled_outside_properties`], so which names are reserved is stated
    /// in one place for both halves of the reserved rule.
    const COLUMNS_FILLED_OUTSIDE_PROPERTIES: &'static [&'static str];

    /// Append a record to the stream it belongs to, under that stream's retention and
    /// under what that retention leaves of `event_id`: `build` is handed whether the
    /// arriving record is the FIRST the stream holds under that id once the push's own
    /// eviction has been applied ([`push_retaining_most_recent`]), which is what makes it
    /// the first event with that id rather than a subsequent one.
    ///
    /// The record is built from that answer rather than before it, because the stream a
    /// record is the first (or a repeat) IN is the stream this push leaves behind.
    fn push_under_retention(
        tracker: &mut EventTracker,
        event_id: &str,
        build: impl FnOnce(bool) -> Self,
    );
}

/// The members of `Event` beside the reserved keywords that the item-interaction stream
/// fills a column of its dataset from ([`StoredEvent::COLUMNS_FILLED_OUTSIDE_PROPERTIES`]
/// documents each of them).
const EVENT_OWN_MEMBERS: [&str; 4] = [
    "eventId",
    "itemId",
    "eventValue",
    "eventAttributionSource",
];

/// The same for `ActionInteraction`
/// ([`StoredActionInteraction::COLUMNS_FILLED_OUTSIDE_PROPERTIES`]).
const ACTION_INTERACTION_OWN_MEMBERS: [&str; 2] = ["eventId", "actionId"];

/// The columns the item-interaction stream's records state outside their `properties`: the
/// reserved keywords and those members, composed rather than written out, so the length is
/// the one the two lists add up to and neither list is restated here.
const EVENT_COLUMNS_FILLED_OUTSIDE_PROPERTIES: [&str; RESERVED_PROPERTY_KEYS.len()
    + EVENT_OWN_MEMBERS.len()] = columns_filled_outside_properties(EVENT_OWN_MEMBERS);

/// The same for the action-interaction stream.
const ACTION_INTERACTION_COLUMNS_FILLED_OUTSIDE_PROPERTIES: [&str; RESERVED_PROPERTY_KEYS.len()
    + ACTION_INTERACTION_OWN_MEMBERS.len()] =
    columns_filled_outside_properties(ACTION_INTERACTION_OWN_MEMBERS);

impl EventStreamRecord for StoredEvent {
    const PROPERTIES_MEMBER: &'static str = "Event.properties";

    const INTERACTION_DATASET_TYPE: DatasetType = DatasetType::Interactions;

    /// `Event` carries the interaction's kind, instant, item and value as its own members
    /// (`eventType`, `sentAt` — "the timestamp (in Unix time) on the client side when the
    /// event occurred", the `TIMESTAMP` column — `itemId`, "the item ID key that
    /// corresponds to the `ITEM_ID` field of the Item interactions dataset's schema",
    /// `eventValue`, "the event value that corresponds to the `EVENT_VALUE` field of the
    /// Item interactions schema", `recommendationId` and `impression`), and `PutEvents`
    /// carries the user and the session of the whole call (`userId`, `sessionId`).
    ///
    /// It carries the interaction's attribution source the same way, one member deeper:
    /// `metricAttribution` ("Contains information about the metric attribution associated
    /// with an event": `smithy_query(query="shape", shape="Event")`) is a member of the
    /// record's own shape carrying one member, `eventAttributionSource` ("The source of
    /// the event, such as a third party"), which `PutEvents` reads off the record and the
    /// stream keeps ([`StoredEvent::metric_attribution`]). The COLUMN of the dataset is
    /// that source — the nested member is the value a record states, the structure around
    /// it is not — so `eventAttributionSource` is the name listed here and a column named
    /// after the structure itself is filled from no member and asked of the properties map
    /// like any other column.
    ///
    /// It carries the event's own id as a member too (`eventId`), which the pass reads off
    /// the record — or mints for a record that sent none, "If an event ID is not provided,
    /// Amazon Personalize generates a unique ID for the event" — and the stream keeps
    /// ([`StoredEvent::event_id`]), so a column named after it is filled from the record
    /// like any other member column, and no properties map is asked for it.
    const COLUMNS_FILLED_OUTSIDE_PROPERTIES: &'static [&'static str] =
        &EVENT_COLUMNS_FILLED_OUTSIDE_PROPERTIES;

    fn push_under_retention(
        tracker: &mut EventTracker,
        event_id: &str,
        build: impl FnOnce(bool) -> Self,
    ) {
        tracker.push_event(event_id, build);
    }
}

impl EventStreamRecord for StoredActionInteraction {
    const PROPERTIES_MEMBER: &'static str = "ActionInteraction.properties";

    const INTERACTION_DATASET_TYPE: DatasetType = DatasetType::ActionInteractions;

    /// `ActionInteraction` carries every one of these as a member of its own: `actionId`
    /// ("this corresponds to the `ACTION_ID` field of the Action interaction schema"),
    /// `userId` ("this corresponds to the `USER_ID` field"), `sessionId`, `eventType`,
    /// `timestamp`, `recommendationId`, `impression` and the interaction's own `eventId`,
    /// which the pass reads off the record — or mints for a record that sent none, "If an
    /// event ID is not provided, Amazon Personalize generates a unique ID for the event" —
    /// and the stream keeps ([`StoredActionInteraction::event_id`]). It has neither an
    /// event value nor a metric attribution, so an `EVENT_VALUE` or
    /// `EVENT_ATTRIBUTION_SOURCE` column of its dataset could only be filled from its
    /// properties.
    const COLUMNS_FILLED_OUTSIDE_PROPERTIES: &'static [&'static str] =
        &ACTION_INTERACTION_COLUMNS_FILLED_OUTSIDE_PROPERTIES;

    fn push_under_retention(
        tracker: &mut EventTracker,
        event_id: &str,
        build: impl FnOnce(bool) -> Self,
    ) {
        tracker.push_action_interaction(event_id, build);
    }
}

/// Ingest one batch of `submitted` records into the stream of `tracker` that holds
/// `Stored` records, under the rules this module documents.
///
/// `shared_members` reads the two members the pass itself needs off a submitted record,
/// and `store` builds the stored record from it once the record is validated and its
/// `eventId` is settled ([`IngestedEventId`]) — so each operation states only what its
/// own stream holds.
///
/// `datasets` is the store's dataset registry, which the pass reads the SCHEMA of the
/// interaction dataset this stream feeds out of: a record's `properties` are that
/// dataset's columns in another spelling, so the batch is checked against them
/// ([`dataset_group_schema_columns`] resolves the dataset from the tracker's dataset group
/// and [`EventStreamRecord::INTERACTION_DATASET_TYPE`]). A tracker whose dataset group,
/// whose interaction dataset or whose schema this store was never told about is checked
/// against no columns, the same bound the metadata puts keep.
///
/// `generated_event_ids` is the store's counter of minted ids, which an omitted `eventId`
/// advances; it is passed in rather than reached from here because the counter is a field
/// of the store while the stream is a field of one tracker.
///
/// On failure, returns the message for the caller's `InvalidInputException` (400) and
/// stores nothing: the batch is validated whole before any of it is pushed.
pub fn ingest_event_stream_records<Submitted, Stored>(
    tracker: &mut EventTracker,
    datasets: &BTreeMap<String, Dataset>,
    generated_event_ids: &mut u64,
    submitted: &[Submitted],
    shared_members: impl for<'a> Fn(&'a Submitted) -> SubmittedEventStreamRecord<'a>,
    store: impl Fn(&Submitted, IngestedEventId, Option<Value>) -> Stored,
) -> Result<(), String>
where
    Stored: EventStreamRecord,
{
    // The columns of the dataset this stream's records are records OF, read once for the
    // batch: every record's `properties` are those columns written in another spelling.
    let columns = dataset_group_schema_columns(
        datasets,
        tracker.dataset_group_arn.as_deref(),
        Stored::INTERACTION_DATASET_TYPE,
    );

    // Validate every record BEFORE storing any of it: the call has one status, so a
    // batch carrying one unusable record ingests none of the batch.
    let mut validated = Vec::with_capacity(submitted.len());
    for record in submitted {
        let members = shared_members(record);
        let properties = match members.properties {
            Some(raw) => Some(parse_properties(Stored::PROPERTIES_MEMBER, raw, true)?),
            None => None,
        };
        validate_properties(
            &columns,
            Stored::COLUMNS_FILLED_OUTSIDE_PROPERTIES,
            properties.as_ref(),
        )?;
        validated.push((record, members.event_id.map(str::to_string), properties));
    }

    for (record, event_id, properties) in validated {
        let event_id = event_id.unwrap_or_else(|| generate_event_id(generated_event_ids));
        // An id this stream already holds a record under makes this a SUBSEQUENT event
        // with that id, and the only consequence the model attaches to that is that model
        // training does not use it — so the record is stored like any other, carrying that
        // fact. Which records the stream holds is decided by the push itself, retention
        // included: the record is built from the answer the push arrives at, never from a
        // reading of the stream taken before the push's own eviction.
        Stored::push_under_retention(tracker, &event_id, |first_under_its_id| {
            store(
                record,
                IngestedEventId {
                    event_id: event_id.clone(),
                    used_in_model_training: first_under_its_id,
                },
                properties,
            )
        });
    }
    Ok(())
}

/// What either stream's `properties` are judged against, driven through the router.
#[cfg(test)]
#[path = "event_stream/properties_follow_the_schema.rs"]
mod properties_follow_the_schema;

/// Which record of a stream model training uses, once retention has had its say.
#[cfg(test)]
#[path = "event_stream/training_eligibility_under_retention.rs"]
mod training_eligibility_under_retention;
