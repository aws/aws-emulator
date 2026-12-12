// SPDX-License-Identifier: CC0-1.0

//! The DELIVERY a sent command still owes a node whose agent has not picked it up yet.
//!
//! # What a delivery is, and why one can be outstanding
//!
//! Run Command delivers a document's script to the AGENT in a node's guest, and this emulator
//! performs that script in the guest as the send goes through
//! ([`crate::ops::send_command`]) — the agent is in that guest and the guest is Amazon EC2's
//! own ([`super::guest_execution`]). An agent whose guest has no operating system up yet has
//! taken nothing: a node is a managed node from the instant its instance was launched
//! ([`super::node_registration`], because the agent is part of the machine the launch starts),
//! while the guest it runs in comes up when that service's own clock brings it up. A send that
//! reaches such a node therefore leaves its invocation exactly where Run Command leaves one
//! nothing has reached — "Pending: The command hasn't been sent to the managed node"
//! (`CommandInvocation$StatusDetails`) — with the script it is to run kept beside it
//! ([`super::commands::AwaitedDelivery`]).
//!
//! # Why a read may make the write
//!
//! The agent takes the command once its guest is up, whether or not anybody calls in between:
//! the delivery is owed to the CLOCK, like every other move this store materialises on a read
//! ([`super::association_patch_runs`] is the same arrangement). So the operations that report
//! what a command did take this first, and what it writes is only ever what was already owed:
//! a run that has happened, recorded on the invocation that was waiting for it, with the move
//! off `Pending` owed at the instant the SEND fixed ([`super::commands::AwaitedDelivery::due_at`])
//! rather than at this call, so a deferred delivery cannot report a command as finished
//! earlier than the send did.
//!
//! # Why a read is not the only thing that makes it
//!
//! What the delivery PRODUCES is read somewhere else entirely: the output of a command whose
//! send enabled CloudWatch output is streamed into a log group
//! ([`super::command_cloudwatch_output`]), and a client watching that group calls CloudWatch
//! Logs and nothing of this service. So the send ARMS the deliveries it left owed
//! ([`arm_owed_deliveries`]) for the instants they come due at: the delivery happens on the
//! clock, whichever service the client goes on calling, and a read that gets there first
//! settles it exactly as before.
//!
//! An invocation whose guest is still not up is left waiting, and one whose guest never comes
//! up is not left waiting for ever: the placeholder the send recorded times out at the
//! command's own delivery timeout ("`ExpiresAfter` is calculated based on the total timeout
//! for the overall command", `Command$ExpiresAfter`), which is what reports it as a command
//! that was never delivered.

use std::sync::Arc;
use std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::state::GuestRun;

use super::commands::{InvocationOutcome, MAX_GUEST_DELIVERIES_PER_SEND};
use super::ComAmazonawsSsmAmazonssmState;

/// One delivery a command owes one node: everything the run needs, read while the store's
/// guard was held.
#[derive(Debug, Clone)]
struct OwedDelivery {
    /// The command whose invocation is waiting.
    command_id: String,
    /// The node whose agent has not taken it yet.
    instance_id: String,
    /// The step of the document whose plugin that agent runs.
    plugin_name: String,
    /// The lines it delivers, as ONE script.
    commands: Vec<String>,
    /// The instant the send fixed for the invocation's move off `Pending`.
    due_at: SystemTime,
    /// When the COMMAND itself expires: "`ExpiresAfter` is calculated based on the total
    /// timeout for the overall command" (`Command$ExpiresAfter`,
    /// [`super::commands::CommandRecord::expires_after`]).
    ///
    /// This is the instant an invocation stops waiting for a run whose end never arrives
    /// ([`super::commands::InvocationOutcome::running_until`]) — far later than [`Self::due_at`],
    /// which is only when the move off `Pending` falls due, and already behind a caller that
    /// waited for this run at all.
    undelivered_at: SystemTime,
    /// The CloudWatch Logs log group this command's output is streamed into, for a send that
    /// enabled CloudWatch output ([`super::command_cloudwatch_output::log_group`]); `None`
    /// for one that enabled none.
    log_group: Option<String>,
}

