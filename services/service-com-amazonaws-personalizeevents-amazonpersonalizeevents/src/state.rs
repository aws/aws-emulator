// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-personalizeevents-amazonpersonalizeevents service.
//!
//! Amazon Personalize Events is a pure ingestion API: every one of its five operations
//! answers an EMPTY 200 body, so the only things a call can be judged by are what it
//! PERSISTS here and the status it computes from what is already here. This module is
//! therefore the whole observable surface of the service, and it also holds the few
//! rules the five handlers share — the registry lookups, the `properties` JSON rule, the
//! server-generated event id and the whole ingestion pass of each kind of put
//! ([`put_metadata_records`] for the three metadata puts,
//! [`ingest_event_stream_records`] for the two event streams) — so the operation files
//! agree on one implementation of each instead of carrying five copies that can drift
//! apart.
//!
//! ## What is "known"
//!
//! A `trackingId` and a `datasetArn` are both minted in the Amazon Personalize control
//! plane, which is a DIFFERENT service (`personalize`), not this one: `CreateDataset`
//! mints the dataset ARN and the tracking id of an Action interactions dataset, and
//! `CreateEventTracker` mints a tracker's. So this crate keeps an explicit registry
//! ([`ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState::register_event_tracker`]
//! / [`ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState::register_dataset`])
//! that the control plane — or a test standing in for it — seeds, rather than accepting
//! any string. EVERY operation refuses a target that is not in it.
//!
//! A registered dataset also carries its [`DatasetType`], derived from the ARN the
//! control plane minted (`dataset/<dataset group>/<DATASET_TYPE>`), because a dataset's
//! type is what decides which metadata put it serves: `PutItems` serves an Items
//! dataset, `PutUsers` a Users dataset and `PutActions` an Actions dataset.
//!
//! A metadata put asks two things of its `datasetArn` — does it resolve, and does it
//! resolve to a dataset of the type this operation serves? — and each failure is an INPUT
//! fault, `InvalidInputException` (400) and never a not-found. An ARN that resolves to no
//! dataset is the field-level refusal of the member, [`INVALID_DATASET_ARN_MESSAGE`], for
//! every put; an ARN that resolves to a dataset of ANOTHER type is a different fault, and
//! the message — the only part of the two refusals that differs, since the status and the
//! error class are identical — is the one the operation ingesting those records is worded
//! with ([`MetadataKind::dataset_type_mismatch_message`]). Both are answered before the
//! dataset's transient busy state (`ResourceInUseException`, 409): no retry changes what
//! a submitted ARN resolves to or what type it resolves to, so a put that can never be
//! served is never reported as one that is merely busy.
//!
//! An ingestion put asks the same of its `trackingId`, and a tracking id this service
//! cannot ingest the requested stream through is an INPUT fault too — never a not-found,
//! whatever each operation's modelled error set also allows: `PutEvents` refuses it with
//! [`invalid_tracking_id_message`] and `PutActionInteractions` with
//! [`ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE`]. Like the dataset refusal, neither
//! echoes the value the caller submitted.
//!
//! What "the requested stream" asks of the tracking id differs by stream, because the two
//! streams are reached through tracking ids of two different provenances: the item
//! interactions a tracker ingests are the event tracker's own, so resolving the id IS the
//! whole question `PutEvents` asks, while an action-interaction stream belongs to an
//! Action interactions dataset, whose tracking id the control plane mints with that
//! dataset ([`EventTracker::ingests_action_interactions`]) — so `PutActionInteractions`
//! asks the capability question too, exactly as a metadata put asks whether its dataset is
//! of the type its records are, and answers it before the tracker's transient busy state
//! for the same reason.
//!
//! ## What this store retains
//!
//! Ingestion never stops, so every place this store can grow is bounded and the bound
//! is enforced where the growth happens:
//!
//! * an event stream and an action-interaction stream retain their most recent
//!   [`MAX_EVENTS_PER_TRACKER`] / [`MAX_ACTION_INTERACTIONS_PER_TRACKER`] records; a
//!   push past that drops the OLDEST record and forgets its hold on its event id in
//!   step, so the ids a stream holds records under can never outgrow the records
//!   themselves (an id whose last record fell out of retention is unseen again, so the
//!   next record sent under it is the first with that id);
//! * a dataset collection holds at most [`MAX_RECORDS_PER_DATASET_COLLECTION`] records,
//!   and a record beyond that is REFUSED rather than evicted — a metadata record is
//!   addressable, so dropping one silently would make a later read wrong;
//! * at most [`MAX_EVENT_TRACKERS`] trackers and [`MAX_DATASETS`] datasets exist. No
//!   modelled operation creates either — only the registry seam does — so a caller
//!   cannot grow those maps at all; the caps bound the seam itself.
//!
//! The counts are this emulator's own capacity, not a documented AWS quota.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::SystemTime;

/// Validating a metadata record's `properties` against the columns of the dataset's own
/// schema — the one rule all three metadata puts share that needs the schema the control
/// plane recorded with the dataset.
mod schema;

/// The ingestion pass both event-stream puts share: validate the whole batch, stamp a
/// generated `eventId` onto a record that omitted one, record whether model training
/// uses it, and push every one of them under the retention rule either stream keeps.
mod event_stream;

pub use event_stream::*;
pub use schema::*;

/// The most event trackers this store holds. Only the registry seam creates one (no
/// modelled operation does), but the cap keeps that seam bounded.
pub const MAX_EVENT_TRACKERS: usize = 256;

/// The most datasets this store holds. Only the registry seam creates one (no modelled
/// operation does), but the cap keeps that seam bounded too.
pub const MAX_DATASETS: usize = 256;

/// The most recent item-interaction events one tracker retains.
pub const MAX_EVENTS_PER_TRACKER: usize = 1_000;

/// The most recent action-interaction events one tracker retains.
pub const MAX_ACTION_INTERACTIONS_PER_TRACKER: usize = 1_000;

/// The most records one dataset collection (items, users or actions) holds.
pub const MAX_RECORDS_PER_DATASET_COLLECTION: usize = 1_000;

