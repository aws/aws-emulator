// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-personalize-amazonpersonalize service.
//!
//! Personalize addresses every resource by ARN, and an ARN is minted from the
//! resource's own identity (a schema's and a dataset group's name, a dataset's group and
//! type), so each map below is keyed by the ARN and no separate name index is needed: a
//! duplicate-name create mints an ARN that is already present.
//!
//! The maps are `BTreeMap`s, so a `List*` enumerates in a stable order and an opaque
//! `nextToken` only has to carry the key the previous page ended on.
//!
//! Besides the state itself this module holds the helpers more than one operation needs —
//! ARN minting, the create-status clock, the page/token codec and the shared value
//! checks — so the handlers of the dataset-group lifecycle cannot drift from each other.

pub mod batch_segments;
pub mod export;
pub mod import;
pub mod ingested;
#[cfg(test)]
mod campaign_deletion;
#[cfg(test)]
mod import_job_lifecycle;
pub mod metric_attribution;
#[cfg(test)]
mod metric_attribution_output;
#[cfg(test)]
mod missing_resource_reporting;
#[cfg(test)]
mod mutations_reach_the_next_read;
pub mod pipeline;
pub mod recommenders;
#[cfg(test)]
mod reported_timestamps;
pub mod tagging;
pub mod trackers;
pub mod training;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    Dataset, DatasetGroup, DatasetGroupSummary, DatasetSchema, DatasetSchemaSummary,
    DatasetSummary, DatasetUpdateSummary, Tag,
};

/// What `CreateSchema` persists, and what `DescribeSchema` reconstructs a
/// [`DatasetSchema`] from.
#[derive(Debug, Clone)]
pub struct SchemaRecord {
    pub name: String,
    pub schema_arn: String,
    /// The Avro schema document exactly as the caller supplied it.
    pub schema: String,
    pub domain: Option<String>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The tags attached to this schema. `CreateSchema` takes no `tags` member at all
    /// (`smithy_query(query="operation", operation="CreateSchema")`), so a schema is
    /// created holding none; a later `TagResource` is what attaches them, like any other
    /// resource this store addresses by ARN ([`tagging`]).
    pub tags: Vec<Tag>,
}

/// What `CreateDatasetGroup` persists, and what `DescribeDatasetGroup` /
/// `ListDatasetGroups` reconstruct a [`DatasetGroup`] / [`DatasetGroupSummary`] from.
///
/// `status` is NOT stored: the model documents the progression "CREATE PENDING > CREATE
/// IN_PROGRESS > ACTIVE", so the status is a function of the clock and is derived from
/// `active_at` on every read (see [`creation_status`]).
#[derive(Debug, Clone)]
pub struct DatasetGroupRecord {
    pub name: String,
    pub dataset_group_arn: String,
    /// The region this group's ARN is scoped to, so a dataset created in the group is
    /// minted in the SAME region as its group whichever region the create is signed for.
    pub region: String,
    pub role_arn: Option<String>,
    pub kms_key_arn: Option<String>,
    pub domain: Option<String>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this group its `ACTIVE` status.
    pub active_at: SystemTime,
    pub tags: Vec<Tag>,
}

/// What `CreateDataset` persists, and what `DescribeDataset` / `ListDatasets` reconstruct
/// a [`Dataset`] / [`DatasetSummary`] from. `status` is derived exactly as it is for a
/// dataset group.
#[derive(Debug, Clone)]
pub struct DatasetRecord {
    pub name: String,
    pub dataset_arn: String,
    pub dataset_group_arn: String,
    /// The dataset's type, in the UPPER-CASE name Amazon Personalize identifies a type
    /// by — the same spelling the dataset's own ARN carries as its last segment. The
    /// create accepts the member case-insensitively
    /// ([`canonical_dataset_type`]) and the casing it was written in is not part of the
    /// dataset, so every read reports this one spelling.
    pub dataset_type: String,
    pub schema_arn: String,
    /// The tracking id Amazon Personalize provides for an ACTION INTERACTIONS dataset and
    /// for no other type: "The ID of the event tracker for an Action interactions
    /// dataset. You specify the tracker's ID in the `PutActionInteractions` API
    /// operation" (`smithy_query(query="doc", shape="Dataset", member="trackingId")`).
    /// Minted once by the create and kept, so every read of the dataset reports the same
    /// id.
    pub tracking_id: Option<String>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this dataset its `ACTIVE` status.
    pub active_at: SystemTime,
    pub tags: Vec<Tag>,
    /// The records a `CreateDatasetImportJob` actually read out of object storage and
    /// imported into this dataset, each row keyed by its CSV column name.
    ///
    /// This is the dataset's BULK content: "a dataset import job replaces any existing
    /// data in the dataset that you imported in bulk" (`CreateDatasetImportJob` doc), so
    /// a `FULL` import replaces it and an `INCREMENTAL` one adds to it. It is what a
    /// solution version is later trained on ([`training::train`]), so no campaign ever
    /// recommends an item no import and no ingestion put there.
    pub imported: Vec<import::Row>,
    /// The latest schema replacement `UpdateDataset` applied to this dataset, or `None`
    /// for a dataset whose schema has never been replaced — "Describes the latest update
    /// to the dataset" (`smithy_query(query="shape", shape="Dataset")`), so a dataset no
    /// update was ever asked for describes none.
    pub latest_update: Option<DatasetUpdateRecord>,
}

/// What `UpdateDataset` records about the schema replacement it applied, and what
/// `DescribeDataset` reconstructs a [`DatasetUpdateSummary`] from.
///
/// `status` is NOT stored: like a create's, the update's status is a function of the clock
/// and is derived from `active_at` on every read ([`creation_status`]).
#[derive(Debug, Clone)]
pub struct DatasetUpdateRecord {
    /// "The Amazon Resource Name (ARN) of the schema that replaced the previous schema of
    /// the dataset" (`smithy_query(query="shape", shape="DatasetUpdateSummary")`).
    pub schema_arn: String,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this update its terminal status.
    pub active_at: SystemTime,
}

