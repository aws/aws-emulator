// SPDX-License-Identifier: CC0-1.0

//! What RUNS a maintenance window: the clock-driven scheduler that opens a window execution
//! at each instant the window's schedule names, dispatches the tasks registered with it, and
//! drives the execution, its task executions and their invocations to a terminal status.
//!
//! "A maintenance window […] defines a schedule for performing potentially disruptive
//! actions on your nodes", as `CreateMaintenanceWindow`'s own documentation puts it, and
//! the schedule is what makes those actions happen: at each occurrence the schedule names
//! inside the interval the window is active over, Systems Manager opens ONE run of the window
//! and runs every task registered with it. The three record levels those runs are read back
//! through — the run ([`super::maintenance_window_executions`]), one record per task the run
//! reached ([`super::maintenance_window_execution_tasks`]) and one per target such a task ran
//! against ([`super::maintenance_window_execution_task_invocations`]) — are written HERE and
//! nowhere else, so every read of that surface projects what a run of the window actually
//! recorded.
//!
//! WHEN a run happens is the window's own statement rather than this module's: the instants
//! come from the stored schedule, the stored activation interval, the stored
//! `ScheduleTimezone` and `ScheduleOffset` and the stored `Enabled`, read through the one
//! series a window reports its upcoming executions from
//! ([`super::maintenance_windows::MaintenanceWindowRecord::scheduled_executions`]) — so a
//! window's next execution, its reported schedule and the runs it opens can never disagree,
//! and a window that is disabled, past its activation interval or on a schedule naming no
//! instant this emulator can place opens no run at all. A window with no registered task has
//! nothing to run, so an occurrence of it opens no run either.
//!
//! ONE occurrence opens exactly ONE run, whoever reads the window and however often: each run
//! is recorded against the occurrence it was opened for
//! ([`super::maintenance_window_executions::MaintenanceWindowExecutionRecord::occurrence`]) and
//! the search for what a window still owes resumes past the last occurrence this store already
//! holds a run for. A run is the record of an occurrence that has BEGUN, so an occurrence the
//! clock has NOT reached opens none: a window that has already run holds no run of its NEXT
//! occurrence until the clock reaches it, because neither the create nor a registration starts an
//! occurrence of it — with ONE compression, the lead-in of the window's FIRST occurrence. The gap
//! between creating a window and the first instant its `Schedule` names is the provisioning span
//! of the work the window was created for, so that first occurrence opens its run as soon as the
//! window has work to run, at the instant it really started ([`first_run_owed_at`]), however far
//! ahead the schedule named it — a client that creates a window, registers a task and then waits
//! for its first run cannot wait out a daily or weekly body. That same first occurrence is the one
//! a window whose schedule names a single instant ALREADY BEHIND the clock is owed its run for
//! ([`super::maintenance_windows::MaintenanceWindowRecord::missed_first_occurrence`]): a one-time
//! `at(...)` names no later occurrence to wait for, so reading that series forward alone would
//! leave such a window never running at all. Either way that FIRST occurrence is brought forward
//! only once the window has work to run: a window nothing is registered with has nothing to bring
//! forward, and an empty run of the only occurrence a one-time schedule ever names would be the
//! window's one run — the work a client registers a moment later would then never run at all. An
//! occurrence the clock HAS reached opens its run whatever is registered, and the work registered
//! with the window by the instant that run hands its first priority group over is work that run
//! takes on
//! ([`ComAmazonawsSsmAmazonssmState::dispatch_what_a_run_has_not_handed_over`]). Every occurrence
//! AFTER the first is
//! waited out exactly as the schedule states it, and the occurrences still ahead of the clock are
//! read where a client reads what it is waiting for: the window's upcoming executions
//! ([`crate::ops::describe_maintenance_window_schedule`]). A window with nothing registered to
//! run, a disabled one, one whose activation is still ahead or whose activation interval has
//! closed, and one on a schedule naming no instant this emulator can place, open no run at all.
//!
//! HOW FAR a run has got is the CLOCK's and the WORK's, not a caller's: the progression is
//! computed from the instant the run opened at, the priority groups its tasks fall into and
//! how far the work each dispatch handed to another service has got ([`RunPhases`]), one span
//! per level — the run's highest-priority tasks are dispatched a span after it opens, each
//! invocation runs for a span OR for as long as the work it handed over takes, whichever is
//! longer, each priority group settles a span after its invocations have (which is when the
//! next group is dispatched) and the run itself settles a span after its last group. So a
//! dispatch whose work is still running is reported as running, and the group queued behind it
//! has not been dispatched at all. Nothing is slept on and nothing is advanced by a
//! call: a read materialises what the clock already owed at the instant it was asked
//! ([`super::ComAmazonawsSsmAmazonssmState::materialize_due`]), so two callers see the same
//! runs whether or not either of them called, and a run is where it would be even if nobody
//! ever read it. The clock carries a record FORWARD and never back
//! ([`carried_forward`]), so a record that has reached an outcome keeps it.
//!
//! Each status a level REACHES is also announced on the account's event bus — the run's own,
//! one of its task executions' and one invocation's, each under its own `detail-type`
//! ([`super::maintenance_window_events`]) — so a client watching a window's work sees the
//! same progression a read of it reports. The walk here is pure computation under this
//! store's lock, so what it does is record the status as OWED; the publication is made with
//! no guard held, by whichever request next reports that surface
//! ([`super::maintenance_window_dispatch::advance_maintenance_window_dispatches`]).
//!
//! What this module does NOT invent: the work a task would do on a node. A run records that
//! its registered tasks were dispatched and what became of each dispatch. For each task type
//! whose `TaskArn` names an action this emulator PERFORMS — a `RUN_COMMAND` task's command
//! document, an `AUTOMATION` task's runbook, a `STEP_FUNCTIONS` task's state machine, a
//! `LAMBDA` task's function — the dispatch really performs it in the serving service and
//! reports the `ExecutionId` that service minted ([`super::maintenance_window_dispatch`]).
//! The window's own `Cutoff` is read by the schedule series that places a run inside the
//! window's open period; it stops no task here, because a run's progression — a span per
//! level, plus however long the work a dispatch handed over runs for, which every serving
//! service of one bounds — falls inside the shortest window the model admits (`Duration`
//! 1..24 hours), so no task of it is ever still waiting when the cutoff is reached.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use super::maintenance_window_execution_task_invocations::MaintenanceWindowExecutionTaskInvocationRecord;
use super::maintenance_window_execution_tasks::MaintenanceWindowExecutionTaskRecord;
use super::maintenance_window_executions::{
    MaintenanceWindowExecutionRecord, EXECUTION_STATUS_PENDING,
};
use super::maintenance_window_dispatch::{TASK_TYPE_AUTOMATION, WORK_CEILING};
use super::maintenance_window_pseudo_parameters::InvocationIds;
use super::maintenance_window_events::{
    WindowEvent, EXECUTION_STATE_CHANGE, INVOCATION_STATE_CHANGE, TASK_EXECUTION_STATE_CHANGE,
};
use super::maintenance_window_tasks::{MaintenanceWindowTaskRecord, WINDOW_TARGET_IDS_KEY};
use super::ComAmazonawsSsmAmazonssmState;

use crate::ops::types::Target;

/// The span this emulator gives ONE level of a run of a maintenance window: how long a run
/// waits before its tasks are dispatched, how long an invocation runs for, and how long each
/// level above it takes to settle once what it holds has finished.
///
/// Three seconds, the span this emulator gives a transition nobody documents — the same one
/// a State Manager association's run is dispatched after
/// ([`super::associations::ASSOCIATION_DISPATCH_DELAY`]); a command's invocation is owed a
/// SHORTER one ([`super::commands::INVOCATION_COMPLETES_AFTER`]), because a client crosses
/// that span once per observation it makes inside a machine rather than once per resource.
/// The real service's figure is
/// whatever the tasks themselves take on the nodes they reach, which nothing documents and
/// nothing here runs; what matters for a caller is that the span is never zero, so a caller
/// polling right after a run opens still sees it `PENDING` and then `IN_PROGRESS` before it
/// settles.
pub const RUN_STEP: Duration = Duration::from_secs(3);

/// How long after a window first has work to run the run of a FIRST occurrence still ahead of
/// the clock is owed ([`first_run_owed_at`]).
///
/// CHOSEN, and the whole of what a brought-forward occurrence waits for: the lead-in to a
/// window's first occurrence is the gap this emulator compresses, and compressing it to NOTHING
/// would report a run of a window that has never run — a client reading
/// `DescribeMaintenanceWindowExecutions` right after creating a window and registering a task
/// would be handed a `WindowExecutionId` for a run that had not begun, and could not tell a
/// window whose occurrence has come round from one that has merely been created. So the gap is
/// given the span this emulator gives any transition it owes ([`RUN_STEP`]): a window has no run
/// at all until it has passed, and from there the run is a real one the clock carries on.
pub const FIRST_RUN_LEAD_IN: Duration = RUN_STEP;

/// How many runs of ONE window this store keeps.
///
/// This is the EMULATOR's own ceiling rather than a retention Systems Manager publishes: a
/// window on a short schedule opens a run per occurrence for as long as the process runs, so
/// without a ceiling the three stores would grow without bound. Past it the OLDEST run of
/// that window is dropped, with the task executions and invocations it holds, so what a
/// listing reports is the window's most recent history.
pub const MAX_RUNS_PER_WINDOW: usize = 10;

/// How many occurrences of one window are opened in a single materialisation.
///
/// A window whose schedule names an occurrence a minute has as many runs owed as minutes
/// have passed, so the catch-up is bounded per pass and resumes on the next one: each pass
/// does a bounded amount of work however long ago the window was created.
pub const MAX_RUNS_OPENED_PER_PASS: usize = 4;

/// How many invocations one task execution of a run holds.
///
/// A task names its targets as criteria, and the registered targets it may name are bounded
/// by the window's own ceiling; this bounds what ONE dispatch records whatever a task names.
pub const MAX_INVOCATIONS_PER_TASK: usize = 20;

/// The `MaintenanceWindowExecutionStatus` of a run, task execution or invocation that is
/// running, from the modelled enum
/// (`crate::ops::types::MAINTENANCE_WINDOW_EXECUTION_STATUS_VALUES`).
pub const EXECUTION_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// The status of one that finished without a failure, from the same enum.
pub const EXECUTION_STATUS_SUCCESS: &str = "SUCCESS";

/// The status of one that failed, from the same enum — what a run holds when a task
/// execution it dispatched failed.
pub const EXECUTION_STATUS_FAILED: &str = "FAILED";

/// The status of one that ran out of the time it was allowed, from the same enum.
pub const EXECUTION_STATUS_TIMED_OUT: &str = "TIMED_OUT";

/// How the state-change event of an `AUTOMATION` task's invocation words the completion of
/// the Automation execution it started ([`announced_invocation_status`]).
pub const AUTOMATION_INVOCATION_COMPLETE: &str = "COMPLETE";

/// The status of a run that a cancel has reached and that is still winding down: "stops a
/// maintenance window execution that is already in progress and cancels any tasks in the
/// window that haven't already starting running", as
/// `CancelMaintenanceWindowExecution`'s own documentation puts it — the run is
/// stopping what it dispatched, which is what a caller that has just cancelled it reads.
pub const EXECUTION_STATUS_CANCELLING: &str = "CANCELLING";

/// The status of one a cancel stopped, from the same enum: every dispatch of the run that
/// had not finished when the cancel arrived reaches it, and so does the run once it has
/// stopped them.
pub const EXECUTION_STATUS_CANCELLED: &str = "CANCELLED";

/// What EXPLAINS the status of a run a cancel stopped: "the details explaining the status"
/// (`MaintenanceWindowExecution$StatusDetails`) of such a run is that the orchestration the
/// window was running has been cancelled — fixed text with no variable part, so nothing of
/// the request or of the run is in it.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-maintenance-window-execution-cancelled-while-running` steps `task#8` and `task#9`):
/// both reads of a window execution cancelled while it was running report this sentence as
/// its detail, which is what tells a cancellation from a failure. It is a property of the
/// run's own status rather than of the work it held, which is why it is stated here rather
/// than read off the task executions below it ([`held_detail`]).
pub const EXECUTION_CANCELLED_DETAIL: &str = "The orchestration has been cancelled.";

/// What a TASK EXECUTION that FAILED states as the detail explaining it: the window task's own
/// verdict over the invocations it dispatched, fixed text with no variable parts.
///
/// "MaxErrors — the maximum number of errors allowed before this task stops being scheduled"
/// (`MaintenanceWindowTask$MaxErrors`): a task whose invocations failed past that budget is
/// failed by the WINDOW, over the error count it kept, rather than by whatever the service
/// performing one invocation answered — so what explains the TASK is the budget it exceeded,
/// while each invocation goes on explaining itself with the sentence that service answered
/// ([`held_detail`], which is also what the RUN above it is explained by).
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, unit
/// `ssm.maintenance-window-with-a-timed-out-automation-task-ends-failed`):
/// `DescribeMaintenanceWindowExecutionTasks` reports a window's timed-out AUTOMATION task
/// `FAILED` beside this sentence, not the runbook step's own message.
pub const MAX_ERROR_COUNT_EXCEEDED_DETAIL: &str = "The maximum error count was exceeded.";

