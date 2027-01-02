// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a DB CLUSTER GROUP's delete LEAVES BEHIND: `DeleteDBClusterGroup`,
//! the `DescribeDBClusterGroupAutomatedBackups` report that reads the group's automated backups
//! before and after it, and the `DeleteDBClusterGroupAutomatedBackup` that reclaims them.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (through `db_instances::emulator`, the one mounting helper
//! this test target has), and each request is a real awsQuery form POST carrying the SigV4
//! credential scope the router keys on. The assertions read the XML the emulator answers with,
//! so a handler that computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * a delete of a DB cluster group this service holds is ACCEPTED — the group reports
//!   `deleting` and is gone from every later read once the transition this service owes comes
//!   due — unless the group's own `DeletionProtection` conflicts with it or its delete is
//!   already running, and an identifier the Region holds no group for is the modelled
//!   not-found fault;
//! * the group's automated backups outlive it when, and only when, the request asked for
//!   exactly that by sending `DeleteAutomatedBackups` FALSE ("the default is to remove the
//!   automated backups immediately after the DB cluster group is deleted"), after which they
//!   are reported `retained` under the group's immutable resource id, with the tags the create
//!   assigned to them through `TagSpecifications`, until
//!   `DeleteDBClusterGroupAutomatedBackup` reclaims them;
//! * the automated backups of a group this service still holds are `active` and go with that
//!   group, so a call naming them is refused and deletes nothing.
//!
//! The table below spans what those rules generalise over: both engines the model publishes for
//! a DB cluster group, the published floor and ceiling of `BackupRetentionPeriod` and a value
//! between them, backups carrying two tags, one tag and none, an identifier spelled in mixed
//! case, and each of the three things a request can say about `DeleteAutomatedBackups` —
//! `false`, `true` and nothing at all.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    db_cluster_group_already_deleting_message, unrecognized_filter_name_message,
    CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE,
    DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE,
    DELETION_PROTECTED_CLUSTER_GROUP_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, expect_error, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The canonical account id every generated emulator presents, which the ARNs below are read
/// against.
const ACCOUNT: &str = "000000000000";

/// The whole sentence a delete of a LIVE group's automated backups is refused with, written out
/// here rather than read off the crate under test: the wording is part of what this suite pins,
/// so a drift away from it must fail. It has no variable part at all — neither the group's
/// identifier nor its resource id appears in it.
const LIVE_GROUP_MESSAGE: &str = "Aurora can't delete the cluster group automated backup \
                                  because the cluster group still exists. You can only delete \
                                  automated backups of deleted cluster groups.";

/// `DBClusterGroupAutomatedBackup$Status` while the group itself is still being created.
const CREATING: &str = "creating";

/// `DBClusterGroupAutomatedBackup$Status` for the backups of a group this service holds:
/// "`active` - Amazon RDS is backing up the DB cluster group".
const ACTIVE: &str = "active";

/// `DBClusterGroupAutomatedBackup$Status` after the group was deleted with its backups kept:
/// "`retained` - The DB cluster group was deleted and Amazon RDS kept its automated backups".
const RETAINED: &str = "retained";

/// `DBClusterGroupAutomatedBackup$Status` once their own delete has been accepted:
/// "`deleting` - Amazon RDS is deleting the automated backups".
const DELETING: &str = "deleting";

/// `DBClusterGroup$Status` while the group's accepted delete is running.
const GROUP_DELETING: &str = "deleting";

/// The wire error `<Code>` of `DBClusterGroupNotFoundFault`, as its `awsQueryError` trait
/// declares it.
const GROUP_NOT_FOUND: &str = "DBClusterGroupNotFound";

/// The wire error `<Code>` of `DBClusterGroupAutomatedBackupNotFoundFault`, likewise.
const BACKUP_NOT_FOUND: &str = "DBClusterGroupAutomatedBackupNotFound";

/// The wire error `<Code>` of `InvalidDBClusterGroupStateFault`, likewise.
const INVALID_GROUP_STATE: &str = "InvalidDBClusterGroupState";