/// Perform every delivery `region`'s commands already owe, so a read of a command reports
/// what the agents in their nodes' guests have run whether or not anybody called.
///
/// Call it with NO guard of this service's store held: each run reaches the store that owns
/// the guest, and the programs one delivery installs in that guest are resolved from several
/// other services' stores ([`super::guest_execution::delivery_in_guest`]).
///
/// Bounded the way a send's own deliveries are ([`MAX_GUEST_DELIVERIES_PER_SEND`]): the work
/// one request can make this process do is the product of the nodes it delivers to and the
/// bound on one run, and this caps the first factor. A delivery past the cap stays owed and is
/// performed by the next read.
pub async fn settle_due_deliveries<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let owed = {
        let store = state.lock();
        owed_deliveries(&store, region)
    };
    if owed.is_empty() {
        return;
    }
    // What the guest PROGRAMS of this one request may spend between them, made once and
    // handed to every delivery of it — the same bound a send's own deliveries share.
    let programs = super::guest_python::ProgramAllowance::for_one_request();
    // Until when THIS call waits for the runs it performs, over every delivery it settles: the
    // span a send waits for its own deliveries in, for the same reason — a script that waits
    // would otherwise hold this read open for as long as it waits
    // ([`super::commands::SEND_WAITS_FOR_DELIVERIES`]). A delivery this call did not get to
    // stays owed for the next read of the command, and one it started and did not see the end
    // of reports its own outcome when that run ends ([`settle_one`]).
    let waits_until = ::std::time::Instant::now() + super::commands::SEND_WAITS_FOR_DELIVERIES;
    for owed in owed {
        // One delivery per node, each performing a bounded run: the yield between them is
        // what keeps the calling handler's task cancellable while they are performed.
        ::tokio::task::yield_now().await;
        let left = waits_until.saturating_duration_since(::std::time::Instant::now());
        if left.is_zero() {
            return;
        }
        let delivery = super::guest_execution::delivery_in_guest(
            &**engine,
            ctx,
            region,
            &owed.instance_id,
            SystemTime::now(),
            &programs,
        );
        settle_one(engine, ctx.callback(), region, &owed, delivery, Some(left)).await;
    }
}

/// Perform ONE owed delivery — the script in the node's guest, with the programs `delivery`
/// installs in it — record what it ran on the invocation that was waiting for it, and stream
/// what it wrote into the command's CloudWatch Logs group.
///
/// The one place a delivery owed to the clock is performed, so the read that materialises one
/// ([`settle_due_deliveries`]) and the task a send arms for one ([`arm_owed_deliveries`]) cannot
/// record or stream it differently. Call it with NO guard of this service's store held.
///
/// `waits_for` is how long the CALLER waits for the run to end, or `None` to wait for its end
/// however long it takes — which is what a task of this process's own does, since no request is
/// held open behind it. A run still going when a caller's wait is spent is one the agent has
/// TAKEN and is performing: the invocation reports the step as running
/// ([`super::commands::InvocationOutcome::running`]) — which is also what takes the delivery off
/// the owed list, so no later read performs the same script a second time — and what the run
/// comes to is recorded on it when it ends ([`record_finishing_deliveries`]).
async fn settle_one<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    owed: &OwedDelivery,
    delivery: super::guest_execution::GuestDelivery,
    waits_for: Option<::std::time::Duration>,
) {
    // The run is synchronous and CPU-bound and is performed with the guard of the store
    // that owns the guest held, so it happens on a BLOCKING thread rather than on a
    // worker of this runtime, exactly as a send's own delivery does.
    let spawned = Arc::clone(engine);
    let node = owed.instance_id.clone();
    let commands = owed.commands.clone();
    let mut running = ::tokio::task::spawn_blocking(move || {
        super::guest_execution::perform_delivery(&*spawned, &node, &commands, delivery)
    });
    let performed = match waits_for {
        None => (&mut running).await,
        Some(waits_for) => match ::tokio::time::timeout(waits_for, &mut running).await {
            Ok(performed) => performed,
            Err(_elapsed) => {
                claim_running_delivery(engine, callback, region, owed, running);
                return;
            }
        },
    };
    // A guest that is still not up has taken nothing, so the delivery stays owed and
    // nothing is written for it: no outcome is reported for a run that did not happen.
    let Some(run) = performed.ok().flatten() else {
        return;
    };
    record_run(engine, callback, region, owed, run, true).await;
}