/// What a RUN that FAILED states as the detail explaining it: the orchestration's own verdict
/// over the tasks it dispatched, fixed text with no variable parts.
///
/// A window execution is an ORCHESTRATION of the tasks registered on the window, so what fails
/// it is one or more of those tasks failing — not whatever the service performing one invocation
/// answered, which explains that invocation
/// ([`held_detail`]) — the way a cancel is the run's own fact
/// ([`EXECUTION_CANCELLED_DETAIL`]).
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, unit
/// `ssm.maintenance-window-with-a-timed-out-automation-task-ends-failed`):
/// `GetMaintenanceWindowExecution` reports the run of a window whose task failed `FAILED`
/// beside this sentence.
pub const ORCHESTRATION_TASKS_FAILED_DETAIL: &str =
    "One or more tasks in the orchestration failed.";

/// The WORK one dispatch of a maintenance-window task handed to the service its `TaskArn`
/// names, as far as how long that dispatch takes is concerned.
///
/// A dispatch either hands over work that service performs while answering — a function it
/// RUNS, which answers once the run of it is over — or SUBMITS work that service goes on doing
/// after it has answered, or hands over nothing at all
/// ([`super::maintenance_window_dispatch`]). Work of EITHER kind says how long the dispatch
/// takes: an invocation whose work is still being performed is still running, however long ago
/// the clock alone would have ended it, and one whose work is over ended no earlier than the
/// instant it was over. A call that RAN the work reports that by answering; for a SUBMITTED one
/// whose work this service runs to completion itself it is read off the record of that work
/// ([`ComAmazonawsSsmAmazonssmState::observe_performed_maintenance_window_work`]). A dispatch
/// that handed over nothing, and one whose work is kept by a component this service holds no
/// record of, are left to the clock.
///
/// A dispatch that has not made its call YET has handed nothing over, so its work has not even
/// started and the dispatch cannot have finished: that is read off the call it still owes
/// rather than stored here
/// ([`super::maintenance_window_execution_task_invocations::MaintenanceWindowExecutionTaskInvocationRecord::work_in_hand`]),
/// which is what every read of a run waits on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DispatchWork {
    /// Nothing this service is waiting on: the clock alone places the dispatch's end. Every
    /// dispatch starts here, and one that handed over no work this service can see stays here.
    #[default]
    None,
    /// Work the serving service is still performing, which it has neither answered for nor
    /// recorded an end for yet, from the instant it was handed over.
    Running(SystemTime),
    /// Work that was over at this instant, and WHAT IT CAME TO as a
    /// `MaintenanceWindowExecutionStatus` — `None` for work whose record reports no failure of
    /// its own, where the dispatch's own progression stands.
    ///
    /// A dispatch is as good as the work it handed over, so the outcome the serving record
    /// reports is what the dispatch reports and what the levels above it roll up
    /// ([`rolled_up_status`]): a window execution is a wrapper over the work its tasks
    /// started, and a wrapper cannot be better than what it wrapped.
    Ended(SystemTime, Option<&'static str>),
}

impl DispatchWork {
    /// What the work itself CAME TO, as a `MaintenanceWindowExecutionStatus` — or `None` for
    /// work still being performed, work nothing handed over and work whose record reports no
    /// failure of its own.
    #[must_use]
    pub fn outcome(self) -> Option<&'static str> {
        match self {
            Self::Ended(_, outcome) => outcome,
            Self::None | Self::Running(_) => None,
        }
    }
}

/// The instants one run of a maintenance window passes through, read off the instant it opened
/// at, the PRIORITY GROUPS its tasks fall into and the WORK each group's dispatches handed to
/// another service.
///
/// "The priority of the task in the maintenance window, with 1 being the highest priority.
/// Tasks in a maintenance window are scheduled in priority order, with tasks that have the
/// same priority scheduled in parallel" (`MaintenanceWindowTask$Priority`): the tasks sharing
/// a priority are ONE group, dispatched together, and the next group is dispatched only once
/// the group before it has finished — so a lower-priority task of a run is still waiting
/// while a higher-priority one runs.
///
/// One [`RUN_STEP`] per level: the run is opened at the occurrence its window's schedule
/// named, its first priority group is dispatched a step later, each invocation of a group runs
/// for a step — or for as long as the work it handed over takes, where that is longer
/// ([`DispatchWork`]) — the group's task executions settle a step after their invocations
/// have, which is when the next group is dispatched, and the run itself settles a step after
/// its last group has. A composite reaches its terminal status only once what it holds has
/// reached one, which is what makes the levels successive rather than simultaneous — and what
/// makes an instant UNKNOWN (`None`) while the work a level is waiting on is still running:
/// nothing has ended yet, and nothing after it has been reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPhases {
    /// The occurrence the window's schedule named, which is when the run opened and the
    /// `StartTime` it reports.
    pub opened_at: SystemTime,
    /// One entry per priority group, in the order they are dispatched in.
    groups: Vec<GroupPhase>,
}

/// The instants ONE priority group of a run passes through, each `None` while what it waits on
/// has not finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GroupPhase {
    /// When the run dispatched this group: a step after the group before it settled, and a
    /// step after the run opened for the first one.
    dispatched_at: Option<SystemTime>,
    /// When the last of its invocations finished.
    invocations_end_at: Option<SystemTime>,
    /// When its task executions settled, once their invocations had.
    tasks_end_at: Option<SystemTime>,
}

impl RunPhases {
    /// The phases of a run that opened at `opened_at` and dispatches `groups` priority groups
    /// of tasks, none of them waiting on work another service is still performing.
    #[must_use]
    pub fn of(opened_at: SystemTime, groups: usize) -> Self {
        let groups = vec![Vec::new(); groups.max(1)];
        Self::following(opened_at, &groups)
    }

    /// The phases of a run that opened at `opened_at` whose priority groups handed over `work`
    /// — one entry per group, in dispatch order, holding the work of each of that group's
    /// dispatches.
    ///
    /// The FIRST group is dispatched a step after the run opened, and each group after it the
    /// instant the group before it settled — so a group whose predecessor is still running work
    /// has no dispatch instant at all, and neither has anything after it.
    #[must_use]
    pub fn following(opened_at: SystemTime, work: &[Vec<DispatchWork>]) -> Self {
        // A run always dispatches at least one group, so a run asked about before its tasks
        // are known is one group's.
        let lone = [Vec::new()];
        let work = if work.is_empty() { &lone[..] } else { work };
        let mut groups: Vec<GroupPhase> = Vec::new();
        // Nothing stands before the first group: it is dispatched a step after the run opened.
        let mut settled_at: Option<SystemTime> = None;
        for (index, held) in work.iter().enumerate() {
            let dispatched_at = match index {
                0 => step_after(opened_at),
                _ => settled_at,
            };
            let invocations_end_at = group_end(dispatched_at, held);
            let tasks_end_at = invocations_end_at.and_then(step_after);
            groups.push(GroupPhase {
                dispatched_at,
                invocations_end_at,
                tasks_end_at,
            });
            settled_at = tasks_end_at;
        }
        Self { opened_at, groups }
    }

    /// The phases of the priority group at `group`, or the last group's for an index past
    /// what the run holds — a run always has one group, so there is always one to answer
    /// with.
    #[must_use]
    fn group(&self, group: usize) -> GroupPhase {
        let last = self.groups.len().saturating_sub(1);
        self.groups[group.min(last)]
    }

    /// When the priority group at `group` was dispatched, or `None` while the group before it
    /// is still running.
    #[must_use]
    pub fn dispatched_at(&self, group: usize) -> Option<SystemTime> {
        self.group(group).dispatched_at
    }

    /// When ONE invocation of that group finished, given the work it handed over: a step after
    /// the group was dispatched, or when that work ended where that is later.
    #[must_use]
    pub fn invocation_end_at(&self, group: usize, work: DispatchWork) -> Option<SystemTime> {
        dispatch_end(self.dispatched_at(group).and_then(step_after), work)
    }

    /// When the last invocation of that group's task executions finished.
    #[must_use]
    pub fn invocations_end_at(&self, group: usize) -> Option<SystemTime> {
        self.group(group).invocations_end_at
    }

    /// When that group's task executions settled, once their invocations had — which is when
    /// the group after it is dispatched.
    #[must_use]
    pub fn tasks_end_at(&self, group: usize) -> Option<SystemTime> {
        self.group(group).tasks_end_at
    }

    /// When the run itself settled, once its last priority group had.
    #[must_use]
    pub fn execution_end_at(&self) -> Option<SystemTime> {
        self.group(self.groups.len().saturating_sub(1))
            .tasks_end_at
            .and_then(step_after)
    }
}

/// One [`RUN_STEP`] after `at`.
///
/// An instant so late that the step falls outside the span a clock reading can hold stops
/// where it is rather than ending the process: such a run never leaves the phase it is in,
/// which is what a `SystemTime` that cannot be advanced means.
#[must_use]
fn step_after(at: SystemTime) -> Option<SystemTime> {
    Some(at.checked_add(RUN_STEP).unwrap_or(at))
}

/// When ONE dispatch finished: `clock_end` is where the clock alone places its end, and `work`
/// what it handed to another service ([`DispatchWork`]).
#[must_use]
fn dispatch_end(clock_end: Option<SystemTime>, work: DispatchWork) -> Option<SystemTime> {
    let clock_end = clock_end?;
    match work {
        DispatchWork::Running(_) => None,
        DispatchWork::Ended(at, _) => Some(clock_end.max(at)),
        DispatchWork::None => Some(clock_end),
    }
}

/// When the LAST of a group's dispatches finished, given the instant the group was dispatched
/// and the work each of its dispatches handed over.
#[must_use]
fn group_end(dispatched_at: Option<SystemTime>, held: &[DispatchWork]) -> Option<SystemTime> {
    let clock_end = dispatched_at.and_then(step_after)?;
    let mut last = clock_end;
    for work in held {
        last = last.max(dispatch_end(Some(clock_end), *work)?);
    }
    Some(last)
}

/// Where one dispatched thing — an invocation, or the task execution that holds it — stands
/// at `now`, as `(status, when it ended)`.
///
/// `dispatched_at` is when the run dispatched it and `ends_at` when it finishes, each `None`
/// for an instant the run has not reached: a dispatch whose priority group is still queued
/// behind a running one has not been dispatched, and one whose work is still being performed
/// has not finished. `cancelled_at` is the instant a cancel of the run reached it. A cancel
/// STOPS every dispatch of the run that had not finished by the instant it arrived — the ones
/// it caught before they started, which never run, and the ones it caught running, which stop
/// where they stood — so each of them ends `CANCELLED` at that instant. One that had already
/// finished keeps the outcome it finished with, so a cancel arriving after it changes nothing
/// about it.
///
/// The terminal status this answers is the status of a dispatch that finished without a
/// failure; a level that holds others reads its own terminal status off what it holds
/// ([`rolled_up_status`]) rather than from here — and an invocation HOLDS the work it handed
/// to the serving service ([`DispatchWork::Ended`]), so what that work came to is rolled up
/// into it the same way.
#[must_use]
fn dispatch_progress(
    now: SystemTime,
    dispatched_at: Option<SystemTime>,
    ends_at: Option<SystemTime>,
    cancelled_at: Option<SystemTime>,
) -> (&'static str, Option<SystemTime>) {
    if let Some(cancelled_at) = cancelled_at {
        if ends_at.is_none_or(|ends_at| cancelled_at < ends_at) {
            return (EXECUTION_STATUS_CANCELLED, Some(cancelled_at));
        }
    }
    if dispatched_at.is_none_or(|dispatched_at| now < dispatched_at) {
        return (EXECUTION_STATUS_PENDING, None);
    }
    let Some(ends_at) = ends_at.filter(|ends_at| *ends_at <= now) else {
        return (EXECUTION_STATUS_IN_PROGRESS, None);
    };
    (EXECUTION_STATUS_SUCCESS, Some(ends_at))
}