/// The wire error `<Code>` of `InvalidDBClusterGroupAutomatedBackupStateFault`, likewise.
const INVALID_BACKUP_STATE: &str = "InvalidDBClusterGroupAutomatedBackupState";

/// The Query API common error a request whose members cannot hold together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The Query API common error a value outside its member's published set is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row of the retention table.
struct BackupCase {
    case: &'static str,
    /// The `DBClusterGroupIdentifier` the create names, in the case it names it.
    identifier: &'static str,
    engine: &'static str,
    /// The `BackupRetentionPeriod` the create names: "must be a value from 1 to 35".
    backup_retention_period: i32,
    preferred_backup_window: &'static str,
    /// The tags the create assigns to the GROUP itself (`Tags`), which the backups never
    /// report: they are the group's own.
    group_tags: &'static [(&'static str, &'static str)],
    /// The tags the create assigns to the group's AUTOMATED BACKUPS, through
    /// `TagSpecifications` under their own resource type.
    backup_tags: &'static [(&'static str, &'static str)],
    /// What the delete sends for `DeleteAutomatedBackups`, if anything.
    delete_automated_backups: Option<bool>,
    /// Whether the backups outlive the group, which follows from the member above.
    retained: bool,
}

/// The rows: every combination the rules generalise over, as the module docs list them.
const BACKUP_CASES: &[BackupCase] = &[
    BackupCase {
        case: "the delete asks to keep the backups",
        identifier: "Emu-Cluster-Group-Keeps-Backups",
        engine: "aurora-mysql",
        backup_retention_period: 7,
        preferred_backup_window: "03:00-03:30",
        group_tags: &[("group-owner", "emu")],
        backup_tags: &[("owner", "emu"), ("tier", "gold")],
        delete_automated_backups: Some(false),
        retained: true,
    },
    BackupCase {
        case: "the delete says nothing about the backups",
        identifier: "emu-cluster-group-default-backups",
        engine: "aurora-postgresql",
        backup_retention_period: 1,
        preferred_backup_window: "04:00-04:30",
        group_tags: &[("group-owner", "emu")],
        backup_tags: &[("owner", "emu")],
        delete_automated_backups: None,
        retained: false,
    },
    BackupCase {
        case: "the delete asks to remove the backups",
        identifier: "emu-cluster-group-removes-backups",
        engine: "aurora-mysql",
        backup_retention_period: 35,
        preferred_backup_window: "05:00-05:30",
        group_tags: &[],
        backup_tags: &[("owner", "emu")],
        delete_automated_backups: Some(true),
        retained: false,
    },
    BackupCase {
        case: "the delete keeps backups the create tagged with nothing",
        identifier: "emu-cluster-group-keeps-untagged-backups",
        engine: "aurora-postgresql",
        backup_retention_period: 20,
        preferred_backup_window: "06:00-06:30",
        group_tags: &[("group-owner", "emu")],
        backup_tags: &[],
        delete_automated_backups: Some(false),
        retained: true,
    },
];

/// Create one DB cluster group, with the tags the row assigns to the group and the ones it
/// assigns to the group's automated backups.
async fn create_group(router: &MultiServiceRouter, row: &BackupCase) -> (u16, String) {
    let mut request: Vec<(String, String)> = vec![
        (
            "DBClusterGroupIdentifier".to_string(),
            row.identifier.to_string(),
        ),
        ("Engine".to_string(), row.engine.to_string()),
        (
            "BackupRetentionPeriod".to_string(),
            row.backup_retention_period.to_string(),
        ),
        (
            "PreferredBackupWindow".to_string(),
            row.preferred_backup_window.to_string(),
        ),
    ];
    for (index, (key, value)) in row.group_tags.iter().enumerate() {
        request.push((format!("Tags.Tag.{}.Key", index + 1), (*key).to_string()));
        request.push((format!("Tags.Tag.{}.Value", index + 1), (*value).to_string()));
    }
    if !row.backup_tags.is_empty() {
        request.push((
            "TagSpecifications.item.1.ResourceType".to_string(),
            CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE.to_string(),
        ));
        for (index, (key, value)) in row.backup_tags.iter().enumerate() {
            request.push((
                format!("TagSpecifications.item.1.Tags.Tag.{}.Key", index + 1),
                (*key).to_string(),
            ));
            request.push((
                format!("TagSpecifications.item.1.Tags.Tag.{}.Value", index + 1),
                (*value).to_string(),
            ));
        }
    }
    call(router, "CreateDBClusterGroup", &request).await
}

