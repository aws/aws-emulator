// SPDX-License-Identifier: CC0-1.0

//! The step actions a HOST run performs: the Amazon Web Services API call an
//! `aws:executeAwsApi` step makes, the property an `aws:assertAwsResourceProperty` step
//! asserts and an `aws:waitForAwsResourceProperty` step waits for, and the script an
//! `aws:executeScript` step runs.
//!
//! The walk in [`super`] is pure computation under this store's lock, so the actions whose
//! work is neither — three of them dispatch a request into this emulator, one runs
//! caller-supplied code — cannot happen there. The walk resolves such a step's inputs and
//! PARKS at it ([`super::HostAction`]); this module is what then runs it, with no guard
//! held, and records what it came to ([`super::AutomationExecutionRecord::record_host_action`]).
//!
//! # When a parked step runs
//!
//! The instant the walk reached it, on the service's own CLOCK — not inside whatever request
//! comes next. Running such a step dispatches a call into this emulator or runs
//! caller-supplied code, and a report held open for that work would answer its caller in the
//! span the work takes rather than in the span a read takes, so the runs are performed by the
//! in-process clock this store runs
//! ([`crate::state::automation_bus_events::drive_automation_event_clock`]), which wakes often
//! enough to pick a parked step up as soon as the walk parks at it. Every operation that
//! reports or signals an automation makes sure such a clock is RUNNING and then answers from
//! what the clock has already materialised — exactly as the walk itself is materialised before
//! a read reports it, and beside the sibling drive of the one action whose work is another
//! service's ([`super::instance_state::drive_due`], which those same operations call because
//! only a call can learn what that service has reached). A client watching what a runbook DOES
//! — the resource a step writes, the rule its status change reaches — calls nothing of this
//! service at all, which is the same reason the clock owns these runs: an execution progresses
//! whether or not anybody reads it. What ONE pass performs is bounded three ways, so the work
//! does not grow with what the Region holds: it performs the owed runs of the executions the
//! pass is ABOUT, at most [`MAX_ACTIONS_PER_CALL`] of them, and only while it has
//! [`ACTIONS_CALL_CEILING`] left; the rest stay owed for the next pass. One action's own run
//! is bounded beside those by what is LEFT of the step's own `timeoutSeconds` window
//! ([`within`]): a step is not run past the window the runbook gave it. A step one pass TOOK is
//! not taken by another until that pass has recorded it or its claim has lapsed
//! ([`super::ACTION_CLAIM_LEASE`]), so one step's action runs once. A step a pass RAN and left
//! parked — a wait whose property is not at a desired value yet, a script that waited for an
//! interpreter and got none — is owed another run rather than one more inside the same pass, so
//! the pass passes over it and goes on to the runs the Region's OTHER executions are owed:
//! being owed another read is not what decides any other execution's work. Across PASSES the
//! same reading is what spreads the runs: the step run longest ago is taken first, and one
//! nothing has run at all ahead of every step that has been
//! ([`super::HostAction::ran_at`]), so a Region holding more parked steps than one pass may run
//! comes round to each of them.
//!
//! A step's own call is dispatched back into this same emulator, so it may reach an operation
//! that performs owed runs itself. That nesting is bounded by the framework's own callback
//! recursion limit, and by the claim above: a step another caller is running is not taken
//! again, so no run performs its own step.
//!
//! # What runs it
//!
//! Neither engine is this crate's:
//!
//! * the API call is dispatched through the ONE generic in-process AWS API seam this
//!   workspace has (the Lambda service crate's `state::execution::aws_api`), which builds
//!   the request the called service's own protocol describes, signs it as the role the
//!   automation runs as, and hands it to this same emulator over the framework's in-process
//!   callback. No socket is opened and nothing outside this process is reachable from it —
//!   and the property an assertion and a wait read is read through the same seam, by the API
//!   the step itself names ([`property_step`]);
//! * the script is run by the ONE contained Python interpreter this workspace embeds (that
//!   same crate's `state::execution::python`), on a thread of its own, with the AWS SDK
//!   modules that runtime supplies on the import path.
//!
//! Every bound and every containment of a script's run is that engine's, in host code no
//! script can reach: the native modules it never registers, the in-memory operating-system
//! modules it supplies instead, and the deadline, step, memory, recursion and output
//! ceilings a run is given ([`script_budget`]). What this module adds is how much of ONE
//! AUTOMATION's work a run may be: how long one action may take ([`ACTION_CEILING`]), how
//! many scripts run at once ([`MAX_CONCURRENT_SCRIPTS`]), and how large a script and a
//! payload one step may carry.
//!
//! Nothing here is synthesised. A step's `Outputs` are selected out of what the API or the
//! script really answered ([`selectors`]), and an action this module cannot run reports the
//! step as failed rather than as having produced anything.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, Instant, SystemTime};

