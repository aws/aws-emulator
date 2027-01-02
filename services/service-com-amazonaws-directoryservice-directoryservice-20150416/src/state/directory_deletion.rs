// SPDX-License-Identifier: CC0-1.0

//! DIRECTORY TEARDOWN: the chain `DeleteDirectory` starts.
//!
//! A delete is ACCEPTED, not finished, by the call that orders it. The directory leaves
//! SERVICE inside that call — it counts towards no directory limit and serves no DNS from
//! that instant, the entry the Directory Service DATA plane reads is dropped, so that plane
//! stops claiming the account holds it, and the network interfaces its servers answered on
//! and the domain controller security group they sat behind are deleted in the service that
//! OWNS them — but its RECORD stays readable while the teardown runs: the
//! modelled `DirectoryStage` enum declares `Deleting` and then `Deleted`
//! (`smithy_query(query="shape",shape="DirectoryStage")`) for exactly that, and a client
//! confirms its own delete by polling `DescribeDirectories` until the stage it reports is one
//! of them.
//!
//! What the clock owes from the instant the delete was answered, which is why this teardown is
//! a CHAIN and not one step:
//!
//! * the directory is reported [`STAGE_DELETING`] while what it was given is being released
//!   ([`DIRECTORY_DELETING_SPAN`]);
//! * it is reported [`STAGE_DELETED`] once that is done ([`DIRECTORY_DELETED_SPAN`]);
//! * and the record itself then leaves the account's directories, with everything that
//!   describes nothing without it.
//!
//! Why none of it is settled inside the call: a delete-and-wait client reads the PROGRESS of
//! its teardown off the directory's stage, and a client that could only ever see the resource
//! disappear cannot tell its own in-progress delete (do not take the VPC and the subnets away
//! yet) from an id that was never its own. Both transient stages are therefore observable, on
//! the same span every other clock-owed transition of this service uses, and every stage-gated
//! operation is refused for them because the directory is no longer `Active`.
//!
//! What the final removal leaves behind is NOTHING: from that instant the account holds no
//! directory under the id, so every call that names it — a mutation, a read whose SUBJECT the
//! directory is, and a reporting read merely SCOPED by it — is refused with the modelled
//! not-found error exactly the way one naming an id that was never minted is
//! ([`ComAmazonawsDirectoryserviceDirectoryservice20150416State::resolves_directory_id`]). This
//! service keeps no memory of an id it once issued: an id resolves while, and only while, there
//! is a record under it. That refusal is the END of the teardown a delete-and-wait client's poll
//! settles on — the stages of the chain were reported under the same id a look earlier, and the
//! look after the chain runs out reports that the entity is gone.
//!
//! Everything that describes nothing without the directory goes with its record: the snapshots
//! taken of it, the trusts it is one party to and the shares consumer accounts hold on it.

use super::*;

/// The stage a directory is in while its teardown runs: the `Deleting` value of the modelled
/// `DirectoryStage` enum (`smithy_query(query="shape",shape="DirectoryStage")`).
///
/// `DeleteDirectory` answers before the teardown is over, so this is the stage the FIRST
/// reporting call after a delete reports — the one a delete-and-wait client reads "still
/// tearing down" off.
pub const STAGE_DELETING: &str = "Deleting";

/// How long a directory is reported [`STAGE_DELETING`] before it reaches [`STAGE_DELETED`].
///
/// The FIRST leg of the chain a delete owes, and one whole [`TRANSITION_SPAN`] like every
/// other clock-owed leg of this service: a leg shorter than the span a client's waiter waits
/// between looks is a stage it reads straight past.
pub const DIRECTORY_DELETING_SPAN: Duration = TRANSITION_SPAN;

/// The stage a directory reaches once its teardown has run: the `Deleted` value of the same
/// modelled enum.
pub const STAGE_DELETED: &str = "Deleted";

/// How long the record of a directory that has reached [`STAGE_DELETED`] is still reported
/// before it leaves the account's directories.
///
/// The SECOND leg of the same chain, and its own whole [`TRANSITION_SPAN`] for the same
/// reason: a terminal stage no client can read is one a delete-and-wait client cannot confirm
/// the END of its own delete by.
pub const DIRECTORY_DELETED_SPAN: Duration = TRANSITION_SPAN;