/// When the run of `window`'s FIRST occurrence — one the clock has not reached at `now` — is owed
/// all the same, because the lead-in to it is the gap this emulator compresses; `None` for a
/// window that is owed no run of it YET, or none at all.
///
/// The gap between creating a window and the first instant its `Schedule` names is the
/// provisioning span of the work the window was created for: a client that creates a window,
/// registers a task with it and then waits for `DescribeMaintenanceWindowExecutions` to report a
/// run — the documented way to learn whether the window's work succeeded — is waiting for that
/// FIRST run, and it cannot wait out the hours or days a daily or weekly body names. So this
/// emulator brings that one occurrence forward, the same way every other transition it owes is
/// given a span of its own rather than the span the real thing takes. Only the FIRST occurrence is
/// compressed: every one after it is waited out exactly as the `Schedule` states it, which is why
/// a window that has already run waits for its next occurrence (the caller only asks about a
/// window no run has been opened of).
///
/// The compressed lead-in is still a SPAN ([`FIRST_RUN_LEAD_IN`]) and never nothing: "describes
/// the information about an execution of a maintenance window"
/// (`DescribeMaintenanceWindowExecutions`) reports runs that have BEGUN, so a window whose
/// brought-forward occurrence has not come round yet has no run to report — a client reading
/// right after the create is told what is true, that the window has not run — and one waiting for
/// its first run sees it open a span later and settle from there.
///
/// `work_from` is the instant the window first had work to run, which is what that span is
/// counted from: a window with nothing registered runs nothing, so the run of a brought-forward
/// occurrence starts where the work did and not where a caller happened to read. A window that is
/// not active yet runs nothing either — "`StartDate` allows you to delay activation of the
/// maintenance window until the specified future date"
/// (`CreateMaintenanceWindowRequest$StartDate`) is a wait the client asked for — so a run owed
/// before that activation is owed AT it, and one owed while the window is still inactive is not
/// owed at all.
#[must_use]
fn first_run_owed_at(
    window: &super::maintenance_windows::MaintenanceWindowRecord,
    work_from: SystemTime,
    now: SystemTime,
) -> Option<SystemTime> {
    let mut opens_at = work_from;
    if let Some(active_from) = window.activation_instant() {
        if active_from > now {
            return None;
        }
        opens_at = opens_at.max(active_from);
    }
    let opens_at = opens_at.checked_add(FIRST_RUN_LEAD_IN)?;
    (opens_at <= now).then_some(opens_at)
}

/// Where the RUN itself stands at `now`, as `(status, when it ended)`.
///
/// `ends_at` is when the run settles, `None` while the work one of its dispatches handed over
/// is still being performed. A cancel that reaches a run before it has finished takes it
/// through `CANCELLING` — it is still stopping what it dispatched — to `CANCELLED` one step
/// later, once everything it dispatched has stopped. A cancel that arrives once the run is
/// over changes nothing about it.
#[must_use]
fn run_progress(
    now: SystemTime,
    dispatched_at: Option<SystemTime>,
    ends_at: Option<SystemTime>,
    cancelled_at: Option<SystemTime>,
) -> (&'static str, Option<SystemTime>) {
    if let Some(cancelled_at) = cancelled_at {
        if ends_at.is_none_or(|ends_at| cancelled_at < ends_at) {
            // The run is stopping for at least one step, so a caller that cancels and then
            // reads sees it `CANCELLING` rather than a run that was never in progress.
            let stopped_at = cancelled_at.checked_add(RUN_STEP).unwrap_or(cancelled_at);
            if now < stopped_at {
                return (EXECUTION_STATUS_CANCELLING, None);
            }
            return (EXECUTION_STATUS_CANCELLED, Some(stopped_at));
        }
    }
    if dispatched_at.is_none_or(|dispatched_at| now < dispatched_at) {
        return (EXECUTION_STATUS_PENDING, None);
    }
    let Some(ends_at) = ends_at.filter(|ends_at| *ends_at <= now) else {
        return (EXECUTION_STATUS_IN_PROGRESS, None);
    };
    (EXECUTION_STATUS_SUCCESS, Some(ends_at))
}

/// The terminal status a level holding `held` reaches: the worst outcome among them.
///
/// A run is as good as the task executions it dispatched and a task execution as good as its
/// invocations, so a failure, a timeout or a cancellation of one of them is what the level
/// above it reports; a level holding nothing that failed reports the success its own
/// progression reached. Ordered by how much a caller has to act on: a failure first, then a
/// timeout, then a cancellation.
#[must_use]
pub fn rolled_up_status<'a>(
    held: impl IntoIterator<Item = &'a str>,
    settled: &'static str,
) -> &'static str {
    let mut failed = false;
    let mut timed_out = false;
    let mut cancelled = false;
    for status in held {
        match status {
            EXECUTION_STATUS_FAILED => failed = true,
            EXECUTION_STATUS_TIMED_OUT => timed_out = true,
            EXECUTION_STATUS_CANCELLED | EXECUTION_STATUS_CANCELLING => cancelled = true,
            _ => {}
        }
    }
    if failed {
        return EXECUTION_STATUS_FAILED;
    }
    if timed_out {
        return EXECUTION_STATUS_TIMED_OUT;
    }
    if cancelled {
        return EXECUTION_STATUS_CANCELLED;
    }
    settled
}

/// How far along a status stands, so the CLOCK only ever carries a record forward.
///
/// `PENDING` is where a dispatch starts, `IN_PROGRESS` where it runs and `CANCELLING` where it
/// is stopping. Past them a record has reached an OUTCOME, and the outcomes are ordered by how
/// much a caller has to act on — the order a level holding others reads its own status off
/// ([`rolled_up_status`]) — so a level that had settled without a failure reports the failure
/// of a dispatch it holds once that dispatch reports one (a dispatch the serving service
/// refused, recorded by [`super::maintenance_window_dispatch`]), and nothing ever trades a
/// failure for a success.
#[must_use]
fn progress_rank(status: &str) -> u8 {
    match status {
        EXECUTION_STATUS_PENDING => 0,
        EXECUTION_STATUS_IN_PROGRESS => 1,
        EXECUTION_STATUS_CANCELLING => 2,
        EXECUTION_STATUS_CANCELLED => 4,
        EXECUTION_STATUS_TIMED_OUT => 5,
        EXECUTION_STATUS_FAILED => 6,
        // `SUCCESS`, and every other value of the modelled enum: an outcome reached without a
        // failure.
        _ => 3,
    }
}

/// Carry one record forward to `status`, ending it at `ended_at`, and answer the status it
/// now stands at.
///
/// A record the clock would place EARLIER than where it already stands is left exactly where
/// it stands: materialising what the clock owes moves a run along and never back, so two
/// reads in a row leave the same record and a record that has reached an outcome keeps it —
/// which is also what makes a status a level REACHED publishable once, since a level left
/// where it stood reached nothing ([`super::maintenance_window_events`]).
fn carried_forward(
    held_status: &mut String,
    held_end: &mut Option<SystemTime>,
    status: &'static str,
    ended_at: Option<SystemTime>,
) -> String {
    if status == held_status.as_str() || progress_rank(status) > progress_rank(held_status) {
        *held_status = status.to_string();
        *held_end = ended_at;
    }
    held_status.clone()
}

/// How many PRIORITY GROUPS the priorities `held` fall into: the distinct priorities among
/// them, and at least one.
///
/// "Tasks in a maintenance window are scheduled in priority order, with tasks that have the
/// same priority scheduled in parallel" (`MaintenanceWindowTask$Priority`), so the tasks
/// sharing a priority are one group and the groups run one after another.
#[must_use]
fn priority_groups(held: impl IntoIterator<Item = i32>) -> usize {
    let distinct: ::std::collections::BTreeSet<i32> = held.into_iter().collect();
    distinct.len().max(1)
}

/// Which group `priority` falls into among the priorities `held`: its place in the ascending
/// order of the distinct ones, counted from zero — "with 1 being the highest priority", so a
/// lower number is dispatched first.
#[must_use]
fn priority_group_of(priority: i32, held: impl IntoIterator<Item = i32>) -> usize {
    let distinct: ::std::collections::BTreeSet<i32> = held.into_iter().collect();
    distinct
        .iter()
        .position(|held| *held == priority)
        .unwrap_or_default()
}

/// Whether the target criterion `criterion` names REGISTERED targets of the window by id
/// ([`WINDOW_TARGET_IDS_KEY`]) rather than describing nodes.
#[must_use]
fn names_registered_targets(criterion: &Target) -> bool {
    criterion
        .key
        .as_deref()
        .is_some_and(|key| key.eq_ignore_ascii_case(WINDOW_TARGET_IDS_KEY))
}

/// The targets ONE dispatch of `task` records an invocation for.
///
/// Each registered target of the window the task names by id
/// ([`WINDOW_TARGET_IDS_KEY`]) is one invocation of its own, because "the maintenance window
/// target ID" is what such an invocation is reported against
/// (`MaintenanceWindowExecutionTaskInvocationIdentity$WindowTargetId`). Everything else a
/// task may name — node criteria, or no target at all, which is what
/// `AllowUnassociatedTargets` admits — is ONE dispatch against no registered target, so it
/// records one invocation carrying no `WindowTargetId`.
///
/// Bounded by [`MAX_INVOCATIONS_PER_TASK`] however many targets a task names.
#[must_use]
fn invocation_targets(task: &MaintenanceWindowTaskRecord) -> Vec<Option<String>> {
    let mut targets: Vec<Option<String>> = Vec::new();
    let mut names_nodes = false;
    for criterion in &task.targets {
        if !names_registered_targets(criterion) {
            names_nodes = true;
            continue;
        }
        for value in criterion.values.as_deref().unwrap_or_default() {
            if targets.len() < MAX_INVOCATIONS_PER_TASK {
                targets.push(Some(value.clone()));
            }
        }
    }
    if (names_nodes || targets.is_empty()) && targets.len() < MAX_INVOCATIONS_PER_TASK {
        targets.push(None);
    }
    targets
}

/// What a level that reached `status` STATES as the detail explaining it: the detail of what it
/// holds, where that explains a failure.
///
/// "The details explaining the status. Not available for all status values"
/// (`MaintenanceWindowExecution$StatusDetails`): a level that finished without a failure has
/// nothing to explain, and one that failed because what it held failed explains itself with
/// that — the sentence the service asked to perform the work answered, never one invented here.
/// The FIRST such detail, because a level reports one sentence.
#[must_use]
fn held_detail(status: &str, held: Option<&[String]>) -> Option<String> {
    if status == EXECUTION_STATUS_PENDING
        || status == EXECUTION_STATUS_IN_PROGRESS
        || status == EXECUTION_STATUS_SUCCESS
    {
        return None;
    }
    held?.iter().find(|detail| !detail.is_empty()).cloned()
}

/// What a RUN that reached `status` states as the detail explaining it, where that status is
/// the run's own fact rather than the work it held.
///
/// A cancel is such a fact: the orchestration was stopped by a caller, which nothing the run
/// dispatched can explain, so the run states the cancellation itself
/// ([`EXECUTION_CANCELLED_DETAIL`]) — while it is still stopping what it dispatched as much as
/// once it has stopped, the two being one cancellation reported at two points of it. Every
/// other status is explained by what the run HELD, or by nothing ([`held_detail`]).
#[must_use]
fn cancellation_detail(status: &str) -> Option<String> {
    (status == EXECUTION_STATUS_CANCELLING || status == EXECUTION_STATUS_CANCELLED)
        .then(|| EXECUTION_CANCELLED_DETAIL.to_string())
}

/// What a TASK EXECUTION that reached `status` states as the detail explaining it, where that
/// status is the task's OWN verdict rather than the work it dispatched.
///
/// A failure is such a verdict: the window task kept the error count its `MaxErrors` bounds and
/// that budget was exceeded, which is what failed the task — so the task states that
/// ([`MAX_ERROR_COUNT_EXCEEDED_DETAIL`]) rather than repeating the sentence one invocation's
/// service answered, which belongs to the invocation and explains the run above it. Every other
/// status is explained by what the task HELD, or by nothing ([`held_detail`]).
#[must_use]
fn task_verdict_detail(status: &str) -> Option<String> {
    (status == EXECUTION_STATUS_FAILED).then(|| MAX_ERROR_COUNT_EXCEEDED_DETAIL.to_string())
}

/// What a RUN that reached `status` states as the detail explaining it, where that status is
/// the run's own verdict over the TASKS it dispatched.
///
/// A failure is such a verdict: an orchestration fails because work it dispatched failed, which
/// is what the run states ([`ORCHESTRATION_TASKS_FAILED_DETAIL`]) rather than repeating one
/// invocation's own sentence — that belongs to the invocation. Every other status is explained
/// by what the run HELD, or by nothing ([`held_detail`]).
#[must_use]
fn run_verdict_detail(status: &str) -> Option<String> {
    (status == EXECUTION_STATUS_FAILED).then(|| ORCHESTRATION_TASKS_FAILED_DETAIL.to_string())
}