/// The message every handler answers with when this service's store cannot be reached.
///
/// Unreachable when the service is mounted on the shared `InMemoryEngine` the router
/// builds: [`service_state`] only answers `None` for some other engine type.
pub const STORE_UNAVAILABLE: &str = "the Personalize Events store is unavailable";

/// The keys Amazon Personalize reserves in an event's `properties` map, documented
/// case-insensitively on both `Event$properties` and `ActionInteraction$properties`
/// ("The following can't be included as a keyword for properties (case insensitive)":
/// `smithy_query(query="doc", shape="Event", member="properties")`).
///
/// Item, user and action metadata (`PutItems` / `PutUsers` / `PutActions`) document NO
/// reserved keys, so the rule is applied to the two event streams only.
pub const RESERVED_PROPERTY_KEYS: [&str; 6] = [
    "userId",
    "sessionId",
    "eventType",
    "timestamp",
    "recommendationId",
    "impression",
];

/// The columns one event stream's records state OUTSIDE their `properties` map, composed
/// from the ONE statement of which keys are reserved: [`RESERVED_PROPERTY_KEYS`] — reserved
/// precisely because the record carries those fields as its own members — followed by
/// `own_members`, the remaining members of that record's own shape.
///
/// Both halves of the reserved rule are then read off ONE list: the half that refuses a
/// `properties` key naming a reserved keyword ([`reserved_property_key`]) and the half that
/// asks no properties map for a column one of them names ([`validate_properties`], through
/// [`EventStreamRecord::COLUMNS_FILLED_OUTSIDE_PROPERTIES`]). A keyword added to or removed
/// from the reserved set therefore cannot leave a stream's exempt columns behind it, which
/// is the one way the two halves could disagree — a dataset column named after a reserved
/// keyword being required of a properties map that is simultaneously forbidden to carry a
/// key for it.
///
/// `COLUMNS` is the length of the composed list and is checked at compile time against the
/// reserved keywords plus `own_members`, so a list declared with any other length does not
/// build.
pub const fn columns_filled_outside_properties<const OWN: usize, const COLUMNS: usize>(
    own_members: [&'static str; OWN],
) -> [&'static str; COLUMNS] {
    assert!(
        COLUMNS == RESERVED_PROPERTY_KEYS.len() + OWN,
        "a stream states the reserved keywords plus its record's own remaining members"
    );
    let mut columns = [""; COLUMNS];
    let mut index = 0;
    while index < RESERVED_PROPERTY_KEYS.len() {
        columns[index] = RESERVED_PROPERTY_KEYS[index];
        index += 1;
    }
    while index < COLUMNS {
        columns[index] = own_members[index - RESERVED_PROPERTY_KEYS.len()];
        index += 1;
    }
    columns
}

/// The characters of the dataset FIELD a `properties` key names: the key without its
/// word separators and with its case folded.
///
/// A key and the field it names are TWO SPELLINGS of one name. `Event$properties` /
/// `ActionInteraction$properties` and the three metadata `properties` members state the
/// correspondence — "The keys use camel case names that match the fields in the Item
/// interactions dataset's schema. In the above example, the `numberOfRatings` would match
/// the 'NUMBER_OF_RATINGS' field defined in the Item interactions dataset's schema" — so
/// the two differ only in case and in the underscores that separate the words, and folding
/// both away leaves one form per field.
pub fn field_characters(name: &str) -> impl Iterator<Item = char> + '_ {
    name.chars()
        .filter(|character| *character != '_')
        .map(|character| character.to_ascii_lowercase())
}

/// Whether two names are two spellings of ONE dataset field ([`field_characters`]).
///
/// The comparison a reserved keyword is screened by, because a keyword is reserved as the
/// field it names: Amazon Personalize fills such a field from the record's own member, so
/// no key naming one is a key a caller may send, in whichever spelling the request writes
/// that name. It is the same question anything else asks of a record's column name and a
/// schema field's name — whether the two name one field — so it is public for a reader of
/// a dataset's records to match the two with rather than re-deriving the correspondence.
pub fn names_same_field(key: &str, other: &str) -> bool {
    field_characters(key).eq(field_characters(other))
}

/// The reserved keyword `key` names, if any.
pub fn reserved_property_key(key: &str) -> Option<&'static str> {
    RESERVED_PROPERTY_KEYS
        .into_iter()
        .find(|reserved| names_same_field(reserved, key))
}

/// The sentence Amazon Personalize refuses a `properties` map using one of
/// [`RESERVED_PROPERTY_KEYS`] with.
///
/// Fixed text with ONE variable part — the offending keyword, interpolated twice — and the
/// keyword is written LOWER-CASED, because the rule it broke is case insensitive and the
/// service states the keyword in one normal form rather than echoing the caller's casing.
///
/// `reserved` is the RESERVED keyword the request's key named, not the key as submitted:
/// the sentence states the keyword the service reserves, so no part of the request is
/// reflected back in it however the request spelled that keyword's name.
pub fn reserved_property_key_message(reserved: &str) -> String {
    let keyword = reserved.to_lowercase();
    format!(
        "{keyword} is not allowed in properties. Please refer to documentation to include \
         {keyword}"
    )
}

/// Parse a `properties` member: the modelled shape is a JSON string map
/// (`@mediaType("application/json")`, documented as "a string map of ... data" whose
/// elements are key-value pairs), so a value that is not a JSON object, or — when
/// `reserved_keys_apply` — one naming a reserved field ([`reserved_property_key`]), is not
/// a `properties` map at all.
///
/// Returns the parsed object on success, and on failure the message for the caller's
/// `InvalidInputException`. A value that is not a JSON object at all is stated against the
/// member it was submitted in; a reserved keyword is stated with the service's own
/// sentence ([`reserved_property_key_message`]). Neither reports a property's VALUE
/// (every `properties` member is `@sensitive`).
pub fn parse_properties(
    member: &str,
    raw: &str,
    reserved_keys_apply: bool,
) -> Result<serde_json::Value, String> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|err| format!("{member} is not valid JSON: {err}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{member} must be a JSON object of key-value pairs"))?;
    if reserved_keys_apply {
        for key in object.keys() {
            if let Some(reserved) = reserved_property_key(key) {
                return Err(reserved_property_key_message(reserved));
            }
        }
    }
    Ok(value)
}