/// Per-service state for com-amazonaws-personalize-amazonpersonalize. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsPersonalizeAmazonpersonalizeState {
    /// Schemas, keyed by `schemaArn`.
    pub schemas: BTreeMap<String, SchemaRecord>,
    /// Dataset groups, keyed by `datasetGroupArn`.
    pub dataset_groups: BTreeMap<String, DatasetGroupRecord>,
    /// Datasets, keyed by `datasetArn`.
    pub datasets: BTreeMap<String, DatasetRecord>,
    /// Event trackers, keyed by `eventTrackerArn`.
    pub event_trackers: BTreeMap<String, trackers::EventTrackerRecord>,
    /// Dataset import jobs, keyed by `datasetImportJobArn`.
    pub dataset_import_jobs: BTreeMap<String, pipeline::DatasetImportJobRecord>,
    /// Dataset export jobs, keyed by `datasetExportJobArn`.
    pub dataset_export_jobs: BTreeMap<String, export::DatasetExportJobRecord>,
    /// Solutions, keyed by `solutionArn`.
    pub solutions: BTreeMap<String, pipeline::SolutionRecord>,
    /// Solution versions, keyed by `solutionVersionArn`.
    pub solution_versions: BTreeMap<String, pipeline::SolutionVersionRecord>,
    /// Campaigns, keyed by `campaignArn`.
    pub campaigns: BTreeMap<String, pipeline::CampaignRecord>,
    /// Filters, keyed by `filterArn`.
    pub filters: BTreeMap<String, pipeline::FilterRecord>,
    /// Recommenders, keyed by `recommenderArn`.
    pub recommenders: BTreeMap<String, recommenders::RecommenderRecord>,
    /// Metric attributions, keyed by `metricAttributionArn`.
    pub metric_attributions: BTreeMap<String, metric_attribution::MetricAttributionRecord>,
    /// Batch segment jobs, keyed by `batchSegmentJobArn`.
    pub batch_segment_jobs: BTreeMap<String, batch_segments::BatchSegmentJobRecord>,
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsPersonalizeAmazonpersonalizeState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsPersonalizeAmazonpersonalizeState>)
}

/// The INGESTION registry in the shared engine: call it with a handler's `&*self.engine`.
///
/// A `datasetArn` is minted HERE (`CreateDataset`) and used by Amazon Personalize Events,
/// whose own API carries no dataset definition: a `PutItems` names an ARN and nothing
/// else. So that data plane can resolve the ARN only because this service recorded it, in
/// the registry that crate's store already reads
/// ([`::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState`]).
/// The engine keys state by TYPE, so a copy of its own inside
/// [`ComAmazonawsPersonalizeAmazonpersonalizeState`] would be invisible to that reader.
///
/// LOCK ORDER: a writer takes [`service_state`] first and this registry second, and the
/// ingestion handlers take only their own store, so the order cannot invert.
///
/// Answers `None` only for an engine that is not the shared in-memory one; the
/// registration is an aid to another service, so leave it unwritten then.
pub fn ingestion_registry<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState,
            >,
        )
}

// ---------------------------------------------------------------------------
// Store bounds
// ---------------------------------------------------------------------------

/// How many schemas this store holds before a NEW `CreateSchema` is refused with the
/// modelled `LimitExceededException`.
///
/// This is the EMULATOR's own bound, not a claim about any AWS account quota: a
/// long-lived emulator serves many callers and `name` is a free-form string, so without a
/// ceiling N requests leave N resident records for ever. It is set far above any realistic
/// workflow, so nothing a test or a client does legitimately reaches it.
pub const MAX_SCHEMAS: usize = 10_000;

/// The same bound for dataset groups. See [`MAX_SCHEMAS`].
pub const MAX_DATASET_GROUPS: usize = 10_000;

/// The same bound for datasets. See [`MAX_SCHEMAS`].
pub const MAX_DATASETS: usize = 50_000;

/// The same bound for dataset import jobs. See [`MAX_SCHEMAS`].
pub const MAX_DATASET_IMPORT_JOBS: usize = 1_000;

/// The same bound for solutions. See [`MAX_SCHEMAS`].
pub const MAX_SOLUTIONS: usize = 1_000;

/// The same bound for solution versions. See [`MAX_SCHEMAS`].
///
/// Lower than the resource bounds above because a solution version retains the CATALOG
/// it was trained on, so each one costs memory rather than a record; how much in total is
/// bounded by [`pipeline::MAX_RETAINED_CATALOG_ENTRIES`].
pub const MAX_SOLUTION_VERSIONS: usize = 500;

/// The same bound for campaigns, which keep a copy of their solution version's catalog
/// in the inference registry. See [`MAX_SOLUTION_VERSIONS`].
pub const MAX_CAMPAIGNS: usize = 500;

/// The same bound for filters. See [`MAX_SCHEMAS`].
pub const MAX_FILTERS: usize = 1_000;

/// The same bound for recommenders, which keep a copy of the catalog they were fitted to
/// in the inference registry exactly as a campaign does. See [`MAX_CAMPAIGNS`].
pub const MAX_RECOMMENDERS: usize = 500;

// ---------------------------------------------------------------------------
// Request-derived values
// ---------------------------------------------------------------------------

/// The region every ARN this service mints is scoped to when the request carries no
/// SigV4 credential scope.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The region to stamp into an ARN for this request.
pub fn request_region(parts: &http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

// ---------------------------------------------------------------------------
// ARNs
// ---------------------------------------------------------------------------

/// A schema's ARN: `arn:aws:personalize:<region>:<account>:schema/<name>`.
///
/// Derived from the name, so a schema deleted and created again under the same name is
/// never handed two ARNs that are both "current", and the value is reproducible rather
/// than per-run.
pub fn schema_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("personalize", region, &format!("schema/{name}"))
}

/// A dataset group's ARN: `arn:aws:personalize:<region>:<account>:dataset-group/<name>`.
pub fn dataset_group_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("personalize", region, &format!("dataset-group/{name}"))
}

