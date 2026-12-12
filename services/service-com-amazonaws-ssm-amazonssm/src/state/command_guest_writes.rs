// SPDX-License-Identifier: CC0-1.0

//! The WRITES a command's run still owes the node it is running on.
//!
//! # Why a run's writes are not one event
//!
//! A Run Command invocation is the document's script PERFORMED in the node's guest
//! ([`super::guest_execution`]), and the time a script's `sleep` states is the time the run
//! TOOK: "the sleep utility shall suspend execution for at least the integral number of
//! seconds specified by the time operand", read here as the duration the invocation reports
//! ([`super::commands::run_finishes_at`]) — an invocation whose script waits a minute is "In
//! Progress: the command has been sent to the managed node but hasn't reached a terminal
//! state" (`CommandInvocation$StatusDetails`) for that minute, and its exit code and output are
//! only there to read once the run has ended.
//!
//! What the script WRITES on the node follows the same run. A script that writes a file once
//! its wait is over has not written it while that wait is still running: a program of the same
//! node that looks then — the next command a client sends, which is how a client sees the node
//! at all — finds what the script had written by its wait and nothing after it. So the writes
//! of one run arrive in pieces, each owed at the instant the run reaches it
//! ([`::service_com_amazonaws_ec2_amazonec2::state::StagedGuestWrites`], which is what the
//! guest's own session reads off the script's waits).
//!
//! # Why that is what makes a CANCEL reach the work
//!
//! "Attempts to cancel the command specified by the Command ID" (`CancelCommand`) stops work
//! that is still RUNNING. A cancel that only moved the invocation's status to `Cancelled` would
//! leave the node holding everything the script went on to write, which is the opposite of what
//! a client cancels a command for. A piece this store has not applied yet is work the script
//! had not got to, so a cancel drops it ([`super::commands::CommandInvocationRecord::cancel`])
//! and it never reaches the node; what the script had already written stays, because that work
//! was done.
//!
//! # Why a read may make the write
//!
//! The pieces are owed to the CLOCK, like every other move this store materialises on a read
//! ([`super::command_deliveries`] is the same arrangement): the run reaches them whether or not
//! anybody calls. So the operations that report a command take them first, a send takes them
//! before it performs anything in a guest — so what one command does is performed on the node
//! as the one before it left it — and a send that leaves pieces owed ARMS them for their own
//! instants ([`arm_owed_guest_writes`]), because what a run writes is read through the node
//! rather than through this service.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ::service_com_amazonaws_ec2_amazonec2::state as ec2_store;
use ::service_com_amazonaws_ec2_amazonec2::state::StagedGuestWrites;

use super::ComAmazonawsSsmAmazonssmState;

/// One piece of what an invocation's run wrote, with the instant it falls due at.
///
/// The writes themselves are the node's: the paths the piece puts contents at and the paths it
/// takes away, applied through the seams an agent's own write of a machine goes through
/// (`ComAmazonawsEc2Amazonec2State::put_in_instance_guest` and `::remove_in_instance_guest`),
/// so a write another caller made to the same node in the meantime is left where it is unless
/// this piece wrote the same path.
#[derive(Debug, Clone)]
pub struct OwedGuestWrites {
    /// When the run reaches this piece — the instant the agent took the command plus the
    /// stated time the script had taken when it wrote it, and never later than the end of the
    /// run itself.
    pub due_at: SystemTime,
    /// The paths this piece writes, as `(path, contents)`.
    pub written: Vec<(String, String)>,
    /// The paths this piece takes off the node's storage.
    pub removed: Vec<String>,
}

/// How many pieces ONE call applies, leaving the rest to the next call or to the armed task.
///
/// The emulator's own guard, not an AWS quota: each piece costs a write of one node's storage,
/// so what a single request can be made to do is bounded here. A piece whose turn did not come
/// stays owed at its own instant, so nothing is lost and nothing lands early.
pub const MAX_GUEST_WRITES_SETTLED_PER_CALL: usize = 64;

/// The slack a wake adds to the instant it waited for, so the clock is PAST that instant when
/// the piece is applied rather than a sliver before it.
const DUE_SLACK: Duration = Duration::from_millis(250);

/// What the run of one invocation still owes its node: the pieces `staged` holds, each at the
/// instant the run reaches it.
///
/// `taken_at` is the instant the node's agent took the command — what the stated times of the
/// script's waits are measured from — and `ends_at` is where the run itself ends
/// ([`super::commands::run_finishes_at`]), which no piece of it falls due after.
#[must_use]
pub fn owed(
    staged: Vec<StagedGuestWrites>,
    taken_at: SystemTime,
    ends_at: SystemTime,
) -> Vec<OwedGuestWrites> {
    staged
        .into_iter()
        .map(|piece| OwedGuestWrites {
            due_at: taken_at
                .checked_add(piece.after)
                .unwrap_or(ends_at)
                .min(ends_at),
            written: piece.written,
            removed: piece.removed,
        })
        .collect()
}

