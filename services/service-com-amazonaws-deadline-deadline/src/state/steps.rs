// SPDX-License-Identifier: CC0-1.0

//! The steps and tasks a job holds: what its template declared, and what running them does
//! to the job's own reported status.
//!
//! The work hangs off its job exactly as the model's paths nest it
//! (`/2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/steps/{stepId}/tasks/{taskId}`),
//! so a step is reachable only through its job and a task only through its step. The ids
//! follow the same nesting, which is what the modeled label patterns spell: a step's id is
//! `step-` plus 32 hex characters, and its tasks are that same hex with the index of the
//! task appended (`^task-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$`), so a task id names the step
//! it belongs to.
//!
//! The steps are minted when the job is created, from the work
//! [`super::job_template_work`] read out of its template: a job's steps exist from the
//! moment the job does, not from the moment a worker first asks for work.

use std::collections::HashMap;
use std::time::SystemTime;

use super::{
    ComAmazonawsDeadlineDeadlineState, DeclaredWork, Job, TASK_RUN_STATUS_PENDING,
    TASK_RUN_STATUS_READY,
};
use crate::ops::types::{TaskParameterValue, TASK_RUN_STATUS_VALUES};

/// `resourceType` this service reports for a task in `ResourceNotFoundException`.
///
/// Spelled the way the API path spells that resource, like every other type this service
/// refuses — the segment `/tasks/` names it `task`.
pub const RESOURCE_TYPE_TASK: &str = "task";

/// `StepLifecycleStatus` a step carries once its job has been assembled.
///
/// From `smithy_query(query="shape", shape="StepLifecycleStatus")`: `CREATE_COMPLETE`,
/// `UPDATE_IN_PROGRESS`, `UPDATE_FAILED`, `UPDATE_SUCCEEDED`. A step is created in this
/// status and leaves it when an update of its tasks' run status is applied to it (see
/// [`Step::apply_task_run_status`]).
pub const STEP_LIFECYCLE_CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// `StepLifecycleStatus` a step carries once an update of its tasks' run status has been
/// applied to it.
///
/// The terminal value of that enum for an update that landed: `UPDATE_IN_PROGRESS` is the
/// update being worked through and `UPDATE_FAILED` an update that did not land. This
/// emulator applies such an update in one go, at the instant the clock makes it due, so a
/// step is left in this status rather than in the in-progress one.
pub const STEP_LIFECYCLE_UPDATE_SUCCEEDED: &str = "UPDATE_SUCCEEDED";

/// `TaskRunStatus` a task carries from the moment the scheduler puts it on a worker until
/// that worker reports it started.
///
/// From `smithy_query(query="shape", shape="TaskRunStatus")`: `PENDING`, `READY`,
/// `ASSIGNED`, `STARTING`, `SCHEDULED`, `INTERRUPTING`, `RUNNING`, `SUSPENDED`, `CANCELED`,
/// `FAILED`, `SUCCEEDED`, `NOT_COMPATIBLE`.
pub const TASK_RUN_STATUS_ASSIGNED: &str = "ASSIGNED";
/// `TaskRunStatus` a task carries while the worker it is assigned to is running it.
pub const TASK_RUN_STATUS_RUNNING: &str = "RUNNING";
/// `TaskRunStatus` a task that ran to completion carries.
pub const TASK_RUN_STATUS_SUCCEEDED: &str = "SUCCEEDED";
/// `TaskRunStatus` a task whose runs have all failed carries.
pub const TASK_RUN_STATUS_FAILED: &str = "FAILED";
/// `TaskRunStatus` a task that was cancelled rather than run carries.
pub const TASK_RUN_STATUS_CANCELED: &str = "CANCELED";
/// `TaskRunStatus` a task held back from scheduling carries.
pub const TASK_RUN_STATUS_SUSPENDED: &str = "SUSPENDED";