/// The group's automated backups, narrowed by the identifier the caller chose.
async fn read_backups_by_identifier(
    router: &MultiServiceRouter,
    named: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroupAutomatedBackups",
        &params!["DBClusterGroupIdentifier" => named],
    )
    .await
}

/// The same report, narrowed by the group's immutable resource id — "use the resource ID for
/// a DB cluster group that was deleted", the one member that still names a group this service
/// no longer holds.
async fn read_backups_by_resource_id(
    router: &MultiServiceRouter,
    resource_id: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroupAutomatedBackups",
        &params!["DBClusterGroupResourceId" => resource_id],
    )
    .await
}

/// `DescribeDBClusterGroups` for one group.
async fn read_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroups",
        &params!["DBClusterGroupIdentifier" => named],
    )
    .await
}

/// The one `<DBClusterGroupAutomatedBackup>` subtree a report carries.
fn the_backup(case: &str, body: &str) -> String {
    let reported = subtrees(body, "DBClusterGroupAutomatedBackup");
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: exactly one set of automated backups must be reported, got {body}"
    );
    reported.into_iter().next().expect("checked just above")
}

/// Assert every member of one row against a reported `DBClusterGroupAutomatedBackup`, for the
/// `status` it is expected to report and the `resource_id` of the group it belongs to.
fn assert_backup_members(
    case: &str,
    backup: &str,
    row: &BackupCase,
    status: &str,
    resource_id: &str,
) {
    let folded = row.identifier.to_ascii_lowercase();
    for (member, expected) in [
        ("DBClusterGroupIdentifier", folded.clone()),
        ("DBClusterGroupResourceId", resource_id.to_string()),
        ("Status", status.to_string()),
        ("Engine", row.engine.to_string()),
        (
            "BackupRetentionPeriod",
            row.backup_retention_period.to_string(),
        ),
        (
            "PreferredBackupWindow",
            row.preferred_backup_window.to_string(),
        ),
        ("Region", REGION.to_string()),
        (
            "DBClusterGroupArn",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-group:{resource_id}"),
        ),
    ] {
        let reported = text(backup, member);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {member} {expected:?}, got {reported:?} in {backup}"
        );
    }
    // The backups are named by their OWN ARN: the resource type their member's pattern
    // publishes, and a `cgab-` token in the lowercase hexadecimal alphabet it admits.
    let arn = text(backup, "DBClusterGroupAutomatedBackupArn");
    let prefix =
        format!("arn:aws:rds:{REGION}:{ACCOUNT}:{CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE}:cgab-");
    let token = arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected the backups' ARN to start with {prefix:?}, got {arn:?}")
    });
    assert!(
        !token.is_empty()
            && token
                .chars()
                .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character)),
        "case {case:?}: expected an opaque hexadecimal backup token, got {token:?}"
    );
    // "The time when the DB cluster group was created, in Universal Coordinated Time (UTC)."
    let created = text(backup, "DBClusterGroupCreateTime");
    assert!(
        created.starts_with("20") && created.ends_with('Z'),
        "case {case:?}: expected a UTC create time, got {created:?}"
    );
    // "The earliest and latest times to which you can restore the DB cluster group from these
    // automated backups": a window the backups cover, never before the group was created.
    for member in ["EarliestTime", "LatestTime"] {
        let reported = optional_text(backup, member);
        assert!(
            reported
                .as_deref()
                .is_some_and(|value| value.starts_with("20") && value.ends_with('Z')),
            "case {case:?}: expected a restore-window {member}, got {reported:?} in {backup}"
        );
    }
    let earliest = text(backup, "EarliestTime");
    assert!(
        earliest >= created,
        "case {case:?}: the window cannot start before the group existed: {earliest:?} < \
         {created:?}"
    );
    // "The tags assigned to the automated backups of the DB cluster group": the ones the
    // create assigned THEM, never the group's own.
    assert_backup_tags(case, backup, row.backup_tags);
}

