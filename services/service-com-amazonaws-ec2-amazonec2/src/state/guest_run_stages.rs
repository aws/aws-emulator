// SPDX-License-Identifier: CC0-1.0

//! The STAGES one guest run's writes land in: what the script had written by each of its own
//! waits.
//!
//! # Why a run has stages at all
//!
//! A session performs a script in process and spends none of this host's clock on it, so the
//! time a `sleep` of that script states is the time the program TOOK
//! ([`::service_common::posix_shell_session::ShellSession::slept`], reported as
//! [`super::GuestRun::took`]) and a caller whose API reports a duration honours it. A script
//! that waits a minute is therefore a minute's work, and a program of the same machine that
//! reads its storage while that minute is still running must find what the script had written
//! by then — not what it goes on to write once the wait is over. One run's writes are
//! consequently not one event: they are the piece the script wrote before its first wait, and a
//! piece per wait after that.
//!
//! # What this module is
//!
//! The reading of those pieces. The session reports each wait of the program it performs to the
//! environment that asked to be told ([`::service_common::posix_shell_session::ProgramWaits`]),
//! with the tree the program had written by then; [`WaitStages`] keeps those readings, and
//! [`WaitStages::split`] turns them into the piece the machine takes AT ONCE and the
//! [`StagedGuestWrites`] it takes later — each with the stated time of the run it falls due
//! after, for the caller whose own clock reaches that instant
//! ([`super::PreparedGuestRun::performed_in_stages`]).
//!
//! Nothing here waits, reads a clock or decides when a stage is applied: the instants are
//! STATED times of the run, and which of them has passed is the caller's own clock's to say.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use ::service_common::posix_shell_session::ProgramWaits;

/// How many of a run's waits are read, after which the writes still to come land when the run
/// ENDS.
///
/// The EMULATOR's own guard, not an AWS number: reading one wait costs a copy of the tree the
/// script has written, and a script may wait as often as its commands allow (a readiness loop
/// waits once per look), so the copies one run can cost are bounded here. Past it the script's
/// later writes are not staged separately — they fall due with the end of the run, which is
/// never EARLIER than the wait they really happened after, so what a stage past the bound costs
/// is only that those writes land later than they might have, never sooner.
pub const MAX_STAGED_GUEST_RUN_WAITS: usize = 8;

/// One piece of what a run wrote, due after the stated time of the run it belongs to.
///
/// The files are the writes as the machine takes them — the paths this piece put contents at,
/// and the paths it took away — so a caller applies one through the same seams an agent's own
/// write of a machine goes through
/// ([`super::ComAmazonawsEc2Amazonec2State::put_in_instance_guest`] and
/// [`super::ComAmazonawsEc2Amazonec2State::remove_in_instance_guest`]). A write another caller
/// made to the same machine in the meantime is left where it is unless this piece wrote the
/// same path, because a piece carries what the script CHANGED rather than the whole tree.
#[derive(Debug, Clone)]
pub struct StagedGuestWrites {
    /// How long the run had STATED it took when the script wrote this piece: the instant it
    /// falls due is that far after the run began, read off the caller's own clock.
    pub after: Duration,
    /// The paths this piece wrote, as `(path, contents)`.
    pub written: Vec<(String, String)>,
    /// The paths this piece took off the machine's storage.
    pub removed: Vec<String>,
}

/// The readings one run's waits left: the tree the script had written at each wait, with the
/// stated time it had taken by then, in the order the waits happened.
///
/// Shared with the session that performs the run ([`ProgramWaits`] is reported to through a
/// shared handle), so the readings are taken under a guard of its own and the session holds
/// none of this module.
#[derive(Debug, Default)]
pub struct WaitStages {
    /// The readings so far. A lock this process poisoned keeps the readings it has rather than
    /// taking the run with it: what cannot be read is a run with no stages, which lands at
    /// once, exactly as a run that never waited does.
    taken: Mutex<Vec<(Duration, BTreeMap<String, String>)>>,
}

impl ProgramWaits for WaitStages {
    fn waited(&self, waited: Duration, files: Vec<(String, String)>) -> bool {
        let Ok(mut taken) = self.taken.lock() else {
            return false;
        };
        if taken.len() >= MAX_STAGED_GUEST_RUN_WAITS {
            return false;
        }
        taken.push((waited, files.into_iter().collect()));
        // A further wait is read only while there is room for one
        // ([`MAX_STAGED_GUEST_RUN_WAITS`]).
        taken.len() < MAX_STAGED_GUEST_RUN_WAITS
    }
}