/// Report the step `owed` delivered as RUNNING on its invocation, and follow `running` for what
/// it comes to — the answer for a run the caller stopped waiting for.
///
/// Recording the run as taken is what takes this delivery off the owed list
/// ([`owed_deliveries`] walks the invocations still waiting for their agent), so the script is
/// never performed a second time by a later read while this one is still going. An invocation
/// another caller settled in the meantime keeps what that caller recorded.
fn claim_running_delivery<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    owed: &OwedDelivery,
    running: ::tokio::task::JoinHandle<Option<GuestRun>>,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    {
        let mut store = state.lock();
        let Some(invocation) = store
            .command_mut(region, &owed.command_id)
            .and_then(|command| command.invocations.get_mut(&owed.instance_id))
        else {
            return;
        };
        if invocation.awaiting.is_none() {
            return;
        }
        invocation.delivered(super::commands::InvocationOutcome::running(
            owed.plugin_name.clone(),
            SystemTime::now(),
            // Where the end of the run never arrives, the invocation stops waiting for it at
            // the command's own delivery timeout, exactly as one no agent took does — never at
            // the instant the move off `Pending` fell due, which this run has already outlasted.
            owed.undelivered_at,
        ));
    }
    record_finishing_deliveries(
        engine,
        callback,
        region,
        vec![FinishingDelivery {
            command_id: owed.command_id.clone(),
            instance_id: owed.instance_id.clone(),
            plugin_name: owed.plugin_name.clone(),
            due_at: owed.due_at,
            log_group: owed.log_group.clone(),
            run: running,
        }],
    );
}

/// Record what ONE delivery's run came to on the invocation it belongs to, and stream what it
/// wrote into the command's CloudWatch Logs group.
///
/// The one place a run performed outside a send is written down, so a delivery the clock owed
/// ([`settle_one`]) and one the send handed over ([`record_finishing_deliveries`]) cannot be
/// recorded or streamed differently. Call it with NO guard of this service's store held.
///
/// `awaited` says the invocation must still be WAITING for its agent to pick the script up for
/// this run to be recorded: that is the guard a delivery owed to the clock needs, because
/// another caller may have settled the same one while the run was being performed and an agent
/// takes one command once. A run the SEND handed over is waiting for no such pick-up — its
/// invocation already reports the step as running — so nothing but a cancel stands between it
/// and the outcome of its own run.
async fn record_run<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    owed: &OwedDelivery,
    run: GuestRun,
    awaited: bool,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let mut run = run;
    // The pieces of what the script wrote that are not on the node yet, read off the run before
    // its streams are moved into the outcome below.
    let staged = ::std::mem::take(&mut run.staged);
    // The record is written with the guard held and the guard ends with this block, so
    // the delivery below — which reaches CloudWatch Logs — holds none.
    let (streaming, owed_writes) = {
        let mut store = state.lock();
        let Some(invocation) = store
            .command_mut(region, &owed.command_id)
            .and_then(|command| command.invocations.get_mut(&owed.instance_id))
        else {
            return;
        };
        if awaited && invocation.awaiting.is_none() {
            return;
        }
        // An invocation a client CANCELLED was terminated before it was completed, so what the
        // step went on to do is no longer what it reports: the cancel stands. What the script
        // had not written on the node yet is dropped with it — the pieces below are simply not
        // kept, so the work the cancel stopped never reaches the node.
        if invocation.cancel_settles_at.is_some() {
            return;
        }
        // When this run ENDS: the instant the SEND fixed, or the end of the run this delivery
        // performed where that stands later.
        let taken_at = SystemTime::now();
        let ends_at = owed
            .due_at
            .max(super::commands::run_finishes_at(taken_at, run.took));
        let outcome = InvocationOutcome {
            plugin_name: owed.plugin_name.clone(),
            output: run.output,
            errors: run.errors,
            output_ends_with_newline: run.output_ends_with_newline,
            errors_end_with_newline: run.errors_end_with_newline,
            response_code: run.status,
            // The instant the SEND fixed, or the end of the run this delivery performed where
            // that stands later: a delivery that was owed does not report the invocation
            // finished before the send said it would be, and a script that waits is still
            // running until that wait is out
            // ([`super::commands::run_finishes_at`]).
            due_at: ends_at,
            // The agent picked the script up now, which is what its move off `Pending` is
            // measured from.
            taken_at,
            delivered: true,
            // The agent picked the script up and ran it, so nothing of this node was withheld.
            withheld: false,
            // This run has ENDED: what it came to is what the invocation reports from here.
            running_until: None,
        };
        // The run this call performed is the one whose output is streamed, so the records
        // to deliver are read off the outcome THIS call recorded — a delivery another
        // caller settled first was left above, and its own call streams it.
        let streaming = owed
            .log_group
            .clone()
            .map(|log_group| (log_group, outcome.clone()));
        invocation.delivered(outcome);
        // ... and what this run has still to write on the node is kept beside the invocation,
        // for the instants the run reaches those pieces at
        // ([`super::command_guest_writes`]).
        let staged = super::command_guest_writes::owed(staged, taken_at, ends_at);
        invocation.staged_writes = staged.clone();
        (streaming, staged)
    };
    // The pieces this run still owes its node are armed for their own instants, with no guard
    // of this store held: what a run writes is read through the node rather than through this
    // service, so nothing of it waits for a later call here.
    super::command_guest_writes::arm_owed_guest_writes(engine, region, &owed_writes);
    // Delivered with NO guard of this store held, the way the send's own deliveries are:
    // the records go in through CloudWatch Logs' own ingest path.
    if let Some((log_group, outcome)) = streaming {
        super::command_cloudwatch_output::streamed(
            callback,
            region,
            &log_group,
            &owed.command_id,
            &owed.instance_id,
            &outcome,
        )
        .await;
    }
}