/// Assert the `TagList` of a reported set of automated backups.
fn assert_backup_tags(case: &str, backup: &str, expected: &[(&str, &str)]) {
    let keys = texts(backup, "Key");
    let values = texts(backup, "Value");
    let expected_keys: Vec<String> = expected.iter().map(|(key, _)| (*key).to_string()).collect();
    let expected_values: Vec<String> = expected
        .iter()
        .map(|(_, value)| (*value).to_string())
        .collect();
    assert_eq!(
        keys, expected_keys,
        "case {case:?}: expected the backups' tag keys {expected_keys:?}, got {keys:?} in \
         {backup}"
    );
    assert_eq!(
        values, expected_values,
        "case {case:?}: expected the backups' tag values {expected_values:?}, got {values:?} in \
         {backup}"
    );
}

/// RULE: a delete removes the DB cluster group, and its automated backups outlive it when and
/// only when the request asked for exactly that — reported `retained` under the group's
/// immutable resource id, carrying the tags the create assigned to them, until
/// `DeleteDBClusterGroupAutomatedBackup` reclaims them.
#[tokio::test]
async fn a_group_delete_keeps_its_automated_backups_only_when_the_request_asks() {
    let router = emulator();

    for row in BACKUP_CASES {
        let folded = row.identifier.to_ascii_lowercase();
        expect_ok(row.case, create_group(&router, row).await);

        // The backups of a group this service HOLDS: polled to `active` — a REPORTING call,
        // so only a transition this service's clock owes can end the loop.
        let (live, _polls) = poll_until(
            row.case,
            "the group's automated backups to become active",
            || read_backups_by_identifier(&router, &folded),
            |status, body| {
                status == 200 && text(&the_backup(row.case, body), "Status") == ACTIVE
            },
        )
        .await;
        let live = the_backup(row.case, &live);
        let resource_id = text(&live, "DBClusterGroupResourceId");
        assert_backup_members(row.case, &live, row, ACTIVE, &resource_id);
        let backup_arn = text(&live, "DBClusterGroupAutomatedBackupArn");
        // ... and the resource id reaches the same backups, which is the member a caller keeps
        // for after the group is gone.
        let by_id = expect_ok(
            row.case,
            read_backups_by_resource_id(&router, &resource_id).await,
        );
        assert_eq!(
            text(&the_backup(row.case, &by_id), "DBClusterGroupAutomatedBackupArn"),
            backup_arn,
            "case {:?}: both members must reach the one set of backups, got {by_id}",
            row.case
        );

        // The delete is accepted and answers the group as it now stands.
        let mut request = params!["DBClusterGroupIdentifier" => folded.clone()].to_vec();
        if let Some(asked) = row.delete_automated_backups {
            request.push(("DeleteAutomatedBackups", asked.to_string()));
        }
        let deleted = expect_ok(
            row.case,
            call(&router, "DeleteDBClusterGroup", &request).await,
        );
        for (member, expected) in [
            ("DBClusterGroupIdentifier", folded.clone()),
            ("Status", GROUP_DELETING.to_string()),
        ] {
            let reported = text(&deleted, member);
            assert_eq!(
                reported, expected,
                "case {:?}: expected the accepted delete to report {member} {expected:?}, got \
                 {reported:?} in {deleted}",
                row.case
            );
        }
        // ... and the group is gone from every later read once the removal comes due.
        poll_until(
            row.case,
            "the deleted group to stop being reported",
            || read_group(&router, &folded),
            |status, _body| status == 404,
        )
        .await;

        match row.retained {
            // "If you keep them, Amazon RDS retains them": the backups are reported
            // `retained` under the id that still names them, with everything they carried
            // while the group was there.
            true => {
                let (kept, _polls) = poll_until(
                    row.case,
                    "the kept automated backups to be reported as retained",
                    || read_backups_by_resource_id(&router, &resource_id),
                    |status, body| {
                        status == 200 && text(&the_backup(row.case, body), "Status") == RETAINED
                    },
                )
                .await;
                let kept = the_backup(row.case, &kept);
                assert_backup_members(row.case, &kept, row, RETAINED, &resource_id);
                assert_eq!(
                    text(&kept, "DBClusterGroupAutomatedBackupArn"),
                    backup_arn,
                    "case {:?}: the backups keep the ARN a caller read before the delete, got \
                     {kept}",
                    row.case
                );
                // The identifier of the deleted group still narrows the report to them:
                // "including retained automated backups of deleted DB cluster groups".
                let by_name = expect_ok(
                    row.case,
                    read_backups_by_identifier(&router, &folded).await,
                );
                assert_eq!(
                    text(&the_backup(row.case, &by_name), "Status"),
                    RETAINED,
                    "case {:?}: the deleted group's identifier must still reach its retained \
                     backups, got {by_name}",
                    row.case
                );

                // ... and the reclamation path removes them, answering them as it leaves them:
                // on their way out, still covering the window they were retained with.
                let reclaimed = expect_ok(
                    row.case,
                    call(
                        &router,
                        "DeleteDBClusterGroupAutomatedBackup",
                        &params!["DBClusterGroupResourceId" => resource_id.clone()],
                    )
                    .await,
                );
                assert_eq!(
                    text(&reclaimed, "Status"),
                    DELETING,
                    "case {:?}: expected the reclaimed backups to report {DELETING}, got \
                     {reclaimed}",
                    row.case
                );
                assert_backup_tags(row.case, &reclaimed, row.backup_tags);
                for member in ["EarliestTime", "LatestTime"] {
                    let reported = optional_text(&reclaimed, member);
                    assert!(
                        reported
                            .as_deref()
                            .is_some_and(|value| value.starts_with("20") && value.ends_with('Z')),
                        "case {:?}: expected the delete envelope to carry the restore window's \
                         {member}, got {reported:?} in {reclaimed}",
                        row.case
                    );
                }
                // A second reclamation of the same backups names backups nothing holds.
                expect_error(
                    row.case,
                    call(
                        &router,
                        "DeleteDBClusterGroupAutomatedBackup",
                        &params!["DBClusterGroupResourceId" => resource_id.clone()],
                    )
                    .await,
                    404,
                    BACKUP_NOT_FOUND,
                );
            }
            // "The default is to remove the automated backups immediately after the DB cluster
            // group is deleted": nothing outlives the group, so the report answers the modelled
            // not-found fault for the id that named them.
            false => {
                let (gone, _polls) = poll_until(
                    row.case,
                    "the removed automated backups to stop being reported",
                    || read_backups_by_resource_id(&router, &resource_id),
                    |status, _body| status == 404,
                )
                .await;
                let code = text(&gone, "Code");
                assert_eq!(
                    code, BACKUP_NOT_FOUND,
                    "case {:?}: expected {BACKUP_NOT_FOUND}, got {code:?} in {gone}",
                    row.case
                );
                let message = text(&gone, "Message");
                assert_eq!(
                    message, DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE,
                    "case {:?}: expected {DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE:?}, \
                     got {message:?}",
                    row.case
                );
            }
        }
    }
}