/// Mint the `eventId` for an event whose caller omitted one, advancing the store's
/// counter of generated ids (`minted`) as it does.
///
/// `Event$eventId` / `ActionInteraction$eventId`: "If an event ID is not provided,
/// Amazon Personalize generates a unique ID for the event." Personalize documents no
/// format for that id and the member's only constraint is length 1..256, so it is built
/// from the two things that make it unique without a source of randomness:
///
/// * the store's own counter, which is monotonic and never reset, so no value is minted
///   twice for the life of the store — an id that retention dropped is not minted again
///   either, because the counter does not go back;
/// * the wall clock at the call, which separates the ids one run of the emulator mints
///   from another run's.
///
/// The counter lives on the store rather than on a tracker, so an id is unique across
/// every tracker and both streams, not only within the stream the event lands in.
pub fn generate_event_id(minted: &mut u64) -> String {
    *minted += 1;
    let sequence = *minted;
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{nanos:x}-{sequence:x}")
}

/// The `MetricAttribution` carried by a stored event — its one member,
/// `eventAttributionSource`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMetricAttribution {
    pub event_attribution_source: String,
}

/// One item-interaction event ingested by `PutEvents`, with the session and user of the
/// call that carried it stamped onto it: the stream is per tracker, while `sessionId`
/// and `userId` are per request, so an event that did not keep them could not be read
/// back as the interaction it was.
#[derive(Debug, Clone)]
pub struct StoredEvent {
    /// The caller's `eventId`, or the one [`generate_event_id`] minted for it.
    pub event_id: String,
    /// Whether model training uses this event: "Any subsequent events after the first
    /// with the same event ID are not used in model training"
    /// (`smithy_query(query="doc", shape="Event", member="eventId")`), so this is false
    /// for an event the stream holds another record under the same id as.
    /// Decided once, at ingestion ([`IngestedEventId`]), over the stream as the push that
    /// ingested it LEFT it — retention included, since a push at the cap drops the oldest
    /// record as it appends — and what the store retains afterwards cannot change it.
    pub used_in_model_training: bool,
    pub event_type: String,
    /// The client-side instant the caller reported (`Event$sentAt`), kept as sent.
    pub sent_at: ::aws_smithy_types::DateTime,
    /// The server clock when this service ingested the event.
    pub received_at: SystemTime,
    pub session_id: String,
    pub user_id: Option<String>,
    pub item_id: Option<String>,
    pub event_value: Option<f32>,
    /// The parsed `properties` object, so what was stored is JSON and not a string that
    /// merely looked like it.
    pub properties: Option<serde_json::Value>,
    pub recommendation_id: Option<String>,
    pub impression: Vec<String>,
    pub metric_attribution: Option<StoredMetricAttribution>,
}

/// One action-interaction event ingested by `PutActionInteractions`.
#[derive(Debug, Clone)]
pub struct StoredActionInteraction {
    pub event_id: String,
    /// The same as [`StoredEvent::used_in_model_training`], for the action-interaction
    /// stream: `ActionInteraction$eventId` carries that sentence word for word.
    pub used_in_model_training: bool,
    pub action_id: String,
    pub session_id: String,
    pub user_id: Option<String>,
    pub event_type: String,
    /// `ActionInteraction$timestamp`, the client-side instant of the interaction.
    pub timestamp: ::aws_smithy_types::DateTime,
    pub received_at: SystemTime,
    pub recommendation_id: Option<String>,
    pub impression: Vec<String>,
    pub properties: Option<serde_json::Value>,
}

/// A registered event tracker and everything ingested through it.
#[derive(Debug, Default, Clone)]
pub struct EventTracker {
    pub tracking_id: String,
    /// The dataset group the tracker belongs to, when whoever registered it knows:
    /// this service never mints it (`CreateEventTracker` does).
    pub dataset_group_arn: Option<String>,
    /// The item-interaction stream, most recent [`MAX_EVENTS_PER_TRACKER`] records in
    /// ingestion order. A `VecDeque` so dropping the oldest record is O(1).
    pub events: VecDeque<StoredEvent>,
    /// The action-interaction stream, most recent
    /// [`MAX_ACTION_INTERACTIONS_PER_TRACKER`] records in ingestion order.
    pub action_interactions: VecDeque<StoredActionInteraction>,
    /// The event ids the ITEM-interaction stream holds its retained records under, which
    /// is how ingestion tells the first event with an id from a subsequent one:
    /// "Amazon Personalize uses the event ID to distinguish unique events. Any subsequent
    /// events after the first with the same event ID are not used in model training"
    /// (`smithy_query(query="doc", shape="Event", member="eventId")`).
    pub event_ids: EventIdCounts,
    /// The same, for the ACTION-interaction stream. Counted separately because the two
    /// streams feed two different datasets (Item interactions and Action interactions),
    /// so an id reused across them identifies two different events, not one.
    pub action_interaction_event_ids: EventIdCounts,
    /// Set by whoever registered the tracker while the resource is busy, to make the
    /// modelled `ResourceInUseException` (409) reachable from state.
    pub in_use: bool,
}

impl EventTracker {
    /// Append an item-interaction event, retaining the most recent
    /// [`MAX_EVENTS_PER_TRACKER`] under [`push_retaining_most_recent`] — the one
    /// retention rule either stream is pushed under, which is why this method states
    /// only what the item-interaction stream IS and not the rule itself.
    ///
    /// `build` is handed whether the arriving event is the FIRST the stream holds under
    /// `event_id` once this push's own retention has been applied, which is what model
    /// training reads off the stored event.
    pub fn push_event(&mut self, event_id: &str, build: impl FnOnce(bool) -> StoredEvent) {
        push_retaining_most_recent(
            &mut self.events,
            &mut self.event_ids,
            MAX_EVENTS_PER_TRACKER,
            |record| record.event_id.as_str(),
            event_id,
            build,
        );
    }