/// How the invocation of a task of `task_type` that reached `status` is ANNOUNCED.
///
/// The record itself carries a `MaintenanceWindowExecutionStatus`
/// (`crate::ops::types::MAINTENANCE_WINDOW_EXECUTION_STATUS_VALUES`), which is the status every
/// read of the invocation reports; the EVENT states the completion as the service that
/// performed the work words it, and the two differ for one task type: an Automation execution
/// that ran to the end is a COMPLETED one ([`AUTOMATION_INVOCATION_COMPLETE`]), where a command
/// invocation that ran to the end is a successful one. RECORDED BEHAVIOUR of the invocation
/// events a window's `AUTOMATION` and `RUN_COMMAND` tasks publish (corpus
/// `simparity-behavioral-aws-v1`, units
/// `events__ssm.maintenance-window-automation-task-invocation-events-report-complete` and
/// `events__ssm.maintenance-window-run-command-invocation-events-report-success`). Every other
/// status \u2014 one still running, one that failed, one a cancel stopped \u2014 is announced as the
/// record holds it, for every task type.
#[must_use]
fn announced_invocation_status(task_type: &str, status: &str) -> String {
    if task_type == TASK_TYPE_AUTOMATION && status == EXECUTION_STATUS_SUCCESS {
        return AUTOMATION_INVOCATION_COMPLETE.to_string();
    }
    status.to_string()
}

impl ComAmazonawsSsmAmazonssmState {
    /// Materialise everything the clock owes every maintenance window at `now`: the runs its
    /// schedule has already opened, and how far each of those runs has got.
    ///
    /// Both halves were owed at `now` whether or not anybody called, which is why a read
    /// materialises them before it resolves anything ([`Self::materialize_due`]): a window
    /// whose occurrence has passed has run, and a run that opened long enough ago has
    /// finished, however long it is before a caller asks.
    pub fn advance_maintenance_windows(&mut self, now: SystemTime) {
        self.open_due_maintenance_window_runs(now);
        // The work a run that has handed NOTHING over still takes on, which was owed at the same
        // instant whether or not anybody called
        // ([`Self::dispatch_what_a_run_has_not_handed_over`]).
        self.dispatch_what_a_run_has_not_handed_over();
        // What the WORK each dispatch handed to the serving service has come to, read off that
        // service's own record of it ([`super::maintenance_window_dispatch`]): a dispatch lasts
        // as long as that work does, so this is read BEFORE the runs are settled.
        self.observe_performed_maintenance_window_work(now);
        self.lapse_abandoned_maintenance_window_work(now);
        self.settle_maintenance_window_runs(now);
    }

    /// End the work of every dispatch this store still holds as IN FLIGHT past the span one
    /// such call may take at all ([`WORK_CEILING`]).
    ///
    /// A call that RUNS the work is performed by a task of its own, which records what the call
    /// came to as soon as it answers and cannot answer later than that bound
    /// ([`super::maintenance_window_dispatch`]). So a dispatch still in flight past it is one
    /// whose task is gone — the process was stopped while the store survived it — and the work
    /// nothing is waiting for ended when that bound ran out: a run is never left reported as
    /// running for work nothing will answer for.
    ///
    /// It is the ONE bound on how long any dispatch is reported as running, so it bounds a
    /// dispatch whose SUBMITTED work the serving service is still performing too
    /// ([`Self::observe_performed_maintenance_window_work`]) — and it is shorter than the
    /// shortest period a window may be open for ("the duration of the maintenance window in
    /// hours", `CreateMaintenanceWindowRequest$Duration`, range 1..24), so a run never outlives
    /// the window it belongs to however long the work it started goes on.
    ///
    /// A call a dispatch still OWES is waited on the same way
    /// ([`super::maintenance_window_execution_task_invocations::MaintenanceWindowExecutionTaskInvocationRecord::work_in_hand`]),
    /// so a call nothing has made inside that span is given up here too: the dispatch stops
    /// owing it and the work nothing performed ended when the bound ran out.
    fn lapse_abandoned_maintenance_window_work(&mut self, now: SystemTime) {
        for record in self
            .maintenance_window_execution_task_invocations
            .values_mut()
        {
            let DispatchWork::Running(since) = record.work_in_hand() else {
                continue;
            };
            let lapsed = since.checked_add(WORK_CEILING).unwrap_or(since);
            if lapsed <= now {
                record.owed_start = None;
                // Nothing answered for this work, so nothing reported an outcome for it
                // either: the dispatch ended where the bound ran out.
                record.work = DispatchWork::Ended(lapsed, None);
            }
        }
    }

    /// Open the run every window owes at `now`: one per occurrence its schedule named that
    /// the clock has REACHED and that no run of that window has been opened for yet.
    ///
    /// The occurrences come from the window's own series, so the activation interval, the
    /// zone, the offset and `Enabled` are read exactly as a report of the window's upcoming
    /// executions reads them, and the search resumes at the LAST occurrence this store
    /// already holds a run for — so one occurrence opens one run however often this is
    /// materialised.
    ///
    /// An occurrence the clock has NOT reached opens nothing: a run is the record of an
    /// occurrence that has BEGUN, so a window that has already run has no run of its next
    /// occurrence — however often it is read and whatever is registered with it — and the instants
    /// it is going to open at are reported as its upcoming executions instead
    /// ([`super::maintenance_windows::MaintenanceWindowRecord::scheduled_executions`]). The ONE
    /// exception is the window's FIRST occurrence, whose lead-in this emulator compresses
    /// ([`first_run_owed_at`]): the run of it is opened as soon as the window has work to
    /// run, at the instant it really starts. The occurrence each run was opened FOR is what it is
    /// recorded against
    /// ([`super::maintenance_window_executions::MaintenanceWindowExecutionRecord::occurrence`]),
    /// so the same occurrence is never opened twice.
    ///
    /// What is registered with the window decides what the run DISPATCHES and not whether it
    /// opens: a window registered with no task opens its run at its own occurrence like any
    /// other, dispatches nothing and settles with no task execution of its own.
    fn open_due_maintenance_window_runs(&mut self, now: SystemTime) {
        let windows: Vec<(String, String)> = self.maintenance_windows.keys().cloned().collect();
        for (region, window_id) in windows {
            let (occurrences, tasks) = {
                let Some(window) = self.maintenance_window(&region, &window_id) else {
                    continue;
                };
                let created_date = window.created_date;
                // The tasks this run DISPATCHES, which may be none: a run records that the
                // window OPENED at an occurrence of its own schedule, and a window registered
                // with no task opens at its occurrences exactly as one registered with tasks
                // does — it simply dispatches nothing, so its run holds no task execution and
                // settles on its own progression alone
                // ([`Self::settle_maintenance_window_runs`]).
                let tasks = self.maintenance_window_tasks_in_dispatch_order(&region, &window_id);
                // The search resumes past the last occurrence this window already holds a run
                // for, so one occurrence opens one run however often this is materialised; the
                // window's own ACTIVATION is read by the series itself
                // ([`super::maintenance_windows::MaintenanceWindowRecord::scheduled_executions`]),
                // which names no instant before it. A window no run has been opened of searches
                // from its own creation — to the MINUTE where its schedule states its
                // occurrences to the minute, so a window created inside an occurrence of its own
                // schedule runs at that occurrence rather than sitting out the rest of the
                // minute
                // ([`super::maintenance_windows::MaintenanceWindowRecord::first_run_searches_after`]).
                let last_opened =
                    self.last_opened_maintenance_window_occurrence(&region, &window_id);
                let searches_after =
                    last_opened.unwrap_or_else(|| window.first_run_searches_after());
                let scheduled =
                    window.scheduled_executions(searches_after, None, MAX_RUNS_OPENED_PER_PASS);
                // Each occurrence a run is owed for, with the instant that run OPENS at: an
                // occurrence the clock has reached has begun, so its run opens AT it — and never
                // before the window it is a run of existed.
                let mut occurrences: Vec<(SystemTime, SystemTime)> = scheduled
                    .iter()
                    .copied()
                    // An occurrence still ahead of the clock has not begun, so nothing of it
                    // has run and no record of a run of it exists.
                    .filter(|at| *at <= now)
                    .map(|at| (at, at.max(created_date)))
                    .collect();
                // The window's FIRST occurrence, when the clock has not reached it, opens its run
                // a span after the instant the window really had work to run
                // ([`first_run_owed_at`]) — the lead-in to it is the gap this emulator compresses,
                // to that span rather than to nothing — recorded against the occurrence it was
                // brought forward from, so that occurrence opens no second run and the window's
                // upcoming executions start past it. Until that span has passed the window has no
                // run at all, so a client reading one it has just created is told what is true. A
                // first occurrence already BEHIND the clock opens its run the same way: the window
                // had nothing to run at it, so the run it owes for it starts where that work did.
                if occurrences.is_empty() && last_opened.is_none() {
                    let work_from = tasks
                        .iter()
                        .map(|task| task.registered_at)
                        .min()
                        .unwrap_or(created_date);
                    // WHICH occurrence that run is owed for: the first one the window's series
                    // names, or — for a series naming none ahead of this search — the one the
                    // window MISSED
                    // ([`super::maintenance_windows::MaintenanceWindowRecord::missed_first_occurrence`]).
                    // A one-time schedule names a single occurrence, so a window whose work arrives
                    // once that instant has passed has no later occurrence to wait for, and reading
                    // its series forward alone would skip the only occurrence it ever named.
                    //
                    // A run exists to run the window's TASKS, so the FIRST occurrence — the one
                    // this emulator brings forward rather than waiting out — owes a run only once
                    // something is registered to run at it, wherever that occurrence stands: a
                    // window nothing is registered with has no work to bring forward, and an
                    // occurrence it opened an EMPTY run of would be one the window never runs its
                    // work at, since one occurrence opens one run and a one-time `at(...)` names no
                    // later occurrence to wait for. What is registered still decides what a run of
                    // an occurrence the CLOCK has reached dispatches rather than whether it opens
                    // (the branch above), which is why a window created inside an occurrence of its
                    // own schedule opens its run there whatever is registered with it — and the
                    // work a client registers before that run hands its first priority group over
                    // is taken on by that run ([`Self::dispatch_what_a_run_has_not_handed_over`]).
                    let first_occurrence = if tasks.is_empty() {
                        None
                    } else {
                        match scheduled.first().copied() {
                            Some(occurrence) => Some(occurrence),
                            None => window.missed_first_occurrence(searches_after),
                        }
                    };
                    if let Some((occurrence, opened_at)) =
                        first_occurrence.zip(first_run_owed_at(window, work_from, now))
                    {
                        occurrences.push((occurrence, opened_at));
                    }
                }
                if occurrences.is_empty() {
                    continue;
                }
                (occurrences, tasks)
            };
            for (occurrence, opened_at) in occurrences {
                // A run opens AT the occurrence that owed it, so what the clock owes it from
                // there is counted from there and two callers read the same run whenever
                // either of them first asked.
                self.open_maintenance_window_run(
                    &region,
                    &window_id,
                    &tasks,
                    occurrence,
                    opened_at,
                );
            }
            self.retain_recent_maintenance_window_runs(&region, &window_id);
        }
    }

    /// The last occurrence of `window_id`'s series this store holds a run for, in `region`, or
    /// `None` for a window no run has been opened of.
    ///
    /// The ONE reading of what a window has already run: the scheduler resumes its search for
    /// what the window still owes past it, and every report of the window's upcoming executions
    /// searches after it ([`Self::maintenance_window_schedule_searches_after`]), so the two
    /// cannot drift apart.
    #[must_use]
    fn last_opened_maintenance_window_occurrence(
        &self,
        region: &str,
        window_id: &str,
    ) -> Option<SystemTime> {
        self.maintenance_window_executions_of(region, window_id)
            .iter()
            .map(|run| run.occurrence)
            .max()
    }

    /// The instant a report of `window_id`'s UPCOMING executions searches after, in `region`.
    ///
    /// The clock, or the last occurrence this store already holds a run of that window for when
    /// that stands later: one occurrence opens one run
    /// ([`super::maintenance_window_executions::MaintenanceWindowExecutionRecord::occurrence`]),
    /// so an occurrence a run has already been opened for is not one the window will run at
    /// again — "the next time the maintenance window will actually run"
    /// (`MaintenanceWindowIdentity$NextExecutionTime`) is the one AFTER it. Every report of a
    /// window's upcoming executions searches from here, so the next execution it states, the
    /// schedule it reports and the runs it has opened can never disagree.
    #[must_use]
    pub fn maintenance_window_schedule_searches_after(
        &self,
        region: &str,
        window_id: &str,
        now: SystemTime,
    ) -> SystemTime {
        self.last_opened_maintenance_window_occurrence(region, window_id)
            .map_or(now, |opened_through| opened_through.max(now))
    }