/// One task of a step: one point of the step's parameter space, and how its runs have gone.
#[derive(Debug, Clone)]
pub struct Task {
    pub task_id: String,
    /// The parameters this task runs with, as the step's parameter space enumerated them.
    pub parameters: HashMap<String, TaskParameterValue>,
    pub run_status: String,
    /// How many times a run of this task has failed and been re-queued. `GetTask` reports
    /// it as `failureRetryCount`.
    pub failure_retry_count: i32,
    /// The session action of the most recent run of this task, `None` until one is assigned.
    pub latest_session_action_id: Option<String>,
    pub started_at: Option<SystemTime>,
    pub ended_at: Option<SystemTime>,
    pub updated_at: Option<SystemTime>,
    /// The principal of the change [`updated_at`](Self::updated_at) dates: the caller whose
    /// call made it, or [`super::SERVICE_PRINCIPAL`] for a change the service's own
    /// reconciliation or scheduling made. `None` until something has changed the task.
    pub updated_by: Option<String>,
}

impl Task {
    /// The task at `index` of the step `step_id`, carrying `parameters`.
    ///
    /// A task's id is its step's hex with the index appended, which is what the modeled
    /// `TaskId` pattern spells.
    fn new(step_id: &str, index: usize, parameters: HashMap<String, TaskParameterValue>) -> Self {
        let hex = step_id.strip_prefix("step-").unwrap_or(step_id);
        Self {
            task_id: format!("task-{hex}-{index}"),
            parameters,
            // The job is still being assembled when its tasks are minted, so nothing can
            // be scheduled yet; the move to the submitted target comes with the job's own
            // (see `Job::settle`).
            run_status: TASK_RUN_STATUS_PENDING.to_string(),
            failure_retry_count: 0,
            latest_session_action_id: None,
            started_at: None,
            ended_at: None,
            updated_at: None,
            updated_by: None,
        }
    }

    /// Record that `by` moved this task's run status to `status` at `at`.
    ///
    /// Every change this service makes to a task's run status goes through here, so the
    /// task always dates the change and names the principal that made it — which is what
    /// `updatedAt`/`updatedBy` report ("the date and time the resource was updated" and
    /// "the user or system that updated this resource").
    pub fn record_run_status(&mut self, status: &str, by: &str, at: SystemTime) {
        self.run_status = status.to_string();
        // A task's run is over the moment it reaches a status it does not come back out of,
        // so the change that takes it there is what dates its end (`endedAt`, "the date and
        // time the resource ended running"); a change that leaves it in a status it can
        // still run in leaves it with no end, as a re-queued run does.
        self.ended_at = self.terminal().then_some(at);
        self.stamp_update(by, at);
    }

    /// Date and attribute a change to this task that is not a move of its run status on its
    /// own — the progress a worker reports about the run it is in, say.
    pub fn stamp_update(&mut self, by: &str, at: SystemTime) {
        self.updated_at = Some(at);
        self.updated_by = Some(by.to_string());
    }

    /// Whether an update asking this task's run status to become `target` can move it.
    ///
    /// A task already carrying the asked-for status has nothing to move, and a task nothing
    /// can ever run ([`super::TASK_RUN_STATUS_NOT_COMPATIBLE`]) cannot be moved into a run
    /// either. Every other task the update moves, including one whose run is over: recorded
    /// behavior, from a batch update that moved tasks a run had already ended for and reported
    /// no error for any of them — a run that finished is re-queued by an update asking for a
    /// status it can run in, and re-marked by one asking for another end. The tasks an update
    /// does not move are what it reports as SKIPPED (see [`Step::apply_task_run_status`]).
    pub fn updatable_to(&self, target: &str) -> bool {
        self.run_status != super::TASK_RUN_STATUS_NOT_COMPATIBLE && self.run_status != target
    }

    /// Whether this task is waiting for a worker.
    pub fn schedulable(&self) -> bool {
        self.run_status == TASK_RUN_STATUS_READY
    }

    /// Whether this task has finished, however it finished.
    pub fn terminal(&self) -> bool {
        matches!(
            self.run_status.as_str(),
            TASK_RUN_STATUS_SUCCEEDED | TASK_RUN_STATUS_FAILED | TASK_RUN_STATUS_CANCELED
        )
    }

    /// Whether a worker is holding this task right now.
    pub fn in_flight(&self) -> bool {
        matches!(
            self.run_status.as_str(),
            TASK_RUN_STATUS_ASSIGNED | TASK_RUN_STATUS_RUNNING
        )
    }
}

