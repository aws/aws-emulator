// SPDX-License-Identifier: CC0-1.0

//! The model-customization JOB slice of this service's state: what `CreateJob` persists,
//! what `StopJob` moves and what `DescribeJob` replays.
//!
//! A child module of [`crate::state`] rather than another map beside it: the record, the
//! constants that bound and word it and the lookup every job operation performs live
//! here, while the ONE state struct keeps the single
//! [`jobs`](super::ComAmazonawsSagemakerSagemakerState::jobs) map, and [`crate::state`]
//! re-exports this module's items so a handler names them as `crate::state::…` like the
//! rest of the slice.
//!
//! # The job is also a resource of another service
//!
//! A job of one of the reinforcement-fine-tuning categories is the control-plane half of
//! a two-service resource: the job runtime data plane serves its rollouts, addressing it
//! by the ARN this slice mints and carrying no job definition of its own. So a create
//! records the job in the SHARED directory
//! ([`::service_common::agentic_rft_jobs::JobDirectory`]) beside this store, which is the
//! only place that data plane can resolve a job ARN against.

use std::time::{Duration, SystemTime};

// The modelled shapes this slice keeps, reached through the parent module's import list
// rather than imported again here.
use super::Tag;

/// See [`super::MODEL_QUOTA`]. A job is released by `DeleteJob`, so this is what bounds the
/// job store between a create and that release: a caller varying `JobName` cannot grow it
/// without end.
pub const JOB_QUOTA: usize = 1_000;

/// `JobStatus`'s member a job this emulator accepted is reported in
/// (`smithy_query` shape=JobStatus: InProgress | Completed | Failed | Stopping | Stopped |
/// Deleting | DeleteFailed).
///
/// A job AWS has accepted is `InProgress`, and it is what this emulator reports until the
/// clock owes the job its next move: the stages of a workload this service PERFORMS and the
/// terminal status that follows them ([`Job::settle_status`]), or the `Stopped` a caller
/// asked for. A job whose WORK is driven elsewhere — the rollouts the caller's own harness
/// drives through the job runtime data plane — is owed no move at all: nothing here can
/// decide that such a customization finished, and reporting `Completed` or `Failed` would
/// claim an outcome for training nothing ran.
pub const JOB_STATUS_IN_PROGRESS: &str = "InProgress";

/// See [`JOB_STATUS_IN_PROGRESS`]: the TRANSIENT status a job carries from the `StopJob`
/// call until the clock owes it [`JOB_STATUS_STOPPED`] — "When you call StopJob, Amazon
/// SageMaker sets the job status to Stopping" (`StopJob`'s own doc).
pub const JOB_STATUS_STOPPING: &str = "Stopping";

/// See [`JOB_STATUS_STOPPING`]: the terminal status the clock owes a job the caller asked
/// to stop — "After the job stops, the status changes to Stopped" (`StopJob`'s own doc).
pub const JOB_STATUS_STOPPED: &str = "Stopped";

/// `JobSecondaryStatus`'s member a job created here carries
/// (`smithy_query` shape=JobSecondaryStatus). `Starting` is the one secondary status that
/// claims no compute of its own: the job has been accepted and no stage of its work has
/// begun.
pub const JOB_SECONDARY_STATUS_STARTING: &str = "Starting";

/// See [`JOB_STATUS_IN_PROGRESS`]: the terminal status of a job whose own workload this
/// service PERFORMED and which produced what its configuration declared
/// ([`super::job_run`]).
pub const JOB_STATUS_COMPLETED: &str = "Completed";

/// See [`JOB_STATUS_COMPLETED`]: the terminal status of a job whose work could not be done,
/// which carries the `FailureReason` naming what stopped it.
pub const JOB_STATUS_FAILED: &str = "Failed";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the member that goes with
/// [`JOB_STATUS_COMPLETED`] (`JobSecondaryStatus` spells it exactly as `JobStatus` does).
pub const JOB_SECONDARY_STATUS_COMPLETED: &str = "Completed";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the member that goes with [`JOB_STATUS_FAILED`].
pub const JOB_SECONDARY_STATUS_FAILED: &str = "Failed";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the stage a job is in while its evaluation is
/// computed over the records it read — the member of that enum named for exactly that work.
pub const JOB_SECONDARY_STATUS_EVALUATING: &str = "Evaluating";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the stage a job is in while what it produced is
/// written out to the location its configuration declared.
pub const JOB_SECONDARY_STATUS_PUBLISHING: &str = "Publishing";

/// The `JobSecondaryStatus` stages a job whose work this service PERFORMED passes through
/// before its terminal status, in the order it enters them: the evaluation is computed, then
/// what it produced is published.
///
/// The stages of the work itself; the terminal status that follows them is the one the run
/// reported ([`super::JobRunOutcome::recorded_at`]).
pub const JOB_RUN_WORK_STAGES: [&str; 2] = [
    JOB_SECONDARY_STATUS_EVALUATING,
    JOB_SECONDARY_STATUS_PUBLISHING,
];