/// The stages of the teardown chain: the ones a directory this service is taking away reports,
/// and so the ones that say the account no longer holds a LIVE directory under the id.
pub const DIRECTORY_TEARDOWN_STAGES: [&str; 2] = [STAGE_DELETING, STAGE_DELETED];

/// What a directory's teardown has to release in the services that OWN the resources its
/// create was given, read off the record as it leaves service.
///
/// Why it is answered rather than left on the record: the hops into the owner of network
/// interfaces and security groups hold no lock on this store, so the delete takes the record
/// out of service under its own short-lived guard and carries these identifiers out with it.
#[derive(Debug, Clone)]
pub struct DirectoryTeardown {
    /// The directory the delete applied to, as this service stored the id.
    pub directory_id: String,
    /// The domain controller security group the create was given, or `None` for a directory
    /// that was given none.
    pub security_group_id: Option<String>,
    /// The network interfaces the directory's servers answered on, in subnet order.
    pub network_interface_ids: Vec<String>,
}

impl ComAmazonawsDirectoryserviceDirectoryservice20150416State {
    /// Start the teardown of the directory `directory_id` and answer what the caller must now
    /// release in the services that own it — or `None` when the account holds no directory
    /// the delete can take away under that id, which is the caller's cue to refuse the
    /// request.
    ///
    /// THE one place a delete is recorded. The record is put OUT OF SERVICE here — the
    /// transient [`STAGE_DELETING`], with the instant the next leg of the chain falls due
    /// stored on it — and it leaves [`Self::directories`] when that chain runs out
    /// ([`Self::advance_directory_teardowns`]), with everything that describes nothing without
    /// it.
    ///
    /// A delete of a directory whose teardown is already running finds nothing left to take
    /// away and is refused the way a delete of an id that was never there is: the id no longer
    /// names a live directory, so the resources it was given are released exactly once.
    pub fn tear_down_directory(
        &mut self,
        directory_id: &str,
        now: SystemTime,
    ) -> Option<DirectoryTeardown> {
        let directory = self.directories.get_mut(directory_id)?;
        if DIRECTORY_TEARDOWN_STAGES.contains(&directory.stage.as_str()) {
            return None;
        }
        let teardown = DirectoryTeardown {
            directory_id: directory.directory_id.clone(),
            security_group_id: directory.provisioned_security_group_id().map(str::to_string),
            network_interface_ids: directory.provisioned_network_interface_ids(),
        };
        // The stage is reached at the instant of the CALL and the next leg falls due a span
        // after it, both stored here, so every later reader reports the same instants however
        // long after the delete it looks.
        directory.stage = STAGE_DELETING.to_string();
        directory.stage_last_updated = now;
        directory.stage_due_at = Some(now + DIRECTORY_DELETING_SPAN);
        // The network this service provisioned for the directory's servers is released in the
        // service that OWNS it by the caller this answers, so the record stops naming it from
        // the same instant: a `SecurityGroupId` or a server address reported while the rest of
        // the teardown is still being reported would name a resource EC2 no longer holds.
        directory.forget_provisioned_network();
        Some(teardown)
    }

    /// Whether this account holds a directory under `directory_id` NOW.
    ///
    /// THE one question every call that ACTS on a directory asks of its id — a mutation of the
    /// directory, and a read whose SUBJECT the directory itself is: a directory this account
    /// does not hold is one it cannot act on or describe, and for that question an id whose
    /// directory has been deleted is no different from one that was never minted.
    pub fn holds_directory(&self, directory_id: &str) -> bool {
        self.directories.contains_key(directory_id)
    }

    /// Whether `directory_id` RESOLVES: whether the account holds a directory under it.
    ///
    /// THE one question every call that merely RESOLVES a directory id asks of it — the
    /// `DirectoryIds` filter of the inventory, and the listings of the records held under one
    /// directory. The answer is the same one [`Self::holds_directory`] gives, because this
    /// service keeps no memory of an id it once issued: an id whose directory has been deleted
    /// names no entity any more, so a read filtered by it is refused with the modelled
    /// not-found error exactly as one that was never minted is, and a delete-and-wait client
    /// reads the END of its own teardown off that refusal.
    pub fn resolves_directory_id(&self, directory_id: &str) -> bool {
        self.holds_directory(directory_id)
    }