/// The five ids the model's paths reach one task by — `farmId`, `queueId`, `jobId`,
/// `stepId`, `taskId` — carried as one addressing.
///
/// A task is nested under all five (see this module's header), and an update of a task is
/// addressed by exactly that set whether the request spells the ids in its path
/// (`UpdateTask`) or in one entry of a list (`BatchUpdateTask`), so the store takes the
/// addressing rather than five separate strings.
#[derive(Debug, Clone, Copy)]
pub struct TaskAddress<'a> {
    pub farm_id: &'a str,
    pub queue_id: &'a str,
    pub job_id: &'a str,
    pub step_id: &'a str,
    pub task_id: &'a str,
}

/// The four ids the model's paths reach one STEP by, carried as one addressing.
///
/// What [`TaskAddress`] is for a task, for the update addressed at a whole step
/// (`UpdateStep`): the same nesting without the task's own id, since that update is about
/// every task the step holds rather than one of them.
#[derive(Debug, Clone, Copy)]
pub struct StepAddress<'a> {
    pub farm_id: &'a str,
    pub queue_id: &'a str,
    pub job_id: &'a str,
    pub step_id: &'a str,
}

impl<'a> TaskAddress<'a> {
    /// The step this task hangs off, as the addressing both updates of a step's tasks share.
    fn step(&self) -> StepAddress<'a> {
        StepAddress {
            farm_id: self.farm_id,
            queue_id: self.queue_id,
            job_id: self.job_id,
            step_id: self.step_id,
        }
    }
}

/// Why an update addressed at ONE task did not land.
///
/// Two things can refuse such an update: the addressing, when a level of
/// `farm -> queue -> job -> step -> task` is one this service does not hold, and the status
/// the job holding the task is in, when that status accepts no update at all. The refusal
/// is carried back as the modeled error a single-task update answers with, so a batch —
/// which reports the outcome of each of its entries on its own rather than failing the
/// whole call — states the same class and the same sentence in the entry for that task.
#[derive(Debug, Clone)]
pub enum TaskUpdateRefusal {
    /// A level of the task's path this service does not hold, named by that level.
    NotFound(crate::ops::types::ResourceNotFoundException),
    /// The status the job holding the task is in does not permit the update.
    Conflict(crate::ops::types::ConflictException),
}

impl TaskUpdateRefusal {
    /// The refusal for a level of the task's path this service does not hold.
    ///
    /// Boxed, as every refusal this type carries is where it is returned: the modeled error
    /// shapes are far larger than the success this update answers with, so a `Result`
    /// carrying one inline would size every call by its unhappy path.
    fn missing(resource_type: &str, resource_id: &str) -> Box<Self> {
        Box::new(Self::NotFound(super::not_found(
            resource_type,
            resource_id,
        )))
    }

    /// The refusal for a job whose own status accepts no update of the work under it.
    fn job_archived(job_id: &str) -> Box<Self> {
        Box::new(Self::Conflict(super::job_archived(job_id)))
    }

    /// The error code a batch entry reports this refusal under.
    ///
    /// The member of `BatchUpdateTaskErrorCode` for the refusal's class, from
    /// `smithy_query(query="shape", shape="BatchUpdateTaskErrorCode")`: `ConflictException`,
    /// `InternalServerErrorException`, `ResourceNotFoundException`, `ValidationException`,
    /// `AccessDeniedException`, `ThrottlingException` — the codes are spelled as the
    /// modeled error shapes are, so an entry's code is the error the same refusal carries
    /// when it is answered on its own.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "ResourceNotFoundException",
            Self::Conflict(_) => "ConflictException",
        }
    }

    /// The sentence this refusal states.
    ///
    /// Read off the modeled error itself, so the wording of each class lives in the one
    /// place this crate builds that class (`super::not_found`, `super::job_archived`) and a
    /// batch entry cannot word it differently from the single call.
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(error) => &error.message,
            Self::Conflict(error) => &error.message,
        }
    }
}