    /// Whether an Action interactions dataset stands behind this tracker's tracking id,
    /// which is what makes its action-interaction stream ingestible at all
    /// ([`ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE`]).
    ///
    /// The dataset GROUP is what ties the two together: an Action interactions dataset's
    /// tracking id is minted with the dataset itself, against that dataset's group, so the
    /// dataset standing behind a tracking id is the group's dataset of that type
    /// ([`dataset_group_dataset`]) — there exactly while the control plane reports that
    /// dataset, since the seam registering the pair withdraws both together.
    ///
    /// A pure read of the registry, and the same question
    /// [`dataset_group_schema_columns`] asks to find the dataset a stream's records are
    /// records OF, which is why both go through one resolution.
    pub fn ingests_action_interactions(&self, datasets: &BTreeMap<String, Dataset>) -> bool {
        dataset_group_dataset(
            datasets,
            self.dataset_group_arn.as_deref(),
            DatasetType::ActionInteractions,
        )
        .is_some()
    }

    /// Append an action-interaction event, retaining the most recent
    /// [`MAX_ACTION_INTERACTIONS_PER_TRACKER`] under the same
    /// [`push_retaining_most_recent`], which decides the arriving record's hold on
    /// `event_id` the same way.
    pub fn push_action_interaction(
        &mut self,
        event_id: &str,
        build: impl FnOnce(bool) -> StoredActionInteraction,
    ) {
        push_retaining_most_recent(
            &mut self.action_interactions,
            &mut self.action_interaction_event_ids,
            MAX_ACTION_INTERACTIONS_PER_TRACKER,
            |record| record.event_id.as_str(),
            event_id,
            build,
        );
    }
}

/// What an ingestion put answers for a `trackingId` whose item-interaction stream this
/// service cannot ingest into — the tracking id resolves to no usable event tracker.
///
/// Amazon Personalize words this refusal against the ACCOUNT the call is authenticated to
/// rather than against the value submitted: the fixed text is `Invalid trackingId in
/// account ` and the single variable part is that account's 12-digit id, which for this
/// emulator is the one account it serves ([`::engine::emulator_account_id`]). Like
/// [`INVALID_DATASET_ARN_MESSAGE`] it names the member that could not be resolved and
/// never the id itself, so the refusal reveals nothing about which ids exist.
pub fn invalid_tracking_id_message() -> String {
    format!(
        "Invalid trackingId in account {}",
        ::engine::emulator_account_id()
    )
}

/// What `PutActionInteractions` answers for a `trackingId` whose action-interaction
/// stream this service cannot ingest into.
///
/// Ingesting action interactions is a capability of what the tracking id names — a
/// tracking id serves them only where an Action interactions dataset stands behind it
/// ([`EventTracker::ingests_action_interactions`]) — so a tracking id this service cannot
/// ingest that stream through is reported as the capability fault it is
/// (`InvalidInputException`, 400) rather than as a missing resource. The whole sentence is
/// fixed: nothing from the request or from state is interpolated into it, so it carries no
/// tracking id and no account.
pub const ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE: &str = "ActionInteractions is not supported.";

/// One stored metadata record — an item, a user or an action — of a dataset.
#[derive(Debug, Clone)]
pub struct Record {
    pub id: String,
    pub properties: Option<serde_json::Value>,
    /// The server clock when the last `Put*` call for this id was ingested.
    pub updated_at: SystemTime,
}

/// The dataset types Amazon Personalize publishes, in the spelling its control plane
/// reports them back in.
///
/// Source: the documentation of `CreateDatasetRequest$datasetType` in the Amazon
/// Personalize control-plane model — "One of the following (case insensitive) values:
/// Interactions, Items, Users, Actions, Action_Interactions"
/// (`smithy_query(query="doc", shape="CreateDatasetRequest", member="datasetType",
/// model_path="services/service-com-amazonaws-personalize-amazonpersonalize/smithy-model/com-amazonaws-personalize-amazonpersonalize.json")`).
/// `CreateDataset` belongs to the `personalize` service, not this one, which is why the
/// catalog is restated here (the sibling crate keeps the same list in its own
/// `canonical_dataset_type`) rather than making one service crate depend on another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatasetType {
    Interactions,
    Items,
    Users,
    Actions,
    ActionInteractions,
}

impl DatasetType {
    /// Every published dataset type, so a caller (or a test) enumerates the set from one
    /// place instead of restating it.
    pub const ALL: [DatasetType; 5] = [
        DatasetType::Interactions,
        DatasetType::Items,
        DatasetType::Users,
        DatasetType::Actions,
        DatasetType::ActionInteractions,
    ];

    /// The canonical spelling, as `CreateDataset` documents it.
    pub fn as_str(self) -> &'static str {
        match self {
            DatasetType::Interactions => "Interactions",
            DatasetType::Items => "Items",
            DatasetType::Users => "Users",
            DatasetType::Actions => "Actions",
            DatasetType::ActionInteractions => "Action_Interactions",
        }
    }

    /// The type `value` names, matched case-insensitively because the control plane
    /// documents the values that way (and renders them upper-cased inside an ARN), or
    /// `None` when it names no published type at all.
    pub fn parse(value: &str) -> Option<Self> {
        DatasetType::ALL
            .into_iter()
            .find(|candidate| candidate.as_str().eq_ignore_ascii_case(value))
    }

    /// The type a dataset ARN names: see [`dataset_type_segment`].
    pub fn from_arn(dataset_arn: &str) -> Option<Self> {
        Self::parse(dataset_type_segment(dataset_arn))
    }
}

/// The segment of a dataset ARN that names its TYPE: a Personalize dataset ARN's
/// resource is `dataset/<dataset group name>/<DATASET_TYPE>`, so the type is the last
/// `/`-delimited segment — a dataset's identity inside its group IS its type, which is
/// why the control plane puts it there instead of a name.
///
/// The one place this emulator decides a dataset's type from its ARN.
pub fn dataset_type_segment(dataset_arn: &str) -> &str {
    dataset_arn.split('/').next_back().unwrap_or(dataset_arn)
}

