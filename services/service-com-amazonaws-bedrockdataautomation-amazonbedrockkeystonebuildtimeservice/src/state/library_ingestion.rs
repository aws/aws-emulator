// SPDX-License-Identifier: CC0-1.0

//! The data automation library INGESTION JOB this store holds: the record
//! `InvokeDataAutomationLibraryIngestionJob` mints, the status the clock owes it, and the
//! two projections `GetDataAutomationLibraryIngestionJob` and
//! `ListDataAutomationLibraryIngestionJobs` serve. What an accepted submission gives the
//! LIBRARY it ingests into is [`super::library_entity_types`].
//!
//! RULE. An ingestion job is a resource OF the one library its `libraryArn` names
//! (`smithy_query(query="operation",operation="InvokeDataAutomationLibraryIngestionJob")`
//! binds that ARN as the `@httpLabel` of the job collection's path,
//! `/data-automation-libraries/{libraryArn}/library-ingestion-jobs/`): a submission mints
//! one under that library, a read of the (library, job) pair reports it, and a listing of
//! that library enumerates exactly the jobs minted under it — never a job of another
//! library — in this service's listing order ([`super::in_listing_order`]), one page at a
//! time. A job is accepted [`INGESTION_JOB_IN_PROGRESS`] and settles into the terminal
//! status its own payload decides once the clock has made that transition due
//! ([`INGESTION_JOB_COMPLETED`] for a job that ingests what its submission described,
//! [`INGESTION_JOB_FAILED`] for one whose source could not be read as a payload), from which
//! instant every read of it reports the same `completionTime`.
//!
//! Single-homed here because all three operations project the same record: three copies
//! of that projection are three readings waiting to drift.

use std::time::{Duration, SystemTime};

use super::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState as ServiceState;
use crate::ops::types::{
    DataAutomationLibraryIngestionJob, DataAutomationLibraryIngestionJobSummary,
    InputConfiguration, NotificationConfiguration, OutputConfiguration, Tag,
};

/// The status an ingestion job carries from the moment
/// `InvokeDataAutomationLibraryIngestionJob` accepts it.
///
/// Source: `smithy_query(shape="LibraryIngestionJobStatus")` -> `["IN_PROGRESS",
/// "COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED"]`. The submission is asynchronous — it
/// answers the job's ARN rather than its result — so the status that holds when it
/// returns is the in-flight one.
pub const INGESTION_JOB_IN_PROGRESS: &str = "IN_PROGRESS";

/// The terminal status of an ingestion job that INGESTED what its submission described. See
/// [`INGESTION_JOB_IN_PROGRESS`] for the source of the value.
///
/// A job reaches it only if the payload it ingests is one this store resolved
/// ([`super::ingested_payload`]); one whose source could not be read as a payload ingested
/// nothing and reaches [`INGESTION_JOB_FAILED`] instead, so this status is never a success
/// claimed for work that left the library unchanged.
pub const INGESTION_JOB_COMPLETED: &str = "COMPLETED";

/// The terminal status of an ingestion job whose source this service could not read as a
/// payload: it ingested nothing, and reports the `errorType` and `errorMessage` saying why
/// ([`super::ingested_payload`]). See [`INGESTION_JOB_IN_PROGRESS`] for the source of the
/// value.
///
/// The remaining status of that set (`COMPLETED_WITH_ERRORS`) is reached by no path here: a
/// payload is applied WHOLE — the document either describes the payload the job applies or
/// describes none — so no job of this store half-succeeds.
pub const INGESTION_JOB_FAILED: &str = "FAILED";

/// How long after `InvokeDataAutomationLibraryIngestionJob` the clock owes a job its
/// `IN_PROGRESS` -> `COMPLETED` transition.
///
/// AWS documents no duration for it — the submission is modelled as an async invoke whose
/// result is read back through `GetDataAutomationLibraryIngestionJob`, precisely because
/// the job is not finished when the call returns — so this span is CHOSEN, not modelled.
/// It is deliberately non-zero, so a caller reading the job straight after the submission
/// still observes `IN_PROGRESS` and the status it reports is never skipped. Nothing sleeps
/// for it: the due instant is stored on the record and compared against the clock.
pub const INGESTION_JOB_SPAN: Duration = Duration::from_secs(3);