/// One step of a job: the work its template declared under a `steps` entry.
#[derive(Debug, Clone)]
pub struct Step {
    pub step_id: String,
    pub name: String,
    pub lifecycle_status: String,
    /// What the move into [`lifecycle_status`](Self::lifecycle_status) did, as
    /// `lifecycleStatusMessage` ("a message that describes the lifecycle of the step")
    /// reports it. `None` for a step no update has been applied to.
    pub lifecycle_status_message: Option<String>,
    /// When the update [`lifecycle_status`](Self::lifecycle_status) describes was applied;
    /// `None` for a step no update has been applied to.
    pub updated_at: Option<SystemTime>,
    /// The principal that applied that update: the caller whose call asked for it, or
    /// [`super::SERVICE_PRINCIPAL`] for one the service's own reconciliation made.
    pub updated_by: Option<String>,
    /// The names of the step's own environments, in declared order.
    pub environments: Vec<String>,
    /// The step's tasks, in the order its parameter space enumerates them.
    pub tasks: Vec<Task>,
}

impl Step {
    /// The run status this step reports: what its own tasks have settled to.
    ///
    /// A step aggregates exactly as a job does — the same rule over a narrower set of tasks
    /// (see [`aggregate_run_status`]) — but carries no failure budget of its own: the budget
    /// `maxFailedTasksCount` states is the JOB's, so only the job applies it.
    ///
    /// `job_run_status` is what the job itself has settled to, which is what a step this
    /// emulator read no task out of the template for reports: such a step has nothing to
    /// aggregate, and the modeled member is required.
    pub fn run_status(&self, job_run_status: &str) -> String {
        let tasks: Vec<&Task> = self.tasks.iter().collect();
        aggregate_run_status(&tasks).unwrap_or_else(|| job_run_status.to_string())
    }

    /// How many of this step's tasks carry each run status.
    ///
    /// A complete histogram over the run statuses a task can be in (see
    /// [`task_run_status_counts`]), so the counts always sum to the step's task count.
    pub fn task_run_status_counts(&self) -> HashMap<String, i32> {
        task_run_status_counts(self.tasks.iter())
    }

    /// Apply an update of this step's tasks to `target`, as the service applying it at `at`
    /// on behalf of `by`, and record it on the step.
    ///
    /// Every task the update can move ([`Task::updatable_to`]) carries `target` afterwards
    /// and dates the change; the rest are SKIPPED. The step itself records what the update
    /// did: it lands in [`STEP_LIFECYCLE_UPDATE_SUCCEEDED`], dates the update and names its
    /// principal, and its message states the status asked for and the three tallies of the
    /// tasks — updated, failed to update, skipped. A step that holds no task has no task
    /// update to report, so nothing is recorded for it.
    pub fn apply_task_run_status(&mut self, target: &str, by: &str, at: SystemTime) {
        if self.tasks.is_empty() {
            return;
        }
        let mut updated = 0usize;
        let mut skipped = 0usize;
        for task in &mut self.tasks {
            if task.updatable_to(target) {
                task.record_run_status(target, by, at);
                updated += 1;
            } else {
                skipped += 1;
            }
        }
        // Nothing can fail to update: a move this store makes to a task it holds always
        // lands, so a task the update did not move is one it skipped.
        let failed = 0usize;
        self.lifecycle_status = STEP_LIFECYCLE_UPDATE_SUCCEEDED.to_string();
        self.lifecycle_status_message =
            Some(tasks_updated_message(target, updated, failed, skipped));
        self.stamp_update(by, at);
    }

    /// Date and attribute a change to this step or to one of its tasks.
    ///
    /// Every path that changes a task goes through here as well as through the task, so what
    /// the step reports as `updatedAt`/`updatedBy` is the last change made anywhere under
    /// it — a change to a task is a change to the step that holds it.
    pub fn stamp_update(&mut self, by: &str, at: SystemTime) {
        self.updated_at = Some(at);
        self.updated_by = Some(by.to_string());
    }

