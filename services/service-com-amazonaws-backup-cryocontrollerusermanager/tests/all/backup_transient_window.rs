// SPDX-License-Identifier: CC0-1.0

//! How long the backup a start accepted stays in flight — both ends of the window.
//!
//! RULE under test: **the completion this service owes a started backup — the job's
//! `CREATED` -> `COMPLETED` and the `CREATING` -> `COMPLETED` of the recovery point it
//! writes — falls due a span AFTER the call that accepted it and inside the window this
//! project fixes for a transition the clock owes, so the request that FOLLOWS the start
//! still finds the backup in flight while a client that polls the job from that same first
//! call observes it settle inside one round of its poll.** Both ends matter: a completion
//! owed at the start's own instant leaves a client no window to stop the backup in or to be
//! refused the delete of a point not written yet, and one owed a multi-second stretch later
//! costs every client that waits for the backup — and every cross-service sequence built on
//! one — a whole round of its poll for work this emulator has already done.
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` ->
//! `CREATED | PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED |
//! PARTIAL`, and `smithy_query(query="operation",
//! operation="StartBackupJob,DescribeBackupJob")`.
//!
//! What this suite pins that its siblings do not: the UPPER end of that window, read off
//! the due instants the start recorded for the job AND for the point it wrote.
//! `started_job_is_in_flight_for_the_next_request.rs` pins the lower end — that the window
//! exists at all — and `backup_job_completes_when_its_backup_is_taken.rs` what the settled
//! job and point report.
//!
//! The rows differ along what the rule generalises over: the type of the protected resource
//! the backup is taken of, including an ARN form that names neither Region nor account, and
//! whether the start asks for an index beside the data.
//!
//! No case is decided by how fast the host runs: the due instants are read off the store,
//! and the settled state is looked for again until it is reported rather than waited for.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::vault_and_backup_job::{
    create_vault, router_with_engine, settled_backup_job, start_job, string_at, ACCOUNT, REGION,
};

/// The widest window a transition this emulator's clock owes may fall due in. Spelled out
/// here rather than imported, so a wrong constant in the implementation cannot make this
/// suite pass: it is the top of the band this project fixes for such a transition, and it
/// is far shorter than one round of a client's poll.
const WIDEST_TRANSIENT_WINDOW: Duration = Duration::from_millis(750);

/// The terminal state a backup that was taken comes to rest in, and the progress it
/// reports there (model enums `BackupJobState` and the `PercentDone` of a finished job).
const JOB_COMPLETED: &str = "COMPLETED";
const PERCENT_DONE_COMPLETE: &str = "100.0";

/// One row: the protected resource the backup is taken of, the vault it lands in, and what
/// the start asks for beside the data.
///
/// Every row is a backup this service performs ITSELF, which is the window this suite is
/// about: this target mounts AWS Backup alone, so no other service holds the resource the
/// row names and none of them mints an artefact for it. A backup whose recovery point IS
/// another service's artefact waits for that service's clock instead
/// (`NATIVE_ARTEFACT_BACKUP_SETTLE_AFTER`), and is pinned across the two services by
/// `core/router/tests/all/backup_ec2_artefact_is_ready_when_the_job_completes.rs`.
struct Row {
    case: &'static str,
    vault: &'static str,
    resource_arn: String,
    extras: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an EFS file system",
            vault: "transient-window-efs",
            resource_arn: format!(
                "arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-0123456789abcdef0"
            ),
            extras: json!({}),
        },
        Row {
            case: "a DynamoDB table",
            vault: "transient-window-ddb",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders"),
            extras: json!({}),
        },
        Row {
            case: "an EBS volume",
            vault: "transient-window-ebs",
            resource_arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0"),
            extras: json!({}),
        },
        Row {
            case: "an S3 bucket, whose ARN names neither Region nor account, indexed",
            vault: "transient-window-s3",
            resource_arn: "arn:aws:s3:::orders-archive".to_string(),
            extras: json!({ "Index": "ENABLED" }),
        },
    ]
}

/// The role every row's backup is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// The instants the store holds for the backup `job_id` and for the point it wrote: when
/// each was created, and when the clock owes each its completion.
fn stored_windows(
    engine: &engine::InMemoryEngine,
    job_id: &str,
) -> ((SystemTime, SystemTime), (SystemTime, SystemTime)) {
    use service_com_amazonaws_backup_cryocontrollerusermanager::state as backup;

    let state = backup::service_state(engine).expect("the backup store of this engine");
    let store = state.lock();
    let job = store
        .backup_jobs
        .get(job_id)
        .unwrap_or_else(|| panic!("the started job {job_id:?} is stored"));
    let point = store
        .recovery_points
        .get(&job.recovery_point_arn)
        .unwrap_or_else(|| {
            panic!(
                "the point {:?} the job wrote is stored",
                job.recovery_point_arn
            )
        });
    (
        (job.creation_date, job.settles_at),
        (point.creation_date, point.settles_at),
    )
}

/// THE RULE, over the protected-resource types a start accepts a backup of.
#[tokio::test]
async fn a_started_backup_is_owed_its_completion_inside_one_poll_round() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let (status, created) = create_vault(&router, row.vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );

        let mut request = json!({
            "BackupVaultName": row.vault,
            "ResourceArn": row.resource_arn,
            "IamRoleArn": role(),
        });
        for (member, value) in row.extras.as_object().expect("an object of members") {
            request[member] = value.clone();
        }
        let (status, started) = start_job(&router, &request.to_string()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartBackupJob 200, got {status} {started:?}"
        );
        let job_id = string_at(&started, "BackupJobId");

        // BOTH ENDS OF THE WINDOW, read off the store the start wrote: the completion is
        // owed LATER than the call that accepted the backup — so the next request still
        // finds it in flight — and no later than the widest window a clock-owed transition
        // may fall due in, so a client polling from that request observes it settle.
        let ((job_created, job_due), (point_created, point_due)) = stored_windows(&engine, &job_id);
        for (record, created_at, due_at) in [
            ("the job", job_created, job_due),
            ("the point it wrote", point_created, point_due),
        ] {
            assert!(
                due_at > created_at,
                "case {case:?}: {record} must be owed its completion after the call that \
                 accepted the backup, got created {created_at:?} due {due_at:?}"
            );
            assert!(
                due_at <= created_at + WIDEST_TRANSIENT_WINDOW,
                "case {case:?}: {record} must be owed its completion inside \
                 {WIDEST_TRANSIENT_WINDOW:?} of that call, got created {created_at:?} due \
                 {due_at:?}"
            );
        }

        // AND THE WINDOW CLOSES: the settle falls due on the clock, so the job is looked at
        // again until it reports the state its backup came to.
        let settled = settled_backup_job(&router, case, &job_id).await;
        assert_eq!(
            (
                settled.get("State").and_then(Value::as_str),
                settled.get("PercentDone").and_then(Value::as_str),
            ),
            (Some(JOB_COMPLETED), Some(PERCENT_DONE_COMPLETE)),
            "case {case:?}: expected the backup to come to rest completed, got {settled:?}"
        );
        assert!(
            settled.get("CompletionDate").is_some(),
            "case {case:?}: a settled job reports the instant its backup completed, \
             got {settled:?}"
        );
    }
}