/// How long after the create that performed it the clock owes such a job its terminal status.
///
/// AWS publishes no duration for a job's work, so the span is this emulator's own: the one
/// every clock-owed walk of this crate settles in ([`super::LIFECYCLE_WALK_SETTLES_AFTER`]),
/// shared out between the stages of the work and the terminal status that follows them
/// ([`JOB_RUN_STAGE_SPAN`]). It is never zero, so a caller that reads the job straight after
/// creating it still observes `InProgress` with no stage of the work begun, and one that
/// keeps polling observes each stage in turn and then the terminal status, so a waiter
/// terminates. The due instants are stored and materialised by whichever reporting call first
/// runs at or after them; nothing sleeps.
pub const JOB_RUN_ENDS_AFTER: Duration = super::LIFECYCLE_WALK_SETTLES_AFTER;

/// One stage's share of [`JOB_RUN_ENDS_AFTER`]: the stages of the work, plus the terminal
/// status that follows the last of them.
pub const JOB_RUN_STAGE_SPAN: Duration = super::stage_span(
    JOB_RUN_ENDS_AFTER,
    // The stages of the work, and the terminal status after them.
    JOB_RUN_WORK_STAGES.len() as u32 + 1,
);

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the secondary status a job carries while the
/// stop the caller asked for is in flight, the member of that enum named for the status
/// the job itself is in.
pub const JOB_SECONDARY_STATUS_STOPPING: &str = "Stopping";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the secondary status of a job whose stop the
/// clock has completed.
pub const JOB_SECONDARY_STATUS_STOPPED: &str = "Stopped";

/// How long after `StopJob` the clock owes a job its `Stopping` -> `Stopped` move.
///
/// "When you call StopJob, Amazon SageMaker sets the job status to Stopping. After the job
/// stops, the status changes to Stopped" — so stopping is a state the job PASSES THROUGH.
/// AWS publishes no duration for the passage, so the span is CHOSEN: the same three seconds
/// this service gives the training session's own stop
/// ([`super::TRAINING_SESSION_STOPPED_AFTER`]). It is never zero, so a caller that reads the
/// job straight after stopping it still observes `Stopping`, and one that waits observes
/// `Stopped`, so a waiter terminates. The due instant is derived from the stored request
/// instant and materialised by whichever reporting call first runs at or after it; nothing
/// sleeps.
pub const JOB_STOPS_AFTER: Duration = Duration::from_secs(3);

/// The `<kind>` segment a job's ARN carries, from `JobArn`'s own pattern
/// (`^arn:(aws[a-z\-]*):sagemaker:[a-z0-9\-]+:[0-9]{12}:job/[a-zA-Z0-9]+/…`). The segment
/// after it is the job's `JobCategory`, and the last one its `JobName`.
pub const JOB_ARN_KIND: &str = "job";

/// The kind label [`super::could_not_find`] names a job by, for the operations that name a
/// job as a resource of this service rather than by its own category-qualified type
/// ([`job_not_found`]).
pub const JOB_KIND_LABEL: &str = "job";

/// How this service states that the account already holds a job under the name a create
/// named: the name AS THE CALLER SENT IT, single-quoted, in the sentence this resource kind
/// answers a collision with.
///
/// Recorded behaviour: a second `CreateJob` under a held name is refused `ResourceInUse`
/// with this sentence rather than with the generic one other resource kinds answer
/// ([`super::RESOURCE_IN_USE_MESSAGE`]), so a client reading it learns WHICH name it has to
/// change. The name is the only variable part.
#[must_use]
pub fn job_already_exists(name: &str) -> String {
    format!("Job '{name}' already exists")
}

/// How the READER of a job states that the account holds none under the pair a request
/// named: the `JobName` AS THE CALLER SENT IT, single-quoted, then the job TYPE the category
/// it was looked up under is spelled by ([`job_type_of_category`]).
///
/// A job is addressed by BOTH halves — its category and its name — so the sentence names
/// both: a caller probing several categories for one name tells from the sentence alone which
/// pair the account holds no job for. Both values come from the request, and the sentence
/// carries nothing else.
///
/// This is the sentence recorded behaviour evidences for `DescribeJob`. The calls that STOP
/// or DELETE a job word the same fact by the composite job KEY instead
/// ([`job_key_not_found`]), which is the sentence recorded behaviour evidences for them, so
/// each is stated once here and neither is reworded per call site.
#[must_use]
pub fn job_not_found(name: &str, category: &str) -> String {
    format!(
        "Job '{name}' not found for jobType {}",
        job_type_of_category(category)
    )
}

/// How this service states that the account holds no job under the KEY a stop or a delete
/// named: the fixed sentence those calls answer, then the composite job key as an ARN —
/// `arn:aws:sagemaker:<region>:<account>:job/<JobCategory>/<JobName>`, the `JobArn` form a
/// create mints for exactly that pair.
///
/// A job is addressed by BOTH halves of that key and the ARN is the only identifier that
/// carries the pair as one value, so a caller that stopped or deleted a job under the wrong
/// category reads back the key that was probed. The category is rendered in its MODELLED
/// casing, the way the ARN pattern's own `job/<JobCategory>/<JobName>` carries it, and every
/// variable part — the Region, the account, the category and the name — comes from the
/// request and this emulator's identity.
///
/// Stated once here so the stop and the delete of a job cannot word the KEY they probed
/// differently; the delete goes on to report the relayed call that answered it
/// ([`job_key_not_found_relayed`]). The READER of a job words the fact by the name and the job
/// type instead ([`job_not_found`]), which is the sentence recorded behaviour evidences for it.
#[must_use]
pub fn job_key_not_found(region: &str, category: &str, name: &str) -> String {
    format!(
        "RFT job not found for key: {}",
        super::resource_arn(region, JOB_ARN_KIND, &format!("{category}/{name}"))
    )
}