    /// How many times a run of one of this step's tasks has failed and been re-queued.
    ///
    /// Absent for a step that holds no task, which has no run to count retries of — the
    /// same rule [`Job::task_failure_retry_count`] applies to a job that holds no step.
    pub fn task_failure_retry_count(&self) -> Option<i32> {
        (!self.tasks.is_empty()).then(|| {
            self.tasks
                .iter()
                .map(|task| task.failure_retry_count)
                .fold(0, i32::saturating_add)
        })
    }

    /// When the first of this step's tasks started running, or `None` while none has: the
    /// step's run started when its earliest task's did.
    pub fn started_at(&self) -> Option<SystemTime> {
        self.tasks.iter().filter_map(|task| task.started_at).min()
    }

    /// When this step's run ended: the last of its tasks to finish, reported only once
    /// every one of them has, since a step with a task still to run has not ended.
    pub fn ended_at(&self) -> Option<SystemTime> {
        if !self.tasks.iter().all(Task::terminal) {
            return None;
        }
        self.tasks.iter().filter_map(|task| task.ended_at).max()
    }
}

/// What an update of a set of tasks to `target` did, as the resource it was applied to
/// describes it.
///
/// The one wording of that transition in this crate: a step whose tasks an update moved
/// reports it as its `lifecycleStatusMessage`, and so does the job whose tasks a
/// `targetTaskRunStatus` update moved — the fixed text with the status asked for and the
/// three tallies of the tasks (updated, failed to update, skipped) taken from the update and
/// the resource's own state.
pub fn tasks_updated_message(
    target: &str,
    updated: usize,
    failed: usize,
    skipped: usize,
) -> String {
    format!(
        "Tasks updated to {target}: {updated}. Tasks failed to update: {failed}. \
         Tasks skipped: {skipped}."
    )
}

/// How many of `tasks` carry each run status, as `taskRunStatusCounts` reports it.
///
/// `TaskRunStatusCounts` is `map<TaskRunStatus, Integer>` and carries an entry for EVERY
/// status of that enum ([`TASK_RUN_STATUS_VALUES`], the model's own value list), zero for a
/// status none of the tasks is in: the key set is the enum rather than whatever is non-zero,
/// so a reader can index any status and the counts sum to the task count.
pub fn task_run_status_counts<'a>(tasks: impl Iterator<Item = &'a Task>) -> HashMap<String, i32> {
    let mut counts: HashMap<String, i32> = TASK_RUN_STATUS_VALUES
        .iter()
        .map(|status| ((*status).to_string(), 0))
        .collect();
    for task in tasks {
        *counts.entry(task.run_status.clone()).or_default() += 1;
    }
    counts
}

/// What one task costs the budgets that bound this store's work, beside its parameters: a
/// flat figure for its id and its record, so a task that carries no parameter costs
/// something too.
pub const TASK_BYTES: usize = 128;

/// What one task parameter costs those budgets: the key and the value text stored for it.
///
/// Every member of `TaskParameterValue` is a string on the wire
/// (`smithy_query(query="shape", shape="TaskParameterValue")`), so what a parameter costs is
/// the length of its name and of that string.
pub fn task_parameter_bytes(name: &str, value: &TaskParameterValue) -> usize {
    let text = match value {
        TaskParameterValue::Int(text)
        | TaskParameterValue::Float(text)
        | TaskParameterValue::String(text)
        | TaskParameterValue::Path(text)
        | TaskParameterValue::chunkInt(text) => text.len(),
    };
    name.len().saturating_add(text)
}

/// What the work in `steps` costs the store's budget for it
/// ([`super::MAX_STORED_TASK_BYTES`]): every task's parameters, plus [`TASK_BYTES`] per
/// task.
pub fn stored_task_bytes(steps: &[Step]) -> usize {
    steps
        .iter()
        .flat_map(|step| step.tasks.iter())
        .map(|task| {
            task.parameters
                .iter()
                .map(|(name, value)| task_parameter_bytes(name, value))
                .fold(TASK_BYTES, usize::saturating_add)
        })
        .fold(0, usize::saturating_add)
}