/// How many ingestion jobs the store holds before
/// `InvokeDataAutomationLibraryIngestionJob` refuses with the modelled
/// `ServiceQuotaExceededException` (HTTP 402).
///
/// Same reasoning as [`super::LIBRARY_QUOTA`]: Bedrock Data Automation publishes
/// adjustable quotas per account per Region and this emulator models neither Service
/// Quotas nor an account's adjustments, so this is the emulator's OWN bound on the store —
/// what stops a caller submitting jobs from growing the state without end.
pub const INGESTION_JOB_QUOTA: usize = 1_000;

/// The largest page `ListDataAutomationLibraryIngestionJobs` serves, and the page size it
/// uses when the request names no `maxResults`. The same value as
/// [`super::LIBRARY_PAGE_LIMIT`] because it has the same source: this listing binds
/// `maxResults` to the one modelled `MaxResults` shape
/// (`smithy_query(query="operation",operation="ListDataAutomationLibraryIngestionJobs")`
/// -> `@range(min: 1, max: 1000)`), so no caller can ask for more than this and an absent
/// `maxResults` cannot serialise the whole store either.
pub const INGESTION_JOB_PAGE_LIMIT: i32 = super::LIBRARY_PAGE_LIMIT;

/// [`super::LIBRARY_ARN_NOT_FOUND_MESSAGE`] for the resource this module holds: what a
/// read answers when a `jobArn` it was handed names no ingestion job of the library the
/// request addressed.
///
/// The RECORDED sentence for this error class: it names the resource kind as the service
/// does, and takes nothing from the request.
pub const INGESTION_JOB_ARN_NOT_FOUND_MESSAGE: &str = "Library ingestion job not found.";

/// The resource portion prefix of an ingestion job ARN, as the modelled
/// `DataAutomationLibraryIngestionJobArn` pattern spells it
/// (`smithy_query(query="operation",operation="InvokeDataAutomationLibraryIngestionJob")`:
/// `…:data-automation-library-ingestion-job/[a-zA-Z0-9-]{12,36}`).
const INGESTION_JOB_RESOURCE_PREFIX: &str = "data-automation-library-ingestion-job/";

/// What `InvokeDataAutomationLibraryIngestionJob` answers for a submission whose
/// `inputConfiguration` names neither of the two sources it can read.
///
/// The modelled `InputConfiguration` carries `s3Object` and `inlinePayload` and makes
/// NEITHER required (`smithy_query(query="shape",shape="InputConfiguration")`), so the
/// pair cannot be refused by the constraint walk that runs before the handler: a
/// configuration that names no source describes nothing to ingest, and only the service
/// can say so. Fixed text naming the member and the two sources, with nothing taken from
/// the request.
pub const MISSING_INGESTION_INPUT_MESSAGE: &str =
    "inputConfiguration must specify either s3Object or inlinePayload.";

/// What `InvokeDataAutomationLibraryIngestionJob` answers for a submission it refuses as
/// carrying an invalid input parameter — an Amazon S3 location naming no bucket of this
/// account's object store among them ([`super::ingestion_locations`]), or an `inlinePayload`
/// that is not the arm the `operationType` it names performs
/// ([`super::ingested_payload::inline_payload_is_unperformed`]).
///
/// RECORDED behaviour, and entirely FIXED text: the sentence names no member, interpolates
/// no value from the request and reads nothing from state, so it is spelled here once and
/// never formatted.
pub const INVALID_INGESTION_INPUT_MESSAGE: &str = "Invalid input parameter provided.";

/// What `InvokeDataAutomationLibraryIngestionJob` answers for a submission against a library
/// that is not in the ready status.
///
/// RULE. Ingestion is admitted only INTO a library that reads back [`super::LIBRARY_ACTIVE`]:
/// a library whose delete has been accepted reports
/// [`super::library_deletion::LIBRARY_DELETING`] until the removal the clock owes it settles
/// ([`super::library_deletion`]), and a library being torn down can take no new work, so the
/// submission is refused with the modelled `ConflictException` (HTTP 409) before anything is
/// minted rather than minting a job that would vanish with the library. Once the removal has
/// settled the same submission resolves no library at all, which is this service's
/// [`super::LIBRARY_ARN_NOT_FOUND_MESSAGE`] instead.
///
/// RECORDED behaviour for this error class, and entirely FIXED text: the sentence names the
/// status a library has to be in, and takes neither the library's ARN nor its current status
/// from the request or from state — so it is spelled here once and never formatted.
pub const LIBRARY_NOT_ACTIVE_MESSAGE: &str = "Library is not in ACTIVE status.";