/// The internal job store the DELETE of a job fronts, as the rendering it relays names it.
///
/// A job's record lives in a store of its own behind this endpoint, and deleting a key that
/// store holds nothing under is ITS refusal rather than this endpoint's: recorded behaviour
/// for this operation is the store's own sentence ([`job_key_not_found`]) inside the envelope
/// the SDK layer that relayed the call states around it, which names the service that answered.
pub const JOB_STORE_SERVICE: &str = "SageMakerDuplo";

/// The status that store answered the relayed delete with: a key it holds nothing under is its
/// own `404`, which the endpoint in front of it answers as the modelled `ResourceNotFound`
/// (HTTP 400) — so the inner status is reported in the message, the one place it surfaces.
pub const JOB_STORE_NOT_FOUND_STATUS: u16 = 404;

/// How `DeleteJob` states that the job store holds nothing under the KEY the request named:
/// that store's own sentence ([`job_key_not_found`]) followed by the envelope the relayed call
/// is reported inside — the service that answered, the status it answered with, that call's own
/// request id and the one attempt it took
/// (`service_common::relayed_refusal::relay_envelope`, the workspace's ONE rendering of that
/// envelope).
///
/// The request id is the only per-run field: it belongs to the relayed CALL, so it is minted
/// per call by that shared rendering rather than derived from anything in the request — no
/// value of one recorded run is baked in. Everything else comes from the request and from this
/// emulator's identity, through the sentence above.
#[must_use]
pub fn job_key_not_found_relayed(region: &str, category: &str, name: &str) -> String {
    format!(
        "{}{}",
        job_key_not_found(region, category, name),
        ::service_common::relayed_refusal::relay_envelope(
            ::service_common::relayed_refusal::RelayedCall::once(
                JOB_STORE_SERVICE,
                JOB_STORE_NOT_FOUND_STATUS,
            )
        )
    )
}

/// The job TYPE a `JobCategory` is spelled by in the sentences this service words about a
/// job: the upper-case, underscore-separated name of the workload.
///
/// The categories are a modelled enum of camel-case names
/// (`smithy_query(query="shape",shape="JobCategory")`) while the service's own refusals name
/// the workload in its constant form, and the two spellings differ by more than case for the
/// one the recordings evidence — a dataset-quality evaluation — so the catalogue states the
/// pairing per category rather than deriving it.
#[must_use]
pub fn job_type_of_category(category: &str) -> String {
    JOB_TYPES
        .iter()
        .find(|(member, _)| *member == category)
        .map_or_else(|| screaming_snake_case(category), |(_, spelled)| {
            (*spelled).to_string()
        })
}

/// How each `JobCategory` the model declares is spelled as a job type.
///
/// Category source: `smithy_query(query="shape", shape="JobCategory")`. The
/// `DataQualityEvaluation` row is the one a recorded refusal evidences; every other row is
/// that category's own name in the same constant form ([`screaming_snake_case`]), which is how
/// the evidenced one is spelled apart from the noun it names the data by.
const JOB_TYPES: [(&str, &str); 1] = [("DataQualityEvaluation", "DATASET_QUALITY_EVALUATION")];

/// `name` in the constant form a job type is spelled in: upper case, with an underscore
/// before each word the camel-case name starts.
///
/// A run of capitals is ONE word, so `AgentRFT` is `AGENT_RFT` and `AgentRFTEvaluation` is
/// `AGENT_RFT_EVALUATION`: a capital opens a word when it follows a lower-case letter or a
/// digit, and when it ends a run of capitals by being followed by a lower-case letter.
fn screaming_snake_case(name: &str) -> String {
    let characters: Vec<char> = name.chars().collect();
    let mut spelled = String::with_capacity(name.len() + name.len() / 4);
    for (index, character) in characters.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|before| characters.get(before));
        let next = characters.get(index + 1);
        let opens_a_word = character.is_uppercase()
            && (previous.is_some_and(|previous| previous.is_lowercase() || previous.is_numeric())
                || (previous.is_some_and(|previous| previous.is_uppercase())
                    && next.is_some_and(|next| next.is_lowercase())));
        if opens_a_word {
            spelled.push('_');
        }
        spelled.extend(character.to_uppercase());
    }
    spelled
}

/// Why deleting a job whose run is still going is refused, naming the job, the status it is
/// in and the stop that has to come first.
///
/// `DeleteJob`'s own doc: "If the job is currently running, you must stop it before deleting it
/// by calling `StopJob`." That is the modelled `ResourceInUse` — the job is in use by its own
/// run — and the sentence names the two things a caller needs: which job, and what to do about
/// it. The name comes from the request and the status from state.
#[must_use]
pub fn job_not_deletable(name: &str, status: &str) -> String {
    format!(
        "Job '{name}' is {status} and cannot be deleted. Stop it by calling StopJob before \
         deleting it."
    )
}