/// The ARN resource type of a dataset group, whose resource field is
/// `dataset-group/<name>`.
const DATASET_GROUP_RESOURCE_TYPE: &str = "dataset-group";

/// The ARN resource type of a dataset, whose resource field is
/// `dataset/<dataset group name>/<DATASET_TYPE>` — a dataset's identity inside its group
/// is its type, which is what ties a dataset ARN to its group's.
const DATASET_RESOURCE_TYPE: &str = "dataset";

/// Whether `dataset_arn` names a dataset of the dataset group `group_arn`.
///
/// A Personalize dataset ARN's resource is `dataset/<dataset group name>/<DATASET_TYPE>`
/// and a dataset group's is `dataset-group/<name>`, so a dataset belongs to the group
/// whose name its own resource names, in the same partition, vendor, region and account.
/// Read through this tree's one ARN parse (`service_common::arn`).
///
/// Public because the linkage is the same question wherever it is asked — this store
/// resolves the dataset an event stream's records belong to by it, and the inference plane
/// resolves the datasets of the group a campaign was fitted to — so it is stated once here
/// beside the registry that holds both sides of it.
pub fn in_dataset_group(dataset_arn: &str, group_arn: &str) -> bool {
    let Some(group) = ::service_common::arn::parse(group_arn) else {
        return false;
    };
    let Some(dataset) = ::service_common::arn::parse(dataset_arn) else {
        return false;
    };
    if (group.partition, group.vendor, group.region, group.account)
        != (
            dataset.partition,
            dataset.vendor,
            dataset.region,
            dataset.account,
        )
    {
        return false;
    }
    let Some(name) =
        ::service_common::arn::resource_id_of_type(group_arn, DATASET_GROUP_RESOURCE_TYPE)
    else {
        return false;
    };
    ::service_common::arn::resource_id_of_type(dataset_arn, DATASET_RESOURCE_TYPE)
        .and_then(|resource| resource.strip_prefix(name))
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The columns of the `dataset_type` dataset of the dataset group `dataset_group_arn`, as
/// the control plane recorded that dataset's schema ([`Dataset::schema`]).
///
/// What a record put into a dataset this service never sees addressed directly — the
/// interaction dataset an event stream feeds — is validated against: the stream is reached
/// through a tracking id, the tracker records which dataset GROUP it belongs to, and a
/// dataset's own ARN names both its group and its type ([`in_dataset_group`]), so the
/// dataset behind a stream is the group's dataset of that type.
///
/// NO columns — so nothing is constrained — when the tracker records no dataset group,
/// when the group holds no dataset of that type, and when the dataset it holds was
/// registered without a schema: this service never mints a schema, so a column it was not
/// told about constrains nothing.
pub fn dataset_group_schema_columns(
    datasets: &BTreeMap<String, Dataset>,
    dataset_group_arn: Option<&str>,
    dataset_type: DatasetType,
) -> Vec<SchemaColumn> {
    dataset_group_dataset(datasets, dataset_group_arn, dataset_type)
        .and_then(|dataset| dataset.schema.as_deref())
        .map(schema::schema_columns)
        .unwrap_or_default()
}

/// The registered dataset of type `dataset_type` belonging to the dataset group
/// `dataset_group_arn`, or `None` when the group holds none — and when the caller knows no
/// group at all, since a dataset stands behind nothing this service was told no group for.
///
/// A dataset group holds at most one dataset of each type — a dataset's identity inside its
/// group IS its type, which is what its own ARN records ([`in_dataset_group`]) — so this is
/// the one dataset of that type standing behind anything reached through the group.
///
/// The one resolution of "the group's dataset of this type", because every caller asking it
/// is asking about a dataset addressed through a tracking id rather than by its own ARN:
/// which dataset's schema an event-stream record is validated against
/// ([`dataset_group_schema_columns`]), and whether the dataset a stream belongs to stands
/// behind the tracker at all ([`EventTracker::ingests_action_interactions`]).
pub fn dataset_group_dataset<'a>(
    datasets: &'a BTreeMap<String, Dataset>,
    dataset_group_arn: Option<&str>,
    dataset_type: DatasetType,
) -> Option<&'a Dataset> {
    let group_arn = dataset_group_arn?;
    datasets.values().find(|dataset| {
        dataset.dataset_type == Some(dataset_type) && in_dataset_group(&dataset.arn, group_arn)
    })
}

/// A registered dataset and the metadata records put into it. `BTreeMap` so a reader
/// walks the records in a deterministic order.
///
/// A dataset carries the three metadata collections AND its [`DatasetType`], derived
/// once from its ARN when it is registered: the type is what decides which metadata put
/// a dataset serves, so a `PutUsers` into an Items dataset is refused rather than
/// stored.
#[derive(Debug, Default, Clone)]
pub struct Dataset {
    pub arn: String,
    /// The dataset's schema document: the Avro record the control plane's `CreateSchema`
    /// stored and `CreateDataset` associated with this dataset, recorded here because the
    /// ingestion API carries no dataset definition and a metadata put is validated
    /// against the dataset's own columns ([`schema::validate_properties`]).
    ///
    /// `None` for a dataset registered without one, whose records are then validated
    /// against no columns: this service never mints a schema, so a column it was not told
    /// about constrains nothing.
    pub schema: Option<String>,
    /// The type the ARN names, as [`DatasetType::from_arn`] derived it. `None` when that
    /// segment is not one of the published values — such a dataset serves no metadata put
    /// at all (every one of them is refused with `InvalidInputException`).
    pub dataset_type: Option<DatasetType>,
    pub items: BTreeMap<String, Record>,
    pub users: BTreeMap<String, Record>,
    pub actions: BTreeMap<String, Record>,
    /// Set by whoever registered the dataset while it is busy (an import job running,
    /// say), to make the modelled `ResourceInUseException` (409) reachable from state.
    pub in_use: bool,
}