use ::serde_json::{Map, Value};

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    function_sdk_access, AwsAccess, ENVIRONMENT_BUILD_SPAN, INIT_PHASE_LIMIT,
};

/// The name the session of an execution's `AutomationAssumeRole` is opened under: the fixed
/// prefix `Automation-` followed by the execution's own `AutomationExecutionId`.
///
/// RECORDED BEHAVIOUR: a parameter a role-run step writes reports `LastModifiedUser`
/// `arn:aws:sts::<account>:assumed-role/<role name>/Automation-<AutomationExecutionId>`. The
/// prefix is what makes a write an automation performed tellable from one a human made — it
/// is the session name `aws:PrincipalArn` conditions and audit queries are written against —
/// so it is fixed text here and the id is the execution's own.
fn assume_role_session_name(execution_id: &str) -> String {
    format!("{AUTOMATION_SESSION_NAME_PREFIX}{execution_id}")
}

/// The fixed text [`assume_role_session_name`] opens an execution's session with.
const AUTOMATION_SESSION_NAME_PREFIX: &str = "Automation-";

/// The API call an `aws:executeAwsApi` step makes.
pub mod aws_api_step;

/// The resources an `aws:createTags` step tags, in the service that owns each of them.
pub mod create_tags_step;

/// The command an `aws:runCommand` step sends to the managed nodes it names.
pub mod run_command_step;

/// The property an `aws:assertAwsResourceProperty` step asserts and an
/// `aws:waitForAwsResourceProperty` step waits for.
pub mod property_step;

/// The script an `aws:executeScript` step runs.
pub mod script_step;

/// The values a step's declared `outputs` select out of what its action answered.
pub mod selectors;

/// How long ONE in-process API call an `aws:executeAwsApi` step makes may take, from the
/// instant this emulator begins it.
///
/// CHOSEN, not an AWS duration: a step's own `timeoutSeconds` is the runbook's, and a
/// request of this emulator cannot be held open for a span a document chose. This is the
/// span one such call is given; a SCRIPT run is bounded by its own spans instead
/// ([`SCRIPT_PERMIT_WAIT`] waiting for an interpreter, then [`SCRIPT_HOST_WAIT`] for the
/// thread it runs on), which are stated there.
pub const ACTION_CEILING: Duration = Duration::from_secs(10);

/// How many parked steps ONE call performs.
///
/// CHOSEN: a call that finds several executions parked performs this many and leaves the
/// rest to the next call, so no single request can be made to run an unbounded number of
/// steps.
pub const MAX_ACTIONS_PER_CALL: usize = 8;

/// How long ONE call spends performing parked steps before it leaves the rest to the next
/// call.
///
/// CHOSEN: the ceiling on what the CLOCK's own pass costs, beside the ceiling on what one
/// step's own run costs ([`ACTION_CEILING`] for a call, [`SCRIPT_HOST_WAIT`] for a script). A
/// further step is STARTED only while the pass has this span left, so the worst case a pass
/// takes is this span plus ONE action's own — a pass that has already spent it answers rather
/// than beginning another run.
pub const ACTIONS_CALL_CEILING: Duration = Duration::from_secs(30);