impl ComAmazonawsDeadlineDeadlineState {
    /// Mint the steps and tasks of a job from the work its template declared.
    pub fn mint_steps(&mut self, work: &DeclaredWork) -> Vec<Step> {
        let mut steps = Vec::with_capacity(work.steps.len());
        for declared in &work.steps {
            let step_id = self.mint_id("step");
            let tasks = declared
                .tasks
                .iter()
                .enumerate()
                .map(|(index, parameters)| Task::new(&step_id, index, parameters.clone()))
                .collect();
            steps.push(Step {
                step_id,
                name: declared.name.clone(),
                lifecycle_status: STEP_LIFECYCLE_CREATE_COMPLETE.to_string(),
                // Nothing has been applied to a step the job's creation just minted, so it
                // describes no update and dates none.
                lifecycle_status_message: None,
                updated_at: None,
                updated_by: None,
                environments: declared.environments.clone(),
                tasks,
            });
        }
        steps
    }

    /// Apply an update of ONE task's run status, as `by` asked for it at `at`.
    ///
    /// `target` is a `TaskTargetRunStatus` — "the run status with which to start the task"
    /// (`smithy_query(query="doc", shape="UpdateTaskRequest", member="targetRunStatus")`) —
    /// so the task the addressing names carries it from here on. An update addressed at ONE
    /// task is applied to that task, as opposed to the sweep an update of a step or a job
    /// makes over every task under it, which moves only the tasks it can
    /// ([`Step::apply_task_run_status`]). A task already carrying the asked-for status has
    /// nothing to move, so nothing is written for it and the instants it reports stay as
    /// they were.
    ///
    /// The task and the step holding it date the change and name the principal that asked
    /// for it, and the job's own run status is re-settled from its tasks afterwards, so
    /// every reader of the job reports the run its tasks are actually in.
    pub fn update_task_run_status(
        &mut self,
        address: TaskAddress<'_>,
        target: &str,
        by: &str,
        at: SystemTime,
    ) -> Result<(), Box<TaskUpdateRefusal>> {
        self.update_step_tasks(address.step(), |step| {
            let Some(task) = step
                .tasks
                .iter_mut()
                .find(|task| task.task_id == address.task_id)
            else {
                return Err(TaskUpdateRefusal::missing(
                    RESOURCE_TYPE_TASK,
                    address.task_id,
                ));
            };
            if task.run_status == target {
                return Ok(false);
            }
            // The run of a task that has reached an end state is over, and a task asked back
            // out of one is waiting again rather than finished: the rule
            // [`Task::record_run_status`] applies to every move of a task's run status, here
            // and where the store records what a worker did with one.
            task.record_run_status(target, by, at);
            step.stamp_update(by, at);
            Ok(true)
        })
    }

    /// Apply an update of EVERY task of one step, as `by` asked for it at `at`.
    ///
    /// `target` is a `StepTargetTaskRunStatus` — the status to update the step's tasks to —
    /// so this is the sweep [`Step::apply_task_run_status`] makes over the tasks the step
    /// holds: each task the update can move carries it and dates the change, the step records
    /// what the update did to its tasks, and the ones it could not move are counted as
    /// skipped. The addressing is refused exactly as an update of one of those tasks is.
    pub fn update_step_task_run_statuses(
        &mut self,
        address: StepAddress<'_>,
        target: &str,
        by: &str,
        at: SystemTime,
    ) -> Result<(), Box<TaskUpdateRefusal>> {
        self.update_step_tasks(address, |step| {
            step.apply_task_run_status(target, by, at);
            Ok(true)
        })
    }