    /// Open ONE run of `window_id` for the `occurrence` of its own schedule that owed it,
    /// dispatching `tasks`; `opened_at` is the instant the run really started — the occurrence
    /// itself for one the clock has reached, and the instant the window first had work to run
    /// for a first occurrence brought forward ([`first_run_owed_at`]).
    ///
    /// Every record the run is read back through is written here: the run, one task execution
    /// per task dispatched — carrying what that registered task states, so a read of the task
    /// execution reports the task that ran rather than anything made up for it — and one
    /// invocation per target that dispatch reached ([`invocation_targets`]). A run stands at the
    /// instant it opened at, so the statuses are the ones it held THERE; how far it has got
    /// from there is settled by the clock ([`Self::settle_maintenance_window_runs`]).
    ///
    /// A run never stands before the window it is a run of existed: an occurrence the window was
    /// created INSIDE opens its run at that creation, and so does a brought-forward one, so the
    /// spans the clock gives the run are counted from there and a caller reading right after the
    /// create still sees it `PENDING`.
    fn open_maintenance_window_run(
        &mut self,
        region: &str,
        window_id: &str,
        tasks: &[MaintenanceWindowTaskRecord],
        occurrence: SystemTime,
        opened_at: SystemTime,
    ) {
        let window_execution_id =
            self.mint_maintenance_window_run_id(super::ID_KIND_MAINTENANCE_WINDOW_EXECUTION);
        let task_execution_ids = self.record_maintenance_window_run_dispatches(
            region,
            window_id,
            &window_execution_id,
            tasks,
            opened_at,
        );
        self.insert_maintenance_window_execution(MaintenanceWindowExecutionRecord {
            window_execution_id,
            window_id: window_id.to_string(),
            region: region.to_string(),
            started_at: opened_at,
            ended_at: None,
            status: EXECUTION_STATUS_PENDING.to_string(),
            status_details: None,
            task_execution_ids,
            cancelled_at: None,
            occurrence,
        });
    }

    /// The tasks registered with `window_id` in the order a run of it DISPATCHES them.
    ///
    /// "The priority of the task in the maintenance window […] the lower the number the higher
    /// the priority" (`MaintenanceWindowTask$Priority`), with the order they were registered in
    /// breaking a tie — the one reading of that order, so a run opened for an occurrence and a
    /// run that takes its work on later ([`Self::dispatch_what_a_run_has_not_handed_over`])
    /// dispatch the same tasks in the same order.
    #[must_use]
    fn maintenance_window_tasks_in_dispatch_order(
        &self,
        region: &str,
        window_id: &str,
    ) -> Vec<MaintenanceWindowTaskRecord> {
        let mut tasks: Vec<MaintenanceWindowTaskRecord> = self
            .maintenance_window_tasks_of(region, window_id)
            .into_iter()
            .cloned()
            .collect();
        tasks.sort_by(|left, right| {
            left.priority
                .cmp(&right.priority)
                .then_with(|| left.registered_at.cmp(&right.registered_at))
                .then_with(|| left.window_task_id.cmp(&right.window_task_id))
        });
        tasks
    }

    /// Record the dispatches of `tasks` on the run `window_execution_id` of `window_id`, and
    /// answer the task execution ids in the order they were dispatched.
    ///
    /// Every record below the run is written here: one task execution per task dispatched —
    /// carrying what that registered task states, so a read of the task execution reports the
    /// task that ran rather than anything made up for it — and one invocation per target that
    /// dispatch reached ([`invocation_targets`]). Each stands at the instant the run hands its
    /// priority group over, so the statuses are the ones the run held THERE; how far each has
    /// got from there is settled by the clock ([`Self::settle_maintenance_window_runs`]).
    fn record_maintenance_window_run_dispatches(
        &mut self,
        region: &str,
        window_id: &str,
        window_execution_id: &str,
        tasks: &[MaintenanceWindowTaskRecord],
        opened_at: SystemTime,
    ) -> Vec<String> {
        let phases = RunPhases::of(opened_at, priority_groups(tasks.iter().map(|task| task.priority)));
        let mut task_execution_ids: Vec<String> = Vec::new();
        for task in tasks {
            // The priority group this task falls into is what decides WHEN it was
            // dispatched: the groups run one after another, highest priority first.
            let group = priority_group_of(task.priority, tasks.iter().map(|held| held.priority));
            // Nothing of this run has handed work over yet, so the clock alone places the
            // dispatch; a group the run has not reached by the time it is settled holds the
            // instant that settle works out ([`Self::settle_maintenance_window_runs`]).
            let dispatched_at = phases.dispatched_at(group).unwrap_or(opened_at);
            let task_execution_id = self
                .mint_maintenance_window_run_id(super::ID_KIND_MAINTENANCE_WINDOW_EXECUTION_TASK);
            for window_target_id in invocation_targets(task) {
                let invocation_id = self.mint_maintenance_window_run_id(
                    super::ID_KIND_MAINTENANCE_WINDOW_EXECUTION_TASK_INVOCATION,
                );
                // "User-provided value to be included in any Amazon CloudWatch Events […]
                // events raised while running tasks for these targets in this maintenance
                // window" is the REGISTERED target's, so it is read off that registration
                // rather than invented for the invocation.
                let owner_information = window_target_id
                    .as_deref()
                    .and_then(|target_id| {
                        self.maintenance_window_target(region, window_id, target_id)
                    })
                    .and_then(|target| target.owner_information.clone());
                // What this dispatch has to PERFORM in the service the task's `TaskArn`
                // names: the call that task TYPE owes, built from what the registration
                // states and from the registered target this invocation is for
                // ([`super::maintenance_window_task_calls`]). Recorded as OWED rather than
                // made here — this walk is pure computation under the store's lock, and a
                // call into another service is neither — so it is made by whichever request
                // next reports the run.
                //
                // The parameters the registration states are a template, resolved against the
                // ids of THIS dispatch as the document is built
                // ([`super::maintenance_window_pseudo_parameters`]) — which is why the ids are
                // minted before it.
                let owed_start = self.owed_task_start(
                    region,
                    task,
                    InvocationIds {
                        window_id,
                        window_task_id: &task.window_task_id,
                        window_execution_id,
                        task_execution_id: &task_execution_id,
                        invocation_id: &invocation_id,
                        window_target_id: window_target_id.as_deref(),
                        // Which resource the dispatch runs against is read off the criteria it
                        // is for, where the node store can be reached
                        // ([`ComAmazonawsSsmAmazonssmState::owed_task_start`]).
                        resource_id: None,
                    },
                );
                self.insert_maintenance_window_execution_task_invocation(
                    MaintenanceWindowExecutionTaskInvocationRecord {
                        region: region.to_string(),
                        window_execution_id: window_execution_id.to_string(),
                        task_execution_id: task_execution_id.clone(),
                        invocation_id,
                        // The id of the action in the service the task names is that
                        // service's to mint, and nothing has called it yet: the invocation
                        // reports one once the call this dispatch owes has been made
                        // ([`super::maintenance_window_dispatch`]).
                        execution_id: None,
                        task_type: task.task_type.clone(),
                        // "The parameters that were provided for the invocation when it was
                        // run": the inputs of the call this dispatch makes, resolved against
                        // its own ids
                        // ([`super::maintenance_window_task_calls::invocation_parameters`]).
                        parameters: owed_start.as_ref().and_then(|start| {
                            super::maintenance_window_task_calls::invocation_parameters(
                                &start.body,
                            )
                        }),
                        status: EXECUTION_STATUS_PENDING.to_string(),
                        status_details: None,
                        started_at: dispatched_at,
                        ended_at: None,
                        owner_information,
                        window_target_id,
                        owed_start,
                        // Nothing has been handed to the serving service yet: the call this
                        // dispatch owes is made by whichever request next reports the run.
                        work: DispatchWork::None,
                    },
                );
            }
            self.insert_maintenance_window_execution_task(MaintenanceWindowExecutionTaskRecord {
                region: region.to_string(),
                window_execution_id: window_execution_id.to_string(),
                task_execution_id: task_execution_id.clone(),
                window_task_id: Some(task.window_task_id.clone()),
                task_arn: task.task_arn.clone(),
                task_type: task.task_type.clone(),
                service_role: Some(task.service_role_arn.clone()),
                task_parameters: if task.task_parameters.is_empty() {
                    Vec::new()
                } else {
                    vec![task.task_parameters.clone()]
                },
                priority: task.priority,
                max_concurrency: task.max_concurrency.clone(),
                max_errors: task.max_errors.clone(),
                status: EXECUTION_STATUS_PENDING.to_string(),
                status_details: None,
                started_at: dispatched_at,
                ended_at: None,
                alarm_configuration: task.alarm_configuration.clone(),
                // No alarm was evaluated for this dispatch, so none was invoked by it.
                triggered_alarms: Vec::new(),
            });
            task_execution_ids.push(task_execution_id);
        }
        task_execution_ids
    }

    /// Take on, for every run this store holds that has handed NOTHING over, the work that was
    /// registered with its window by the instant that run hands its first priority group over.
    ///
    /// A run dispatches the window's tasks, and WHICH tasks those are is settled when the run hands
    /// its highest-priority group over — one span after it opened ([`RUN_STEP`]) — so a run that
    /// has handed nothing over has settled nothing: the work registered with the window before that
    /// instant is work that run dispatches. A window created INSIDE an occurrence of its own
    /// schedule opens the run of that occurrence at the create
    /// ([`super::maintenance_windows::MaintenanceWindowRecord::first_run_searches_after`]), which is
    /// before a client that creates a window and then registers its work has registered any;
    /// without this that run would dispatch nothing at all, and — since one occurrence opens one run
    /// and a one-time `at(...)` names no later occurrence — the registered task would never run
    /// while the window reported a successful run of work nothing performed.
    ///
    /// WHICH tasks those are is read off the clock and the store alone — the instant each task was
    /// registered against the instant the run dispatches — so it does not depend on whether anybody
    /// was reading when the run opened: a task registered after that dispatch instant is the NEXT
    /// run's, and a run that already HOLDS task executions has handed its list over and keeps it. A
    /// run a cancel has reached dispatches nothing more either — "cancels any tasks in the window
    /// that haven't already starting running" (`CancelMaintenanceWindowExecution`).
    fn dispatch_what_a_run_has_not_handed_over(&mut self) {
        let holding_nothing: Vec<(String, String)> = self
            .maintenance_window_executions
            .iter()
            .filter(|(_, run)| run.task_execution_ids.is_empty() && run.cancelled_at.is_none())
            .map(|(key, _)| key.clone())
            .collect();
        for key in holding_nothing {
            let Some(run) = self.maintenance_window_executions.get(&key) else {
                continue;
            };
            let region = run.region.clone();
            let window_id = run.window_id.clone();
            let window_execution_id = run.window_execution_id.clone();
            let opened_at = run.started_at;
            // The instant this run hands its first group over: the work registered with the window
            // by then is the work it dispatches.
            let dispatches_at = opened_at.checked_add(RUN_STEP).unwrap_or(opened_at);
            let tasks: Vec<MaintenanceWindowTaskRecord> = self
                .maintenance_window_tasks_in_dispatch_order(&region, &window_id)
                .into_iter()
                .filter(|task| task.registered_at <= dispatches_at)
                .collect();
            if tasks.is_empty() {
                continue;
            }
            let task_execution_ids = self.record_maintenance_window_run_dispatches(
                &region,
                &window_id,
                &window_execution_id,
                &tasks,
                opened_at,
            );
            if let Some(run) = self.maintenance_window_executions.get_mut(&key) {
                run.task_execution_ids = task_execution_ids;
            }
        }
    }

    /// The phases the run `window_execution_id` of `region` has reached, given the instant it
    /// opened at: the clock's spans, held back by the work its dispatches handed to another
    /// service and that service has not answered for yet ([`RunPhases`]).
    ///
    /// The groups come from the PRIORITIES the run's task executions carry, in the order they
    /// are dispatched in, each carrying the work of every invocation of every task execution
    /// in it — so a group is as far along as the slowest dispatch in it, and the group behind
    /// it is dispatched only once this one has settled.
    #[must_use]
    fn maintenance_window_run_phases(
        &self,
        region: &str,
        window_execution_id: &str,
        opened_at: SystemTime,
    ) -> RunPhases {
        let tasks = self.maintenance_window_execution_tasks_of(region, window_execution_id);
        let priorities: Vec<i32> = tasks.iter().map(|task| task.priority).collect();
        let mut work: Vec<Vec<DispatchWork>> =
            vec![Vec::new(); priority_groups(priorities.iter().copied())];
        for task in tasks {
            let group = priority_group_of(task.priority, priorities.iter().copied());
            let Some(held) = work.get_mut(group) else {
                continue;
            };
            held.extend(
                self.maintenance_window_execution_task_invocations_of(
                    region,
                    window_execution_id,
                    &task.task_execution_id,
                )
                .into_iter()
                .map(|invocation| invocation.work_in_hand()),
            );
        }
        RunPhases::following(opened_at, &work)
    }

