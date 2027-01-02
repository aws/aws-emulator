// SPDX-License-Identifier: CC0-1.0

//! The AUTOMATED BACKUPS of a DB CLUSTER GROUP: the record a delete that was asked to keep
//! them leaves behind, and the projection every operation that reports them answers with.
//!
//! `DBClusterGroupAutomatedBackup` is "the details of the automated backups of a DB cluster
//! group, including the restore window, retention period, and status", and its status member
//! publishes which group has backups that OUTLIVE it: `retained` — "the DB cluster group was
//! deleted and Amazon RDS kept its automated backups". So, exactly as on the DB cluster side
//! ([`super::cluster_automated_backups`]):
//!
//! * a group this store still holds has `active` backups, projected from the group's own
//!   record ([`DbClusterGroupRecord::automated_backup_to_wire`]), so the two can never
//!   disagree about the group's backup settings;
//! * a DELETED group leaves a [`RetainedClusterGroupBackupRecord`] behind — the backup
//!   settings it had when the delete was accepted — which the store keeps until
//!   `DeleteDBClusterGroupAutomatedBackup` removes it.
//!
//! The retained records are bounded: at most
//! [`RETAINED_CLUSTER_GROUP_BACKUP_QUOTA_PER_REGION`] per Region.

use super::*;

/// `creating` — "Amazon RDS is creating the automated backups", the status they report while
/// the DB cluster group they are taken of is itself still being created
/// (`DBClusterGroupAutomatedBackup$Status`).
pub const DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_CREATING: &str = "creating";

/// `active` — "Amazon RDS is backing up the DB cluster group", the status the automated
/// backups of a group this store still holds report
/// (`DBClusterGroupAutomatedBackup$Status`).
pub const DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_ACTIVE: &str = "active";

/// `retained` — "the DB cluster group was deleted and Amazon RDS kept its automated
/// backups", the status of the backups a delete kept after the group itself is gone. "The
/// status is `retained` for the automated backups of a deleted DB cluster group."
pub const DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_RETAINED: &str = "retained";

/// `deleting` — "Amazon RDS is deleting the automated backups", the status they report once
/// `DeleteDBClusterGroupAutomatedBackup` has been accepted: they are on their way out, so
/// they are no longer backups a restore can read.
pub const DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_DELETING: &str = "deleting";

/// How many RETAINED sets of DB cluster group automated backups one Region may hold.
///
/// A Region holds at most [`DB_CLUSTER_GROUP_QUOTA_PER_REGION`] DB cluster groups at once,
/// and retires more of them over its life than it holds at any instant, so the allowance for
/// what their deletes LEAVE BEHIND is that quota several times over.
pub const RETAINED_CLUSTER_GROUP_BACKUP_QUOTA_PER_REGION: usize =
    DB_CLUSTER_GROUP_QUOTA_PER_REGION * 4;

/// How many characters the token of a DB cluster group automated backup's id carries after
/// its `cgab-` prefix, in the lowercase hexadecimal alphabet
/// `DBClusterGroupAutomatedBackupArn`'s own pattern writes it in
/// (`^arn:aws[a-z\-]*:rds:[a-z0-9\-]*:[0-9]*:cluster-group-auto-backup:cgab-[a-f0-9]+$`).
const CLUSTER_GROUP_AUTOMATED_BACKUP_ID_TOKEN_LEN: usize = 32;

/// The resource type a DB cluster group's automated backups are named by in their ARN, as
/// that member's own pattern states it: `cluster-group-auto-backup`.
///
/// It is also how `TagSpecification$ResourceType` names them: that member's published values
/// are the ARN resource types of the resources a create tags
/// ([`DbClusterGroupRecord::associated_resource_tags`]), so the tags these backups report are
/// the ones the create assigned under this type.
pub const CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE: &str = "cluster-group-auto-backup";