    /// Run `change` over the step `address` names, and re-settle the job it hangs off when
    /// that change moved one of its tasks.
    ///
    /// The ONE path to a stored step that an update of the work under a job travels: a step is
    /// reached only through its own job, queue and farm, so each level this store does not
    /// hold refuses the update as that level and nothing is written, and an archived job — at
    /// the end of its life, so it can't be scheduled and can't be recovered — accepts no
    /// update of the work under it either. The job as it stands NOW is what the update
    /// changes, so every move the clock already made due is materialised first; each was owed
    /// at this instant whether or not anybody called. `change` answers whether it moved
    /// anything, and a job whose tasks moved re-settles its own run status from them, so every
    /// reader of the job reports the run its tasks are actually in.
    fn update_step_tasks(
        &mut self,
        address: StepAddress<'_>,
        change: impl FnOnce(&mut Step) -> Result<bool, Box<TaskUpdateRefusal>>,
    ) -> Result<(), Box<TaskUpdateRefusal>> {
        if self.farm(address.farm_id).is_none() {
            return Err(TaskUpdateRefusal::missing(
                super::RESOURCE_TYPE_FARM,
                address.farm_id,
            ));
        }
        if self.queue(address.farm_id, address.queue_id).is_none() {
            return Err(TaskUpdateRefusal::missing(
                super::RESOURCE_TYPE_QUEUE,
                address.queue_id,
            ));
        }
        let Some(job) = self.settled_job_mut(address.farm_id, address.queue_id, address.job_id)
        else {
            return Err(TaskUpdateRefusal::missing(
                super::RESOURCE_TYPE_JOB,
                address.job_id,
            ));
        };
        if job.archived() {
            return Err(TaskUpdateRefusal::job_archived(address.job_id));
        }
        let Some(step) = job.step_mut(address.step_id) else {
            return Err(TaskUpdateRefusal::missing(
                super::RESOURCE_TYPE_STEP,
                address.step_id,
            ));
        };
        if change(step)? {
            job.settle_run_status_from_tasks();
        }
        Ok(())
    }

    /// Mint the steps of a job created FROM another job: the same work under ids of its
    /// own, with nothing of the source job's run carried over.
    ///
    /// The source job's template was read when IT was created, so the document is not
    /// parsed again — the work is copied from what that read stored.
    pub fn copy_steps(&mut self, steps: &[Step]) -> Vec<Step> {
        let mut copied = Vec::with_capacity(steps.len());
        for step in steps {
            let step_id = self.mint_id("step");
            let tasks = step
                .tasks
                .iter()
                .enumerate()
                .map(|(index, task)| Task::new(&step_id, index, task.parameters.clone()))
                .collect();
            copied.push(Step {
                step_id,
                name: step.name.clone(),
                lifecycle_status: STEP_LIFECYCLE_CREATE_COMPLETE.to_string(),
                // The copy is a step of a job of its own, with nothing of the source job's
                // run — or of the updates applied to it — carried over.
                lifecycle_status_message: None,
                updated_at: None,
                updated_by: None,
                environments: step.environments.clone(),
                tasks,
            });
        }
        copied
    }
}