    /// Settle every run this store holds at `now`: the status and end instant each of its
    /// three levels has reached.
    ///
    /// Read off the instant the run opened at, the work its dispatches handed to another
    /// service ([`RunPhases`]) and the instant a cancel of it arrived, so a run is exactly as
    /// far along as the clock and that work have carried it however often this is
    /// materialised, and the level above reads its terminal status off what it holds
    /// ([`rolled_up_status`]) rather than deciding one of its own. The clock only ever carries
    /// a record FORWARD ([`carried_forward`]): a record already further along than the
    /// instant it opened at would place it is left where it stands.
    ///
    /// A record the clock MOVED is a state change of that record, which this service publishes
    /// onto the account's default event bus ([`super::maintenance_window_events`]): the change
    /// is recorded here, where the move is made, and published with no store guard held by
    /// whichever request next reports this surface — so a move owed at `now` is reported and
    /// published whether or not anybody was reading when it fell due.
    fn settle_maintenance_window_runs(&mut self, now: SystemTime) {
        let runs: Vec<(String, String)> = self
            .maintenance_window_executions
            .keys()
            .cloned()
            .collect();
        for key in runs {
            let (region, window_execution_id) = key.clone();
            let Some(run) = self.maintenance_window_executions.get(&key) else {
                continue;
            };
            let opened_at = run.started_at;
            let cancelled_at = run.cancelled_at;
            let window_id = run.window_id.clone();
            // Every status one of this run's levels REACHES in this pass, to be published once
            // the walk is over and the lock released ([`super::maintenance_window_events`]):
            // collected here because the walk holds this store mutably borrowed.
            let mut reached_statuses: Vec<WindowEvent> = Vec::new();

            // Which priority group each of the run's task executions falls into, and so when
            // it was dispatched: the groups run one after another, highest priority first.
            let priorities: Vec<i32> = self
                .maintenance_window_execution_tasks_of(&region, &window_execution_id)
                .into_iter()
                .map(|task| task.priority)
                .collect();
            let phases = self.maintenance_window_run_phases(&region, &window_execution_id, opened_at);
            let groups: BTreeMap<String, usize> = self
                .maintenance_window_execution_tasks_of(&region, &window_execution_id)
                .into_iter()
                .map(|task| {
                    (
                        task.task_execution_id.clone(),
                        priority_group_of(task.priority, priorities.iter().copied()),
                    )
                })
                .collect();

            // The invocations first: each one is a dispatch against one target, and nothing
            // below it reports anything.
            let mut invocation_statuses: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut invocation_details: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for ((held_region, held_run, task_execution_id, _), invocation) in self
                .maintenance_window_execution_task_invocations
                .iter_mut()
            {
                if held_region != &region || held_run != &window_execution_id {
                    continue;
                }
                let group = groups.get(task_execution_id).copied().unwrap_or_default();
                let dispatched_at = phases.dispatched_at(group);
                let work = invocation.work_in_hand();
                let (progress, ended_at) = dispatch_progress(
                    now,
                    dispatched_at,
                    // This dispatch's own end: the clock's span, or the instant the work it
                    // handed over ended where that is later — and no end at all while that
                    // work is still being performed.
                    phases.invocation_end_at(group, work),
                    cancelled_at,
                );
                // A dispatch is as good as the WORK it handed over, the same way a level
                // holding others is as good as what it holds ([`rolled_up_status`]): an
                // invocation holds that work, so a dispatch whose work ended at a failure, a
                // timeout or a cancellation of its own reports that rather than the success
                // its own progression reached ([`DispatchWork::Ended`]).
                let status = if ended_at.is_some() {
                    rolled_up_status(work.outcome(), progress)
                } else {
                    progress
                };
                let stood_at = invocation.status.clone();
                let reached = carried_forward(
                    &mut invocation.status,
                    &mut invocation.ended_at,
                    status,
                    ended_at,
                );
                if reached != stood_at {
                    reached_statuses.push(WindowEvent {
                        region: region.clone(),
                        detail_type: INVOCATION_STATE_CHANGE,
                        window_id: window_id.clone(),
                        window_execution_id: Some(window_execution_id.clone()),
                        task_execution_id: Some(task_execution_id.clone()),
                        window_target_id: invocation.window_target_id.clone(),
                        window_version: None,
                        // How the service that PERFORMED the work words the completion it
                        // reached ([`announced_invocation_status`]).
                        status: announced_invocation_status(&invocation.task_type, &reached),
                        start_time: Some(invocation.started_at),
                        end_time: invocation.ended_at,
                        owner_information: invocation.owner_information.clone(),
                        at: invocation.ended_at.unwrap_or(now),
                    });
                }
                invocation_statuses
                    .entry(task_execution_id.clone())
                    .or_default()
                    .push(reached.clone());
                // The instant the run DISPATCHED this invocation, once the run has reached
                // it: a group queued behind a running one is dispatched when that group
                // settles, so while the work ahead of it runs that instant is not knowable at
                // all and the record keeps the one the run's own progression placed it at. A
                // dispatch the run has not reached is the PENDING one, and nothing performs
                // the call it owes ([`super::maintenance_window_dispatch`]).
                if reached != EXECUTION_STATUS_PENDING {
                    if let Some(dispatched_at) = dispatched_at {
                        invocation.started_at = dispatched_at;
                    }
                }
                // What EXPLAINS a failure is the invocation's own detail — the sentence the
                // service that was asked to perform the work answered
                // ([`super::maintenance_window_dispatch`]) — so the level above can state it
                // too ([`held_detail`]).
                if let Some(detail) = invocation.status_details.clone() {
                    invocation_details
                        .entry(task_execution_id.clone())
                        .or_default()
                        .push(detail);
                }
            }

            // Then the task executions, each as good as the invocations it holds.
            let mut task_statuses: Vec<String> = Vec::new();
            let mut task_details: Vec<String> = Vec::new();
            for ((held_region, held_run, task_execution_id), task) in
                self.maintenance_window_execution_tasks.iter_mut()
            {
                if held_region != &region || held_run != &window_execution_id {
                    continue;
                }
                let group = groups.get(task_execution_id).copied().unwrap_or_default();
                let dispatched_at = phases.dispatched_at(group);
                let (progress, ended_at) = dispatch_progress(
                    now,
                    dispatched_at,
                    phases.tasks_end_at(group),
                    cancelled_at,
                );
                let held: Vec<String> = invocation_statuses
                    .get(task_execution_id)
                    .cloned()
                    .unwrap_or_default();
                let status = if ended_at.is_some() {
                    rolled_up_status(held.iter().map(String::as_str), progress)
                } else {
                    progress
                };
                let stood_at = task.status.clone();
                let reached =
                    carried_forward(&mut task.status, &mut task.ended_at, status, ended_at);
                // "The details explaining the status"
                // (`MaintenanceWindowExecutionTaskIdentity$StatusDetails`): a task that FAILED
                // is the window's own verdict over the invocations it dispatched — the error
                // budget it kept was exceeded ([`task_verdict_detail`]) — and every other
                // status it reaches is explained by what its invocations explained theirs with
                // ([`held_detail`]).
                let explained_by_invocations = held_detail(
                    &reached,
                    invocation_details.get(task_execution_id).map(Vec::as_slice),
                );
                if task.status_details.is_none() {
                    task.status_details =
                        task_verdict_detail(&reached).or_else(|| explained_by_invocations.clone());
                }
                if reached != stood_at {
                    reached_statuses.push(WindowEvent {
                        region: region.clone(),
                        detail_type: TASK_EXECUTION_STATE_CHANGE,
                        window_id: window_id.clone(),
                        window_execution_id: Some(window_execution_id.clone()),
                        task_execution_id: Some(task_execution_id.clone()),
                        window_target_id: None,
                        window_version: None,
                        status: reached.clone(),
                        start_time: Some(task.started_at),
                        end_time: task.ended_at,
                        owner_information: None,
                        at: task.ended_at.unwrap_or(now),
                    });
                }
                task_statuses.push(reached.clone());
                // The instant the run DISPATCHED this task execution, once it has reached it —
                // the same instant its own invocations hold.
                if reached != EXECUTION_STATUS_PENDING {
                    if let Some(dispatched_at) = dispatched_at {
                        task.started_at = dispatched_at;
                    }
                }
                if let Some(detail) = explained_by_invocations.or_else(|| task.status_details.clone())
                {
                    task_details.push(detail);
                }
            }

            // And the run itself, as good as the task executions it dispatched.
            let Some(run) = self.maintenance_window_executions.get_mut(&key) else {
                continue;
            };
            let (progress, ended_at) = run_progress(
                now,
                phases.dispatched_at(0),
                phases.execution_end_at(),
                cancelled_at,
            );
            let status = if ended_at.is_some() {
                rolled_up_status(task_statuses.iter().map(String::as_str), progress)
            } else {
                progress
            };
            let stood_at = run.status.clone();
            let reached = carried_forward(&mut run.status, &mut run.ended_at, status, ended_at);
            // "The details explaining the status"
            // (`MaintenanceWindowExecution$StatusDetails`): every level of a run states its OWN
            // verdict rather than repeating the one below it — a cancel is the run's own fact
            // ([`cancellation_detail`]), a run that FAILED failed because one or more of the
            // tasks it dispatched did ([`run_verdict_detail`]), and the sentence the service
            // performing one invocation answered explains that INVOCATION. Every other status
            // is explained by what the run HELD, or by nothing ([`held_detail`]).
            if run.status_details.is_none() {
                run.status_details = cancellation_detail(&reached)
                    .or_else(|| run_verdict_detail(&reached))
                    .or_else(|| held_detail(&reached, Some(task_details.as_slice())));
            }
            if reached != stood_at {
                reached_statuses.push(WindowEvent {
                    region: region.clone(),
                    detail_type: EXECUTION_STATE_CHANGE,
                    window_id: window_id.clone(),
                    window_execution_id: Some(window_execution_id.clone()),
                    task_execution_id: None,
                    window_target_id: None,
                    window_version: None,
                    status: reached,
                    start_time: Some(run.started_at),
                    end_time: run.ended_at,
                    owner_information: None,
                    at: run.ended_at.unwrap_or(now),
                });
            }
            // The statuses this pass carried the run's levels to, owed to EventBridge now that
            // the walk is over: a status a level reached is published once, by whichever
            // request next reports that surface.
            for event in reached_statuses {
                self.owe_window_event(event);
            }
        }
    }

    /// Record that a cancel of `window_execution_id` arrived at `now`, answering whether this
    /// endpoint holds a run under that id at all.
    ///
    /// "Stops a maintenance window execution that is already in progress": a run that had
    /// already finished is left exactly as it finished, so a cancel of it changes nothing a
    /// later caller sees. A run still going is stopped from `now`, and what that means for
    /// each level of it is settled from this instant
    /// ([`Self::settle_maintenance_window_runs`]) rather than written here.
    ///
    /// And the cancel is what WITHHOLDS the work the run had not started: "cancels any tasks in
    /// the window that haven't already starting running", so every dispatch of it the cancel
    /// stopped gives up the call it owed the service its task's `TaskArn` names
    /// ([`Self::give_up_stopped_maintenance_window_starts`]) and nothing performs it after this
    /// — while one that had already started "will continue to completion", keeping the action
    /// it reports.
    pub fn cancel_maintenance_window_run(
        &mut self,
        region: &str,
        window_execution_id: &str,
        now: SystemTime,
    ) -> bool {
        // Everything the clock already owed is materialised first, so the cancel reaches the
        // run as it stands at `now` rather than as the last reader left it.
        self.advance_maintenance_windows(now);
        let key = (region.to_string(), window_execution_id.to_string());
        let Some(run) = self.maintenance_window_executions.get_mut(&key) else {
            return false;
        };
        if run.ended_at.is_none() && run.cancelled_at.is_none() {
            run.cancelled_at = Some(now);
        }
        // So the read that follows this call reports the run as the cancel left it.
        self.settle_maintenance_window_runs(now);
        // A task the cancel caught before it ran performs nothing from here on.
        self.give_up_stopped_maintenance_window_starts(region);
        true
    }

    /// Mint the id of one record of a run of a maintenance window.
    ///
    /// `kind` names which of the three id spaces the id is for
    /// ([`super::ID_KIND_MAINTENANCE_WINDOW_EXECUTION`] and its siblings), so a run's id
    /// names no task execution and a task execution's id no invocation, each being a
    /// different kind of record reached through its own operation. Through this service's one
    /// minter of a UUID-shaped identifier ([`super::minted_uuid`]), from the store's own
    /// creation instant and its mint counter: nothing of any request is in it.
    pub fn mint_maintenance_window_run_id(&mut self, kind: &str) -> String {
        self.minted_maintenance_window_run_ids += 1;
        let since_epoch = self
            .created_at
            .duration_since(::std::time::UNIX_EPOCH)
            .unwrap_or_default();
        super::minted_uuid(
            kind,
            since_epoch.as_nanos(),
            self.minted_maintenance_window_run_ids,
        )
    }