/// The id of the automated backups of the DB cluster group whose immutable
/// `DBClusterGroupResourceId` is `resource_id`: `cgab-` and a fixed-width lowercase
/// hexadecimal token, the form that member's ARN pattern publishes.
///
/// DERIVED from the group's own resource id rather than minted beside it, for the reason
/// [`cluster_automated_backup_arn`] gives on the DB cluster side: one group has one set of
/// automated backups, the resource id "can't be changed and … is unique to an Amazon Web
/// Services Region", so the id is stable across every read and still names the same backups
/// after the group that owns them is deleted.
pub fn cluster_group_automated_backup_id(resource_id: &str) -> String {
    format!(
        "cgab-{}",
        super::minted_hex(
            &format!("db-cluster-group-automated-backup:{resource_id}"),
            CLUSTER_GROUP_AUTOMATED_BACKUP_ID_TOKEN_LEN
        )
    )
}

/// `arn:aws:rds:<region>:<account>:cluster-group-auto-backup:cgab-<token>` — the ARN form
/// `DBClusterGroupAutomatedBackupArn` publishes, over the account this emulator presents.
///
/// The ONE reading of that form, shared by the live group's projection
/// ([`DbClusterGroupRecord::automated_backup_to_wire`]) and by the retained record below, so
/// a caller that read the ARN before the delete finds the same backups after it.
pub fn cluster_group_automated_backup_arn(region: &str, resource_id: &str) -> String {
    emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!(
            "{CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE}:{}",
            cluster_group_automated_backup_id(resource_id)
        ),
    )
}

/// The message a `DBClusterGroupAutomatedBackupNotFoundFault` carries.
///
/// Aurora words the fault as what it could not find and what to check — the automated backup of
/// a cluster group, and the account it is looked for in — and the sentence has no variable part:
/// neither the identifier nor the resource id the request named appears in it, so this is a
/// constant rather than a `format!` over the request, the way this service holds every refusal
/// whose text interpolates nothing ([`CLUSTER_STILL_HAS_MEMBERS_MESSAGE`]). One wording for
/// both calls that answer the fault, the report and the delete, so the two cannot drift.
pub const DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE: &str =
    "Aurora can't find the specified auto backup for cluster group. Verify that the resource \
     exists and is available in your account.";

/// What a delete of the automated backups of a LIVE DB cluster group is refused with.
///
/// `InvalidDBClusterGroupAutomatedBackupStateFault` is "the automated backup of the DB cluster
/// group isn't in a valid state": the backups of a group this store still holds go with that
/// group — `DeleteDBClusterGroup` is what retires them — so a call naming them deletes nothing.
/// Aurora words the refusal as WHY it cannot be served and what the caller may delete instead,
/// and the two sentences have no variable part: neither the identifier nor the resource id the
/// request named appears in them, so this is a constant rather than a `format!` over the
/// request, the way this service holds every refusal whose text interpolates nothing
/// ([`DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE`]).
pub const CLUSTER_GROUP_AUTOMATED_BACKUP_ACTIVE_MESSAGE: &str =
    "Aurora can't delete the cluster group automated backup because the cluster group still \
     exists. You can only delete automated backups of deleted cluster groups.";