/// RULE: the automated backups of a group this service still holds go WITH that group — the
/// group's own delete is what retires them — so a call naming them is refused and removes
/// nothing, in the one fixed sentence Aurora answers, which carries no part of the request.
#[tokio::test]
async fn the_automated_backups_of_a_live_group_cannot_be_reclaimed() {
    let router = emulator();
    // Two groups, so the refusal is read for more than one request: a different identifier —
    // one of them spelled in mixed case — on each of the two engines a DB cluster group takes,
    // which is what the sentence must not vary with.
    let groups: &[(&str, &str)] = &[
        ("emu-cluster-group-live-backups", "aurora-mysql"),
        ("EMU-Cluster-Group-Live-PG", "aurora-postgresql"),
    ];
    for (identifier, engine) in groups {
        expect_ok(
            "the create",
            call(
                &router,
                "CreateDBClusterGroup",
                &params![
                    "DBClusterGroupIdentifier" => *identifier,
                    "Engine" => *engine,
                ],
            )
            .await,
        );
        // Read while the group is still coming up: its backups are `creating` then `active`, as
        // their own status list reads, and both are statuses of a LIVE group.
        let (live, _polls) = poll_until(
            "the live group",
            "the group's automated backups to be reported",
            || read_backups_by_identifier(&router, identifier),
            |status, body| {
                status == 200
                    && [CREATING, ACTIVE].contains(&text(&the_backup("the live group", body), "Status").as_str())
            },
        )
        .await;
        let resource_id = text(&the_backup("the live group", &live), "DBClusterGroupResourceId");

        let refused = expect_error(
            "the live group's backups",
            call(
                &router,
                "DeleteDBClusterGroupAutomatedBackup",
                &params!["DBClusterGroupResourceId" => resource_id.clone()],
            )
            .await,
            400,
            INVALID_BACKUP_STATE,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message, LIVE_GROUP_MESSAGE,
            "case {identifier:?}: expected {LIVE_GROUP_MESSAGE:?}, got {message:?} in {refused}"
        );
        // And it carries nothing of the request: the sentence is the same whatever the group is
        // called, so a client keying on it is not reading a per-run name.
        assert!(
            !message.contains(identifier) && !message.contains(&resource_id),
            "case {identifier:?}: expected a refusal that names neither the group nor its \
             resource id, got {message:?}"
        );
        // Nothing was removed: the backups are still the live group's own.
        let still_there = expect_ok(
            "the live group's backups after the refusal",
            read_backups_by_resource_id(&router, &resource_id).await,
        );
        let status = text(&the_backup("the live group", &still_there), "Status");
        assert!(
            [CREATING, ACTIVE].contains(&status.as_str()),
            "case {identifier:?}: expected the refused call to leave the live group's backups, \
             got {status:?} in {still_there}"
        );
    }
}