/// How long a pass made by a CALL that reports an execution spends performing that
/// execution's parked steps, which is shorter than the clock's own
/// ([`ACTIONS_CALL_CEILING`]).
///
/// CHOSEN: a report performs the runs that answer inside ONE call's own ceiling
/// ([`REPORT_PERFORMED_ACTIONS`]), and the whole pass is given that same span — so the worst
/// case a client polling for a status waits is one action's ceiling for the pass plus the one
/// action that was already running when it was reached, rather than the span the clock's own
/// pass may take. An in-process call of this emulator answers in milliseconds, so a runbook of
/// several API steps is carried in one pass well inside it.
pub const ACTIONS_REPORT_CEILING: Duration = ACTION_CEILING;

/// How many automation scripts run at once in this process.
///
/// CHOSEN: a script runs per parked step, so without this the bounds below would be
/// multiplied by the number of automations an account starts. Two scripts run at a time and
/// the rest wait for a permit.
pub const MAX_CONCURRENT_SCRIPTS: usize = 2;

/// How long a parked step waits for one of [`MAX_CONCURRENT_SCRIPTS`], at most.
///
/// CHOSEN: the wait is bounded, so the call answers either way. A step that waited the whole
/// wait has not been run at all: it stays parked, so a later call runs it rather than this
/// one recording an outcome nothing produced.
pub const SCRIPT_PERMIT_WAIT: Duration = Duration::from_secs(5);

/// The permits [`MAX_CONCURRENT_SCRIPTS`] hands out, for the whole process.
///
/// Held as an owned permit MOVED INTO the thread that runs the script, so it is given back
/// when that thread really ends — including a run the caller has already given up waiting
/// for, which would otherwise take this bound past its count while its thread was still
/// going.
static SCRIPT_PERMITS: ::std::sync::LazyLock<::std::sync::Arc<::tokio::sync::Semaphore>> =
    ::std::sync::LazyLock::new(|| {
        ::std::sync::Arc::new(::tokio::sync::Semaphore::new(MAX_CONCURRENT_SCRIPTS))
    });

/// The longest ONE script may run in the RUN'S OWN time.
///
/// CHOSEN, not an AWS duration: the execution happens inside the call that performs it, so
/// this is the span this emulator gives a script. It is a span of the RUN's own time rather
/// than of this host's: it is read against a clock the run itself drives
/// ([`SCRIPT_CLOCK_TICK`]) and spent by the waits the script asks for, so what a step comes
/// to rest in is the same on an idle host and on a loaded one. What the run may take of THIS
/// host is bounded beside it ([`SCRIPT_HOST_CEILING`]).
pub const SCRIPT_RUN_CEILING: Duration = Duration::from_secs(5);

/// How far ONE reading of a script run's clock moves it.
///
/// The span a script's run may last ([`SCRIPT_RUN_CEILING`]) is spent by what the RUN does,
/// and a traced event is one of those. The tick is sized so that the whole step budget
/// ([`MAX_SCRIPT_STEPS`]) spends well under that span — which is what leaves a script that
/// computes without end to be answered by the step budget, a count of its OWN work, and
/// leaves the span itself for the waits a script asks for.
pub const SCRIPT_CLOCK_TICK: Duration = Duration::from_nanos(100);

/// How much of THIS HOST's own time ONE script run may take, past which the engine stops it
/// whatever its own clock reads.
///
/// CHOSEN: the span above is the RUN's own time, so it bounds no CPU of this host — a script
/// spending traced events, or sitting in one long native call that delivers none, would hold
/// a thread of this process for as long as the host took over it. This is the bound that
/// stops it, read from this host's own clock at every traced event and from the host's own
/// watch over the run.
///
/// It covers EVERY span the engine spends on one run beside the script's own: the interpreter
/// it builds before a line of the script is read ([`ENVIRONMENT_BUILD_SPAN`]) and the imports
/// the script's own first lines make in it ([`INIT_PHASE_LIMIT`]). The engine charges neither
/// to the run — it judges the build against a deadline of its own and the init phase against
/// the run's own clock — while this ceiling is read from before the build begins, so a ceiling
/// under that sum would stop a script this emulator had not finished standing an interpreter
/// up for, on a host running every other suite of a build beside it and never on an idle one.
/// A script that FINISHED must be reported on what it came to rather than on this host's load.
pub const SCRIPT_HOST_CEILING: Duration = ENVIRONMENT_BUILD_SPAN
    .saturating_add(INIT_PHASE_LIMIT)
    .saturating_add(SCRIPT_RUN_CEILING);