/// Why stopping a job whose run is already over is refused, naming the job and the status
/// it had already reached.
///
/// `StopJob` "stops a running job", so a job in a status nothing leaves on its own has no
/// run left to stop. The operation models only `ResourceNotFound` and the job IS found, so
/// the refusal is a 400 `ValidationException` carrying this sentence — the form this
/// service's other job stops answer (see [`super::processing_job_not_running`]), over the
/// name the request presented and the status read from state.
#[must_use]
pub fn job_not_running(name: &str, status: &str) -> String {
    format!("The job \"{name}\" is {status} and is not running, so there is nothing to stop.")
}

/// One stretch of a job's secondary-status history: the status, the instant the job
/// entered it and the instant it left it, which a status the job is still in has none of.
///
/// `JobSecondaryStatusTransition`'s own doc — "Jobs progress through multiple secondary
/// statuses during execution. Each transition records the status, start time, optional end
/// time" — stated here in the record's own terms, so the readers that report that history
/// ([`Job::secondary_status_periods`]) all report the same one and none of them reconstructs
/// it from the current status alone.
#[derive(Debug, Clone)]
pub struct JobSecondaryStatusPeriod {
    /// A `JobSecondaryStatus` value.
    pub status: String,
    pub start_time: SystemTime,
    /// The instant this stretch ENDED, or `None` while the job is still in it.
    pub end_time: Option<SystemTime>,
}

/// A job created by `CreateJob`, as `DescribeJob` replays it.
///
/// Every request member the job was created with is kept, so the describe replays what
/// was stored rather than a reconstruction.
///
/// `stop_requested_at` is the instant a `StopJob` asked this job to stop, and `None` for a
/// job nobody has stopped. The whole of the stop's schedule follows from it — the clock
/// owes `Stopped` at [`JOB_STOPS_AFTER`] past it, and that due instant is the job's
/// `EndTime` ([`Job::end_time`]) — so no two of those instants can disagree, and the
/// transition is stored rather than slept on.
///
/// `run` is what the job's own WORK reported, for a job whose workload this service performs
/// ([`super::job_run`]): the stages the clock reveals that work over and the terminal status
/// that follows them. `None` is a job with no work of this service's own to reveal, which
/// stays `InProgress` until a caller stops it.
#[derive(Debug, Clone)]
pub struct Job {
    /// The `JobName` the job was created with, which is also its key in the store.
    pub name: String,
    /// The `JobArn` this service minted for it.
    pub arn: String,
    /// A `JobCategory` value: which workload the job runs.
    pub category: String,
    /// The `RoleArn` SageMaker assumes to perform the job.
    pub role_arn: String,
    /// The `JobConfigSchemaVersion` the configuration document was declared against.
    pub config_schema_version: String,
    /// The `JobConfigDocument` the job was created with, kept verbatim — then the document
    /// the job REPUBLISHES once the clock has revealed the work that wrote its metadata
    /// ([`JobRun::published_document`]).
    pub config_document: String,
    /// The tags the create carried.
    pub tags: Vec<Tag>,
    /// A `JobStatus` value.
    pub status: String,
    /// A `JobSecondaryStatus` value.
    pub secondary_status: String,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// Why the job is in a terminal failure status, once the clock has revealed one.
    pub failure_reason: Option<String>,
    /// The instant `StopJob` asked this job to stop; see the struct's own docs.
    pub stop_requested_at: Option<SystemTime>,
    /// What this job's own run reported; see the struct's own docs.
    pub run: Option<JobRun>,
}

/// What a job's RUN reported, as the clock reveals it ([`Job::settle_status`]).
///
/// The run happens inside the create that accepted the job ([`super::run_evaluation_job`]);
/// this is the schedule the clock walks afterwards, so the stages and the outcome are stored
/// rather than recomputed by whichever call reads the job.
#[derive(Debug, Clone)]
pub struct JobRun {
    /// The stages the work is revealed over, in order, each with the instant the clock owes
    /// it. The LAST is the terminal `JobSecondaryStatus` the run reached, so the schedule ends
    /// where the job does.
    pub stages: Vec<JobStage>,
    /// How many of [`Self::stages`] the clock has already materialised, so a read never
    /// reports a stage that is not due yet and never un-reports one that is.
    pub entered: usize,
    /// The terminal `JobStatus` the run reached, revealed with the last of the stages.
    pub status: String,
    /// The job's `FailureReason`, for a run that failed.
    pub failure_reason: Option<String>,
    /// The `JobConfigDocument` the job republishes once its work is revealed, for a run that
    /// wrote one.
    pub published_document: Option<String>,
}

/// One stage of a job's work: the `JobSecondaryStatus` member the job is in, and the instant
/// the clock owes it.
#[derive(Debug, Clone)]
pub struct JobStage {
    /// A `JobSecondaryStatus` member.
    pub status: String,
    pub starts_at: SystemTime,
}

impl JobRun {
    /// The instant the clock owes this run its terminal status: the last stage's own.
    #[must_use]
    pub fn ends_at(&self) -> Option<SystemTime> {
        self.stages.last().map(|stage| stage.starts_at)
    }
}

impl Job {
    /// Whether this job's run is still going, i.e. it sits in the one status a stop acts on
    /// ([`JOB_STATUS_IN_PROGRESS`]).
    #[must_use]
    pub fn is_in_progress(&self) -> bool {
        self.status == JOB_STATUS_IN_PROGRESS
    }