    /// Materialise every leg of a teardown chain the clock has already made due at `now`.
    ///
    /// Called from [`Self::advance_clock`], so a reporting call reports the leg the clock owed
    /// whether or not anybody asked: the stage a directory in [`STAGE_DELETING`] reaches is
    /// [`STAGE_DELETED`], and a record that has been [`STAGE_DELETED`] for a whole
    /// [`DIRECTORY_DELETED_SPAN`] leaves the store.
    ///
    /// Each stage is reported as reached at the instant its leg fell DUE rather than at the
    /// instant of the look, so reading a teardown late reports exactly what reading it on time
    /// reported, and reading it twice at one instant changes nothing.
    pub(crate) fn advance_directory_teardowns(&mut self, now: SystemTime) {
        for directory in self.directories.values_mut() {
            if directory.stage != STAGE_DELETING {
                continue;
            }
            let Some(due) = directory.stage_due_at else {
                continue;
            };
            if now < due {
                continue;
            }
            directory.stage = STAGE_DELETED.to_string();
            directory.stage_last_updated = due;
            directory.stage_due_at = Some(due + DIRECTORY_DELETED_SPAN);
        }
        // The records whose chain has run out, collected before any is taken away: retiring
        // one cascades into other maps of this store, so the pass decides WHAT to retire from
        // one reading of the directories.
        let retired: Vec<String> = self
            .directories
            .values()
            .filter(|directory| {
                directory.stage == STAGE_DELETED
                    && directory.stage_due_at.is_some_and(|due| now >= due)
            })
            .map(|directory| directory.directory_id.clone())
            .collect();
        for directory_id in retired {
            self.retire_directory(&directory_id);
        }
    }

    /// Take the record of the directory `directory_id` away, with everything that describes
    /// nothing without it.
    ///
    /// The alias index is deliberately NOT touched: an alias "cannot be deleted or reused",
    /// so it stays reserved against the id it was created for and a later `CreateAlias`
    /// asking for it is refused.
    ///
    /// What is kept of the id is NOTHING: the account holds no directory under it from this
    /// instant, so every call that names it — a mutation, a read whose SUBJECT the directory
    /// is, and a reporting read merely SCOPED by it — is refused the way one naming an id that
    /// was never minted is ([`Self::holds_directory`], [`Self::resolves_directory_id`]).
    fn retire_directory(&mut self, directory_id: &str) {
        if self.directories.remove(directory_id).is_none() {
            return;
        }
        // A snapshot is a snapshot OF this directory, so it does not outlive it: real
        // Directory Service deletes a directory's snapshots with the directory ("all
        // snapshots of a directory are deleted when the directory is deleted"), and keeping
        // them would leave records naming an id no caller can resolve — and a store a
        // create/delete cycle could grow without end.
        self.snapshots
            .retain(|_, snapshot| snapshot.directory_id != directory_id);
        // A trust is the Amazon Web Services side of a relationship this directory is one
        // party to, so it does not outlive the directory either.
        self.trusts
            .retain(|_, trust| trust.directory_id != directory_id);
        // A directory share is the consumer account's handle on THIS directory, so it does
        // not outlive it either: keeping it would leave records naming an owner id no caller
        // can resolve.
        self.shared_directories
            .retain(|_, share| share.owner_directory_id != directory_id);
        // The SYSTEM assessment a hybrid create started FOR this directory is the service's
        // own record of that one build, so it does not outlive the directory either — and
        // nothing else would ever remove it: `DeleteADAssessment` serves only the
        // CUSTOMER ones ("you cannot delete system-initiated assessments"), so keeping it
        // would leave a record naming an id no caller can resolve, and a store a
        // create/delete cycle could grow without end. A CUSTOMER assessment is the caller's
        // own record and stays: it is one the caller started and can delete.
        self.assessments.retain(|_, assessment| {
            assessment.report_type != ASSESSMENT_REPORT_TYPE_SYSTEM
                || assessment.directory_id.as_deref() != Some(directory_id)
        });
    }
}