/// How long the call that performs one script waits for the thread it runs on.
///
/// The host ceiling above plus the grace the engine's own stop needs to land: the stop is
/// latched by the host and RAISED at the next traced event the interpreter delivers, so a
/// thread the engine has stopped answers a moment after the ceiling rather than at it. A
/// thread that has still not answered by then is one this emulator gave up on, and the step
/// says so.
pub const SCRIPT_HOST_WAIT: Duration = SCRIPT_HOST_CEILING.saturating_add(SCRIPT_STOP_GRACE);

/// How long the engine's own stop is given to land, once the host ceiling has latched it.
pub const SCRIPT_STOP_GRACE: Duration = Duration::from_secs(5);

/// How many traced events one script may execute.
///
/// CHOSEN: large enough for any script a runbook computes a value with — the frozen standard
/// library's own import chain spends a large share of it before the script's first line —
/// and far below what the span the run's clock gives it allows for, so a script that loops
/// without end is answered by THIS budget rather than by a clock. It is a count of the
/// script's OWN work, so it is the same count on an idle host and on a loaded one.
pub const MAX_SCRIPT_STEPS: u64 = 2_000_000;

/// How much memory one script may add to this process. CHOSEN, for the same reason.
const MAX_SCRIPT_MEMORY_BYTES: u64 = 256 * 1024 * 1024;

/// How much one script may write to the `/tmp` of the environment it runs in. CHOSEN, for the
/// same reason: that directory is a disk on a real instance and is held in this process's
/// memory here, so what one run leaves there is bounded like everything else it holds.
const MAX_SCRIPT_SCRATCH_BYTES: u64 = 256 * 1024 * 1024;

/// How deep one script may recurse. The interpreter's own default is below what the frozen
/// standard library's import chain needs, so this is the limit a run is given; the call that
/// would raise it is taken away by the engine before any script code runs.
const MAX_SCRIPT_RECURSION: usize = 2_000;

/// How much of a script's output is kept.
///
/// It reaches no response — a step reports its declared outputs, not what its script
/// printed — so this only bounds what one run holds in memory.
const MAX_SCRIPT_LOG_BYTES: usize = 64 * 1024;

/// How large a value one script may answer with, which is what its outputs are selected out
/// of.
const MAX_SCRIPT_ANSWER_BYTES: usize = 256 * 1024;

/// The stack a script's thread is given: well above the interpreter's clamped recursion
/// limit, so deep recursion in a script ends that run with the interpreter's own
/// `RecursionError` rather than touching the thread's guard page.
const SCRIPT_STACK_BYTES: usize = 16 * 1024 * 1024;

/// What one script run may spend.
#[must_use]
pub fn script_budget() -> ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::Budget
{
    ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::Budget {
        wall_clock: SCRIPT_RUN_CEILING,
        steps: MAX_SCRIPT_STEPS,
        memory_bytes: MAX_SCRIPT_MEMORY_BYTES,
        ephemeral_bytes: MAX_SCRIPT_SCRATCH_BYTES,
        log_bytes: MAX_SCRIPT_LOG_BYTES,
        response_bytes: MAX_SCRIPT_ANSWER_BYTES,
        recursion_limit: MAX_SCRIPT_RECURSION,
    }
}