    /// Whether a stop the caller already asked for is still in flight, i.e. the job sits in
    /// the transient [`JOB_STATUS_STOPPING`].
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.status == JOB_STATUS_STOPPING
    }

    /// The instant the clock owes this job its `Stopping` -> `Stopped` move, or `None` for
    /// a job nobody has stopped.
    #[must_use]
    pub fn stop_due_at(&self) -> Option<SystemTime> {
        self.stop_requested_at
            .map(|requested| requested + JOB_STOPS_AFTER)
    }

    /// The instant the job ENDED, which only a job that has reached a terminal status has.
    ///
    /// It is the instant that status was DUE rather than the instant some call observed it, so
    /// it is stable across later reads and never names an instant after the status it belongs
    /// to: the stop's own due instant for a job the caller stopped, and the end of the run's
    /// schedule for a job whose work this service performed.
    #[must_use]
    pub fn end_time(&self) -> Option<SystemTime> {
        if self.status == JOB_STATUS_STOPPED {
            return self.stop_due_at();
        }
        self.run
            .as_ref()
            .filter(|run| self.status == run.status)
            .and_then(JobRun::ends_at)
    }

    /// Whether this job has reached a status nothing leaves on its own, which is what a delete
    /// weighs: the terminal statuses of a run and of a stop alike.
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            JOB_STATUS_COMPLETED | JOB_STATUS_FAILED | JOB_STATUS_STOPPED
        )
    }

    /// Materialise the moves the clock already owes this job: the stages of the work its own
    /// run reported and the terminal status that follows them, or the `Stopping` -> `Stopped`
    /// move of a job the caller asked to stop.
    ///
    /// This is the one write a reporting operation may make: each move was due at its stored
    /// instant whether or not anybody read the job, so the observer makes no difference to the
    /// result. `LastModifiedTime` takes the instant the move was due, not "now", so it is
    /// stable across later reads.
    ///
    /// A stop takes precedence over the run's own remaining schedule: stopping is what the
    /// caller asked for, and the run's outcome is not revealed as the job's own afterwards.
    ///
    /// Answers whether a transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if let Some(due_at) = self.stop_due_at().filter(|_| self.is_stopping()) {
            if now < due_at {
                return false;
            }
            self.status = JOB_STATUS_STOPPED.to_string();
            self.secondary_status = JOB_SECONDARY_STATUS_STOPPED.to_string();
            self.last_modified_time = due_at;
            return true;
        }
        self.settle_run(now)
    }

    /// Materialise the stages of this job's own run the clock has already made due, and the
    /// terminal status that follows the last of them ([`JobRun`]).
    fn settle_run(&mut self, now: SystemTime) -> bool {
        if !self.is_in_progress() {
            return false;
        }
        let Some(run) = self.run.as_mut() else {
            return false;
        };
        let mut reached: Option<JobStage> = None;
        while run
            .stages
            .get(run.entered)
            .is_some_and(|stage| now >= stage.starts_at)
        {
            reached = run.stages.get(run.entered).cloned();
            run.entered += 1;
        }
        let terminal = run.entered == run.stages.len();
        let status = run.status.clone();
        let failure_reason = run.failure_reason.clone();
        let published_document = run.published_document.clone();
        let Some(reached) = reached else {
            return false;
        };
        self.secondary_status = reached.status;
        self.last_modified_time = reached.starts_at;
        if terminal {
            self.status = status;
            self.failure_reason = failure_reason;
            // The document the job REPUBLISHES: what the run wrote its metadata under, which a
            // client reads back through the describe once the work it names is revealed.
            if let Some(document) = published_document {
                self.config_document = document;
            }
        }
        true
    }

    /// Record that the caller asked this job to stop: it reports [`JOB_STATUS_STOPPING`]
    /// now, and the clock owes it the terminal [`JOB_STATUS_STOPPED`] at
    /// [`JOB_STOPS_AFTER`] ([`Self::settle_status`]). The span is never zero, so the
    /// transient status is observable.
    pub fn request_stop(&mut self, now: SystemTime) {
        self.status = JOB_STATUS_STOPPING.to_string();
        self.secondary_status = JOB_SECONDARY_STATUS_STOPPING.to_string();
        self.last_modified_time = now;
        self.stop_requested_at = Some(now);
    }

    /// The secondary statuses this job HAS BEEN IN, oldest first, each with the instants it
    /// entered and left that status.
    ///
    /// Derived from the job's own stored schedule rather than kept as a second copy of it:
    /// the job was accepted in [`JOB_SECONDARY_STATUS_STARTING`] at its creation, then it
    /// entered each stage of its work the clock has already materialised
    /// ([`JobRun::entered`]), and a stop ends whatever stretch it found and opens the
    /// `Stopping` one, which the clock-owed move ends in turn. Each stretch ends where the
    /// next one begins, and the last one — the status the job is still in — has no end.
    #[must_use]
    pub fn secondary_status_periods(&self) -> Vec<JobSecondaryStatusPeriod> {
        let mut entered: Vec<(String, SystemTime)> = vec![(
            JOB_SECONDARY_STATUS_STARTING.to_string(),
            self.creation_time,
        )];
        if let Some(run) = self.run.as_ref() {
            entered.extend(
                run.stages
                    .iter()
                    .take(run.entered)
                    .map(|stage| (stage.status.clone(), stage.starts_at)),
            );
        }
        if let Some(requested_at) = self.stop_requested_at {
            entered.push((JOB_SECONDARY_STATUS_STOPPING.to_string(), requested_at));
            if let Some(ended_at) = self.end_time().filter(|_| self.status == JOB_STATUS_STOPPED) {
                entered.push((JOB_SECONDARY_STATUS_STOPPED.to_string(), ended_at));
            }
        }
        entered
            .iter()
            .enumerate()
            .map(|(index, (status, start_time))| JobSecondaryStatusPeriod {
                status: status.clone(),
                start_time: *start_time,
                end_time: entered.get(index + 1).map(|(_, next)| *next),
            })
            .collect()
    }
}