/// What `InvokeDataAutomationLibraryIngestionJob` answers once the store holds
/// [`INGESTION_JOB_QUOTA`] jobs: this service's quota voice (the sentence form its other
/// quota refusals take), with the quota itself read off the constant rather than spelled
/// twice.
#[must_use]
pub fn quota_message() -> String {
    format!(
        "the quota of {INGESTION_JOB_QUOTA} data automation library ingestion jobs per \
         account has been reached"
    )
}

/// Mint a fresh ingestion job ARN for `region`.
///
/// `DataAutomationLibraryIngestionJobArn` is
/// `^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-library-ingestion-job/[a-zA-Z0-9-]{12,36}$`
/// with `@length(..128)`, and both the submission's response member and the read's
/// `@httpLabel` carry those constraints — so an ARN this service mints has to satisfy them,
/// or it would name a job no caller could address. The resource id is the one
/// [`super::mint_data_automation_library_arn`] builds and rests its uniqueness on (the
/// creating instant's nanoseconds-within-the-second, then the store's never-rolled-back
/// sequence number in full 64-bit width), and `region` is reduced to a region label through
/// [`super::arn_region_label`] — so the whole value stays inside the pattern and well
/// under 128 characters whatever a caller signs for.
#[must_use]
pub fn mint_ingestion_job_arn(
    region: &str,
    created_at: ::aws_smithy_types::DateTime,
    sequence: u64,
) -> String {
    let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        super::arn_region_label(region),
        &format!("{INGESTION_JOB_RESOURCE_PREFIX}{id}"),
    )
}

/// A stored data automation library ingestion job: the submission
/// `InvokeDataAutomationLibraryIngestionJob` accepted, the library it was submitted
/// against, and the instant the clock owes its completion.
#[derive(Debug, Clone)]
pub struct DataAutomationLibraryIngestionJobRecord {
    pub job_arn: String,
    /// The library this job was submitted against, which is the only library whose
    /// listing enumerates it and whose read resolves it.
    pub library_arn: String,
    pub entity_type: String,
    pub operation_type: String,
    /// The submission's input, as submitted: what the job reads.
    pub input_configuration: InputConfiguration,
    /// What this job INGESTS, resolved from [`Self::input_configuration`] at the instant the
    /// submission was accepted: the payload the entity fold applies when the job's completion
    /// falls due, or why the job's source could not be read as one
    /// ([`super::ingested_payload`]). Stored, because an Amazon S3 source is read over a call
    /// into another emulated service and a read of this job may make no such call: every
    /// projection below is a pure function of the record.
    pub payload: super::ingested_payload::IngestedPayload,
    pub output_configuration: OutputConfiguration,
    pub notification_configuration: Option<NotificationConfiguration>,
    pub creation_time: ::aws_smithy_types::DateTime,
    /// When this job stops being [`INGESTION_JOB_IN_PROGRESS`]. Every reader derives
    /// [`Self::status_at`] from it rather than storing a status a read would have to
    /// write.
    pub completes_at: SystemTime,
    /// The same instant as the modelled `date-time` a completed job reports for
    /// `completionTime`, so two reads of a completed job cannot report two instants.
    pub completion_time: ::aws_smithy_types::DateTime,
    pub tags: Vec<Tag>,
}