/// One delivery a SEND left owed, with the delivery its own context resolved for that node's
/// guest — what [`arm_owed_deliveries`] waits for the clock to make due.
pub struct ArmedDelivery {
    /// The command whose invocation is waiting.
    pub command_id: String,
    /// The node whose agent has not taken the script yet.
    pub instance_id: String,
    /// The step of the document whose plugin that agent runs.
    pub plugin_name: String,
    /// The lines it delivers, as ONE script.
    pub commands: Vec<String>,
    /// The instant the send fixed for the invocation's move off `Pending`, which is the
    /// instant this delivery is waited for.
    pub due_at: SystemTime,
    /// When the COMMAND itself expires ([`super::commands::CommandRecord::expires_after`]),
    /// which is where an invocation stops waiting for a run whose end never arrives.
    pub undelivered_at: SystemTime,
    /// The CloudWatch Logs log group the command's output is streamed into, or `None` for a
    /// send that enabled none.
    pub log_group: Option<String>,
    /// What the send resolved to install in that node's guest, built with the SEND's own
    /// context: what the agent is handed was fixed when the command was sent, exactly as the
    /// step and the lines it delivers were ([`super::commands::AwaitedDelivery`]).
    pub delivery: super::guest_execution::GuestDelivery,
}

/// One delivery whose RUN the send did not wait for the end of: the agent took the script and
/// is still performing it, so what it comes to is recorded on the invocation when it ends
/// ([`record_finishing_deliveries`]).
pub struct FinishingDelivery {
    /// The command whose invocation the run belongs to.
    pub command_id: String,
    /// The node whose guest is performing it.
    pub instance_id: String,
    /// The step of the document whose plugin it is performing.
    pub plugin_name: String,
    /// The instant the send fixed for the invocation's move off `Pending`, which the end of the
    /// run cannot stand before ([`super::commands::run_finishes_at`]).
    pub due_at: SystemTime,
    /// The CloudWatch Logs log group the command's output is streamed into, or `None` for a
    /// send that enabled none.
    pub log_group: Option<String>,
    /// The run itself, in flight on the blocking thread the send started it on: it answers what
    /// the guest wrote and the status it ended on, or nothing for a run this process could not
    /// perform at all.
    pub run: ::tokio::task::JoinHandle<Option<GuestRun>>,
}