    /// Keep the most recent [`MAX_RUNS_PER_WINDOW`] runs of `window_id`, dropping the oldest
    /// ones with the task executions and invocations they hold — so this store is bounded
    /// however long a window keeps opening runs.
    fn retain_recent_maintenance_window_runs(&mut self, region: &str, window_id: &str) {
        let held: Vec<String> = self
            .maintenance_window_executions_of(region, window_id)
            .into_iter()
            .map(|run| run.window_execution_id.clone())
            .collect();
        let dropped = held.len().saturating_sub(MAX_RUNS_PER_WINDOW);
        for window_execution_id in held.into_iter().take(dropped) {
            self.maintenance_window_execution_task_invocations
                .retain(|(held_region, held_run, _, _), _| {
                    held_region != region || held_run != &window_execution_id
                });
            self.maintenance_window_execution_tasks
                .retain(|(held_region, held_run, _), _| {
                    held_region != region || held_run != &window_execution_id
                });
            self.maintenance_window_executions
                .remove(&(region.to_string(), window_execution_id));
        }
    }
}

#[cfg(test)]
mod tests {
    //! The rules this module owns, over a SET of inputs rather than one run. What the whole
    //! surface answers over the wire — a window's schedule producing a run, the three levels
    //! it is read back through and a cancel of one — is driven through real requests in
    //! `tests/all/maintenance_window_schedule_runs.rs`.

    use super::*;

    /// A clock reading `seconds` after the epoch.
    fn epoch(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// RULE: a run's levels settle one span apart, each level only once what it holds has
    /// finished — so a caller reading at any instant sees the phase the clock has carried the
    /// run to. The rows differ along how long after the run opened the read happens.
    #[test]
    fn a_run_settles_one_span_per_level() {
        let opened_at = epoch(1_893_456_000);
        let phases = RunPhases::of(opened_at, 1);
        let step = RUN_STEP.as_secs();

        // (case, seconds after the run opened, the invocation's status, the run's status)
        let rows: [(&str, u64, &str, &str); 6] = [
            (
                "the instant it opened",
                0,
                EXECUTION_STATUS_PENDING,
                EXECUTION_STATUS_PENDING,
            ),
            (
                "one step in, the tasks dispatched",
                step,
                EXECUTION_STATUS_IN_PROGRESS,
                EXECUTION_STATUS_IN_PROGRESS,
            ),
            (
                "two steps in, the invocations finished",
                2 * step,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_IN_PROGRESS,
            ),
            (
                "three steps in, the task executions finished",
                3 * step,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_IN_PROGRESS,
            ),
            (
                "four steps in, the run finished",
                4 * step,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_SUCCESS,
            ),
            (
                "long after it finished",
                4 * step + 3_600,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_SUCCESS,
            ),
        ];

        for (case, after, invocation, run) in rows {
            let now = opened_at + Duration::from_secs(after);
            let (reported_invocation, _) = dispatch_progress(
                now,
                phases.dispatched_at(0),
                phases.invocations_end_at(0),
                None,
            );
            assert_eq!(
                reported_invocation, invocation,
                "case {case:?}: expected the invocation {invocation}, got {reported_invocation}"
            );
            let (reported_run, ended_at) = run_progress(
                now,
                phases.dispatched_at(0),
                phases.execution_end_at(),
                None,
            );
            assert_eq!(
                reported_run, run,
                "case {case:?}: expected the run {run}, got {reported_run}"
            );
            assert_eq!(
                ended_at.is_some(),
                reported_run == EXECUTION_STATUS_SUCCESS,
                "case {case:?}: a run reports an end once it has settled, got {ended_at:?}"
            );
        }
    }

    /// RULE: a cancel stops every dispatch of a run that had not finished when it arrived —
    /// the ones it caught before they started and the ones it caught running alike — while a
    /// dispatch that had already finished keeps the outcome it finished with; the run itself
    /// goes through `CANCELLING` to `CANCELLED`. The rows differ along when the cancel
    /// arrived.
    #[test]
    fn a_cancel_stops_what_had_not_finished() {
        let opened_at = epoch(1_893_456_000);
        let phases = RunPhases::of(opened_at, 1);
        let step = RUN_STEP.as_secs();

        // (case, seconds after the run opened that the cancel arrived, the invocation's
        // status a long time later, the run's status a long time later)
        let rows: [(&str, u64, &str, &str); 4] = [
            (
                "before the tasks were dispatched",
                0,
                EXECUTION_STATUS_CANCELLED,
                EXECUTION_STATUS_CANCELLED,
            ),
            (
                "while the invocations were running",
                step,
                EXECUTION_STATUS_CANCELLED,
                EXECUTION_STATUS_CANCELLED,
            ),
            (
                "once the invocations had finished but the run had not",
                3 * step,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_CANCELLED,
            ),
            (
                "once the run was over",
                5 * step,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_SUCCESS,
            ),
        ];

        for (case, at, invocation, run) in rows {
            let cancelled_at = Some(opened_at + Duration::from_secs(at));
            let later = opened_at + Duration::from_secs(10 * step);
            let (reported_invocation, _) = dispatch_progress(
                later,
                phases.dispatched_at(0),
                phases.invocations_end_at(0),
                cancelled_at,
            );
            assert_eq!(
                reported_invocation, invocation,
                "case {case:?}: expected the invocation {invocation}, got {reported_invocation}"
            );
            let (reported_run, _) = run_progress(
                later,
                phases.dispatched_at(0),
                phases.execution_end_at(),
                cancelled_at,
            );
            assert_eq!(
                reported_run, run,
                "case {case:?}: expected the run {run}, got {reported_run}"
            );
        }

        // A cancel of a run that had not finished is observable as `CANCELLING` for a step,
        // so a caller that cancels and reads back sees the run stopping.
        let cancelled_at = opened_at + Duration::from_secs(step);
        let (stopping, _) = run_progress(
            cancelled_at,
            phases.dispatched_at(0),
            phases.execution_end_at(),
            Some(cancelled_at),
        );
        assert_eq!(
            stopping, EXECUTION_STATUS_CANCELLING,
            "a cancel is observable: expected {EXECUTION_STATUS_CANCELLING}, got {stopping}"
        );
    }

    /// RULE: the tasks sharing a priority are dispatched together and the next priority is
    /// dispatched only once the one before it has finished — so a lower-priority task of a run
    /// is still waiting while a higher-priority one runs. The rows differ along the priorities
    /// registered and which of them is asked about.
    #[test]
    fn a_lower_priority_task_waits_for_the_one_before_it() {
        let opened_at = epoch(1_893_456_000);
        let step = RUN_STEP.as_secs();

        // (case, the priorities the run's tasks carry, the priority asked about, the group it
        // falls into, how many groups the run has)
        let rows: [(&str, &[i32], i32, usize, usize); 5] = [
            ("one task", &[1], 1, 0, 1),
            ("two tasks of one priority", &[1, 1], 1, 0, 1),
            ("the highest of two priorities", &[1, 10], 1, 0, 2),
            ("the lowest of two priorities", &[1, 10], 10, 1, 2),
            (
                "the middle of three priorities, registered out of order",
                &[10, 1, 5],
                5,
                1,
                3,
            ),
        ];

        for (case, held, priority, group, groups) in rows {
            let reported_groups = priority_groups(held.iter().copied());
            assert_eq!(
                reported_groups, groups,
                "case {case:?}: expected {groups} priority group(s), got {reported_groups}"
            );
            let reported_group = priority_group_of(priority, held.iter().copied());
            assert_eq!(
                reported_group, group,
                "case {case:?}: expected group {group}, got {reported_group}"
            );

            // The group's own phases follow from where it stands: it is dispatched once every
            // group before it has finished, and the run settles a step after the last one.
            let phases = RunPhases::of(opened_at, groups);
            let dispatched_after = phases
                .dispatched_at(reported_group)
                .expect("a run holding no work in flight dispatches every group")
                .duration_since(opened_at)
                .expect("the dispatch stands after the run opened")
                .as_secs();
            assert_eq!(
                dispatched_after,
                (1 + 2 * group as u64) * step,
                "case {case:?}: expected the group dispatched after the ones before it, got \
                 {dispatched_after}s"
            );
            let settled_after = phases
                .execution_end_at()
                .expect("a run holding no work in flight settles")
                .duration_since(opened_at)
                .expect("the run settles after it opened")
                .as_secs();
            assert_eq!(
                settled_after,
                (2 * groups as u64 + 2) * step,
                "case {case:?}: expected the run to settle after its last group, got \
                 {settled_after}s"
            );
        }
    }

    /// One row of [`the_work_a_dispatch_handed_over_decides_how_long_it_runs`]: what a failing
    /// assertion calls it, the work the run's first group handed over, how many seconds after
    /// the run opened that group's dispatch ends, how many its task executions settle after,
    /// how many the group behind it is dispatched after, and how many the run settles after —
    /// `None` for an instant the run has not reached.
    type HeldByWorkRow = (
        &'static str,
        DispatchWork,
        Option<u64>,
        Option<u64>,
        Option<u64>,
        Option<u64>,
    );

    /// RULE: a dispatch takes as long as the work it handed to the serving service, where that
    /// is longer than the span the clock alone gives it — so a dispatch whose work is still
    /// being performed has not finished, its task execution and its run have not either, and
    /// the priority group queued behind it has not been dispatched at all.
    ///
    /// The rows differ along what became of the work: nothing handed over, work still running,
    /// work that ended inside the clock's own span, and work that ran far past it.
    #[test]
    fn the_work_a_dispatch_handed_over_decides_how_long_it_runs() {
        let opened_at = epoch(1_893_456_000);
        let step = RUN_STEP.as_secs();
        let after = |seconds: u64| opened_at + Duration::from_secs(seconds);

        // (case, the first group's work, its invocation's end, its task executions' end, the
        //  second group's dispatch, the run's end — each in seconds after the run opened)
        let rows: [HeldByWorkRow; 4] = [
            (
                "a dispatch that handed nothing over",
                DispatchWork::None,
                Some(2 * step),
                Some(3 * step),
                Some(3 * step),
                Some(6 * step),
            ),
            (
                "work the serving service is still performing",
                DispatchWork::Running(after(step)),
                None,
                None,
                None,
                None,
            ),
            (
                "work that ended inside the span the clock gives it",
                DispatchWork::Ended(after(1), None),
                Some(2 * step),
                Some(3 * step),
                Some(3 * step),
                Some(6 * step),
            ),
            (
                "work that ran far past that span",
                DispatchWork::Ended(after(100), None),
                Some(100),
                Some(100 + step),
                Some(100 + step),
                Some(100 + 4 * step),
            ),
        ];

        for (case, work, invocation_end, tasks_end, next_dispatch, run_end) in rows {
            let phases = RunPhases::following(opened_at, &[vec![work], vec![DispatchWork::None]]);
            let seconds = |at: Option<SystemTime>| {
                at.map(|at| {
                    at.duration_since(opened_at)
                        .expect("every phase stands after the run opened")
                        .as_secs()
                })
            };
            assert_eq!(
                seconds(phases.invocation_end_at(0, work)),
                invocation_end,
                "case {case:?}: expected the dispatch to end {invocation_end:?}s in, got {:?}",
                seconds(phases.invocation_end_at(0, work))
            );
            assert_eq!(
                seconds(phases.tasks_end_at(0)),
                tasks_end,
                "case {case:?}: expected its task executions to settle {tasks_end:?}s in, got \
                 {:?}",
                seconds(phases.tasks_end_at(0))
            );
            assert_eq!(
                seconds(phases.dispatched_at(1)),
                next_dispatch,
                "case {case:?}: expected the group behind it dispatched {next_dispatch:?}s in, \
                 got {:?}",
                seconds(phases.dispatched_at(1))
            );
            assert_eq!(
                seconds(phases.execution_end_at()),
                run_end,
                "case {case:?}: expected the run to settle {run_end:?}s in, got {:?}",
                seconds(phases.execution_end_at())
            );

            // What a caller reading long afterwards sees: a dispatch whose work is still being
            // performed is running, and the group behind it is still waiting.
            let later = after(100_000);
            let (dispatched, _) =
                dispatch_progress(later, phases.dispatched_at(0), phases.invocation_end_at(0, work), None);
            let expected = match invocation_end {
                Some(_) => EXECUTION_STATUS_SUCCESS,
                None => EXECUTION_STATUS_IN_PROGRESS,
            };
            assert_eq!(
                dispatched, expected,
                "case {case:?}: expected the dispatch {expected}, got {dispatched}"
            );
            let (queued, _) = dispatch_progress(
                later,
                phases.dispatched_at(1),
                phases.invocation_end_at(1, DispatchWork::None),
                None,
            );
            let expected = match next_dispatch {
                Some(_) => EXECUTION_STATUS_SUCCESS,
                None => EXECUTION_STATUS_PENDING,
            };
            assert_eq!(
                queued, expected,
                "case {case:?}: expected the queued group {expected}, got {queued}"
            );
        }
    }

    /// RULE: work still held as in flight past the span one such call may take at all is work
    /// nothing will answer for, so the dispatch ended when that span ran out — a run is never
    /// left reported as running for work whose task is gone. The rows differ along how long ago
    /// the work was handed over.
    #[test]
    fn work_nothing_will_answer_for_ends_when_its_call_could_no_longer_answer() {
        let handed_over_at = epoch(1_893_456_000);

        // (case, how long after the hand-over the store is materialised, the work it then
        //  holds)
        let rows: [(&str, Duration, DispatchWork); 3] = [
            (
                "the instant it was handed over",
                Duration::ZERO,
                DispatchWork::Running(handed_over_at),
            ),
            (
                "one step short of the span that call may take",
                WORK_CEILING - RUN_STEP,
                DispatchWork::Running(handed_over_at),
            ),
            (
                "past that span",
                WORK_CEILING,
                DispatchWork::Ended(handed_over_at + WORK_CEILING, None),
            ),
        ];

        for (case, elapsed, expected) in rows {
            let mut store = ComAmazonawsSsmAmazonssmState::default();
            let mut record = running_invocation();
            record.work = DispatchWork::Running(handed_over_at);
            store.insert_maintenance_window_execution_task_invocation(record);
            store.lapse_abandoned_maintenance_window_work(handed_over_at + elapsed);
            let held = store
                .maintenance_window_execution_task_invocation(
                    "us-west-2",
                    "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                    "11111111-2222-3333-4444-555555555555",
                    "66666666-7777-8888-9999-aaaaaaaaaaaa",
                )
                .expect("the invocation is still held");
            assert_eq!(
                held.work, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                held.work
            );
        }
    }

    /// One invocation of one run, for the rows above: what it ran against and when it started
    /// are not what they are about.
    fn running_invocation() -> MaintenanceWindowExecutionTaskInvocationRecord {
        MaintenanceWindowExecutionTaskInvocationRecord {
            region: "us-west-2".to_string(),
            window_execution_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string(),
            task_execution_id: "11111111-2222-3333-4444-555555555555".to_string(),
            invocation_id: "66666666-7777-8888-9999-aaaaaaaaaaaa".to_string(),
            execution_id: None,
            task_type: "LAMBDA".to_string(),
            parameters: None,
            status: EXECUTION_STATUS_IN_PROGRESS.to_string(),
            status_details: None,
            started_at: epoch(1_893_456_000),
            ended_at: None,
            owner_information: None,
            window_target_id: None,
            owed_start: None,
            work: DispatchWork::None,
        }
    }

    /// RULE: materialising what the clock owes carries a record FORWARD and never back, so a
    /// record that has reached an outcome keeps it and two materialisations in a row leave the
    /// same record. The rows differ along where the record stands and where the clock would
    /// place it.
    #[test]
    fn the_clock_carries_a_record_forward_only() {
        let ended_at = epoch(1_893_456_000);

        // (case, the status held, the status the clock computes, the status it stands at)
        let rows: [(&str, &str, &'static str, &str); 7] = [
            (
                "a record the clock has started",
                EXECUTION_STATUS_PENDING,
                EXECUTION_STATUS_IN_PROGRESS,
                EXECUTION_STATUS_IN_PROGRESS,
            ),
            (
                "a record already further along than the clock would place it",
                EXECUTION_STATUS_IN_PROGRESS,
                EXECUTION_STATUS_PENDING,
                EXECUTION_STATUS_IN_PROGRESS,
            ),
            (
                "a record that has reached an outcome",
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_PENDING,
                EXECUTION_STATUS_SUCCESS,
            ),
            (
                "one outcome is never traded for another",
                EXECUTION_STATUS_CANCELLED,
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_CANCELLED,
            ),
            (
                "a running record a cancel has reached",
                EXECUTION_STATUS_IN_PROGRESS,
                EXECUTION_STATUS_CANCELLING,
                EXECUTION_STATUS_CANCELLING,
            ),
            (
                "a record whose dispatch then reported a failure",
                EXECUTION_STATUS_SUCCESS,
                EXECUTION_STATUS_FAILED,
                EXECUTION_STATUS_FAILED,
            ),
            (
                "a record the clock leaves where it is",
                EXECUTION_STATUS_PENDING,
                EXECUTION_STATUS_PENDING,
                EXECUTION_STATUS_PENDING,
            ),
        ];

        for (case, held, computed, expected) in rows {
            let mut status = held.to_string();
            let mut end = None;
            let reached = carried_forward(&mut status, &mut end, computed, Some(ended_at));
            assert_eq!(
                reached, expected,
                "case {case:?}: expected {expected}, got {reached}"
            );
            assert_eq!(
                status, expected,
                "case {case:?}: the record stands at what it answers, got {status}"
            );
        }
    }

    /// RULE: a level holding others reports the worst outcome among them, and the success its
    /// own progression reached when none of them is worse. The rows differ along what the
    /// level holds.
    #[test]
    fn a_level_reports_the_worst_outcome_it_holds() {
        // (case, the statuses held, the status reported)
        let rows: [(&str, &[&str], &str); 6] = [
            ("nothing held", &[], EXECUTION_STATUS_SUCCESS),
            (
                "every one succeeded",
                &[EXECUTION_STATUS_SUCCESS, EXECUTION_STATUS_SUCCESS],
                EXECUTION_STATUS_SUCCESS,
            ),
            (
                "one failed",
                &[EXECUTION_STATUS_SUCCESS, EXECUTION_STATUS_FAILED],
                EXECUTION_STATUS_FAILED,
            ),
            (
                "one timed out",
                &[EXECUTION_STATUS_SUCCESS, EXECUTION_STATUS_TIMED_OUT],
                EXECUTION_STATUS_TIMED_OUT,
            ),
            (
                "one was cancelled",
                &[EXECUTION_STATUS_CANCELLED, EXECUTION_STATUS_SUCCESS],
                EXECUTION_STATUS_CANCELLED,
            ),
            (
                "a failure beside a cancellation",
                &[EXECUTION_STATUS_CANCELLED, EXECUTION_STATUS_FAILED],
                EXECUTION_STATUS_FAILED,
            ),
        ];

        for (case, held, expected) in rows {
            let reported = rolled_up_status(held.iter().copied(), EXECUTION_STATUS_SUCCESS);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected}, got {reported}"
            );
        }
    }