/// ONE host run a caller has TAKEN: which step of which execution, and everything running
/// its action takes.
///
/// Copied out from under the store lock, because the run happens with no guard held.
#[derive(Debug, Clone)]
pub struct ClaimedAction {
    /// The execution the step belongs to.
    pub execution_id: String,
    /// The Region that execution runs in, which is the Region its call is made in.
    pub region: String,
    /// Which step of the execution, by index into its own step records.
    pub step_index: usize,
    /// The step's name, as the runbook declares it.
    pub step_name: String,
    /// The step's action ([`super::HOST_RUN_ACTIONS`]).
    pub action: String,
    /// The step's `inputs`, as the walk resolved them.
    pub inputs: Map<String, Value>,
    /// The outputs the step declares it produces.
    pub outputs: Vec<super::runbook::StepOutput>,
    /// The role the automation runs as ([`super::ASSUME_ROLE_PARAMETER`]), which is the
    /// identity its call is signed as and its script's own calls are made as; `None` where
    /// the runbook declares none.
    pub assume_role: Option<String>,
    /// The principal the execution was STARTED by (`AutomationExecution$ExecutedBy`), which is
    /// the identity its steps act as where it declares no assume role of its own
    /// ([`sdk_access`]).
    pub started_by: String,
    /// The instant the step's own `timeoutSeconds` window closes at, for a step that
    /// declares one: what is LEFT of it is all the time this run is given
    /// ([`within`]), because a step is not run past the window the runbook gave
    /// it. `None` for a step that declares no timeout, which is given the action's own
    /// ceiling.
    pub closes_at: Option<SystemTime>,
}

/// How long a host run of one step is given: the action's own ceiling, cut short by what is
/// left of the step's own `timeoutSeconds` window.
///
/// A step the runbook gave a window is not run past it: the call answers at the window's end
/// and the step is reported as having outlived it
/// ([`super::AutomationExecutionRecord::time_out_step`]) rather than the request being held
/// open for the whole of what one action may take.
pub(crate) fn within(claimed: &ClaimedAction, ceiling: Duration) -> Duration {
    match claimed.closes_at {
        None => ceiling,
        Some(closes) => closes
            .duration_since(SystemTime::now())
            .unwrap_or_default()
            .min(ceiling),
    }
}

/// Whether the step's own `timeoutSeconds` window has already closed, which is what tells a
/// run that did not finish in the span it was given from one that outlived the step itself.
pub(crate) fn window_closed(claimed: &ClaimedAction) -> bool {
    claimed
        .closes_at
        .is_some_and(|closes| closes <= SystemTime::now())
}

/// What one host run came to.
#[derive(Debug, Clone)]
pub enum ActionOutcome {
    /// The action ran and produced the step's declared outputs.
    Succeeded(BTreeMap<String, Vec<String>>),
    /// The action did not run, or ran and failed: this is why, as the step's
    /// `FailureMessage`.
    Failed(String),
    /// The API the step INVOKED REFUSED the call: the step failed while that call was being
    /// made, and what it carries is the refusal as the SDK the action calls through renders it
    /// ([`aws_api_step::client_error`]) — which is the one thing the step's `FailureDetails`
    /// then report (`super::StepFailure::verification`).
    Refused(String),
    /// The call the step made was ANSWERED and the property the step asserted was not at a
    /// value it accepts: what did not hold is the condition the step verifies. This is how the
    /// mismatch reads, reported in the same place a refusal is
    /// (`super::StepFailure::verification`).
    Verification(String),
    /// Nothing about the action was established: this emulator had no interpreter free for
    /// it, or the property a wait is waiting for is not there yet. The step stays PARKED and
    /// a later call runs it, so no outcome is recorded for work nothing performed; the
    /// string is what that was, for the log.
    NotRun(String),
}

