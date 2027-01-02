// SPDX-License-Identifier: CC0-1.0

//! What the call a client makes straight AFTER creating a file system is told about it.
//!
//! RULE under test: **a file system is provisioned within the call that creates it — the
//! create answers with the transient `creating` state it was minted in ("the
//! CreateFileSystem call returns while the file system's lifecycle state is still
//! creating", that operation's own doc), and the move to `available` is owed from the
//! instant that call returns — so the NEXT call a client makes finds it `available` and is
//! served what an available file system is served, whichever configuration it was created
//! with and whichever call that is.** The resources this service makes a caller genuinely
//! WAIT for keep the phase their own span covers
//! (`state::CREATING_FOR`): a mount target is owed its `available` a span after the call
//! that placed it, which is the boundary of the rule above.
//!
//! Why it matters: "Amazon EFS sets its lifecycle state to available, at which point you
//! can create one or more mount targets" — a client waits for that by POLLING
//! `DescribeFileSystems`, so a `creating` phase outlasting its next request costs it a
//! whole round of that poll for a transition nothing is still working on. The clients that
//! pay it are the cross-service sequences that create a file system and then use it (AWS
//! Backup taking a backup of one, and the restore that creates another), whose own
//! clock-owed transitions the same client budget has to cover.
//!
//! Member and value source: `smithy_query(query="shape", shape="LifeCycleState")` ->
//! `available | creating | deleted | deleting | error | updating`, and
//! `smithy_query(query="operation", operation="CreateFileSystem,DescribeFileSystems")`.
//!
//! The rows differ along what the rule generalises over: the configuration the create
//! carries (performance mode, throughput mode, encryption, One Zone placement, tags) and
//! WHICH call the client makes next — the two reads, and each family of call that is
//! refused while a file system is not `available`.
//!
//! Nothing here sleeps for a phase and nothing asserts on elapsed time: the due instants
//! are read off the store, and what a call is answered is read off the wire.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_efs_magnolioapiservice_v20150201::state;

use crate::harness::{policy_document, Emulator, Reply};

/// The two `LifeCycleState` values this suite reads.
const CREATING: &str = "creating";
const AVAILABLE: &str = "available";

/// The refusal every call that needs an available file system answers with while it is not
/// one — "Returned if the file system's lifecycle state is not available" — which no row
/// below may reach.
const NOT_AVAILABLE_STATUS: u16 = 409;
const NOT_AVAILABLE_ERROR: &str = "IncorrectFileSystemLifeCycleState";

/// One create this suite drives, named by the configuration it carries.
struct Created {
    case: &'static str,
    token: &'static str,
    extra: Value,
}

fn creates() -> Vec<Created> {
    vec![
        Created {
            case: "all defaults",
            token: "next-call-defaults",
            extra: json!({}),
        },
        Created {
            case: "maxIO performance",
            token: "next-call-max-io",
            extra: json!({ "PerformanceMode": "maxIO" }),
        },
        Created {
            case: "elastic throughput",
            token: "next-call-elastic",
            extra: json!({ "ThroughputMode": "elastic" }),
        },
        Created {
            case: "provisioned throughput",
            token: "next-call-provisioned",
            extra: json!({
                "ThroughputMode": "provisioned",
                "ProvisionedThroughputInMibps": 64.0,
            }),
        },
        Created {
            case: "encrypted",
            token: "next-call-encrypted",
            extra: json!({ "Encrypted": true }),
        },
        Created {
            case: "One Zone, which turns automatic backups on",
            token: "next-call-one-zone",
            extra: json!({ "AvailabilityZoneName": "us-east-1c" }),
        },
        Created {
            case: "two tags, one of them Name",
            token: "next-call-tagged",
            extra: json!({
                "Tags": [
                    { "Key": "Name", "Value": "next-call" },
                    { "Key": "team", "Value": "platform" },
                ],
            }),
        },
    ]
}

/// `CreateFileSystem` for one row, asserted to be served and to report the transient state
/// the create is answered in.
async fn created_file_system(efs: &Emulator, row: &Created) -> String {
    let mut body = json!({ "CreationToken": row.token });
    for (member, value) in row.extra.as_object().expect("an object of members") {
        body[member] = value.clone();
    }
    let created = efs.create_file_system(body).await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected CreateFileSystem 201, got {} {:?}",
        row.case, created.status, created.body
    );
    assert_eq!(
        created.string("LifeCycleState"),
        CREATING,
        "case {:?}: the create answers with the state the file system was minted in, got {:?}",
        row.case,
        created.get("LifeCycleState")
    );
    created.string("FileSystemId")
}

/// THE RULE, over the configurations a create may carry: the call after the create reports
/// `available`, and the store owes that move at the instant the create answered rather than
/// a span later.
#[tokio::test]
async fn the_read_after_a_create_reports_the_file_system_available() {
    let efs = Emulator::new();
    for row in creates() {
        let case = row.case;
        let id = created_file_system(&efs, &row).await;

        // THE NEXT CALL: the read a client waiting for the file system makes.
        let read = efs
            .describe_file_systems(&format!("FileSystemId={id}"))
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected DescribeFileSystems 200, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.get("FileSystems")[0]["LifeCycleState"],
            json!(AVAILABLE),
            "case {case:?}: the call after the create must find the file system available, \
             got {:?}",
            read.get("FileSystems")[0]
        );

        // The same for the other read a client waiting for what IT created makes: by the
        // creation token it chose.
        let by_token = efs
            .describe_file_systems(&format!("CreationToken={}", row.token))
            .await;
        assert_eq!(
            by_token.get("FileSystems")[0]["LifeCycleState"],
            json!(AVAILABLE),
            "case {case:?}: the read by creation token must find it available too, got {:?}",
            by_token.get("FileSystems")[0]
        );

        // AND THE DUE INSTANT THE CREATE RECORDED, read off the store: the move is owed at
        // the instant the create answered, not a span after it — so no case here is decided
        // by how fast the host runs.
        let (created_at, due_at) = efs.file_system_clock(&id);
        assert!(
            due_at <= created_at,
            "case {case:?}: the move to available must be owed from the create's own \
             instant, got created {created_at:?} due {due_at:?}"
        );
    }
}