/// A dataset's ARN:
/// `arn:aws:personalize:<region>:<account>:dataset/<dataset group name>/<DATASET_TYPE>`.
///
/// A dataset's identity inside its group is its TYPE, not its name — the model documents
/// that a group holds at most one dataset of each type — so the type, upper-cased the way
/// Personalize renders it in an ARN and holds it on the record, is the last segment.
pub fn dataset_arn(region: &str, dataset_group_name: &str, dataset_type: &str) -> String {
    ::emulator_server::emulator_arn(
        "personalize",
        region,
        &format!(
            "dataset/{dataset_group_name}/{}",
            dataset_type.to_ascii_uppercase()
        ),
    )
}

// ---------------------------------------------------------------------------
// Refusal wording
// ---------------------------------------------------------------------------
//
// Personalize words each refusal class itself rather than letting a rejection site compose
// a local diagnostic, so the text lives here. Only the parts the service itself varies are
// arguments — and the not-found class varies by the LOOKUP that failed: the kind of
// resource the ARN addresses, together with what the call was doing with it, since a kind's
// delete and its reads need not word the class alike.

/// The kind of resource a lookup failed to resolve, one half of what selects the not-found
/// sentence; the other half is the kind of call that resolved it, which is which entry point
/// words the refusal ([`resource_not_found_message`] for a read or a reference,
/// [`delete_not_found_message`] for a delete).
///
/// Only the resources an ACCOUNT holds are here. A recipe is published by the service
/// rather than created by a caller, so an ARN naming no recipe is an unsupported parameter
/// value ([`pipeline::unsupported_recipe_message`]) and not a missing resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingResource {
    Schema,
    DatasetGroup,
    Dataset,
    DatasetImportJob,
    DatasetExportJob,
    Solution,
    SolutionVersion,
    Campaign,
    Filter,
    EventTracker,
    Recommender,
    MetricAttribution,
    BatchSegmentJob,
}

/// What a lookup that READS or merely REFERENCES a resource answers for `arn`, in the
/// wording Personalize uses for that kind of resource. The ARN the caller asked about is
/// the sentence's one variable part.
///
/// A DELETE's own lookup is worded by [`delete_not_found_message`]: Personalize selects the
/// not-found sentence per LOOKUP — the call together with the kind — and for some kinds the
/// delete names the kind where every read of the same resource does not.
pub fn resource_not_found_message(resource: MissingResource, arn: &str) -> String {
    match resource {
        MissingResource::Schema => arn_generic_not_found_message(arn),
        MissingResource::DatasetGroup => kind_not_found_message("dataset group", arn),
        MissingResource::Dataset => kind_not_found_message("dataset", arn),
        MissingResource::Solution => kind_not_found_message("solution", arn),
        MissingResource::DatasetImportJob => kind_not_found_message("dataset import job", arn),
        MissingResource::Filter => kind_not_found_message("filter", arn),
        MissingResource::MetricAttribution => kind_not_found_message("metric attribution", arn),
        MissingResource::BatchSegmentJob => kind_not_found_message("batch segment job", arn),
        // Every other kind this service addresses by ARN reads the same sentence: the
        // ARN the caller named is its one variable part. A solution VERSION is among
        // them — Amazon Personalize words a version lookup Arn-generically even though
        // the version's ARN is its solution's with the version id appended.
        MissingResource::SolutionVersion
        | MissingResource::DatasetExportJob
        | MissingResource::Campaign
        | MissingResource::Recommender
        | MissingResource::EventTracker => arn_generic_not_found_message(arn),
    }
}

/// What a DELETE whose own lookup resolves to nothing answers for `arn`.
///
/// Personalize words the not-found class per LOOKUP rather than per kind alone: for some
/// kinds the delete names the kind of resource while every READ of the same resource words
/// the class Arn-generically, so the delete path selects its sentence here instead of
/// through [`resource_not_found_message`], which stays the wording of a read or a
/// reference. Where the two agree the match falls through to it, so each sentence the two
/// paths share is still written once.
pub fn delete_not_found_message(resource: MissingResource, arn: &str) -> String {
    match resource {
        // The EVENT TRACKER is the kind whose two paths differ: its delete names the kind,
        // while `DescribeEventTracker` answers the Arn-generic sentence for the very same
        // ARN.
        MissingResource::EventTracker => kind_not_found_message("event tracker", arn),
        read_alike => resource_not_found_message(read_alike, arn),
    }
}

/// The kind-naming not-found sentence: the fixed text around `kind`, the kind of resource
/// spelled as Personalize words it in prose, with the ARN the caller asked about last.
fn kind_not_found_message(kind: &str, arn: &str) -> String {
    format!("The given {kind} does not exist: {arn}")
}

/// The Arn-generic not-found sentence: the ARN the caller asked about is its one variable
/// part, and it names neither the kind of resource nor the operation that looked it up.
///
/// A read of every kind but the dataset group, the dataset, the solution, the dataset
/// import job and the filter reads it, and so does a
/// lookup whose ARN names a kind this store holds no resources of at all
/// ([`tagging::not_found_message`]) — a caller must not learn from the wording which
/// resource kinds this emulator implements.
pub fn arn_generic_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// What a create whose resource already exists answers, for the ARN of the resource it
/// collided with: the sentence is Arn-generic, naming neither the resource kind nor the
/// name the caller asked for, so one wording serves every create this service holds a
/// resource for.
pub fn resource_already_exists_message(arn: &str) -> String {
    format!("Another resource with Arn {arn} already exists.")
}

/// What a schema document that does not declare every field its dataset type requires
/// answers, for the names it left out: the sentence's fixed text is followed by the
/// bracketed, comma-separated list of those names.
///
/// `missing` is expected in the order the dataset type requires its fields (see
/// [`required_schema_fields`]), so two documents omitting the same names read the same
/// however their own field lists are ordered.
pub fn missing_schema_fields_message(missing: &[&str]) -> String {
    format!("Schema is missing required fields: [{}]", missing.join(", "))
}