impl DataAutomationLibraryIngestionJobRecord {
    /// This job's modeled `jobStatus` as of `now`: in flight until the transition the
    /// submission owed falls due, and from then on the terminal status its own payload
    /// decides — completed for a job that ingests what its submission described, failed for
    /// one whose source could not be read as a payload.
    ///
    /// A pure function of the stored due instant and the stored payload, so reporting it
    /// writes nothing and two readers at the same instant agree.
    #[must_use]
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now < self.completes_at {
            INGESTION_JOB_IN_PROGRESS
        } else if self.ingests_a_payload() {
            INGESTION_JOB_COMPLETED
        } else {
            INGESTION_JOB_FAILED
        }
    }

    /// Whether this job has a payload to apply at all — what decides both its terminal status
    /// and whether its library has somewhere to resolve entities of the type it names
    /// ([`super::library_entity_types`]).
    #[must_use]
    pub fn ingests_a_payload(&self) -> bool {
        self.payload.applied().is_some()
    }

    /// The `completionTime` this job reports as of `now`: the instant it settled on once it
    /// has, and nothing while it is still in flight — a job that has not finished has
    /// no completion instant to report, which is why the modelled member is optional where
    /// `creationTime` is required. A job that failed has finished, so it reports its instant
    /// exactly as a completed one does.
    #[must_use]
    pub fn completion_time_at(&self, now: SystemTime) -> Option<::aws_smithy_types::DateTime> {
        (now >= self.completes_at).then_some(self.completion_time)
    }

    /// Project the record onto the modeled `DataAutomationLibraryIngestionJob` shape a
    /// read serves, with the status the clock has made due at `now`.
    ///
    /// INFALLIBLE: every member of the projection is a member of the record, so no request
    /// can make this fail and no handler needs an unwrap for it.
    #[must_use]
    pub fn to_job(&self, now: SystemTime) -> DataAutomationLibraryIngestionJob {
        DataAutomationLibraryIngestionJob {
            job_arn: self.job_arn.clone(),
            creation_time: self.creation_time,
            entity_type: self.entity_type.clone(),
            operation_type: self.operation_type.clone(),
            job_status: self.status_at(now).to_string(),
            output_configuration: self.output_configuration.clone(),
            completion_time: self.completion_time_at(now),
            // The two error members are what a job whose source could not be read reports,
            // and only once it has settled: a job still in flight has reached no failure
            // yet, and one that ingests its payload has none to report.
            error_type: self.failure_at(now).map(|(error_type, _)| error_type.to_string()),
            error_message: self
                .failure_at(now)
                .map(|(_, message)| message.to_string()),
        }
    }

    /// The `errorType` and `errorMessage` this job reports as of `now`: the pair its stored
    /// payload carries once the clock has settled the job, and nothing before that.
    #[must_use]
    pub fn failure_at(&self, now: SystemTime) -> Option<(&str, &str)> {
        (now >= self.completes_at)
            .then(|| self.payload.failure())
            .flatten()
    }

    /// Project the record onto the NARROW `DataAutomationLibraryIngestionJobSummary` item
    /// a listing serves.
    ///
    /// `smithy_query(query="shape",shape="DataAutomationLibraryIngestionJobSummary")`
    /// carries the job's identity, its status, the two members that say what it does and
    /// the two instants — every one of them filled from the same record, and the status and
    /// completion instant from the same `now` a read of the job would use, so a listing and
    /// a read at one instant cannot disagree about a job.
    #[must_use]
    pub fn to_summary(&self, now: SystemTime) -> DataAutomationLibraryIngestionJobSummary {
        DataAutomationLibraryIngestionJobSummary {
            job_arn: self.job_arn.clone(),
            job_status: self.status_at(now).to_string(),
            entity_type: self.entity_type.clone(),
            operation_type: self.operation_type.clone(),
            creation_time: self.creation_time,
            completion_time: self.completion_time_at(now),
        }
    }
}

impl super::ListedResource for DataAutomationLibraryIngestionJobRecord {
    fn order_key(&self) -> (i64, u32, &str) {
        (
            self.creation_time.secs(),
            self.creation_time.subsec_nanos(),
            self.job_arn.as_str(),
        )
    }
}

impl ServiceState {
    /// The ingestion jobs of ONE library, in this service's listing order (`creationTime`,
    /// then ARN) — the order [`super::in_listing_order`] gives every listing of this
    /// service.
    ///
    /// Scoped to the library the job was submitted against, so a listing of one library
    /// never serves a job of another.
    pub fn library_ingestion_jobs_in_order(
        &self,
        library_arn: &str,
    ) -> Vec<&DataAutomationLibraryIngestionJobRecord> {
        super::in_listing_order(
            self.ingestion_jobs
                .values()
                .filter(|record| record.library_arn == library_arn),
        )
    }

    /// The ingestion job `job_arn` names, if this store holds it UNDER the library
    /// `library_arn` addressed.
    ///
    /// A job is a resource of one library, so a pair naming a job of a different library
    /// resolves to nothing: the read is of the pair, never of the job alone.
    pub fn library_ingestion_job(
        &self,
        library_arn: &str,
        job_arn: &str,
    ) -> Option<&DataAutomationLibraryIngestionJobRecord> {
        self.ingestion_jobs
            .get(job_arn)
            .filter(|record| record.library_arn == library_arn)
    }
}