impl super::ComAmazonawsSagemakerSagemakerState {
    /// Whether another job fits, i.e. the store is below [`JOB_QUOTA`]. Beside the state
    /// struct's other `*_below_quota` readers.
    pub fn jobs_below_quota(&self) -> bool {
        self.jobs.len() < JOB_QUOTA
    }

    /// The job `name` names when it was created under `category`, or `None` when the
    /// account holds no such job.
    ///
    /// `JobName` is documented unique "within your account and Amazon Web Services
    /// Region", so the NAME is the store's key; every job operation takes the category
    /// beside the name, and a pair naming a job of another category names no job at all.
    pub fn job(&self, category: &str, name: &str) -> Option<&Job> {
        self.jobs
            .get(name)
            .filter(|held| held.category == category)
    }

    /// [`Self::job`] for a caller that has to MOVE the job it names — the stop — resolving
    /// the `(JobCategory, JobName)` pair through the one reading of a job's identity.
    pub fn job_mut(&mut self, category: &str, name: &str) -> Option<&mut Job> {
        self.jobs
            .get_mut(name)
            .filter(|held| held.category == category)
    }

    /// The job `category` / `name` names, with the transition the clock already made due
    /// applied, or `None` when the account holds no such job.
    ///
    /// For a REPORTING operation: a pair no create has written answers `None` rather than
    /// being materialised here. Answers the job beside whether the transition happened on
    /// this call, so the caller can record the state change it materialised.
    pub fn advance_job(
        &mut self,
        category: &str,
        name: &str,
        now: SystemTime,
    ) -> Option<(&Job, bool)> {
        let job = self.job_mut(category, name)?;
        let settled = job.settle_status(now);
        Some((job, settled))
    }

    /// Materialise every job's clock-owed move, answering the ARNs that moved so a listing
    /// can record them.
    ///
    /// A listing reports the status a `DescribeJob` at this same instant reports, which is
    /// what makes its `StatusEquals` filter and its `Status` sort agree with the reader
    /// instead of selecting on a status the job has already left.
    pub fn settle_jobs(&mut self, now: SystemTime) -> Vec<String> {
        self.jobs
            .values_mut()
            .filter_map(|job| job.settle_status(now).then(|| job.arn.clone()))
            .collect()
    }

    /// Every job the account holds under `category`, in the store's one stable order (by
    /// `JobName`), so `ListJobs` has a single result set to filter, sort and paginate over.
    ///
    /// The category is part of a job's identity here for the same reason it is in
    /// [`Self::job`]: `ListJobs` "lists jobs in a specified category", and a job of another
    /// category is not in that listing's result set at all.
    pub fn jobs_in_category<'a>(&'a self, category: &'a str) -> impl Iterator<Item = &'a Job> + 'a {
        self.jobs
            .values()
            .filter(move |held| held.category == category)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every member of the `JobCategory` enum, with the job type the service's own sentences
    /// spell it by — written out here rather than derived, so the expectation does not come
    /// from the code under test.
    ///
    /// Category source: `smithy_query(query="shape", shape="JobCategory")`. The dataset
    /// evaluation's spelling is the one a recorded refusal evidences; the rest are the same
    /// transformation of their own names.
    const CATEGORY_TYPES: [(&str, &str); 7] = [
        ("AgentRFT", "AGENT_RFT"),
        ("SyntheticDataGeneration", "SYNTHETIC_DATA_GENERATION"),
        ("DataQualityEvaluation", "DATASET_QUALITY_EVALUATION"),
        ("AgentRFTEvaluation", "AGENT_RFT_EVALUATION"),
        ("GenAIEvaluation", "GEN_AI_EVALUATION"),
        ("GapAnalysis", "GAP_ANALYSIS"),
        ("DataTransformation", "DATA_TRANSFORMATION"),
    ];

    /// A job accepted at `created_at`, with no work of this service's own to reveal.
    fn accepted(created_at: SystemTime) -> Job {
        Job {
            name: "quality-1".to_string(),
            arn: "arn:aws:sagemaker:us-east-1:000000000000:job/DataQualityEvaluation/quality-1"
                .to_string(),
            category: "DataQualityEvaluation".to_string(),
            role_arn: "arn:aws:iam::000000000000:role/execution".to_string(),
            config_schema_version: "3.0.0".to_string(),
            config_document: "{}".to_string(),
            tags: Vec::new(),
            status: JOB_STATUS_IN_PROGRESS.to_string(),
            secondary_status: JOB_SECONDARY_STATUS_STARTING.to_string(),
            creation_time: created_at,
            last_modified_time: created_at,
            failure_reason: None,
            stop_requested_at: None,
            run: None,
        }
    }