/// What a schema REPLACEMENT that no longer declares a field the dataset's current schema
/// declares answers, for the names it left out.
///
/// A different class from [`missing_schema_fields_message`], which words a document that
/// does not declare the fields its DATASET TYPE requires: this one refuses an otherwise
/// well-formed document for removing a column the dataset already has, and its second
/// sentence is the invariant reason ("Update a dataset to replace its schema with a new or
/// existing one" — a replacement may only ADD fields). The bracketed, comma-separated list
/// of the omitted names is the one variable part, and the names are lower-cased however the
/// schema declares them, so one dropped field reads the same whatever case it is spelled
/// in.
pub fn dropped_schema_fields_message(dropped: &[&str]) -> String {
    let names: Vec<String> = dropped
        .iter()
        .map(|field| field.to_ascii_lowercase())
        .collect();
    format!(
        "Missing field(s) in new schema: [{}]. Deletion of schema fields is not supported yet.",
        names.join(", ")
    )
}

/// What a schema delete still referenced by a dataset answers. The whole sentence is
/// fixed: it names neither the schema nor the datasets holding it, however many there
/// are, so a caller never learns the referencing ARNs from the refusal.
pub const SCHEMA_IN_USE_MESSAGE: &str =
    "The provided schema is being referenced by one or more datasets";

/// What a create whose dataset group holds no records yet answers — fixed in the same
/// way, naming neither the group, the operation nor the datasets it holds.
///
/// A solution is fitted to the records of its dataset group, and a filter selects what a
/// recommendation drawn from them may return, so Amazon Personalize takes neither for a
/// group nothing has been loaded into: the records arrive either as the bulk data a
/// dataset import job read in or as the stream the ingestion data plane takes
/// ([`holds_records`]).
pub const GROUP_RECORDS_REQUIRED_MESSAGE: &str = "Dataset group must contain an \
     INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS";

/// What a dataset-group delete that still holds datasets answers — fixed in the same way,
/// naming neither the group nor its datasets.
pub const DATASET_GROUP_IN_USE_MESSAGE: &str =
    "The provided dataset-group is being referenced by one or more datasets";

/// What this service answers a request that needs an IAM service role and names none: the
/// whole sentence is the class's fixed text, naming neither the operation, the member nor
/// anything of the request.
///
/// One sentence serves every such request, whether the role is the one a job reads its data
/// under ("you must specify an IAM service role that has permission to read from the data
/// source" — `smithy_query(query="doc", shape="CreateDatasetImportJob")`) or the one that
/// has to accompany a KMS key ("If you specify a KMS key, you must also include an Identity
/// and Access Management (IAM) role that has permission to access the key" —
/// `smithy_query(query="doc", shape="CreateDatasetGroup")`).
pub const MISSING_ROLE_ARN_MESSAGE: &str = "Please provide a valid Role ARN";

/// What this service answers a request that names an IAM role without the KMS key the role
/// is only valid alongside ("Supplying an IAM role is only valid when also specifying a KMS
/// key" — `smithy_query(query="doc", shape="CreateDatasetGroupRequest", member="roleArn")`):
/// the other direction of the same pairing, and fixed text in the same way.
pub const MISSING_KMS_KEY_ARN_MESSAGE: &str =
    "Provide a non-empty value for kms key arn for the provided role.";

/// What a solution delete that a campaign still deploys a version of answers — fixed in the
/// same way, naming neither the solution nor the campaigns deploying it, however many
/// there are: "Before deleting a solution, you must delete all campaigns based on the
/// solution" (`DeleteSolution` doc).
pub const SOLUTION_IN_USE_MESSAGE: &str =
    "The provided solution is being referenced by one or more campaigns";

/// What an operation whose dataset group must ALREADY hold a dataset of one type answers
/// when the group holds none of it: the sentence names the type, in the upper-case spelling
/// the service identifies a dataset type by, and the group ARN the request asked for —
/// those two are its only variable parts.
pub fn missing_dataset_message(dataset_type: &str, dataset_group_arn: &str) -> String {
    format!(
        "Missing {} dataset with datasetgroup: [{dataset_group_arn}]",
        dataset_type.to_ascii_uppercase()
    )
}

/// What a schema replacement asked for a dataset whose schema this service does not
/// replace answers ([`DATASET_TYPES_WITHOUT_SCHEMA_REPLACEMENT`]): the dataset ARN the
/// request named and the type it is of, in the upper-case spelling the service identifies a
/// dataset type by, are the sentence's only variable parts.
pub fn dataset_schema_replacement_unsupported_message(
    dataset_arn: &str,
    dataset_type: &str,
) -> String {
    format!(
        "Failed to update dataset: {dataset_arn}. Updates to {} dataset is not supported.",
        dataset_type.to_ascii_uppercase()
    )
}

// ---------------------------------------------------------------------------
// The create-status clock
// ---------------------------------------------------------------------------

/// `CREATE PENDING`: the first status a freshly created dataset group or dataset reports.
pub const STATUS_CREATE_PENDING: &str = "CREATE PENDING";
/// `CREATE IN_PROGRESS`: the second status of the documented progression.
pub const STATUS_CREATE_IN_PROGRESS: &str = "CREATE IN_PROGRESS";
/// `ACTIVE`: the terminal status of a successful create.
pub const STATUS_ACTIVE: &str = "ACTIVE";
/// `CREATE FAILED`: the terminal status of a create whose own work did not succeed —
/// the import a dataset import job could not read, the training a solution version had
/// no data for. The model documents it as the alternative terminal state of those
/// progressions ("CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED").
pub const STATUS_CREATE_FAILED: &str = "CREATE FAILED";
/// `CREATE STOPPING`: a solution version whose creation a caller asked to stop, while the
/// stop is still outstanding. One of the states the model documents for a solution version
/// (`smithy_query(query="doc", shape="SolutionVersion", member="status")`), reached only
/// through `StopSolutionVersionCreation`.
pub const STATUS_CREATE_STOPPING: &str = "CREATE STOPPING";
/// `CREATE STOPPED`: the terminal status of a solution version whose creation was stopped
/// — "You cannot resume creating a solution version once it has been stopped"
/// (`StopSolutionVersionCreation` doc).
pub const STATUS_CREATE_STOPPED: &str = "CREATE STOPPED";