/// RULE: a delete is refused where the group's own `DeletionProtection` conflicts with it,
/// where its delete is already running, and where the identifier names no group of the Region
/// — and a refused delete leaves the group and its automated backups exactly as they were.
#[tokio::test]
async fn a_group_delete_is_refused_where_the_group_or_the_region_says_so() {
    let router = emulator();

    // An identifier this Region holds no group for.
    let unknown = "emu-cluster-group-nothing-created";
    let missing = expect_error(
        "an identifier that names no group",
        call(
            &router,
            "DeleteDBClusterGroup",
            &params!["DBClusterGroupIdentifier" => unknown],
        )
        .await,
        404,
        GROUP_NOT_FOUND,
    );
    let expected = DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE;
    let message = text(&missing, "Message");
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?} in {missing}"
    );

    // "You can't delete a DB cluster group that has deletion protection enabled."
    let protected = "emu-cluster-group-protected";
    expect_ok(
        "the protected create",
        call(
            &router,
            "CreateDBClusterGroup",
            &params![
                "DBClusterGroupIdentifier" => protected,
                "Engine" => "aurora-postgresql",
                "DeletionProtection" => true,
            ],
        )
        .await,
    );
    let refused = expect_error(
        "a group with deletion protection enabled",
        call(
            &router,
            "DeleteDBClusterGroup",
            &params!["DBClusterGroupIdentifier" => protected],
        )
        .await,
        400,
        INVALID_GROUP_STATE,
    );
    let expected = DELETION_PROTECTED_CLUSTER_GROUP_MESSAGE;
    let message = text(&refused, "Message");
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?} in {refused}"
    );
    // The refused delete performed nothing: the group is still there and still has its
    // automated backups.
    let kept = expect_ok("the protected group", read_group(&router, protected).await);
    assert_eq!(
        text(&kept, "DBClusterGroupIdentifier"),
        protected,
        "expected the protected group to survive its refused delete, got {kept}"
    );
    expect_ok(
        "the protected group's backups",
        read_backups_by_identifier(&router, protected).await,
    );

    // A delete "can't be canceled or reverted after it begins": a second one inside the window
    // is the modelled state fault.
    let twice = "emu-cluster-group-deleted-twice";
    expect_ok(
        "the create",
        call(
            &router,
            "CreateDBClusterGroup",
            &params![
                "DBClusterGroupIdentifier" => twice,
                "Engine" => "aurora-mysql",
            ],
        )
        .await,
    );
    expect_ok(
        "the first delete",
        call(
            &router,
            "DeleteDBClusterGroup",
            &params!["DBClusterGroupIdentifier" => twice],
        )
        .await,
    );
    let again = expect_error(
        "the second delete",
        call(
            &router,
            "DeleteDBClusterGroup",
            &params!["DBClusterGroupIdentifier" => twice],
        )
        .await,
        400,
        INVALID_GROUP_STATE,
    );
    let expected = db_cluster_group_already_deleting_message(twice, GROUP_DELETING);
    let message = text(&again, "Message");
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?} in {again}"
    );
}

