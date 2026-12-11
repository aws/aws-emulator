// SPDX-License-Identifier: CC0-1.0

//! Applying an update to a stored resource of this service.
//!
//! Every `Update*`/`BatchUpdate*` call of this service patches a resource the store already
//! holds: the members the request carries replace what the resource held for them, the
//! members it leaves out keep the resource's own values, and the resource records WHEN the
//! change was made and WHO made it (`updatedAt`/`updatedBy`, "the date and time the resource
//! was updated" and "the user or system that updated this resource"). An operation and its
//! BATCH twin take the same members — a batch item of `BatchUpdateJob` is `UpdateJob`'s
//! member set without the client token
//! (`smithy_query(query="closure", operation="BatchUpdateJob")`) — so the patch of a JOB
//! lives here once and each handler only maps the refusal it answered with onto its own error
//! channel. The updates addressed at the WORK under a job — one task, or every task of one
//! step — are applied in `super::steps`, beside the state they move.

use std::time::SystemTime;

use super::{ComAmazonawsDeadlineDeadlineState, Job};

/// Why an update of one resource was not applied.
///
/// The single-resource operations answer it as their own modeled failure; the batch ones
/// report it as one entry of their `errors` list, which carries the modeled error CODE and
/// the message of exactly that failure — so both spell one refusal, worded once. Each modeled
/// exception is held behind a box, so the `Result` every path here returns stays small.
#[derive(Debug, Clone)]
pub enum UpdateRefusal {
    /// A level of the resource's path this store does not hold.
    NotFound(Box<crate::ops::types::ResourceNotFoundException>),
    /// The status the resource is in does not permit the update.
    Conflict(Box<crate::ops::types::ConflictException>),
    /// The values the request carries do not hold together, whatever the store holds.
    Validation(Box<crate::ops::types::ValidationException>),
}

impl UpdateRefusal {
    /// The 404 this refusal is for a level of a path the store does not hold.
    pub fn not_found(resource_type: &str, resource_id: &str) -> Self {
        Self::NotFound(Box::new(super::not_found(resource_type, resource_id)))
    }

    /// The modeled error code a batch entry reports this refusal under.
    ///
    /// From `smithy_query(query="shape", shape="BatchUpdateJobErrorCode")` (and its task
    /// twin): `ConflictException`, `InternalServerErrorException`,
    /// `ResourceNotFoundException`, `ValidationException`, `AccessDeniedException`,
    /// `ThrottlingException` — the names of the service's own error shapes, so the code is
    /// the name of the failure this refusal IS.
    pub fn code(&self) -> String {
        match self {
            Self::NotFound(_) => "ResourceNotFoundException".to_string(),
            Self::Conflict(_) => "ConflictException".to_string(),
            Self::Validation(_) => "ValidationException".to_string(),
        }
    }

    /// The sentence this refusal carries, the same one the single-resource operation answers
    /// with.
    pub fn message(&self) -> String {
        match self {
            Self::NotFound(error) => error.message.clone(),
            Self::Conflict(error) => error.message.clone(),
            Self::Validation(error) => error.message.clone(),
        }
    }
}

/// The members an update of a job carries, as both `UpdateJob` and one item of
/// `BatchUpdateJob` carry them.
///
/// Every field is optional because the operation is a PATCH of the job: `Some` replaces what
/// the job held, `None` leaves it alone.
#[derive(Debug, Clone, Default)]
pub struct JobPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub priority: Option<i32>,
    pub max_failed_tasks_count: Option<i32>,
    pub max_retries_per_task: Option<i32>,
    pub max_worker_count: Option<i32>,
    /// The run status to work the job's TASKS to, which the service works through the job
    /// over the span the clock owes that update (see [`Job::retarget`]).
    pub target_task_run_status: Option<String>,
    /// `UpdateJobLifecycleStatus` holds `ARCHIVED` and nothing else, so a request that
    /// carries the member at all is a request to archive the job.
    pub lifecycle_status: Option<String>,
}

impl JobPatch {
    /// The refusal this patch earns before any store is reached, or `None` where its values
    /// hold together.
    ///
    /// A `maxWorkerCount` of 0 describes a job no worker may process, which the member is
    /// documented not to accept, and the modeled `@range -1..2147483647` spans it — so the
    /// handler is what refuses it, and nothing of the request is applied. Answered through the
    /// same channel as every other refusal of an update, so the single-job operation and one
    /// item of the batch spell it the same way.
    pub fn refusal(&self) -> Option<UpdateRefusal> {
        (self.max_worker_count == Some(0)).then(|| {
            UpdateRefusal::Validation(Box::new(super::zero_max_worker_count()))
        })
    }