/// The actions a CALL that reports an execution may perform itself, rather than leaving to the
/// service's own clock.
///
/// Each of these makes ONE call of this emulator and answers inside that call's own ceiling
/// ([`ACTION_CEILING`]), so a report that performs them is held open for the span its own pass
/// is given ([`ACTIONS_REPORT_CEILING`]) and one such call, and no longer. The two left out are
/// the ones whose span is somebody else's: a script runs for as long as an interpreter takes to
/// stand up and run it ([`SCRIPT_HOST_WAIT`]) and a command step waits for the nodes the command
/// was sent to — neither is a span a client polling for a status may be held for, so those stay
/// the clock's alone.
pub const REPORT_PERFORMED_ACTIONS: &[&str] = &[
    super::ACTION_EXECUTE_AWS_API,
    super::ACTION_ASSERT_PROPERTY,
    super::ACTION_WAIT_FOR_PROPERTY,
    create_tags_step::ACTION_CREATE_TAGS,
];

/// Perform what `region`'s automation executions are owed at this instant: every step the
/// walk has parked at, in turn, bounded by [`MAX_ACTIONS_PER_CALL`] and by the span this pass
/// is given ([`ACTIONS_CALL_CEILING`] for the clock's own, [`ACTIONS_REPORT_CEILING`] for a
/// report's).
///
/// `about` narrows what this pass performs to one execution and the children a rate-controlled
/// one runs; `None` is every execution of the Region, which is what the clock's own pass is
/// about.
///
/// `performable` narrows it to the steps whose ACTION this caller performs at all: the clock
/// passes `None` and performs every parked step, while a call that reports ONE execution passes
/// [`REPORT_PERFORMED_ACTIONS`] — the runs that answer inside one call's own ceiling — and is
/// held to the shorter pass ceiling besides.
///
/// Both the in-process CLOCK ([`crate::state::automation_bus_events`]) and the call that reports
/// an execution reach this: the runs are owed from the instant the walk parked the step,
/// whoever calls next, and an execution must not sit at a parked step because no clock is
/// carrying it. The store's guard is not held across a run — the lock is taken to claim a step
/// and again to record what its run came to.
pub async fn advance_automation_actions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    about: Option<&str>,
    clock: Option<u64>,
    performable: Option<&[&str]>,
) {
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    let began = Instant::now();
    // What the whole pass may spend: the clock's own span, and the shorter one a REPORT is
    // given, because a client polling for a status waits for it.
    let pass_ceiling = if performable.is_some() {
        ACTIONS_REPORT_CEILING
    } else {
        ACTIONS_CALL_CEILING
    };
    // The steps this pass has already found PARKED, as (execution, step index): a step
    // nothing could be established about stays owed its run, so the pass goes on to the next
    // execution's step instead of taking the same one again. Without this, one execution
    // parked on a wait its resource never satisfies would be the only step every pass ever
    // claims, and every OTHER execution of the Region would stand still until its own
    // timeoutSeconds ended it.
    let mut parked_here: Vec<(String, usize)> = Vec::new();
    for _ in 0..MAX_ACTIONS_PER_CALL {
        if began.elapsed() >= pass_ceiling {
            return;
        }
        let claimed = {
            let now = SystemTime::now();
            let mut store = state.lock();
            // Everything the clock already owed at `now` is materialised first, because
            // what the walk has reached is what decides whether a step is parked at all.
            store.materialize_due(now);
            // A run is the one thing this pass spends a span of its own on, so the clock
            // records a HEARTBEAT before it begins one: a clock that recorded nothing while
            // it waited for a run would be taken for one that ended, and aborted where it
            // stands with the step it had taken left claimed and nothing recorded for it
            // (`crate::state::automation_bus_events`). A pass whose claim another clock has
            // taken over stands down here instead of performing one more run beside it.
            if clock
                .is_some_and(|generation| !store.automation_clock_still_held(generation, now))
            {
                return;
            }
            store.claim_automation_action(region, about, now, &parked_here, performable)
        };
        let Some(claimed) = claimed else {
            return;
        };
        let outcome = run_action(engine, ctx, region, &claimed).await;
        // A step nothing could be run for stays parked, so this pass does not take it again:
        // the next call to reach the execution runs it, and this one goes on to whatever
        // other step is owed one.
        let parked = matches!(outcome, ActionOutcome::NotRun(_));
        if parked {
            parked_here.push((claimed.execution_id.clone(), claimed.step_index));
        }
        // What this call did to the execution, as the one record of a step's action having
        // been performed: the ids and the action, all of them this store's own or the
        // runbook's, and nothing of the answer or the script.
        ::tracing::debug!(
            region = %claimed.region,
            execution = %claimed.execution_id,
            step = %claimed.step_name,
            action = %claimed.action,
            outcome = match &outcome {
                ActionOutcome::Succeeded(_) => "succeeded",
                ActionOutcome::Failed(_) => "failed",
                ActionOutcome::Refused(_) => "was refused the call it invoked",
                ActionOutcome::Verification(_) => "came to a verification failure",
                ActionOutcome::NotRun(_) => "stays owed its run",
            },
            "an automation step's action was performed"
        );
        let now = SystemTime::now();
        let still_held = {
            let mut store = state.lock();
            // The run is over, so the heartbeat above is recorded again before the outcome is
            // taken down: what the run came to is this pass's to record even where another
            // clock has since taken the claim over.
            let still_held = clock
                .is_none_or(|generation| store.automation_clock_still_held(generation, now));
            store.record_automation_action(&claimed, outcome, now);
            still_held
        };
        // A pass whose claim has moved stops here rather than beginning another run beside the
        // clock that took it. A step that stays PARKED does not stop the pass: it is skipped
        // from here on ([`parked_here`]) and the next step owed a run is taken.
        if !still_held {
            return;
        }
    }
}