/// A RETAINED set of DB cluster group automated backups: the backup settings of a group that
/// has been deleted with `DeleteAutomatedBackups` turned off, kept after the group itself is
/// gone.
///
/// Every member is copied from the group at the instant its delete was accepted, because the
/// group record is dropped from the store once the delete runs its course and the backups
/// must still report the group they were taken of.
#[derive(Debug, Clone)]
pub struct RetainedClusterGroupBackupRecord {
    /// `DBClusterGroupResourceId`: "the resource ID of the DB cluster group" — what this
    /// record is keyed by within its Region, and the one member
    /// `DeleteDBClusterGroupAutomatedBackup` names it by.
    pub resource_id: String,
    /// `DBClusterGroupIdentifier`: "the identifier of the DB cluster group", in the folded
    /// spelling it was stored under.
    pub identifier: String,
    /// The Region the group was created in: the scope of the backups and of the ARNs they
    /// report.
    pub region: String,
    /// When the delete that retained these backups was accepted: the LATEST instant they
    /// cover, since nothing was written to the group after it.
    pub retained_at: ::aws_smithy_types::DateTime,
    /// `DBClusterGroupCreateTime`: "the time when the DB cluster group was created".
    pub group_create_time: ::aws_smithy_types::DateTime,
    /// `BackupRetentionPeriod`: "the number of days for which the automated backups are
    /// retained".
    pub backup_retention_period: i32,
    /// `PreferredBackupWindow`: "the daily time range during which automated backups are
    /// created".
    pub preferred_backup_window: String,
    /// `Engine`: "the database engine used by the DB cluster group".
    pub engine: String,
    /// `TagList`: "the tags assigned to the automated backups of the DB cluster group" — the
    /// ones `CreateDBClusterGroup$TagSpecifications` assigned to them under their own resource
    /// type, copied from the group because the group's record is dropped once the delete runs
    /// its course.
    pub tags: Vec<Tag>,
    /// The mint this record was stored at, which orders the Region's retained records by
    /// age; see [`ComAmazonawsRdsAmazonrdsv19State::retain_cluster_group_automated_backup`].
    pub retained_mint: u64,
}

impl RetainedClusterGroupBackupRecord {
    /// The backup settings of `group` as of NOW: the instant a delete that keeps its
    /// automated backups was accepted.
    pub fn of(group: &DbClusterGroupRecord, mint: u64) -> Self {
        Self {
            resource_id: group.resource_id.clone(),
            identifier: group.identifier.clone(),
            region: group.region.clone(),
            retained_at: now_as_wire_timestamp(),
            group_create_time: group.create_time,
            backup_retention_period: group.backup_retention_period,
            preferred_backup_window: group.preferred_backup_window.clone(),
            engine: group.engine.clone(),
            tags: group
                .associated_resource_tags_of(CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE),
            retained_mint: mint,
        }
    }

    /// Project the retained backups onto the modelled `DBClusterGroupAutomatedBackup` shape.
    ///
    /// `Status` is `retained` — the value the member documents for the automated backups of a
    /// deleted DB cluster group — and the restore window ENDS at the instant the delete was
    /// accepted: the group wrote nothing after it, so no later instant can be restored to.
    pub fn to_wire(&self) -> DBClusterGroupAutomatedBackup {
        cluster_group_automated_backup_to_wire(
            &self.region,
            &self.identifier,
            &self.resource_id,
            &self.engine,
            self.backup_retention_period,
            &self.preferred_backup_window,
            self.group_create_time,
            self.retained_at,
            DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_RETAINED,
            &self.tags,
        )
    }

    /// The same projection for the envelope `DeleteDBClusterGroupAutomatedBackup` answers
    /// with: the backups as that call LEAVES them.
    ///
    /// The status is the one a delete puts them in
    /// ([`DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_DELETING`]) rather than the `retained` they
    /// stood in a moment ago, so a client confirming the removal by reading the status sees it.
    /// Every other member is the backups as they stand, the restore window included: they are
    /// `deleting` — "Amazon RDS is deleting the automated backups" — and still cover the window
    /// they were retained with, so a client reading `RestoreWindow.LatestTime` off this envelope
    /// reads the same bounds the report gave. A DB CLUSTER's own backup answers its delete in
    /// the terminal `deleted` ([`RetainedClusterBackupRecord::to_wire_deleted`]) and holds no
    /// window by then, which is why only that one reports the member empty.
    pub fn to_wire_deleting(&self) -> DBClusterGroupAutomatedBackup {
        DBClusterGroupAutomatedBackup {
            status: Some(DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_DELETING.to_string()),
            ..self.to_wire()
        }
    }
}