/// Wait for the runs `finishing` are still performing and record what each came to on its
/// invocation, so a send that answered while a script was still running is followed by the
/// outcome of that script rather than by silence.
///
/// Returns at once: a send answers the status Run Command answers a send with and the agent's
/// run goes on ([`super::commands::SEND_WAITS_FOR_DELIVERIES`]), so the waiting happens in a
/// task of its own. One task per run, because the runs are independent: a node whose script
/// waits for a queue does not hold back the node beside it.
///
/// With no async runtime to wait on there is no task, and the invocation reports the step as
/// running until the command's own delivery timeout, which is where a run nothing reports back
/// leaves it.
pub fn record_finishing_deliveries<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    finishing: Vec<FinishingDelivery>,
) {
    if finishing.is_empty() || ::tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    for delivery in finishing {
        // The place this task holds among the ones waiting on a run, taken before it starts and
        // given back however it ends. Past the ceiling the run is not waited on: the invocation
        // reports the step as running until the command's delivery timeout.
        let Some(place) = Armed::take(&**engine) else {
            ::tracing::warn!(
                region = %region,
                "{MAX_ARMED_DELIVERY_TASKS} command deliveries are already waiting in this \
                 process; what this one's run comes to is not recorded"
            );
            return;
        };
        let engine = Arc::clone(engine);
        let callback = callback.clone();
        let region = region.to_string();
        ::tokio::spawn(async move {
            let _place = place;
            let FinishingDelivery {
                command_id,
                instance_id,
                plugin_name,
                due_at,
                log_group,
                run,
            } = delivery;
            // A run this process could not perform at all, or a thread that ended without
            // answering, reports nothing: the invocation keeps the step it is running until the
            // command's own delivery timeout, exactly as one no agent ever took does.
            let Ok(Some(run)) = run.await else {
                return;
            };
            let owed = OwedDelivery {
                command_id,
                instance_id,
                plugin_name,
                // The lines are not needed again: this run has already been performed.
                commands: Vec::new(),
                due_at,
                // ... and so is the instant an invocation would stop waiting for this run:
                // what it came to is being recorded right here.
                undelivered_at: due_at,
                log_group,
            };
            record_run(&engine, &callback, &region, &owed, run, false).await;
        });
    }
}

/// How many deferred deliveries this process waits on at once.
///
/// The emulator's own guard, NOT an AWS quota, and the same ceiling the other armed work of
/// this crate is held to ([`super::parameter_policies::MAX_ARMED_POLICY_TASKS`]): a client may
/// send as often as it likes, and each send that reached a node whose guest was not up yet arms
/// one task. Past the ceiling nothing is armed and the delivery stays owed for the next read of
/// the command, which is where it was before any of this existed.
pub const MAX_ARMED_DELIVERY_TASKS: usize = 64;

/// The slack a wake adds to the instant it waited for, so the clock is PAST that instant when
/// the delivery is performed rather than a sliver before it.
const DUE_SLACK: ::std::time::Duration = ::std::time::Duration::from_millis(250);