    /// RULE: one dispatch of a task records one invocation per registered target it names by
    /// id, and one invocation for a task that names node criteria or no target at all. The
    /// rows differ along what the task's targets name and how many of them there are.
    #[test]
    fn a_dispatch_records_one_invocation_per_target_it_names() {
        use crate::ops::types::Target;

        /// One row: what a failing assertion calls it, the task's targets, and the registered
        /// target ids the invocations of one dispatch of it carry.
        type TargetRow = (&'static str, Vec<Target>, Vec<Option<&'static str>>);

        let target = |key: &str, values: &[&str]| Target {
            key: Some(key.to_string()),
            values: Some(values.iter().map(|value| value.to_string()).collect()),
        };

        // (case, the task's targets, the registered target ids the invocations carry)
        let rows: [TargetRow; 6] = [
            ("a task with no target at all", Vec::new(), vec![None]),
            (
                "a task naming nodes by id",
                vec![target("InstanceIds", &["i-0123456789abcdef0"])],
                vec![None],
            ),
            (
                "a task naming nodes by tag",
                vec![target("tag:Patch Group", &["prod"])],
                vec![None],
            ),
            (
                "a task naming one registered target",
                vec![target("WindowTargetIds", &["1a2b3c4d-0000-0000-0000-000000000000"])],
                vec![Some("1a2b3c4d-0000-0000-0000-000000000000")],
            ),
            (
                "a task naming two registered targets",
                vec![target(
                    "WindowTargetIds",
                    &[
                        "1a2b3c4d-0000-0000-0000-000000000000",
                        "5e6f7a8b-0000-0000-0000-000000000000",
                    ],
                )],
                vec![
                    Some("1a2b3c4d-0000-0000-0000-000000000000"),
                    Some("5e6f7a8b-0000-0000-0000-000000000000"),
                ],
            ),
            (
                "a task naming a registered target beside nodes",
                vec![
                    target("WindowTargetIds", &["1a2b3c4d-0000-0000-0000-000000000000"]),
                    target("InstanceIds", &["i-0123456789abcdef0"]),
                ],
                vec![Some("1a2b3c4d-0000-0000-0000-000000000000"), None],
            ),
        ];

        for (case, targets, expected) in rows {
            let mut task = task_record();
            task.targets = targets;
            let reported = invocation_targets(&task);
            let reported_ids: Vec<Option<&str>> =
                reported.iter().map(|held| held.as_deref()).collect();
            assert_eq!(
                reported_ids, expected,
                "case {case:?}: expected {expected:?}, got {reported_ids:?}"
            );
        }
    }

    /// A registered task, so a row can differ from it in its targets alone.
    fn task_record() -> MaintenanceWindowTaskRecord {
        MaintenanceWindowTaskRecord {
            window_task_id: "11111111-2222-3333-4444-555555555555".to_string(),
            region: "us-west-2".to_string(),
            window_id: "mw-0123456789abcdef0".to_string(),
            task_arn: "AWS-RunShellScript".to_string(),
            task_type: "RUN_COMMAND".to_string(),
            targets: Vec::new(),
            task_parameters: BTreeMap::new(),
            task_invocation_parameters: None,
            priority: 1,
            max_concurrency: None,
            max_errors: None,
            logging_info: None,
            service_role_arn: String::new(),
            name: None,
            description: None,
            cutoff_behavior: None,
            alarm_configuration: None,
            client_token: None,
            registered_at: epoch(1_893_456_000),
        }
    }

    /// RULE: the lead-in this emulator compresses is the gap between a window's CREATION and the
    /// first instant its schedule names, whatever that gap is — so the run of a window's first
    /// occurrence is owed before the clock reaches that occurrence, a span
    /// ([`FIRST_RUN_LEAD_IN`]) after the instant the window first had work to run, and not before
    /// that span has passed. The one wait that still stands is the one the client asked for: a
    /// window the clock has not activated yet is owed nothing, while one activated after its work
    /// was registered counts the span from that activation. The rows differ along the activation
    /// the window states and along where it stands against the work and the clock.
    #[test]
    fn the_first_run_is_owed_a_span_after_the_window_had_work() {
        let created = epoch(1_893_456_000);
        // The clock, and the instant the window's one task was registered at: both after the
        // create, and both behind every occurrence the window's own schedule names.
        let now = created + Duration::from_secs(20);
        let work_from = created + Duration::from_secs(5);
        let lead = FIRST_RUN_LEAD_IN.as_secs();

        // (case, the stated activation, how far after the create the run is owed from — `None` for
        // a run that is not owed)
        let rows: [(&str, Option<&str>, Option<u64>); 7] = [
            ("a window stating no activation at all", None, Some(5 + lead)),
            (
                // "StartDate allows you to delay activation of the maintenance window until the
                // specified future date": a window that is not active yet runs nothing.
                "a window not active yet",
                Some("2030-01-01T00:00:40Z"),
                None,
            ),
            (
                "a window active one second from now",
                Some("2030-01-01T00:00:21Z"),
                None,
            ),
            (
                // The window became active after its work was registered, so the span is counted
                // from that activation rather than from the registration before it.
                "a window activated after its work was registered",
                Some("2030-01-01T00:00:08Z"),
                Some(8 + lead),
            ),
            (
                "a window activated before its work was registered",
                Some("2030-01-01T00:00:02Z"),
                Some(5 + lead),
            ),
            (
                "a window activated at the instant the clock stands at",
                Some("2030-01-01T00:00:20Z"),
                None,
            ),
            (
                // The lead-in has not passed yet, so the window has no run at all: a client
                // reading it is told what is true, that it has not run.
                "a window activated inside the lead-in of its own first run",
                Some("2030-01-01T00:00:19Z"),
                None,
            ),
        ];

        for (case, start_date, expected) in rows {
            let window = super::super::maintenance_windows::MaintenanceWindowRecord {
                window_id: "mw-0123456789abcdef0".to_string(),
                region: "us-west-2".to_string(),
                name: "a-window".to_string(),
                description: None,
                start_date: start_date.map(str::to_string),
                end_date: None,
                schedule: "rate(1 day)".to_string(),
                schedule_timezone: None,
                schedule_offset: None,
                duration: 2,
                cutoff: 1,
                allow_unassociated_targets: false,
                enabled: true,
                client_token: None,
                tags: BTreeMap::new(),
                created_date: created,
                created_sequence: 1,
                modified_date: created,
                version: 1,
            };
            let reported = first_run_owed_at(&window, work_from, now);
            let expected = expected.map(|ahead| created + Duration::from_secs(ahead));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the run to be owed at {expected:?}, got {reported:?}"
            );
        }
    }
}