/// Which metadata collection of a dataset a `Put{Items,Users,Actions}` call writes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataKind {
    Items,
    Users,
    Actions,
}

impl MetadataKind {
    /// The dataset type whose records this kind IS — the only type of dataset the
    /// operation carrying these records serves (`PutItems` an Items dataset, `PutUsers` a
    /// Users dataset, `PutActions` an Actions dataset).
    pub fn dataset_type(self) -> DatasetType {
        match self {
            MetadataKind::Items => DatasetType::Items,
            MetadataKind::Users => DatasetType::Users,
            MetadataKind::Actions => DatasetType::Actions,
        }
    }

    /// The member a record of this kind carries its own identifier in — `Item$itemId`,
    /// `User$userId`, `Action$actionId` (`smithy_query(query="shape", shape="Item,User,
    /// Action")`: each of those structures has exactly that member and `properties`) — in
    /// the camel case a `properties` key would spell the matching schema field with.
    ///
    /// Amazon Personalize fills the column that member names from the member rather than
    /// from the record's `properties`, so a schema declaring it does not make it a
    /// property every record must send ([`schema::validate_properties`]). It is ONE name
    /// per kind, not the three together: a record of this kind carries no other id member,
    /// so a column named after another kind's identifier can only be filled from the
    /// properties map.
    pub fn record_id_member(self) -> &'static str {
        match self {
            MetadataKind::Items => "itemId",
            MetadataKind::Users => "userId",
            MetadataKind::Actions => "actionId",
        }
    }

    /// The member a record of this kind carries its `properties` in, as a refusal of that
    /// member names it — `Item.properties`, `User.properties`, `Action.properties`
    /// (`smithy_query(query="shape", shape="Item,User,Action")`: each of those structures
    /// carries `properties` beside its own identifier member).
    ///
    /// Derived from the kind rather than passed in by each handler, so the batch the
    /// operation submits and the member a refusal of it names cannot disagree
    /// ([`parse_properties`] states the refusal against this name).
    pub fn properties_member(self) -> &'static str {
        match self {
            MetadataKind::Items => "Item.properties",
            MetadataKind::Users => "User.properties",
            MetadataKind::Actions => "Action.properties",
        }
    }

    /// How the operation carrying these records words the refusal of a `datasetArn` that
    /// RESOLVES but names a dataset whose type is not [`MetadataKind::dataset_type`].
    ///
    /// This fault is not the unresolvable-ARN fault: both are `InvalidInputException`
    /// (400), so the message is the only thing that tells a caller holding a usable ARN
    /// of the wrong kind apart from one holding an ARN this service cannot resolve at
    /// all. Amazon Personalize words it per ingestion operation, so each kind renders
    /// what its own operation is recorded answering:
    ///
    /// * the actions put identifies the offending dataset and the dataset type it
    ///   ingests — the submitted ARN, then the fixed clause `is not a valid <TYPE>
    ///   dataset`, with `<TYPE>` the type's name upper-cased the way a dataset ARN
    ///   renders it (constant for the operation, `ACTIONS` here);
    /// * the items and users puts state the field-level refusal of the input member,
    ///   [`INVALID_DATASET_ARN_MESSAGE`], which is the text recorded for them against
    ///   both faults.
    pub fn dataset_type_mismatch_message(self, dataset_arn: &str) -> String {
        match self {
            MetadataKind::Actions => format!(
                "{dataset_arn} is not a valid {} dataset.",
                self.dataset_type().as_str().to_ascii_uppercase()
            ),
            MetadataKind::Items | MetadataKind::Users => INVALID_DATASET_ARN_MESSAGE.to_string(),
        }
    }
}

/// What a metadata put answers for a `datasetArn` that resolves to no dataset at all.
///
/// That is a field-level refusal of the input member, which Amazon Personalize states as
/// FIXED text: the member's name prefixed with `Invalid `. Nothing from the request or
/// from state is interpolated into it, so the refusal never echoes the ARN the caller
/// submitted, never names a dataset type, and never reveals whether some other account
/// holds the ARN.
///
/// It is also what the items and users puts answer for an ARN that resolves to a dataset
/// of another type; the actions put words that second fault differently
/// ([`MetadataKind::dataset_type_mismatch_message`]).
pub const INVALID_DATASET_ARN_MESSAGE: &str = "Invalid datasetArn";

impl Dataset {
    /// The collection `kind` names, for reading.
    pub fn records(&self, kind: MetadataKind) -> &BTreeMap<String, Record> {
        match kind {
            MetadataKind::Items => &self.items,
            MetadataKind::Users => &self.users,
            MetadataKind::Actions => &self.actions,
        }
    }

    /// The collection `kind` names, for writing.
    pub fn records_mut(&mut self, kind: MetadataKind) -> &mut BTreeMap<String, Record> {
        match kind {
            MetadataKind::Items => &mut self.items,
            MetadataKind::Users => &mut self.users,
            MetadataKind::Actions => &mut self.actions,
        }
    }
}

/// What a metadata put answers for a `datasetArn` that resolves to a dataset of the type
/// the put serves while that dataset is marked in use: the sentence naming the submitted
/// ARN, which is the whole of the modelled `ResourceInUseException` (409) body.
///
/// ONE rendering for all three puts, because it is one fault of one kind of resource: the
/// three operations write into three collections of the same dataset, so the sentence
/// states the dataset, not the records that were being put into it.
pub fn dataset_in_use_message(dataset_arn: &str) -> String {
    format!("The dataset with the ARN {dataset_arn} is in use.")
}

/// Why a `Put{Items,Users,Actions}` batch was not ingested, with its message already
/// rendered — the same pair of faults, the same wording and the same statuses for all
/// three, so each handler is left only the lift of a rendered failure into the modelled
/// error of its own operation.
#[derive(Debug, Clone)]
pub enum MetadataPutError {
    /// The dataset is marked in use — `ResourceInUseException` (409), worded by
    /// [`dataset_in_use_message`].
    InUse(String),
    /// A record in the batch is not usable, the store cannot be reached, or the batch
    /// would take the collection past [`MAX_RECORDS_PER_DATASET_COLLECTION`] —
    /// `InvalidInputException` (400).
    InvalidInput(String),
}