/// Wait for the instants `armed` come due at and perform each delivery then, so a node whose
/// guest was not up when the send reached it has its command taken — and its output streamed —
/// whether or not anybody calls this service again.
///
/// Returns at once: the send has to answer `Pending` while the delivery is still owed, so the
/// deliveries are performed from a task of its own. The task does not stand in for the clock:
/// each delivery is performed at the instant that delivery was already owed at, and a delivery
/// another caller settled first is left alone ([`settle_one`] takes the guard again to check).
/// With no async runtime to spawn onto there is no task, and the deliveries stay owed for the
/// next read of the command ([`settle_due_deliveries`]).
pub fn arm_owed_deliveries<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    armed: Vec<ArmedDelivery>,
) {
    if armed.is_empty() || ::tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    // The place this task holds among the armed ones, taken before it starts and given back
    // however it ends.
    let Some(place) = Armed::take(&**engine) else {
        ::tracing::warn!(
            region = %region,
            "{MAX_ARMED_DELIVERY_TASKS} command deliveries are already waiting in this process; \
             these are performed on the next read of their command"
        );
        return;
    };
    let engine = Arc::clone(engine);
    let callback = callback.clone();
    let region = region.to_string();
    ::tokio::spawn(async move {
        let _place = place;
        for owed in armed {
            // What is LEFT until that instant, read off the clock at this wake: a wait that
            // overran leaves the next one shorter rather than pushing it out.
            let left = owed
                .due_at
                .duration_since(SystemTime::now())
                .unwrap_or_default();
            ::tokio::time::sleep(left.saturating_add(DUE_SLACK)).await;
            let ArmedDelivery {
                command_id,
                instance_id,
                plugin_name,
                commands,
                due_at,
                undelivered_at,
                log_group,
                delivery,
            } = owed;
            let owed = OwedDelivery {
                command_id,
                instance_id,
                plugin_name,
                commands,
                due_at,
                undelivered_at,
                log_group,
            };
            settle_one(&engine, &callback, &region, &owed, delivery, None).await;
        }
    });
}

/// One armed task's place in [`MAX_ARMED_DELIVERY_TASKS`], given back however the task that
/// holds it ends — including one dropped at runtime shutdown or unwound by a panic, which a
/// trailing statement would leak.
///
/// The one ceiling the armed work of this crate's Run Command path shares, so a task waiting
/// for the writes a run still owes its node ([`super::command_guest_writes`]) is counted beside
/// the deliveries rather than against a second ceiling of its own.
pub(super) struct Armed {
    /// The store the count is held on, so the place is given back to the one that took it.
    state: ::engine::ServiceState<ComAmazonawsSsmAmazonssmState>,
}

impl Armed {
    /// Take one place, or `None` when this process already holds
    /// [`MAX_ARMED_DELIVERY_TASKS`] of them.
    ///
    /// Counted BEFORE the task starts, so two sends arriving together cannot each see a free
    /// place.
    pub(super) fn take<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        let state = super::service_state(engine)?;
        {
            let mut store = state.lock();
            if store.armed_delivery_tasks >= MAX_ARMED_DELIVERY_TASKS {
                return None;
            }
            store.armed_delivery_tasks = store.armed_delivery_tasks.saturating_add(1);
        }
        Some(Self { state })
    }
}

impl Drop for Armed {
    fn drop(&mut self) {
        let mut store = self.state.lock();
        store.armed_delivery_tasks = store.armed_delivery_tasks.saturating_sub(1);
    }
}

/// Every delivery `region`'s commands owe: one per invocation whose node's agent has not
/// picked the script up yet and whose invocation has not been cancelled or finished since.
///
/// A READ of the store, so the walk that writes above takes the guard again rather than
/// holding one while it reaches another service's state.
fn owed_deliveries(store: &ComAmazonawsSsmAmazonssmState, region: &str) -> Vec<OwedDelivery> {
    store
        .commands_in_region(region)
        .flat_map(|(command_id, command)| {
            command
                .invocations
                .values()
                .filter(|invocation| invocation.cancel_settles_at.is_none())
                .filter_map(|invocation| {
                    let awaited = invocation.awaiting.as_ref()?;
                    Some(OwedDelivery {
                        command_id: command_id.to_string(),
                        instance_id: invocation.instance_id.clone(),
                        plugin_name: awaited.plugin_name.clone(),
                        commands: awaited.commands.clone(),
                        due_at: awaited.due_at,
                        undelivered_at: command.expires_after(),
                        log_group: super::command_cloudwatch_output::log_group(
                            command.cloud_watch_output_config.as_ref(),
                            command.document(),
                        ),
                    })
                })
                .collect::<Vec<OwedDelivery>>()
        })
        .take(MAX_GUEST_DELIVERIES_PER_SEND)
        .collect()
}