/// How long after a create this emulator withholds the new resource's terminal status:
/// no time at all, because the create has already done that resource's work.
///
/// Every provisioning stage here is carried out IN PROCESS, inside the create that starts
/// it and before that create answers: a dataset group, a dataset, an event tracker, a
/// filter and a solution are minted and stored, a dataset import job reads the object and
/// stores its rows, a dataset export job writes its object, a solution version is trained
/// on the records its dataset group holds, and a campaign copies that trained catalog into
/// the inference registry. The outcome — success, or failure with the reason the work
/// recorded — is therefore already decided and already persisted when the create returns,
/// and nothing about the resource is left for a later instant to settle.
///
/// Amazon Personalize documents the progression "CREATE PENDING > CREATE IN_PROGRESS >
/// ACTIVE" and that "you must wait until the status of the dataset group is ACTIVE before
/// adding a dataset to the group", but documents no DURATION for it. A wall-clock span of
/// this emulator's own choosing would then be the only reason a finished stage reported a
/// transient status, and a client written against AWS cadences can only discover the
/// change by sleeping its next poll interval — one AWS-sized interval per stage, for work
/// that is already complete. So the terminal status falls due at the instant the create
/// answers: the FIRST `Describe*` after a create reports `ACTIVE`, or `CREATE FAILED` with
/// the reason, and each poll loop of a provisioning pipeline exits on its first iteration.
///
/// The derivation is unchanged and stays a pure function of the stored due instant
/// ([`creation_status`]), so a stage whose work really is outstanding — one chained behind
/// a stage that is not due yet ([`pipeline::due_after`]) — still reports the documented
/// transient statuses until it is due.
pub const CREATE_SPAN: Duration = Duration::ZERO;

/// The instant a resource created at `created_at` is due its terminal status.
pub fn active_at(created_at: SystemTime) -> SystemTime {
    created_at + CREATE_SPAN
}

/// The status of WORK that began at `started_at` and whose completion falls due at
/// `due_at`.
///
/// A pure function of those two stored instants and the current time: a read reports the
/// transition the clock has already made due and writes nothing, so two callers reading at
/// the same instant see the same status. The documented progression's transient states are
/// what a read before the due instant reports — `CREATE IN_PROGRESS` once the second half
/// of the span the work was given has begun, `CREATE PENDING` before that — so a client
/// polling work that is genuinely outstanding walks the states the model documents for it.
pub fn progress_status(started_at: SystemTime, due_at: SystemTime) -> &'static str {
    let now = SystemTime::now();
    if now >= due_at {
        return STATUS_ACTIVE;
    }
    let span = due_at.duration_since(started_at).unwrap_or_default();
    match due_at.checked_sub(span / 2) {
        Some(in_progress_at) if now >= in_progress_at => STATUS_CREATE_IN_PROGRESS,
        _ => STATUS_CREATE_PENDING,
    }
}

/// Whether `status` is one of the documented statuses a create reports while its work is
/// still outstanding, rather than one it ends in.
pub fn is_creating(status: &str) -> bool {
    status == STATUS_CREATE_PENDING || status == STATUS_CREATE_IN_PROGRESS
}

/// The status of a resource whose terminal status falls due at `active_at`.
///
/// The work such a resource's create carries out is the create itself ([`CREATE_SPAN`]),
/// so the span it is read against begins where it ends; a resource is only ever not-due
/// because the stage it depends on is not ([`pipeline::due_after`]).
pub fn creation_status(active_at: SystemTime) -> &'static str {
    progress_status(
        active_at.checked_sub(CREATE_SPAN).unwrap_or(active_at),
        active_at,
    )
}

/// The status of WORK that began at `started_at`, falls due at `due_at` and could FAIL:
/// `ACTIVE` once the clock has made its completion due and the work succeeded,
/// `CREATE FAILED` once it is due and the work did not, and the transient statuses of
/// [`progress_status`] before then.
pub fn work_status(
    started_at: SystemTime,
    due_at: SystemTime,
    failure_reason: Option<&str>,
) -> &'static str {
    match progress_status(started_at, due_at) {
        STATUS_ACTIVE if failure_reason.is_some() => STATUS_CREATE_FAILED,
        status => status,
    }
}

/// The status of a resource whose own work could FAIL: `ACTIVE` once the clock has made
/// its completion due and the work succeeded, `CREATE FAILED` once it is due and the
/// work did not, and the transient statuses of [`creation_status`] before then.
///
/// `failure_reason` is the reason the work recorded when it ran, so the terminal status
/// is a function of what actually happened plus the clock — never of the read.
pub fn terminal_status(active_at: SystemTime, failure_reason: Option<&str>) -> &'static str {
    match creation_status(active_at) {
        STATUS_ACTIVE if failure_reason.is_some() => STATUS_CREATE_FAILED,
        status => status,
    }
}

/// A `SystemTime` as the modelled timestamp type, at the resolution a modelled timestamp
/// carries.
///
/// Every `Date` member of this service is an epoch-seconds timestamp with no format
/// override, and such a value is reported to at most millisecond resolution, so the
/// sub-millisecond remainder of the instant the host's clock happened to hand out is not
/// part of the modelled value and is dropped here — once, for every `Describe*`/`List*`
/// output, which all build their timestamps through this helper.
///
/// An instant before the epoch, and one beyond what the modelled type can carry, saturate
/// at the epoch and at the largest value respectively rather than wrapping; neither is
/// reachable from a clock this process reads.
pub fn timestamp_of(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let millis = i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX);
    ::aws_smithy_types::DateTime::from_millis(millis)
}

// ---------------------------------------------------------------------------
// Output shapes, rebuilt from the records
// ---------------------------------------------------------------------------