/// Upsert one batch of `submitted` metadata records into the `kind` collection of the
/// dataset `dataset_arn`, in this service's store in `engine` ([`service_state`] — a store
/// that cannot be reached is the [`STORE_UNAVAILABLE`] input fault, as it is for every
/// other operation of this service).
///
/// This is the whole behaviour of `PutItems`, `PutUsers` and `PutActions`, which differ
/// only in the collection they write and the member they name: a repeated id REPLACES
/// the record stored for it (the latest call for an id is that record, not a second
/// one), and the batch is validated before any of it is stored, so a batch carrying one
/// unusable record stores none of it.
///
/// A batch that would take the collection past
/// [`MAX_RECORDS_PER_DATASET_COLLECTION`] records is refused whole: a metadata record is
/// addressable by its id, so evicting one silently would make a later read of it wrong.
/// Replacing a record already stored never grows the collection, so it is accepted at
/// the cap.
///
/// The `datasetArn` must resolve, and it must resolve to a dataset of the TYPE these
/// records are ([`MetadataKind::dataset_type`]) — two input faults, both
/// `InvalidInputException` (400) and neither a not-found, and neither stores anything.
/// An ARN that resolves to no dataset is the field-level refusal of `datasetArn`,
/// [`INVALID_DATASET_ARN_MESSAGE`]. An ARN that resolves to a dataset of another type (or
/// of no published type at all, since a batch of users is not a batch of items) is the
/// mismatch fault, worded by the operation that carries the records
/// ([`MetadataKind::dataset_type_mismatch_message`]).
///
/// The target is resolved FIRST, so a request that names an unusable (or busy) dataset
/// and also carries an unusable record answers for the target rather than for the
/// record: the stronger, more specific fault is the one the caller has to fix. Both
/// questions the ARN itself is asked are answered before the dataset's transient busy
/// state, so a put no retry could ever serve is refused as the input fault it is rather
/// than as `ResourceInUseException` (409), which asks the caller to come back later.
///
/// Every record is then checked against the dataset's own SCHEMA
/// ([`schema::validate_properties`]) — the columns a record's `properties` are written in
/// another spelling of — so a record missing a column its dataset requires, or carrying a
/// value of a type a column does not hold, is refused (`InvalidInputException`, 400) and
/// the batch stores nothing. The one column the properties map is not asked for is the one
/// the record's own identifier member names ([`MetadataKind::record_id_member`]), and only
/// the required-value rule spares it. A dataset registered without a schema is checked
/// against no columns.
///
/// `record_members` reads the two members the pass needs off one submitted record — its
/// own identifier and its raw `properties` — so each handler states only what its own
/// record type calls them, and the assembly of the batch, the store lookup and the whole
/// rendering of either failure are stated here once for the three operations.
pub fn put_metadata_records<Eng, Record>(
    engine: &Eng,
    dataset_arn: &str,
    kind: MetadataKind,
    submitted: &[Record],
    record_members: impl for<'a> Fn(&'a Record) -> (&'a str, Option<&'a str>),
) -> Result<(), MetadataPutError>
where
    Eng: Send + Sync + 'static,
{
    let state = service_state(engine)
        .ok_or_else(|| MetadataPutError::InvalidInput(STORE_UNAVAILABLE.to_string()))?;
    let mut records: Vec<(&str, Option<&str>)> = Vec::with_capacity(submitted.len());
    for record in submitted {
        records.push(record_members(record));
    }
    let mut store = state.lock();
    ingest_metadata_records(&mut store, dataset_arn, kind, &records)
}

/// The pass itself, over a batch already read off the submitted records: one copy of the
/// rules whatever record type carried them, so the generic entry point above adds no more
/// than the assembly of the batch.
fn ingest_metadata_records(
    state: &mut ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState,
    dataset_arn: &str,
    kind: MetadataKind,
    records: &[(&str, Option<&str>)],
) -> Result<(), MetadataPutError> {
    let records_type = kind.dataset_type();
    let member = kind.properties_member();

    let dataset = state.dataset_mut(dataset_arn).ok_or_else(|| {
        MetadataPutError::InvalidInput(INVALID_DATASET_ARN_MESSAGE.to_string())
    })?;

    // The records' type against the dataset's: the operation decides the records' type
    // and the `datasetArn` the dataset's, and a dataset that is not of the records' type
    // is not a dataset this put can serve. Asked BEFORE the dataset's busy state, because
    // the two faults differ in whether the request could EVER be served: the type is a
    // property of the ARN the caller submitted and no later moment changes it, while being
    // in use is a passing condition of the dataset. Reporting a permanently unservable put
    // as a busy resource would send the caller into a retry that can never succeed.
    if dataset.dataset_type != Some(records_type) {
        return Err(MetadataPutError::InvalidInput(
            kind.dataset_type_mismatch_message(dataset_arn),
        ));
    }

    if dataset.in_use {
        return Err(MetadataPutError::InUse(dataset_in_use_message(dataset_arn)));
    }

    let mut parsed = Vec::with_capacity(records.len());
    {
        // The dataset's own columns, as the control plane recorded them with the ARN, read
        // once for the batch. A record's `properties` ARE those columns in another
        // spelling, so every record is checked against them before any of the batch is
        // stored. A dataset registered without a schema has no columns and constrains
        // nothing.
        let columns = dataset
            .schema
            .as_deref()
            .map(schema::schema_columns)
            .unwrap_or_default();
        for (id, raw) in records {
            let properties = match raw {
                Some(raw) => Some(
                    parse_properties(member, raw, false).map_err(MetadataPutError::InvalidInput)?,
                ),
                None => None,
            };
            schema::validate_properties(&columns, &[kind.record_id_member()], properties.as_ref())
                .map_err(MetadataPutError::InvalidInput)?;
            parsed.push(((*id).to_string(), properties));
        }
    }

    // The batch is refused whole when it would take the collection past its cap. Only
    // the ids the collection does not already hold grow it, and an id the batch repeats
    // grows it once: counting through a set so a batch that upserts one new id twice is
    // charged once.
    let collection = dataset.records_mut(kind);
    let new_ids: BTreeSet<&str> = parsed
        .iter()
        .map(|(id, _)| id.as_str())
        .filter(|id| !collection.contains_key(*id))
        .collect();
    if collection.len() + new_ids.len() > MAX_RECORDS_PER_DATASET_COLLECTION {
        // Reported as the modelled `InvalidInputException` (400) because nothing better
        // is modelled: this service declares only 400/404/409, and the request IS the
        // thing that cannot be served — but the limit is this emulator's capacity, not
        // a rule of the real service, so the message says so.
        return Err(MetadataPutError::InvalidInput(format!(
            "this emulator stores at most {MAX_RECORDS_PER_DATASET_COLLECTION} records per \
             dataset collection, and this request would take it to {}",
            collection.len() + new_ids.len()
        )));
    }

    let updated_at = SystemTime::now();
    for (id, properties) in parsed {
        collection.insert(
            id.clone(),
            Record {
                id,
                properties,
                updated_at,
            },
        );
    }
    Ok(())
}