/// Run ONE claimed step and answer what it came to.
async fn run_action<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    claimed: &ClaimedAction,
) -> ActionOutcome {
    let access = sdk_access(engine, ctx, region, claimed);
    match claimed.action.as_str() {
        super::ACTION_EXECUTE_AWS_API => aws_api_step::run(claimed, access.as_ref()).await,
        super::ACTION_EXECUTE_SCRIPT => script_step::run(claimed, access).await,
        create_tags_step::ACTION_CREATE_TAGS => {
            create_tags_step::run(claimed, access.as_ref()).await
        }
        run_command_step::ACTION_RUN_COMMAND => {
            run_command_step::run(claimed, access.as_ref()).await
        }
        super::ACTION_ASSERT_PROPERTY => {
            property_step::run(claimed, access.as_ref(), false).await
        }
        super::ACTION_WAIT_FOR_PROPERTY => {
            property_step::run(claimed, access.as_ref(), true).await
        }
        // Nothing else is parked, so nothing else can reach this; a step that did would be
        // reported as the step whose action nothing ran, as the walk reports every other
        // action it does not run.
        action => ActionOutcome::Failed(format!(
            "The {action} action of step {} runs where this emulator does not reach, so nothing \
             ran for this step",
            claimed.step_name
        )),
    }
}

/// The seam this step's work reaches the rest of this emulator through: the in-process
/// callback, signing every call as the session of the role the automation runs as.
///
/// That session is opened under the name Systems Manager Automation opens one under —
/// [`assume_role_session_name`] — so a write the step makes is attributed to the EXECUTION
/// that made it rather than to the role alone.
///
/// An automation whose runbook declares no `AutomationAssumeRole` runs as the principal that
/// STARTED it: the role is "(Optional) The ARN of the role that allows Automation to perform
/// the actions on your behalf", as every published runbook's own parameter description has it
/// ([`crate::state::published_automation_runbooks`]), and Automation documents that an execution
/// naming none runs with the permissions of whoever started it. So where the start was made as a
/// ROLE of this account — another service's dispatch acting as the role it runs work under, a
/// maintenance window's own task dispatch among them — the step acts as a session of that role,
/// opened under the same name ([`assume_role_session_name`]); a start made by an identity that
/// is no role of this account has none to open, and its calls are signed with the credential the
/// framework hands this emulator's handlers, as every other in-process call between two emulated
/// services is. `None` where there is no seam at all, which is a step that reports the call it
/// could not make.
fn sdk_access<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    claimed: &ClaimedAction,
) -> Option<AwsAccess> {
    let acting_as = claimed.assume_role.clone().or_else(|| {
        crate::state::identity_authorization::role_behind(engine, &claimed.started_by)
    });
    match acting_as {
        Some(role) => function_sdk_access(
            engine,
            ctx,
            region,
            &role,
            &assume_role_session_name(&claimed.execution_id),
        ),
        None => AwsAccess::new(ctx.callback().clone(), region)
            .map(|access| access.addressed_at(ctx.endpoint())),
    }
}