impl WaitStages {
    /// Split what the run wrote into the piece the machine takes AT ONCE and the pieces it
    /// takes later, given the tree the run ENDED with and the time it stated it took.
    ///
    /// The piece taken at once is the tree as the script had it at its FIRST wait: the script
    /// wrote it before stating any time at all, so none of it is owed to the clock. Each later
    /// piece is what the script changed AFTER one wait, which it reached at the stated time
    /// that wait ended — so that is the time the piece falls due after. What it changed after
    /// its LAST read wait falls due when the run ENDS: the stated time the whole run took,
    /// which is where the writes of a script that went on waiting past the waits this reads
    /// land as well ([`MAX_STAGED_GUEST_RUN_WAITS`]). A run that never waited has one piece and
    /// stages nothing: the whole tree is taken at once, which is what a run of a script that
    /// states no time at all leaves behind.
    #[must_use]
    pub fn split(
        &self,
        ended_with: BTreeMap<String, String>,
        took: Duration,
    ) -> (BTreeMap<String, String>, Vec<StagedGuestWrites>) {
        let readings = match self.taken.lock() {
            Ok(mut taken) => ::std::mem::take(&mut *taken),
            Err(_poisoned) => Vec::new(),
        };
        let mut readings = readings.into_iter();
        let Some((first_wait_ended, first)) = readings.next() else {
            return (ended_with, Vec::new());
        };
        let mut staged: Vec<StagedGuestWrites> = Vec::new();
        let mut previous = first.clone();
        // The stated time the wait the next piece was written AFTER ended at.
        let mut written_at = first_wait_ended;
        for (wait_ended, tree) in readings {
            if let Some(piece) = changed_between(&previous, &tree, written_at) {
                staged.push(piece);
            }
            previous = tree;
            written_at = wait_ended;
        }
        // What the script wrote after its last read wait: due when the run ends, which is never
        // earlier than that wait.
        if let Some(piece) = changed_between(&previous, &ended_with, took.max(written_at)) {
            staged.push(piece);
        }
        (first, staged)
    }
}

/// What changed between the trees `before` and `after`, as a piece due `at` — or `None` when
/// nothing did, because a piece that writes and removes nothing is nothing for a machine to
/// take.
fn changed_between(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    at: Duration,
) -> Option<StagedGuestWrites> {
    let written: Vec<(String, String)> = after
        .iter()
        .filter(|(path, contents)| before.get(path.as_str()) != Some(contents))
        .map(|(path, contents)| (path.clone(), contents.clone()))
        .collect();
    let removed: Vec<String> = before
        .keys()
        .filter(|path| !after.contains_key(path.as_str()))
        .cloned()
        .collect();
    (!written.is_empty() || !removed.is_empty()).then_some(StagedGuestWrites {
        after: at,
        written,
        removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree of `(path, contents)`.
    fn tree(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|(path, contents)| ((*path).to_string(), (*contents).to_string()))
            .collect()
    }

    /// The same, as a session reports it.
    fn reported(files: &[(&str, &str)]) -> Vec<(String, String)> {
        tree(files).into_iter().collect()
    }

    /// RULE: the piece a machine takes at once is the tree the script had at its FIRST wait,
    /// and each later piece carries only what the script changed after the wait before it,
    /// due at the stated time of that change.
    #[test]
    fn a_run_is_split_at_the_waits_its_script_took() {
        let stages = WaitStages::default();
        assert!(
            stages.waited(Duration::from_secs(5), reported(&[("/before", "one")])),
            "the first wait of a run is read"
        );
        assert!(
            stages.waited(
                Duration::from_secs(9),
                reported(&[("/before", "one"), ("/between", "two")]),
            ),
            "and so is the wait after it"
        );
        let (at_once, staged) = stages.split(
            tree(&[("/between", "two"), ("/after", "three")]),
            Duration::from_secs(9),
        );
        assert_eq!(
            at_once,
            tree(&[("/before", "one")]),
            "expected the tree the script had at its first wait, got {at_once:?}"
        );
        let described: Vec<String> = staged.iter().map(described_piece).collect();
        assert_eq!(
            described,
            vec![
                "5s: wrote /between=two".to_string(),
                "9s: wrote /after=three, removed /before".to_string(),
            ],
            "expected one piece per change after a wait, got {described:?}"
        );
    }

    /// One staged piece in one line, so a row's expectation reads as what the piece does.
    fn described_piece(piece: &StagedGuestWrites) -> String {
        let mut written: Vec<String> = piece
            .written
            .iter()
            .map(|(path, contents)| format!("wrote {path}={contents}"))
            .collect();
        written.extend(
            piece
                .removed
                .iter()
                .map(|path| format!("removed {path}")),
        );
        format!("{:?}: {}", piece.after, written.join(", "))
    }

    /// RULE: a run whose script never waited stages nothing — the machine takes the whole tree
    /// the run ended with at once.
    #[test]
    fn a_run_that_never_waited_lands_at_once() {
        let stages = WaitStages::default();
        let ended_with = tree(&[("/written", "now")]);
        let (at_once, staged) = stages.split(ended_with.clone(), Duration::ZERO);
        assert_eq!(
            at_once, ended_with,
            "expected the whole tree at once, got {at_once:?}"
        );
        assert!(
            staged.is_empty(),
            "expected nothing staged, got {staged:?}"
        );
    }

    /// RULE: only [`MAX_STAGED_GUEST_RUN_WAITS`] waits of one run are read, so a script that
    /// waits without end cannot cost a copy of the machine's storage per wait.
    #[test]
    fn the_waits_one_run_is_read_at_are_bounded() {
        let stages = WaitStages::default();
        for look in 0..MAX_STAGED_GUEST_RUN_WAITS + 4 {
            let answered = stages.waited(
                Duration::from_secs(look as u64),
                reported(&[("/polled", "again")]),
            );
            assert_eq!(
                answered,
                look + 1 < MAX_STAGED_GUEST_RUN_WAITS,
                "look {look}: expected the reading to stop at {MAX_STAGED_GUEST_RUN_WAITS} \
                 waits, got {answered}"
            );
        }
        let (_at_once, staged) = stages.split(tree(&[("/polled", "again")]), Duration::from_secs(3));
        assert!(
            staged.is_empty(),
            "a script that only polled changed nothing after a wait, got {staged:?}"
        );
    }
}