/// Apply every piece `region`'s commands already owe their nodes at `now`, so a node holds what
/// the runs on it have written by this instant whether or not anybody called.
///
/// Call it with NO guard of this service's store held: the writes reach the store that owns the
/// guest. What it writes is only ever what was already owed — a piece of a run that has reached
/// it — so an operation that REPORTS a command may make it, the way one that reports a command
/// settles a delivery the clock already owed.
pub fn settle_due_guest_writes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    now: SystemTime,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    // The pieces are TAKEN under this service's guard and applied under the other service's, so
    // neither is held across the other and no piece is applied twice.
    let due = {
        let mut store = state.lock();
        take_due_guest_writes(&mut store, region, now)
    };
    if due.is_empty() {
        return;
    }
    let Some(ec2) = ec2_store::service_state(engine) else {
        return;
    };
    let mut guest = ec2.lock();
    // The moves Amazon EC2 already owed its instances were due at their own instants whether or
    // not anybody called, and a piece is written to the guest that service's clock brought up:
    // materialising them is its own write, through its own one-stop materialiser.
    guest.materialize_due_transitions();
    for (node, piece) in due {
        if !piece.written.is_empty() {
            guest.put_in_instance_guest(&node, &piece.written);
        }
        if !piece.removed.is_empty() {
            guest.remove_in_instance_guest(&node, &piece.removed);
        }
    }
}

/// Take the pieces `region`'s invocations owe their nodes by `now` out of the store, as
/// `(node, piece)` in the order they fell due.
///
/// A READ-AND-TAKE under one guard: a piece is applied by whoever took it, so a second caller
/// finds it gone rather than writing it again. A piece still ahead of `now` is left where it
/// is, which is also what leaves it there for a cancel to drop.
fn take_due_guest_writes(
    store: &mut ComAmazonawsSsmAmazonssmState,
    region: &str,
    now: SystemTime,
) -> Vec<(String, OwedGuestWrites)> {
    let mut due: Vec<(String, OwedGuestWrites)> = Vec::new();
    for ((held, _), command) in store.commands.iter_mut() {
        if held != region {
            continue;
        }
        for invocation in command.invocations.values_mut() {
            if invocation.staged_writes.is_empty() {
                continue;
            }
            let node = invocation.instance_id.clone();
            let mut still_owed: Vec<OwedGuestWrites> = Vec::new();
            for piece in ::std::mem::take(&mut invocation.staged_writes) {
                if piece.due_at <= now && due.len() < MAX_GUEST_WRITES_SETTLED_PER_CALL {
                    due.push((node.clone(), piece));
                } else {
                    still_owed.push(piece);
                }
            }
            invocation.staged_writes = still_owed;
        }
    }
    // The pieces of one run are written in the order the script wrote them, which is the order
    // they fell due in.
    due.sort_by_key(|(_, piece)| piece.due_at);
    due
}

/// Wait for the instants `owed` come due at and apply what is owed then, so what a run writes
/// after a wait of its own reaches the node whether or not anybody calls this service again.
///
/// Returns at once: the send has to answer while the run is still going, so the waiting happens
/// in a task of its own, and it stands in for nobody — each piece is applied at the instant it
/// was already owed at, and one a read applied first is simply no longer there to apply. With no
/// async runtime to spawn onto there is no task and the pieces stay owed for the next read of
/// their command ([`settle_due_guest_writes`]).
pub fn arm_owed_guest_writes<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    region: &str,
    owed: &[OwedGuestWrites],
) {
    if owed.is_empty() || ::tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    // The place this task holds among the armed ones, taken before it starts and given back
    // however it ends — the same ceiling the deliveries this crate arms are held to.
    let Some(place) = super::command_deliveries::Armed::take(&**engine) else {
        ::tracing::warn!(
            region = %region,
            "this process is already waiting on as many command tasks as it arms; these writes \
             are applied on the next read of their command"
        );
        return;
    };
    let mut instants: Vec<SystemTime> = owed.iter().map(|piece| piece.due_at).collect();
    instants.sort_unstable();
    instants.dedup();
    let engine = Arc::clone(engine);
    let region = region.to_string();
    ::tokio::spawn(async move {
        let _place = place;
        for due_at in instants {
            // What is LEFT until that instant, read off the clock at this wake: a wait that
            // overran leaves the next one shorter rather than pushing it out.
            let left = due_at
                .duration_since(SystemTime::now())
                .unwrap_or_default();
            ::tokio::time::sleep(left.saturating_add(DUE_SLACK)).await;
            settle_due_guest_writes(&*engine, &region, SystemTime::now());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant a run's agent took its command.
    fn taken_at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// One staged piece: what the script wrote `after` of stated time.
    fn piece(after: Duration, path: &str) -> StagedGuestWrites {
        StagedGuestWrites {
            after,
            written: vec![(path.to_string(), "written".to_string())],
            removed: Vec::new(),
        }
    }

    /// RULE: a piece falls due the stated time of the run after the agent took the command, and
    /// never after the run's own end.
    #[test]
    fn a_piece_is_owed_at_the_instant_its_run_reaches_it() {
        let taken_at = taken_at();
        let ends_at = taken_at + Duration::from_secs(30);
        let owed = owed(
            vec![
                piece(Duration::ZERO, "/at-once"),
                piece(Duration::from_secs(5), "/after-the-first-wait"),
                piece(Duration::from_secs(30), "/when-the-run-ends"),
                piece(Duration::from_secs(600), "/past-the-run"),
            ],
            taken_at,
            ends_at,
        );
        let due: Vec<Duration> = owed
            .iter()
            .map(|piece| {
                piece
                    .due_at
                    .duration_since(taken_at)
                    .expect("a piece is owed no earlier than the command was taken")
            })
            .collect();
        assert_eq!(
            due,
            vec![
                Duration::ZERO,
                Duration::from_secs(5),
                Duration::from_secs(30),
                Duration::from_secs(30),
            ],
            "expected each piece at the stated time of its run, bounded by the run's end, got \
             {due:?}"
        );
    }
}