/// A non-empty text input of a step, by member name.
pub(crate) fn text_input(inputs: &Map<String, Value>, member: &str) -> Option<String> {
    inputs
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The input document ONE call of an action that carries ANOTHER API's parameters travels
/// with: everything the step declared besides `action_inputs`, the action's own, stated as the
/// called API's own model declares each member.
///
/// A runbook's step inputs are the TEXT its document carries — a `{{ … }}` reference resolves
/// to the text of what the execution holds for it — while the API the step names declares
/// every member of its request as a TYPE. So a step that writes the text of a truth for a
/// member that API declares a boolean, the text of a number for one it declares a number, or
/// ONE value for one it declares a list is calling that API with those values, and this is
/// where each is stated as the type that API declares
/// (`::service_com_amazonaws_lambda_awsgirapiservice::state::execution::typed_inputs`, the one
/// reading of a called service's own model this workspace holds — the same place the rest of
/// the client half of such a call is done). A value that reading cannot place travels exactly
/// as the runbook wrote it, for the called API to judge.
pub(crate) fn called_api_document(
    inputs: &Map<String, Value>,
    action_inputs: &[&str],
    service: &str,
    api: &str,
) -> String {
    let mut parameters = Map::new();
    for (member, value) in inputs {
        if !action_inputs.contains(&member.as_str()) {
            parameters.insert(member.clone(), value.clone());
        }
    }
    let body = Value::Object(parameters).to_string();
    ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::typed_inputs::as_the_api_declares(
        service, api, &body,
    )
    .unwrap_or(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a bound on how much of THIS HOST's own time one run of caller-supplied code may
    /// take covers every span the engine spends on that run — the interpreter it builds before
    /// a line of the script is read and the script's own imports read in it, neither of which
    /// the engine charges to the run — beside the whole span the script itself is given, and
    /// the wait for the thread the run happens on outlasts that ceiling so the engine's own
    /// stop lands before the caller gives up. A bound under that sum is spent by this
    /// emulator's own setting-up, so the same script answers on an idle host and is reported as
    /// one this emulator gave up on when the host is loaded.
    ///
    /// The spans the engine itself spends are read from the engine's own published constants
    /// rather than from this module's composition of them.
    #[test]
    fn the_script_host_bounds_cover_the_engine_spans_of_one_run() {
        let case = "the script of an aws:executeScript step";
        let engine_spans = ENVIRONMENT_BUILD_SPAN
            .saturating_add(INIT_PHASE_LIMIT)
            .saturating_add(SCRIPT_RUN_CEILING);
        assert!(
            SCRIPT_HOST_CEILING >= engine_spans,
            "case {case:?}: expected a host ceiling of at least {engine_spans:?} — the \
             interpreter the engine builds ({ENVIRONMENT_BUILD_SPAN:?}), the script's own \
             imports ({INIT_PHASE_LIMIT:?}) and the span the script is given \
             ({SCRIPT_RUN_CEILING:?}) — got {SCRIPT_HOST_CEILING:?}"
        );
        assert!(
            SCRIPT_HOST_WAIT > SCRIPT_HOST_CEILING,
            "case {case:?}: expected the wait for the run's thread to outlast the host ceiling \
             {SCRIPT_HOST_CEILING:?}, got {SCRIPT_HOST_WAIT:?}"
        );
    }
}