/// The `DatasetSchema` `DescribeSchema` returns for a stored record.
pub fn dataset_schema_of(record: &SchemaRecord) -> DatasetSchema {
    DatasetSchema {
        name: Some(record.name.clone()),
        schema_arn: Some(record.schema_arn.clone()),
        schema: Some(record.schema.clone()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        domain: record.domain.clone(),
    }
}

/// The `DatasetSchemaSummary` `ListSchemas` returns for a stored record.
///
/// A summary is the describe answer without the schema document itself: "Provides a
/// summary of the properties of a dataset schema. For a complete listing, call the
/// DescribeSchema API" (`smithy_query(query="doc", shape="DatasetSchemaSummary")`), so a
/// listing never carries the Avro document a describe serves.
pub fn schema_summary_of(record: &SchemaRecord) -> DatasetSchemaSummary {
    DatasetSchemaSummary {
        name: Some(record.name.clone()),
        schema_arn: Some(record.schema_arn.clone()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        domain: record.domain.clone(),
    }
}

/// The `DatasetGroup` `DescribeDatasetGroup` returns for a stored record.
pub fn dataset_group_of(record: &DatasetGroupRecord) -> DatasetGroup {
    DatasetGroup {
        name: Some(record.name.clone()),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        status: Some(creation_status(record.active_at).to_string()),
        role_arn: record.role_arn.clone(),
        kms_key_arn: record.kms_key_arn.clone(),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        // Only a failed create has a reason, and nothing in this emulator fails a
        // create asynchronously, so the member stays absent rather than invented.
        failure_reason: None,
        domain: record.domain.clone(),
    }
}

/// The `DatasetGroupSummary` `ListDatasetGroups` returns for a stored record.
pub fn dataset_group_summary_of(record: &DatasetGroupRecord) -> DatasetGroupSummary {
    DatasetGroupSummary {
        name: Some(record.name.clone()),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        status: Some(creation_status(record.active_at).to_string()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        failure_reason: None,
        domain: record.domain.clone(),
    }
}

/// The `Dataset` `DescribeDataset` returns for a stored record.
pub fn dataset_of(record: &DatasetRecord) -> Dataset {
    Dataset {
        name: Some(record.name.clone()),
        dataset_arn: Some(record.dataset_arn.clone()),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        dataset_type: Some(record.dataset_type.clone()),
        schema_arn: Some(record.schema_arn.clone()),
        status: Some(creation_status(record.active_at).to_string()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        // Present only for a dataset whose schema a replacement really did replace; a
        // dataset no `UpdateDataset` ever named has no latest update to describe.
        latest_dataset_update: record
            .latest_update
            .as_ref()
            .map(dataset_update_summary_of),
        // Only an Action interactions dataset has a tracking id, minted with it.
        tracking_id: record.tracking_id.clone(),
    }
}

/// The `DatasetUpdateSummary` `DescribeDataset` returns for a recorded schema replacement.
pub fn dataset_update_summary_of(record: &DatasetUpdateRecord) -> DatasetUpdateSummary {
    DatasetUpdateSummary {
        schema_arn: Some(record.schema_arn.clone()),
        status: Some(creation_status(record.active_at).to_string()),
        // The replacement is carried out in full by the call that asks for it, so no
        // update of this emulator fails: the member that "provides the reason why" an
        // update failed has no reason to provide.
        failure_reason: None,
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
    }
}

/// The `DatasetSummary` `ListDatasets` returns for a stored record.
pub fn dataset_summary_of(record: &DatasetRecord) -> DatasetSummary {
    DatasetSummary {
        name: Some(record.name.clone()),
        dataset_arn: Some(record.dataset_arn.clone()),
        dataset_type: Some(record.dataset_type.clone()),
        status: Some(creation_status(record.active_at).to_string()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
    }
}

// ---------------------------------------------------------------------------
// Pagination
// ---------------------------------------------------------------------------

/// The page size a `List*` serves when the caller names no `maxResults`.
///
/// The model bounds `maxResults` at 1..100 and the returned list at 0..100, so 100 is the
/// largest page the model allows and therefore the default. Values outside the range are
/// refused by the boundary validator before a handler runs.
pub const DEFAULT_MAX_RESULTS: i32 = 100;

/// The page size this request asks for.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.unwrap_or(DEFAULT_MAX_RESULTS).max(1) as usize
}

/// The separator between a token's kind tag and its payload. A unit separator cannot
/// appear in an ARN, so splitting on it recovers exactly what was encoded.
const TOKEN_SEPARATOR: char = '\u{1f}';

/// An opaque `nextToken` carrying the key a page of `kind` ended on.
///
/// Hex keeps the token inside the model's `^\p{ASCII}{0,1500}$` pattern and makes it
/// opaque, and the `kind` tag is what lets [`decode_next_token`] refuse a token this
/// operation did not issue.
pub fn encode_next_token(kind: &str, key: &str) -> String {
    hex::encode(format!("{kind}{TOKEN_SEPARATOR}{key}"))
}

/// The key a `nextToken` of `kind` carries, or `None` when the token is not one this
/// operation issued — the caller answers that with `InvalidNextTokenException`.
pub fn decode_next_token(kind: &str, token: &str) -> Option<String> {
    let text = String::from_utf8(hex::decode(token).ok()?).ok()?;
    let (tag, key) = text.split_once(TOKEN_SEPARATOR)?;
    (tag == kind).then(|| key.to_string())
}

/// The message every `List*` of this service refuses a `nextToken` it did not issue with.
///
/// Amazon Personalize words that refusal as ONE fixed sentence: it names neither the
/// rejected token nor the member it arrived in, so nothing in it comes from the request and
/// every listing answers an unreadable cursor with exactly this text.
pub const INVALID_NEXT_TOKEN_MESSAGE: &str = "Provide a valid token.";

/// Cut `items` (already filtered and in key order) down to one page.
///
/// Returns the page and, only when items remain beyond it, the `nextToken` that resumes
/// after the last item emitted — so the final page carries no token and a client's loop
/// terminates.
pub fn take_page<T>(
    mut items: Vec<T>,
    page_size: usize,
    token_of: impl Fn(&T) -> String,
) -> (Vec<T>, Option<String>) {
    if items.len() <= page_size {
        return (items, None);
    }
    items.truncate(page_size);
    let token = items.last().map(token_of);
    (items, token)
}

// ---------------------------------------------------------------------------
// Shared value checks
// ---------------------------------------------------------------------------

/// The dataset types Personalize accepts, in the spelling its documentation lists them
/// in. It is the set membership that matters here: a stored dataset's type is held in the
/// upper-case name the service identifies it by (see [`DatasetRecord::dataset_type`]).
///
/// Source: the model's own documentation for `CreateDatasetRequest$datasetType` — "One of
/// the following (case insensitive) values: Interactions, Items, Users, Actions,
/// Action_Interactions". `DatasetType` is a plain string shape (pattern `^[A-Za-z_]+$`),
/// not an enum, so the set is not in the generated value lists.
pub const DATASET_TYPE_VALUES: &[&str] = &[
    "Interactions",
    "Items",
    "Users",
    "Actions",
    "Action_Interactions",
];

/// The canonical spelling of `value`, matched case-insensitively, or `None` when it names
/// no dataset type at all.
///
/// It is what a value IDENTIFIES, so it decides both what the type is stored and reported
/// as (upper-cased, as the service names a type) and what the type's ARN segment is; the
/// casing the request wrote is not kept.
pub fn canonical_dataset_type(value: &str) -> Option<&'static str> {
    DATASET_TYPE_VALUES
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(value))
        .copied()
}

/// What a request naming a dataset type this service does not have is answered with: the
/// service looks the value up in the set its documentation lists
/// ([`DATASET_TYPE_VALUES`]) and a value that resolves to none of them names no dataset
/// type at all.
///
/// The lookup is the SERVICE's and not the wire boundary's — `DatasetType` is a plain
/// string shape whose only modelled constraints are its length and its expression
/// (`smithy_query(query="shape", shape="DatasetType")`), so a value that satisfies those
/// and still names no type has broken no schema constraint — which is why the sentence is
/// this service's own rather than the boundary's constraint clause, and why it states
/// neither a member path nor the set of types. The value the request wrote is its one
/// variable part, in the characters it was written in, since that is the value that
/// resolved to nothing.
pub fn invalid_dataset_type_message(value: &str) -> String {
    format!("{value} is not a valid dataset type")
}

/// Whether a stored dataset is of the dataset type `value` names, compared the way
/// `CreateDataset` accepts the member: case-insensitively, so two spellings of one type
/// are one type however each was written.
pub fn is_dataset_type(record: &DatasetRecord, value: &str) -> bool {
    record.dataset_type.eq_ignore_ascii_case(value)
}

/// The dataset type whose records are a user's interactions with the items of a group:
/// "Interactions", one of [`DATASET_TYPE_VALUES`].
pub const INTERACTIONS_DATASET_TYPE: &str = "Interactions";

/// The dataset types whose schema Amazon Personalize does not replace: an `UpdateDataset`
/// naming a dataset of one of them is refused rather than applied
/// ([`dataset_schema_replacement_unsupported_message`]).
///
/// The item-interaction records are what every model of the group is fitted to and what
/// the real-time ingestion plane validates against one definition, so their columns are
/// not a thing a later call redefines; the schema of the datasets that merely DESCRIBE
/// items, actions and users may gain fields ("Update a dataset to replace its schema with a
/// new or existing one", `UpdateDataset` doc).
pub const DATASET_TYPES_WITHOUT_SCHEMA_REPLACEMENT: &[&str] = &[INTERACTIONS_DATASET_TYPE];

/// Whether `record` is a dataset whose schema this service does not replace.
pub fn schema_replacement_unsupported(record: &DatasetRecord) -> bool {
    DATASET_TYPES_WITHOUT_SCHEMA_REPLACEMENT
        .iter()
        .any(|dataset_type| is_dataset_type(record, dataset_type))
}

/// Whether the dataset group `dataset_group_arn` holds a dataset of the type `dataset_type`
/// names, whatever that dataset holds.
///
/// A group holds at most one dataset of each type, and the type is matched exactly as
/// `CreateDataset` accepts the member ([`is_dataset_type`]), so the answer does not depend
/// on the casing either side was written in.
///
/// A pure read of the store: it answers a question about the group, it changes nothing.
pub fn holds_dataset_of_type(
    store: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    dataset_group_arn: &str,
    dataset_type: &str,
) -> bool {
    store.datasets.values().any(|dataset| {
        dataset.dataset_group_arn == dataset_group_arn && is_dataset_type(dataset, dataset_type)
    })
}

/// Whether the dataset group `dataset_group_arn` holds RECORDS at all — data that
/// actually arrived in one of its datasets, whichever way it came.
///
/// Two sources put records there, and either one counts:
///
/// * BULK: a dataset of the group that a dataset import job read records into and
///   COMPLETED — a job whose import is still outstanding has imported nothing yet, and one
///   that ended in failure ([`pipeline::import_job_status`]) imported nothing at all;
/// * STREAMED: a record the Amazon Personalize Events data plane took for one of the
///   group's datasets — the events a `PutEvents` caller sends through one of the group's
///   event trackers, and the entities a `PutItems`/`PutUsers`/`PutActions` caller sends
///   for one of its datasets. The TRACKER is not the records: a group holding a tracker
///   nothing was ever sent through holds nothing.
///
/// A pure read of both stores: it answers a question about the group, it changes nothing.
/// `ingested` is the ingestion store when this engine carries it
/// ([`ingestion_registry`]); an engine without it holds no streamed records at all, so the
/// answer then rests on the bulk source alone rather than on an invented one.
///
/// At most ONE streamed row is built per dataset, because the question is whether any
/// record exists and not how many ([`ingested::put_rows`]).
pub fn holds_records(
    store: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    ingested: Option<
        &::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState,
    >,
    dataset_group_arn: &str,
) -> bool {
    store
        .datasets
        .values()
        .filter(|dataset| dataset.dataset_group_arn == dataset_group_arn)
        .any(|dataset| {
            let imported = store.dataset_import_jobs.values().any(|job| {
                job.dataset_arn == dataset.dataset_arn
                    && pipeline::import_job_status(job) == STATUS_ACTIVE
            });
            imported || !ingested::put_rows(ingested, dataset, 1).is_empty()
        })
}

/// Whether the dataset group `dataset_group_arn` holds records, read across BOTH stores
/// from a handler's engine ([`holds_records`]).
///
/// The caller has already locked this service's store and hands it in; the ingestion
/// registry is taken second, which is the documented lock order
/// ([`ingestion_registry`]). One seam, so two operations asking the same question cannot
/// read two different answers.
pub fn group_holds_records<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    dataset_group_arn: &str,
) -> bool {
    match ingestion_registry(engine) {
        Some(registry) => {
            let ingested = registry.lock();
            holds_records(store, Some(&ingested), dataset_group_arn)
        }
        None => holds_records(store, None, dataset_group_arn),
    }
}

/// The fields a dataset schema of each dataset type must declare, in the order a refusal
/// lists the ones a document left out.
///
/// A Personalize schema "is associated with a dataset type and has a set of required field
/// and keywords" (`smithy_query(query="doc", shape="CreateSchema")`), and which dataset
/// type a document is written for is the Avro record's own `name`. The model does not
/// enumerate the sets, so these are Amazon Personalize's own per-dataset-type required
/// fields, spelled as the service words them when it reports one missing: an interactions
/// record is keyed by user, item and time; an items or users record by the entity it
/// describes; an actions record by the action; an action-interactions record by user,
/// action, time and the event that happened.
pub const REQUIRED_SCHEMA_FIELDS: &[(&str, &[&str])] = &[
    ("Interactions", &["user_id", "item_id", "timestamp"]),
    ("Items", &["item_id"]),
    ("Users", &["user_id"]),
    ("Actions", &["action_id"]),
    (
        "Action_Interactions",
        &["user_id", "action_id", "timestamp", "event_type"],
    ),
];

/// The fields a schema written for `dataset_type` must declare, or `None` when the value
/// names no dataset type at all — a document whose record names no dataset type has no
/// per-type field set to be checked against, and the type a dataset uses it as is settled
/// by `CreateDataset`.
///
/// The type is matched exactly as `CreateDataset` matches it
/// ([`canonical_dataset_type`]), so one spelling of a type cannot be required fields the
/// other is not.
pub fn required_schema_fields(dataset_type: &str) -> Option<&'static [&'static str]> {
    let canonical = canonical_dataset_type(dataset_type)?;
    REQUIRED_SCHEMA_FIELDS
        .iter()
        .find(|(dataset_type, _)| *dataset_type == canonical)
        .map(|(_, fields)| *fields)
}