    /// RULE: the not-found sentence a READER of a job states names the job as the caller sent
    /// it and the type its category is spelled by, for every category the model declares.
    #[test]
    fn the_not_found_sentence_names_the_name_and_the_job_type() {
        for (category, job_type) in CATEGORY_TYPES {
            assert_eq!(
                job_type_of_category(category),
                job_type,
                "case {category:?}: the job type the category is spelled by"
            );
            // Rows differ along the shape of the name, which the sentence carries verbatim.
            for name in ["j", "quality-1", "QUALITY1"] {
                assert_eq!(
                    job_not_found(name, category),
                    format!("Job '{name}' not found for jobType {job_type}"),
                    "case {category:?}/{name:?}: the not-found sentence"
                );
            }
        }
    }

    /// RULE: the sentence a STOP or a DELETE states for a key nothing answers to is the fixed
    /// text followed by the composite job key as its ARN — the Region signed for, this
    /// account, the category in its MODELLED casing and the name as sent — for every category
    /// the model declares.
    #[test]
    fn the_key_not_found_sentence_names_the_job_key_as_an_arn() {
        for (category, job_type) in CATEGORY_TYPES {
            // Rows differ along the Region signed for and the shape of the name, both of
            // which the key carries verbatim.
            for region in ["us-west-2", "eu-central-1"] {
                for name in ["j", "quality-1", "QUALITY1"] {
                    let sentence = job_key_not_found(region, category, name);
                    assert_eq!(
                        sentence,
                        format!(
                            "RFT job not found for key: arn:aws:sagemaker:{region}:{}:job/\
                             {category}/{name}",
                            ::engine::EMULATOR_ACCOUNT_ID
                        ),
                        "case {category:?}/{region}/{name:?}: the key sentence"
                    );
                    // The key names the category the way the enum spells it, never the job
                    // type the reader's own sentence uses.
                    assert!(
                        !sentence.contains(job_type) || category == job_type,
                        "case {category:?}: the key must not carry the {job_type} spelling, \
                         got {sentence}"
                    );
                }
            }
        }
    }