/// Per-service state for com-amazonaws-personalizeevents-amazonpersonalizeevents. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState {
    /// Every known event tracker, keyed by its `trackingId`.
    pub event_trackers: BTreeMap<String, EventTracker>,
    /// Every known dataset, keyed by its ARN.
    pub datasets: BTreeMap<String, Dataset>,
    /// How many `eventId`s this store has minted for events whose caller omitted one.
    /// Monotonic and never reset — the uniqueness of a generated id rests on it, so
    /// [`generate_event_id`] is the only thing that advances it.
    pub generated_event_ids: u64,
}

impl ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState {
    /// Register the event tracker `tracking_id`, or return the one already registered
    /// with its streams intact — registering is idempotent, so seeding twice never
    /// discards what was ingested.
    ///
    /// This is the ONLY way a tracker comes into existence: no modelled operation
    /// creates one, because a `trackingId` is minted by `CreateEventTracker` in the
    /// Personalize control plane. Answers `None` when the tracker is not known and the
    /// store already holds [`MAX_EVENT_TRACKERS`] of them.
    pub fn register_event_tracker(
        &mut self,
        tracking_id: &str,
        dataset_group_arn: Option<String>,
    ) -> Option<&mut EventTracker> {
        if !self.event_trackers.contains_key(tracking_id)
            && self.event_trackers.len() >= MAX_EVENT_TRACKERS
        {
            return None;
        }
        let tracker = self
            .event_trackers
            .entry(tracking_id.to_string())
            .or_insert_with(|| EventTracker {
                tracking_id: tracking_id.to_string(),
                ..EventTracker::default()
            });
        if dataset_group_arn.is_some() {
            tracker.dataset_group_arn = dataset_group_arn;
        }
        Some(tracker)
    }

    /// The tracker `tracking_id`, or `None` when it was never registered.
    pub fn event_tracker_mut(&mut self, tracking_id: &str) -> Option<&mut EventTracker> {
        self.event_trackers.get_mut(tracking_id)
    }

    /// Drop the tracker `tracking_id` and the streams ingested through it: whoever
    /// registered it reports it gone, so this service stops ingesting through it.
    ///
    /// Forgetting a tracking id that was never registered changes nothing, so a repeated
    /// delete is harmless.
    pub fn forget_event_tracker(&mut self, tracking_id: &str) {
        self.event_trackers.remove(tracking_id);
    }

    /// Register the dataset `dataset_arn`, or return the one already registered with
    /// its records intact.
    ///
    /// The dataset's [`DatasetType`] is DERIVED from the ARN here — the one place that
    /// decides it — so every dataset in the registry carries the type its ARN names
    /// without the seam having to be told it twice.
    ///
    /// Answers `None` once the store holds [`MAX_DATASETS`] of them, for the same
    /// reason as [`Self::register_event_tracker`].
    pub fn register_dataset(&mut self, dataset_arn: &str) -> Option<&mut Dataset> {
        if !self.datasets.contains_key(dataset_arn) && self.datasets.len() >= MAX_DATASETS {
            return None;
        }
        Some(
            self.datasets
                .entry(dataset_arn.to_string())
                .or_insert_with(|| Dataset {
                    arn: dataset_arn.to_string(),
                    dataset_type: DatasetType::from_arn(dataset_arn),
                    ..Dataset::default()
                }),
        )
    }

    /// The dataset `dataset_arn`, or `None` when it was never registered.
    pub fn dataset_mut(&mut self, dataset_arn: &str) -> Option<&mut Dataset> {
        self.datasets.get_mut(dataset_arn)
    }

    /// Drop the dataset `dataset_arn` and everything put into it: whoever registered it
    /// reports it gone, so this service stops ingesting into it and a metadata put naming
    /// it is refused as the unresolvable `datasetArn` it now is
    /// ([`INVALID_DATASET_ARN_MESSAGE`]).
    ///
    /// Forgetting a dataset that was never registered changes nothing, so a repeated
    /// delete is harmless.
    pub fn forget_dataset(&mut self, dataset_arn: &str) {
        self.datasets.remove(dataset_arn);
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>)
}

/// In which order a metadata put answers the faults of its `datasetArn`, driven through the
/// router.
#[cfg(test)]
#[path = "state/metadata_put_target_refusal_order.rs"]
mod metadata_put_target_refusal_order;

/// How the one pass behind the three metadata puts renders either of its failures, driven
/// through the router.
#[cfg(test)]
#[path = "state/metadata_put_failure_rendering.rs"]
mod metadata_put_failure_rendering;

/// Which tracking ids an action-interaction stream can be ingested through, driven through
/// the router.
#[cfg(test)]
#[path = "state/action_interactions_capability.rs"]
mod action_interactions_capability;