    /// Apply this patch to `job` on behalf of `by`.
    ///
    /// Every member the patch carries replaces what the job held for it, and every member it
    /// leaves out leaves the job's own value alone. The two members that ask the service to
    /// DO something to the job rather than to store a value for it are applied through the
    /// job's own moves: the asked-for task run status is worked through the job's tasks over
    /// the span the clock owes that update, and archiving ends the job's life at once —
    /// applied last, so an update that both retargets and archives leaves the job archived.
    ///
    /// `recorded_as_update` is whether applying the patch leaves the job REPORTING that it
    /// was updated. Recorded behavior, and the one thing the two operations that carry this
    /// patch do differently: a read of a job taken right after a BATCH update of its stored
    /// values reports [`super::JOB_LIFECYCLE_UPDATE_SUCCEEDED`], while a read taken right
    /// after the single-job update of a stored value reports the lifecycle the job already
    /// had — so the batch's result is reported as an update of the job and the single call's
    /// as a change of its values. Nothing is owed by the clock either way: the recorded read
    /// follows the call immediately in both cases. Either way the job describes the change the
    /// update made (`lifecycleStatusMessage`), and a patch that asks for a task run status is
    /// worked through the job's tasks over the span the clock owes that move, from both.
    fn apply(self, job: &mut Job, by: &str, at: SystemTime, recorded_as_update: bool) {
        // Whether this patch changed anything about the job at all: a request that carries no
        // member leaves the job as it stands, so it is not reported as an update of it.
        let mut changed = false;
        if let Some(name) = self.name {
            job.name = name;
            changed = true;
        }
        if let Some(description) = self.description {
            // The request's `description` is `len 0..2048` while a read of a job reports
            // `len 1..2048`, so the empty string is how an update takes the description off
            // the job rather than a description it could report back — the same value a
            // create stores no description for.
            job.description = (!description.is_empty()).then_some(description);
            changed = true;
        }
        // The job describes the change the update made to its own values, which for the one
        // such change a recording of this service shows is the priority it was moved to.
        let mut described = None;
        if let Some(priority) = self.priority {
            job.priority = priority;
            described = Some(format!("Updated priority to {priority}"));
            changed = true;
        }
        if let Some(max_failed_tasks_count) = self.max_failed_tasks_count {
            job.max_failed_tasks_count = max_failed_tasks_count;
            changed = true;
        }
        if let Some(max_retries_per_task) = self.max_retries_per_task {
            job.max_retries_per_task = max_retries_per_task;
            changed = true;
        }
        if let Some(max_worker_count) = self.max_worker_count {
            job.max_worker_count = Some(max_worker_count);
            changed = true;
        }
        if let Some(target_task_run_status) = self.target_task_run_status {
            job.retarget(target_task_run_status, by.to_string());
        } else if recorded_as_update && changed {
            job.record_update_applied(described);
        } else if let Some(described) = described {
            job.lifecycle_status_message = described;
        }
        if self.lifecycle_status.is_some() {
            job.archive();
        }
        job.updated_at = Some(at);
        job.updated_by = Some(by.to_string());
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// Apply `patch` to the job `farm_id`/`queue_id`/`job_id` names, on behalf of `by`.
    ///
    /// A job is reached only through its own queue and farm, so each missing level of that
    /// path is refused as that level and nothing is written. An ARCHIVED job is at the end of
    /// its life — it can't be scheduled, can't be archived again and can't be recovered — so
    /// no later update of it is accepted and the refusal names the status it is in.
    ///
    /// `recorded_as_update` is [`JobPatch::apply`]'s: the single-job update leaves the job's
    /// lifecycle where it was, and the batch update leaves the job reporting that it was
    /// updated.
    pub fn apply_job_patch(
        &mut self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        patch: JobPatch,
        by: &str,
        recorded_as_update: bool,
    ) -> Result<(), UpdateRefusal> {
        if self.farm(farm_id).is_none() {
            return Err(UpdateRefusal::not_found(
                super::RESOURCE_TYPE_FARM,
                farm_id,
            ));
        }
        if self.queue(farm_id, queue_id).is_none() {
            return Err(UpdateRefusal::not_found(
                super::RESOURCE_TYPE_QUEUE,
                queue_id,
            ));
        }
        // The update patches the job as it stands NOW, so every move the clock already made
        // due to THAT job is materialised first — each was owed at this instant whether or
        // not anybody called — and this request's patch is applied on top of the result.
        let Some(job) = self.settled_job_mut(farm_id, queue_id, job_id) else {
            return Err(UpdateRefusal::not_found(super::RESOURCE_TYPE_JOB, job_id));
        };
        if job.archived() {
            return Err(UpdateRefusal::Conflict(Box::new(super::job_archived(
                job_id,
            ))));
        }
        patch.apply(job, by, SystemTime::now(), recorded_as_update);
        Ok(())
    }
}