    /// RULE: the message the DELETE of a job reports for a key the job store holds nothing
    /// under is that store's own sentence followed by the envelope naming the relayed call —
    /// the service that answered, the `404` it answered with, that call's own request id and
    /// the one attempt it took — so the inner status surfaces in the one place it can.
    ///
    /// The rows differ along the Region signed for, the category and the shape of the name,
    /// all of which the key carries verbatim; the request id is asserted to be a fresh
    /// identifier per call rather than any value the request carried.
    #[test]
    fn the_delete_key_refusal_reports_the_relayed_call_that_answered_it() {
        for (category, _job_type) in CATEGORY_TYPES {
            for region in ["us-west-2", "eu-central-1"] {
                for name in ["j", "quality-1", "QUALITY1"] {
                    let case = format!("{category}/{region}/{name}");
                    let relayed = job_key_not_found_relayed(region, category, name);
                    let sentence = job_key_not_found(region, category, name);
                    let envelope = relayed.strip_prefix(&sentence).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected the store's own sentence {sentence:?} \
                             first, got {relayed}"
                        )
                    });
                    let opens = format!(
                        " (Service: {JOB_STORE_SERVICE}, Status Code: \
                         {JOB_STORE_NOT_FOUND_STATUS}, Request ID: "
                    );
                    let request_id = envelope
                        .strip_prefix(&opens)
                        .and_then(|rest| rest.strip_suffix(") (SDK Attempt Count: 1)"))
                        .unwrap_or_else(|| {
                            panic!(
                                "case {case:?}: expected the relayed envelope {opens:?}…, got \
                                 {relayed}"
                            )
                        });
                    assert!(
                        !request_id.is_empty()
                            && request_id
                                .chars()
                                .all(|c| c.is_ascii_hexdigit() || c == '-'),
                        "case {case:?}: expected the relayed call's own request id, got \
                         {request_id:?}"
                    );
                    // The id belongs to the CALL, so a second refusal of the same key carries
                    // another one and nothing of the request decides it.
                    assert_ne!(
                        job_key_not_found_relayed(region, category, name),
                        relayed,
                        "case {case:?}: expected one request id per relayed call"
                    );
                }
            }
        }
    }

    /// RULE: a job whose own run reported is revealed by the clock one stage at a time — the
    /// stages of the work in order while it is still `InProgress`, then the terminal status
    /// with the `EndTime` that status was due at and the document the run republished — and
    /// nothing moves before its stage is due.
    #[test]
    fn the_clock_reveals_the_stages_of_the_work_and_then_the_terminal_status() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reported_at = created_at + Duration::from_millis(5);
        // Rows differ along the outcome the run reported: a run that completed and
        // republished its document, and one that failed with a reason.
        let rows = [
            (
                "a completed run",
                JOB_STATUS_COMPLETED,
                JOB_SECONDARY_STATUS_COMPLETED,
                None,
                Some("{\"MetadataS3Uri\":\"s3://bucket/out/metadata.json\"}".to_string()),
            ),
            (
                "a failed run",
                JOB_STATUS_FAILED,
                JOB_SECONDARY_STATUS_FAILED,
                Some("ClientError: no dataset".to_string()),
                None,
            ),
        ];
        for (case, status, secondary, failure_reason, published_document) in rows {
            let mut stages: Vec<JobStage> = JOB_RUN_WORK_STAGES
                .iter()
                .enumerate()
                .map(|(before, stage)| JobStage {
                    status: (*stage).to_string(),
                    starts_at: super::super::stage_due_after(
                        reported_at,
                        JOB_RUN_STAGE_SPAN,
                        before,
                    ),
                })
                .collect();
            stages.push(JobStage {
                status: secondary.to_string(),
                starts_at: super::super::stage_due_after(
                    reported_at,
                    JOB_RUN_STAGE_SPAN,
                    JOB_RUN_WORK_STAGES.len(),
                ),
            });
            let ends_at = stages.last().expect("the terminal stage").starts_at;
            let mut job = accepted(created_at);
            job.run = Some(JobRun {
                stages: stages.clone(),
                entered: 0,
                status: status.to_string(),
                failure_reason: failure_reason.clone(),
                published_document: published_document.clone(),
            });

            // Before the first stage is due nothing has moved, and the job is still in the
            // status it was accepted in.
            assert!(
                !job.settle_status(reported_at),
                "case {case:?}: expected no move before the first stage is due"
            );
            assert_eq!(
                (job.status.as_str(), job.secondary_status.as_str()),
                (JOB_STATUS_IN_PROGRESS, JOB_SECONDARY_STATUS_STARTING),
                "case {case:?}: an accepted job reports no stage of its work"
            );
            assert!(
                job.end_time().is_none(),
                "case {case:?}: a running job has no EndTime"
            );

            // Each stage of the work is revealed in turn, while the job is still running.
            for stage in &stages[..JOB_RUN_WORK_STAGES.len()] {
                assert!(
                    job.settle_status(stage.starts_at),
                    "case {case:?}: expected the stage {:?} to be materialised",
                    stage.status
                );
                assert_eq!(
                    (job.status.as_str(), job.secondary_status.as_str()),
                    (JOB_STATUS_IN_PROGRESS, stage.status.as_str()),
                    "case {case:?}: a stage of the work is reported under InProgress"
                );
            }

            // Then the terminal status, with everything that belongs to it.
            assert!(
                job.settle_status(ends_at),
                "case {case:?}: expected the terminal status to be materialised"
            );
            assert_eq!(
                (
                    job.status.as_str(),
                    job.secondary_status.as_str(),
                    job.failure_reason.clone(),
                    job.end_time(),
                ),
                (status, secondary, failure_reason, Some(ends_at)),
                "case {case:?}: the terminal status the run reached"
            );
            assert_eq!(
                job.config_document,
                published_document.unwrap_or_else(|| "{}".to_string()),
                "case {case:?}: a completed run republishes its document and a failed one \
                 republishes nothing"
            );
            // A later read materialises nothing more: the schedule is over.
            assert!(
                !job.settle_status(ends_at + Duration::from_secs(60)),
                "case {case:?}: expected a settled job to move no further"
            );
            let history: Vec<String> = job
                .secondary_status_periods()
                .into_iter()
                .map(|period| period.status)
                .collect();
            assert_eq!(
                history,
                vec![
                    JOB_SECONDARY_STATUS_STARTING.to_string(),
                    JOB_SECONDARY_STATUS_EVALUATING.to_string(),
                    JOB_SECONDARY_STATUS_PUBLISHING.to_string(),
                    secondary.to_string(),
                ],
                "case {case:?}: the statuses the job has been in, oldest first"
            );
        }
    }

    /// RULE: a job with no work of this service's own to reveal stays in the status it was
    /// accepted in however long the clock runs — only the stop the caller asked for moves it.
    #[test]
    fn a_job_with_no_run_of_its_own_is_owed_no_move() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut job = accepted(created_at);
        for after in [Duration::ZERO, JOB_RUN_ENDS_AFTER, Duration::from_secs(3_600)] {
            assert!(
                !job.settle_status(created_at + after),
                "case {after:?} after the create: expected no move"
            );
            assert_eq!(
                (job.status.as_str(), job.secondary_status.as_str()),
                (JOB_STATUS_IN_PROGRESS, JOB_SECONDARY_STATUS_STARTING),
                "case {after:?} after the create: the status it was accepted in"
            );
        }
        // The stop is the one move such a job is owed.
        let requested_at = created_at + Duration::from_secs(10);
        job.request_stop(requested_at);
        assert!(
            !job.settle_status(requested_at),
            "case the stop: expected the transient status to be observable"
        );
        assert!(
            job.settle_status(requested_at + JOB_STOPS_AFTER),
            "case the stop: expected the terminal status once it is due"
        );
        assert_eq!(
            (job.status.as_str(), job.end_time()),
            (JOB_STATUS_STOPPED, Some(requested_at + JOB_STOPS_AFTER)),
            "case the stop: the terminal status and the instant it was due"
        );
    }
}