/// RULE: the report narrows to ONE group's automated backups — by the identifier the caller
/// chose or by the immutable resource id, never by both — and a value that narrows it to
/// nothing is the modelled not-found fault rather than an empty list.
#[tokio::test]
async fn the_automated_backup_report_narrows_to_one_group_at_a_time() {
    let router = emulator();
    let identifier = "emu-cluster-group-report-narrowing";
    let created = expect_ok(
        "the create",
        call(
            &router,
            "CreateDBClusterGroup",
            &params![
                "DBClusterGroupIdentifier" => identifier,
                "Engine" => "aurora-mysql",
            ],
        )
        .await,
    );
    let resource_id = text(&created, "DBClusterGroupResourceId");

    // "You can't specify both DBClusterGroupIdentifier and DBClusterGroupResourceId."
    expect_error(
        "both narrowing members",
        call(
            &router,
            "DescribeDBClusterGroupAutomatedBackups",
            &params![
                "DBClusterGroupIdentifier" => identifier,
                "DBClusterGroupResourceId" => resource_id.clone(),
            ],
        )
        .await,
        400,
        INVALID_PARAMETER_COMBINATION,
    );

    // A value that narrows the report to nothing, in either member.
    for (case, request) in [
        (
            "an identifier that names no group",
            params!["DBClusterGroupIdentifier" => "emu-cluster-group-absent"],
        ),
        (
            "a resource id that names no group",
            params!["DBClusterGroupResourceId" => "clustergroup-00000000000000000000000000000000"],
        ),
    ] {
        let body = expect_error(
            case,
            call(&router, "DescribeDBClusterGroupAutomatedBackups", &request).await,
            404,
            BACKUP_NOT_FOUND,
        );
        let message = text(&body, "Message");
        assert_eq!(
            message, DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE,
            "case {case:?}: expected {DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE:?}, got \
             {message:?}"
        );
    }

    // The member publishes no filter name at all, so a filter is refused rather than ignored:
    // ignoring it would report backups the caller excluded.
    let filtered = expect_error(
        "an unsupported filter",
        call(
            &router,
            "DescribeDBClusterGroupAutomatedBackups",
            &params![
                "Filters.Filter.1.Name" => "status",
                "Filters.Filter.1.Values.Value.1" => RETAINED,
            ],
        )
        .await,
        400,
        INVALID_PARAMETER_VALUE,
    );
    let expected = unrecognized_filter_name_message("status");
    let message = text(&filtered, "Message");
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?} in {filtered}"
    );
}