/// The ONE projection of a DB cluster group's automated backups, over the group's backup
/// settings and the instant the window reaches up to, so the `active` backups of a group this
/// store holds and the `retained` backups of one it no longer holds publish the same members.
///
/// `TagList` is "the tags assigned to the automated backups of the DB cluster group": the ones
/// `CreateDBClusterGroup$TagSpecifications` named for this resource type, which is why the
/// member is reported as an EMPTY list for a group whose create named none — these backups
/// carry no tag of their own — rather than echoing the tags of the group itself, which are the
/// GROUP's (`DBClusterGroup$TagList`).
#[allow(clippy::too_many_arguments)]
fn cluster_group_automated_backup_to_wire(
    region: &str,
    identifier: &str,
    resource_id: &str,
    engine: &str,
    backup_retention_period: i32,
    preferred_backup_window: &str,
    group_create_time: ::aws_smithy_types::DateTime,
    latest: ::aws_smithy_types::DateTime,
    status: &str,
    tags: &[Tag],
) -> DBClusterGroupAutomatedBackup {
    DBClusterGroupAutomatedBackup {
        engine: Some(engine.to_string()),
        db_cluster_group_automated_backup_arn: Some(cluster_group_automated_backup_arn(
            region,
            resource_id,
        )),
        db_cluster_group_arn: Some(db_cluster_group_arn(region, resource_id)),
        db_cluster_group_identifier: Some(identifier.to_string()),
        db_cluster_group_resource_id: Some(resource_id.to_string()),
        // "The earliest and latest times to which you can restore the DB cluster group from
        // these automated backups": the window reaches `BackupRetentionPeriod` days back from
        // the latest instant the backups cover, and never before the group was created —
        // the one reading of a restore window this service has
        // ([`super::instance_automated_backups::restore_window`]).
        restore_window: Some(super::instance_automated_backups::restore_window(
            latest,
            group_create_time,
            backup_retention_period,
        )),
        region: Some(region.to_string()),
        status: Some(status.to_string()),
        backup_retention_period: Some(backup_retention_period),
        preferred_backup_window: Some(preferred_backup_window.to_string()),
        db_cluster_group_create_time: Some(group_create_time),
        tag_list: Some(tags.to_vec()),
    }
}

impl DbClusterGroupRecord {
    /// The automated backups of a group this store still HOLDS, projected from its own
    /// record.
    ///
    /// The window reaches up to NOW: the group is live, so the backups cover everything
    /// written to it up to this instant. The status follows the group's own progress, as the
    /// member's own value list reads: `creating` — "Amazon RDS is creating the automated
    /// backups" — while the group itself is still being created, and `active` — "Amazon RDS
    /// is backing up the DB cluster group" — once it is there, until a delete decides what
    /// becomes of them.
    pub fn automated_backup_to_wire(&self) -> DBClusterGroupAutomatedBackup {
        let status = match self.status == DB_CLUSTER_GROUP_STATUS_CREATING {
            true => DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_CREATING,
            false => DB_CLUSTER_GROUP_AUTOMATED_BACKUP_STATUS_ACTIVE,
        };
        cluster_group_automated_backup_to_wire(
            &self.region,
            &self.identifier,
            &self.resource_id,
            &self.engine,
            self.backup_retention_period,
            &self.preferred_backup_window,
            self.create_time,
            now_as_wire_timestamp(),
            status,
            &self.associated_resource_tags_of(CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE),
        )
    }