/// The field names an Avro schema document DECLARES, in the order it declares them.
///
/// A Personalize dataset schema "is associated with a dataset type and has a set of
/// required field and keywords" (`smithy_query(query="doc", shape="CreateSchema")`), and
/// those fields are the dataset's own columns: a caller spells each one in its schema, and
/// that spelling is what the dataset's records are addressed by outside this emulator. So
/// anything rendering a dataset's records as columns reads them from here rather than from
/// the case-insensitive canonical names this crate matches with.
///
/// The same `fields` list `CreateSchema` validated the document's required fields against,
/// parsed with `serde_json` and not by hand; a document that is not a record (which
/// `CreateSchema` refuses) declares no fields.
pub fn declared_schema_fields(schema_document: &str) -> Vec<String> {
    let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(schema_document) else {
        return Vec::new();
    };
    let Some(fields) = parsed.get("fields").and_then(::serde_json::Value::as_array) else {
        return Vec::new();
    };
    fields
        .iter()
        .filter_map(|field| field.get("name").and_then(::serde_json::Value::as_str))
        .map(str::to_string)
        .collect()
}

/// Whether two names are two SPELLINGS of one dataset field: the name a record carries a
/// column under and the name the dataset's schema declares that field with.
///
/// The correspondence Amazon Personalize documents for the records a client puts in — "The
/// keys use camel case names that match the fields in the schema for the Items dataset. In
/// the previous example, the `numberOfRatings` matches the 'NUMBER_OF_RATINGS' field
/// defined in the Items schema"
/// (`smithy_query(query="doc", shape="Item", member="properties")`) — so two spellings of
/// one field differ only in case and in the word separators between its words, and nothing
/// reading a dataset's records matches a column to a field any other way.
///
/// The ingestion plane already screens a `properties` key against a dataset's columns by
/// exactly this comparison, so this crate matches with ITS implementation of the rule
/// rather than a second one.
pub fn names_same_field(column: &str, field: &str) -> bool {
    ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state::names_same_field(
        column, field,
    )
}

/// The one dataset type Amazon Personalize provides a tracking id with: an Action
/// interactions dataset, whose `trackingId` a caller "specif[ies] in the
/// `PutActionInteractions` API operation"
/// (`smithy_query(query="doc", shape="Dataset", member="trackingId")`). Every other type
/// is addressed by its ARN alone.
pub const DATASET_TYPE_WITH_TRACKING_ID: &str = "Action_Interactions";

/// The tracking id a new Action interactions dataset is given.
///
/// Amazon Personalize hands out a fresh identifier per tracker and documents no format
/// for it beyond `TrackingId`'s length (0..256), so it is a version-4 UUID from the
/// maintained `uuid` crate — the form the service's own ids take. Minted ONCE, at the
/// create, and stored on the record: the value is per-run, never derived from the
/// request, and stable for every later read of that dataset.
pub fn mint_tracking_id() -> String {
    ::uuid::Uuid::new_v4().hyphenated().to_string()
}