/// Which call the client makes next is not part of the rule: every family of call that is
/// refused while a file system is not `available` is SERVED when it is the first call after
/// the create.
#[tokio::test]
async fn every_call_that_needs_an_available_file_system_is_served_after_the_create() {
    let efs = Emulator::new();
    let subnet = efs.account_subnet(0).await;
    // (case, what the client does next with the file system it just created).
    let rows: Vec<(&str, &str)> = vec![
        ("a mount target", "mount-target"),
        ("an access point", "access-point"),
        ("a backup policy", "backup-policy"),
        ("a lifecycle configuration", "lifecycle-configuration"),
        ("a file-system policy", "file-system-policy"),
        ("a throughput update", "update"),
        ("a replication configuration", "replication-configuration"),
    ];
    for (index, (case, next)) in rows.iter().enumerate() {
        let token = format!("next-call-{index}");
        let created = efs
            .create_file_system(json!({ "CreationToken": token }))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected CreateFileSystem 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.string("FileSystemId");

        let reply: Reply = match *next {
            "mount-target" => {
                efs.create_mount_target(json!({
                    "FileSystemId": id,
                    "SubnetId": subnet.subnet_id,
                }))
                .await
            }
            "access-point" => {
                efs.create_access_point(json!({
                    "ClientToken": format!("next-call-ap-{index}"),
                    "FileSystemId": id,
                }))
                .await
            }
            "backup-policy" => {
                efs.put_backup_policy(&id, json!({ "BackupPolicy": { "Status": "ENABLED" } }))
                    .await
            }
            "lifecycle-configuration" => {
                efs.send(
                    "PUT",
                    &format!("/2015-02-01/file-systems/{id}/lifecycle-configuration"),
                    Some(json!({ "LifecyclePolicies": [{ "TransitionToIA": "AFTER_30_DAYS" }] })),
                )
                .await
            }
            "file-system-policy" => {
                efs.put_file_system_policy(
                    &id,
                    json!({
                        "Policy": policy_document(json!({
                            "Effect": "Allow",
                            "Principal": { "AWS": "*" },
                            "Action": "elasticfilesystem:ClientMount",
                        }))
                        .to_string(),
                    }),
                )
                .await
            }
            "update" => {
                efs.send(
                    "PUT",
                    &format!("/2015-02-01/file-systems/{id}"),
                    Some(json!({ "ThroughputMode": "elastic" })),
                )
                .await
            }
            _ => {
                efs.create_replication_configuration(
                    &id,
                    json!({ "Destinations": [{ "Region": efs.region() }] }),
                )
                .await
            }
        };

        assert_ne!(
            (reply.status, reply.error_type.as_deref()),
            (NOT_AVAILABLE_STATUS, Some(NOT_AVAILABLE_ERROR)),
            "case {case:?}: the first call after the create must not be refused for the \
             file system's lifecycle state, got {} {:?}",
            reply.status,
            reply.body
        );
        assert!(
            (200..300).contains(&reply.status),
            "case {case:?}: the first call after the create must be served, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

/// THE BOUNDARY of the rule: the resources a caller genuinely waits for keep the transient
/// phase their own span covers, so a mount target placed in a subnet is owed its
/// `available` a span after the call that placed it — and reports `creating` in that
/// call's own answer.
#[tokio::test]
async fn a_mount_target_keeps_the_phase_its_own_span_covers() {
    let efs = Emulator::new();
    let subnet = efs.account_subnet(0).await;
    let case = "a mount target of an available file system";
    let file_system = efs.available_file_system("next-call-boundary").await;
    let before = SystemTime::now();
    let placed = efs
        .create_mount_target(json!({
            "FileSystemId": file_system,
            "SubnetId": subnet.subnet_id,
        }))
        .await;
    assert_eq!(
        placed.status, 200,
        "case {case:?}: expected CreateMountTarget 200, got {} {:?}",
        placed.status, placed.body
    );
    assert_eq!(
        placed.string("LifeCycleState"),
        CREATING,
        "case {case:?}: a mount target is placed in the transient state, got {:?}",
        placed.get("LifeCycleState")
    );
    // The due instant the placement recorded, read off the store: at least the span this
    // service gives that work after the call, so the phase is one a later call observes.
    let due_at = efs.mount_target_available_at(&placed.string("MountTargetId"));
    assert!(
        due_at >= before + state::CREATING_FOR,
        "case {case:?}: the mount target's available must be owed a span after the call, \
         got due {due_at:?} against {before:?} + {:?}",
        state::CREATING_FOR
    );
    // And it is reached: the CONDITION is polled, never a span slept for.
    let mount_target_id = placed.string("MountTargetId");
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = efs
            .describe_mount_targets(&format!("MountTargetId={mount_target_id}"))
            .await;
        if read.get("MountTargets")[0]["LifeCycleState"] == json!(AVAILABLE) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the mount target never reached available, last read {:?}",
            read.body
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How long the poll above keeps looking, and how long it waits between looks. The
/// deadline bounds nothing the rule is about: it is far longer than the span a mount
/// target's phase covers, so a slow host only polls more often.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(20);