impl Job {
    /// Every task of this job, in step order.
    pub fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.steps.iter().flat_map(|step| step.tasks.iter())
    }

    /// Every task of this job, mutably, in step order.
    pub fn tasks_mut(&mut self) -> impl Iterator<Item = &mut Task> {
        self.steps.iter_mut().flat_map(|step| step.tasks.iter_mut())
    }

    /// How many of this job's tasks carry each run status, or `None` for a job that holds no
    /// task at all — a job whose template declared no step has no counts to report, which
    /// is not the same as reporting zero of each.
    ///
    /// A job that holds tasks reports the complete histogram over the statuses a task can be
    /// in, exactly as a step does (see [`task_run_status_counts`]).
    pub fn task_run_status_counts(&self) -> Option<HashMap<String, i32>> {
        (self.tasks().next().is_some()).then(|| task_run_status_counts(self.tasks()))
    }

    /// How many times a run of one of this job's tasks has failed and been re-queued.
    ///
    /// Absent for a job that holds no step, which has no run to count retries of.
    pub fn task_failure_retry_count(&self) -> Option<i32> {
        (!self.steps.is_empty()).then(|| {
            self.tasks()
                .map(|task| task.failure_retry_count)
                .fold(0, i32::saturating_add)
        })
    }

    /// The step `step_id` names, mutably.
    pub fn step_mut(&mut self, step_id: &str) -> Option<&mut Step> {
        self.steps.iter_mut().find(|step| step.step_id == step_id)
    }

    /// Settle this job's own run status, and its start and end, from what its tasks now
    /// carry.
    ///
    /// Called where a task's status changed — a worker reporting what it did with one — so
    /// every reader of the job reports the run the tasks are actually in. A job that holds
    /// no task keeps the status its creation settled it to: there is nothing to aggregate.
    pub fn settle_run_status_from_tasks(&mut self) {
        let tasks: Vec<&Task> = self.tasks().collect();
        let Some(aggregate) = aggregate_run_status(&tasks) else {
            return;
        };
        // The job's own failure budget stops the run before its remaining tasks are
        // scheduled: `GetJob` documents `maxFailedTasksCount` as "the number of task
        // failures before the job stops running and is marked as FAILED", so a job that
        // allows none fails on its first failure.
        let failed = tasks
            .iter()
            .filter(|task| task.run_status == TASK_RUN_STATUS_FAILED)
            .count();
        let budget = self.max_failed_tasks_count.max(1) as usize;
        let status = if failed >= budget {
            TASK_RUN_STATUS_FAILED.to_string()
        } else {
            aggregate
        };
        let now = SystemTime::now();
        // A job's run has BEGUN once the scheduler has placed one of its tasks on a worker:
        // the job reports `RUNNING` from that moment, and `startedAt` is "the date and time
        // the resource started running"
        // (`smithy_query(query="doc", shape="GetJobResponse", member="startedAt")`), so a job
        // reporting a status its run has reached cannot be reporting no start. A task a
        // worker is holding or has reported on, and one that ran to an outcome, each say the
        // run began; tasks still waiting, suspended or incompatible say it has not.
        let begun = self
            .tasks()
            .any(|task| task.started_at.is_some() || task.in_flight())
            || matches!(
                status.as_str(),
                TASK_RUN_STATUS_SUCCEEDED | TASK_RUN_STATUS_FAILED
            );
        if begun && self.started_at.is_none() {
            self.started_at = Some(now);
        }
        let ended = matches!(
            status.as_str(),
            TASK_RUN_STATUS_SUCCEEDED | TASK_RUN_STATUS_FAILED | TASK_RUN_STATUS_CANCELED
        );
        if ended && self.ended_at.is_none() {
            self.ended_at = Some(now);
        }
        if !ended {
            self.ended_at = None;
        }
        self.task_run_status = status;
    }
}

/// The run status a set of tasks has settled to, or `None` when the set is empty.
///
/// What the job reports:
///
/// * every task succeeded, and the run succeeded;
/// * a worker is holding a task, or a task is still waiting for one, and the run is still
///   going however its finished tasks went;
/// * every task has finished and some did not succeed, so the run carries what stopped it;
/// * otherwise the run carries what its tasks are waiting as.
///
/// A job's own failure budget is NOT applied here — a step does not carry one — so
/// [`Job::settle_run_status_from_tasks`] applies it to the job on top of this.
fn aggregate_run_status(tasks: &[&Task]) -> Option<String> {
    if tasks.is_empty() {
        return None;
    }
    let count = |status: &str| {
        tasks
            .iter()
            .filter(|task| task.run_status == status)
            .count()
    };
    let total = tasks.len();
    let succeeded = count(TASK_RUN_STATUS_SUCCEEDED);
    let failed = count(TASK_RUN_STATUS_FAILED);
    let not_compatible = count(super::TASK_RUN_STATUS_NOT_COMPATIBLE);
    let terminal = tasks.iter().filter(|task| task.terminal()).count();
    let in_flight = tasks.iter().filter(|task| task.in_flight()).count();
    let ready = tasks.iter().filter(|task| task.schedulable()).count();
    let suspended = count(TASK_RUN_STATUS_SUSPENDED);

    let status = if succeeded == total {
        TASK_RUN_STATUS_SUCCEEDED
    } else if not_compatible == total {
        super::TASK_RUN_STATUS_NOT_COMPATIBLE
    } else if in_flight > 0 {
        TASK_RUN_STATUS_RUNNING
    } else if ready > 0 {
        TASK_RUN_STATUS_READY
    } else if terminal == total {
        if failed > 0 {
            TASK_RUN_STATUS_FAILED
        } else {
            TASK_RUN_STATUS_CANCELED
        }
    } else if suspended > 0 {
        TASK_RUN_STATUS_SUSPENDED
    } else {
        TASK_RUN_STATUS_PENDING
    };
    Some(status.to_string())
}