    /// Whether this group reports automated backups OF ITS OWN: its delete has not been
    /// accepted.
    ///
    /// A group whose DELETE has been accepted reports none: that call decided what becomes of
    /// its automated backups — dropped, or kept as a [`RetainedClusterGroupBackupRecord`] —
    /// so from then on the retained record is the one report of them, exactly as it is on the
    /// DB cluster side ([`DbClusterRecord::reports_own_automated_backup`]). Otherwise one set
    /// of backups would be reported twice for the span between the accepted delete and the
    /// group's removal.
    pub fn reports_own_automated_backup(&self) -> bool {
        !self.is_deleting()
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// The RETAINED DB cluster group automated backups of `region`, in key order — the order
    /// `DescribeDBClusterGroupAutomatedBackups` pages them in.
    ///
    /// Reads one Region's ordered range, bounded by
    /// [`RETAINED_CLUSTER_GROUP_BACKUP_QUOTA_PER_REGION`].
    pub fn retained_cluster_group_backups_in(
        &self,
        region: &str,
    ) -> Vec<&RetainedClusterGroupBackupRecord> {
        range_in(&self.db_cluster_group_automated_backups, region)
    }

    /// Keep `backup` after the DB cluster group it was taken of is gone: what
    /// `DeleteDBClusterGroup` with `DeleteAutomatedBackups` turned off does.
    ///
    /// The operation models no quota fault of its own, so a Region that has reached
    /// [`RETAINED_CLUSTER_GROUP_BACKUP_QUOTA_PER_REGION`] makes room for this record by
    /// dropping the OLDEST retained one — the same way a Region bounds the ids it remembers
    /// having held a cluster's backups for
    /// ([`Self::forget_cluster_automated_backup`]) — rather than refusing a delete AWS
    /// accepts or growing without end.
    pub fn retain_cluster_group_automated_backup(
        &mut self,
        backup: RetainedClusterGroupBackupRecord,
    ) {
        let region = backup.region.clone();
        self.db_cluster_group_automated_backups
            .insert((region.clone(), backup.resource_id.clone()), backup);
        let mut held: Vec<(String, u64)> = self
            .retained_cluster_group_backups_in(&region)
            .into_iter()
            .map(|record| (record.resource_id.clone(), record.retained_mint))
            .collect();
        if held.len() <= RETAINED_CLUSTER_GROUP_BACKUP_QUOTA_PER_REGION {
            return;
        }
        held.sort_by_key(|(_, mint)| *mint);
        let excess = held.len() - RETAINED_CLUSTER_GROUP_BACKUP_QUOTA_PER_REGION;
        for (resource_id, _) in held.into_iter().take(excess) {
            self.db_cluster_group_automated_backups
                .remove(&(region.clone(), resource_id));
        }
    }

    /// The retained DB cluster group automated backups of `region` whose source group's
    /// resource id is `resource_id`.
    pub fn retained_cluster_group_backup_named(
        &self,
        region: &str,
        resource_id: &str,
    ) -> Option<&RetainedClusterGroupBackupRecord> {
        self.retained_cluster_group_backups_in(region)
            .into_iter()
            .find(|backup| backup.resource_id.eq_ignore_ascii_case(resource_id))
    }

    /// The DB cluster group of `region` whose own `active` automated backups are the ones
    /// `resource_id` names — the backups that go with a LIVE group, which
    /// `DeleteDBClusterGroup` is what retires.
    pub fn cluster_group_with_automated_backup_named(
        &self,
        region: &str,
        resource_id: &str,
    ) -> Option<&DbClusterGroupRecord> {
        self.db_cluster_groups_in(region).into_iter().find(|group| {
            group.reports_own_automated_backup()
                && group.resource_id.eq_ignore_ascii_case(resource_id)
        })
    }

    /// Remove those retained backups, answering the record removed: what
    /// `DeleteDBClusterGroupAutomatedBackup` does, after which they read as gone.
    pub fn remove_retained_cluster_group_backup(
        &mut self,
        region: &str,
        resource_id: &str,
    ) -> Option<RetainedClusterGroupBackupRecord> {
        let key = self
            .retained_cluster_group_backup_named(region, resource_id)
            .map(|backup| (region.to_string(), backup.resource_id.clone()))?;
        self.db_cluster_group_automated_backups.remove(&key)
    }
}
