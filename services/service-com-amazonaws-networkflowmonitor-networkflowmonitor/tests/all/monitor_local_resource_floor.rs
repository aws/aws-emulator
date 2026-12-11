// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FLOOR an `UpdateMonitor` leaves a monitor's resource
//! lists above, driven over the service's own `restJson1` wire protocol through the
//! shared harness (`tests/all/harness.rs`).
//!
//! The RULE under test: an update may not leave a stored list outside the bounds
//! the create's own member carries in the model, so because
//! `CreateMonitorInput.localResources` is `@required` with `@length(min: 1)`
//! (`smithy_query(query="operation",operation="CreateMonitor")`) an update whose
//! removals would leave `localResources` empty is refused with the modelled
//! `ValidationException` (HTTP 400, naming `localResourcesToRemove`) and the record
//! is left exactly as it was. `remoteResources` carries no such minimum — it is
//! optional on the create — so emptying the remote list stays allowed.

use serde_json::{json, Value};

use crate::harness::{await_condition, Answer, Emulator};

/// A monitor resource list as the wire carries it: one `{type, identifier}` entry
/// per pair. The types are the ones the model declares for
/// `MonitorLocalResourceType` / `MonitorRemoteResourceType`.
fn resources(entries: &[(&str, &str)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(resource_type, identifier)| {
                json!({ "type": resource_type, "identifier": identifier })
            })
            .collect(),
    )
}

/// How many entries a response's resource list carries.
fn count_of(list: &Value) -> usize {
    list.as_array().map_or(0, Vec::len)
}

/// What an update of the table below must answer with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Refused 400 `ValidationException`, with the record untouched.
    Refused,
    /// Accepted, leaving the named numbers of entries in the two lists.
    Accepted { local: usize, remote: usize },
}

/// One row of the floor table: the monitor to create, the update to apply, and
/// what the update must answer.
struct Row {
    case: &'static str,
    name: &'static str,
    local: Vec<(&'static str, &'static str)>,
    remote: Vec<(&'static str, &'static str)>,
    update: Value,
    outcome: Outcome,
}

/// `count` distinct local resources of one type, identified by `prefix` plus an
/// index — the caller-chosen free text an entry's `identifier` is.
fn many(prefix: &'static str, count: usize) -> Vec<(&'static str, &'static str)> {
    const IDS: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
    IDS.iter()
        .take(count)
        .map(|id| (prefix, *id))
        .collect::<Vec<_>>()
}

/// The table. The rows differ along how many local resources the monitor holds,
/// which of them the request removes, the resource types involved, whether the
/// request also adds entries, and which of the two lists is being emptied.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the monitor's only local resource removed",
            name: "floor-one-local",
            local: vec![("AWS::EC2::VPC", "vpc-1")],
            remote: vec![],
            update: json!({ "localResourcesToRemove": resources(&[("AWS::EC2::VPC", "vpc-1")]) }),
            outcome: Outcome::Refused,
        },
        Row {
            case: "both local resources removed in one request",
            name: "floor-two-local",
            local: vec![("AWS::EC2::VPC", "vpc-1"), ("AWS::EC2::Subnet", "subnet-2")],
            remote: vec![("AWS::AWSService", "S3")],
            update: json!({
                "localResourcesToRemove": resources(&[
                    ("AWS::EC2::VPC", "vpc-1"),
                    ("AWS::EC2::Subnet", "subnet-2"),
                ])
            }),
            outcome: Outcome::Refused,
        },
        Row {
            case: "three local resources of three types, every one removed",
            name: "floor-three-types",
            local: vec![
                ("AWS::EC2::VPC", "vpc-1"),
                ("AWS::AvailabilityZone", "us-west-2a"),
                ("AWS::EKS::Cluster", "cluster-a"),
            ],
            remote: vec![],
            update: json!({
                "localResourcesToRemove": resources(&[
                    ("AWS::EC2::VPC", "vpc-1"),
                    ("AWS::AvailabilityZone", "us-west-2a"),
                    ("AWS::EKS::Cluster", "cluster-a"),
                ])
            }),
            outcome: Outcome::Refused,
        },
        Row {
            case: "eight local resources, every one removed: the count dimension",
            name: "floor-eight-local",
            local: many("AWS::EC2::Subnet", 8),
            remote: vec![],
            update: json!({ "localResourcesToRemove": resources(&many("AWS::EC2::Subnet", 8)) }),
            outcome: Outcome::Refused,
        },
        Row {
            case: "every local resource removed, plus entries the monitor does not hold",
            name: "floor-with-absent",
            local: vec![("AWS::Region", "eu-west-1")],
            remote: vec![],
            update: json!({
                "localResourcesToRemove": resources(&[
                    ("AWS::Region", "eu-west-1"),
                    ("AWS::EC2::VPC", "vpc-absent"),
                ])
            }),
            outcome: Outcome::Refused,
        },
        Row {
            case: "the last local resource removed while a remote one is added",
            name: "floor-with-remote-add",
            local: vec![("AWS::EC2::VPC", "vpc-1")],
            remote: vec![],
            update: json!({
                "localResourcesToRemove": resources(&[("AWS::EC2::VPC", "vpc-1")]),
                "remoteResourcesToAdd": resources(&[("AWS::AWSService", "DynamoDB")]),
            }),
            outcome: Outcome::Refused,
        },
        Row {
            case: "every local resource removed and a different one added back: the floor holds",
            name: "floor-swap-whole-list",
            local: vec![("AWS::EC2::VPC", "vpc-1")],
            remote: vec![],
            update: json!({
                "localResourcesToRemove": resources(&[("AWS::EC2::VPC", "vpc-1")]),
                "localResourcesToAdd": resources(&[("AWS::Region", "ap-south-1")]),
            }),
            outcome: Outcome::Accepted {
                local: 1,
                remote: 0,
            },
        },
        Row {
            case: "all but one local resource removed: an update down TO the floor is accepted",
            name: "floor-down-to-one",
            local: many("AWS::EC2::Subnet", 3),
            remote: vec![("AWS::Region", "us-east-1")],
            update: json!({ "localResourcesToRemove": resources(&many("AWS::EC2::Subnet", 2)) }),
            outcome: Outcome::Accepted {
                local: 1,
                remote: 1,
            },
        },
        Row {
            case: "seven of eight local resources removed",
            name: "floor-eight-down-to-one",
            local: many("AWS::EC2::Subnet", 8),
            remote: vec![],
            update: json!({ "localResourcesToRemove": resources(&many("AWS::EC2::Subnet", 7)) }),
            outcome: Outcome::Accepted {
                local: 1,
                remote: 0,
            },
        },
        Row {
            case: "every remote resource removed: the remote list carries no minimum",
            name: "floor-empty-remote",
            local: vec![("AWS::EC2::VPC", "vpc-1")],
            remote: vec![("AWS::AWSService", "S3"), ("AWS::Region", "us-east-2")],
            update: json!({
                "remoteResourcesToRemove": resources(&[
                    ("AWS::AWSService", "S3"),
                    ("AWS::Region", "us-east-2"),
                ])
            }),
            outcome: Outcome::Accepted {
                local: 1,
                remote: 0,
            },
        },
        Row {
            case: "both lists emptied at once: refused for the local list alone",
            name: "floor-empty-both",
            local: vec![("AWS::EC2::VPC", "vpc-1")],
            remote: vec![("AWS::AWSService", "S3")],
            update: json!({
                "localResourcesToRemove": resources(&[("AWS::EC2::VPC", "vpc-1")]),
                "remoteResourcesToRemove": resources(&[("AWS::AWSService", "S3")]),
            }),
            outcome: Outcome::Refused,
        },
    ]
}

/// The monitor as a reader reports it once the clock has settled it, so a later
/// comparison is against a record nothing but the update can still move.
async fn settled(emulator: &Emulator, name: &str, case: &str) -> Answer {
    await_condition(
        || emulator.get_monitor(name),
        |read| read.status == 200 && read.text("monitorStatus") == "ACTIVE",
        case,
    )
    .await
}

#[tokio::test]
async fn an_update_never_leaves_a_monitor_without_a_local_resource() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    for row in rows() {
        let created = emulator
            .create_monitor(json!({
                "monitorName": row.name,
                "scopeArn": scope_arn,
                "localResources": resources(&row.local),
                "remoteResources": resources(&row.remote),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the monitor under test must be created, got {} with body {}",
            row.case, created.status, created.body
        );
        let before = settled(&emulator, row.name, row.case).await;

        let answer = emulator.update_monitor(row.name, row.update.clone()).await;
        match row.outcome {
            Outcome::Refused => {
                assert_eq!(
                    answer.status, 400,
                    "case {:?}: expected 400 for an update that would empty localResources, \
                     got {} with body {}",
                    row.case, answer.status, answer.body
                );
                assert_eq!(
                    answer.class(),
                    "ValidationException",
                    "case {:?}: expected ValidationException, got {:?} with body {}",
                    row.case,
                    answer.class(),
                    answer.body
                );
                assert!(
                    answer.sentence().contains("localResourcesToRemove"),
                    "case {:?}: the refusal names the member it refuses, got {:?}",
                    row.case,
                    answer.sentence()
                );
                // NOTHING is applied by a refused update: the record — both lists
                // and `modifiedAt` — is exactly as it was.
                let after = emulator.get_monitor(row.name).await;
                assert_eq!(
                    after.body, before.body,
                    "case {:?}: a refused update changes nothing, got {} instead of {}",
                    row.case, after.body, before.body
                );
            }
            Outcome::Accepted { local, remote } => {
                assert_eq!(
                    answer.status, 200,
                    "case {:?}: expected 200, got {} with body {}",
                    row.case, answer.status, answer.body
                );
                assert_eq!(
                    count_of(answer.member("localResources")),
                    local,
                    "case {:?}: expected {local} localResources, got {:?}",
                    row.case,
                    answer.member("localResources")
                );
                assert_eq!(
                    count_of(answer.member("remoteResources")),
                    remote,
                    "case {:?}: expected {remote} remoteResources, got {:?}",
                    row.case,
                    answer.member("remoteResources")
                );
                // The answer is the state: the following read reports it.
                let after = emulator.get_monitor(row.name).await;
                for member in ["localResources", "remoteResources"] {
                    assert_eq!(
                        after.member(member),
                        answer.member(member),
                        "case {:?}: GetMonitor reports what the update stored for {member}, \
                         got {:?} after {:?}",
                        row.case,
                        after.member(member),
                        answer.member(member)
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn the_update_floor_is_the_create_s_own_bound() {
    // The floor an update keeps is the minimum the CREATE's member carries, so a
    // create naming an empty `localResources` is refused the same way — and a
    // monitor whose local list is empty is reachable by neither path.
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    let empty_create = emulator
        .create_monitor(json!({
            "monitorName": "floor-empty-create",
            "scopeArn": scope_arn,
            "localResources": resources(&[]),
        }))
        .await;
    assert_eq!(
        empty_create.status, 400,
        "a create naming no local resource is refused, got {} with body {}",
        empty_create.status, empty_create.body
    );
    assert_eq!(
        empty_create.class(),
        "ValidationException",
        "expected ValidationException for an empty localResources, got {:?} with body {}",
        empty_create.class(),
        empty_create.body
    );
    let absent = emulator.get_monitor("floor-empty-create").await;
    assert_eq!(
        absent.status, 404,
        "a refused create stores no monitor, got {} with body {}",
        absent.status, absent.body
    );

    // And the floor holds ACROSS calls: removing the local resources one at a time
    // stops at the last one rather than passing it.
    let created = emulator
        .create_monitor(json!({
            "monitorName": "floor-one-at-a-time",
            "scopeArn": scope_arn,
            "localResources": resources(&many("AWS::EC2::Subnet", 4)),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the monitor under test must be created, got {} with body {}",
        created.status, created.body
    );
    let mut held = 4usize;
    for (index, entry) in many("AWS::EC2::Subnet", 4).into_iter().enumerate() {
        let answer = emulator
            .update_monitor(
                "floor-one-at-a-time",
                json!({ "localResourcesToRemove": resources(&[entry]) }),
            )
            .await;
        if held > 1 {
            held -= 1;
            assert_eq!(
                answer.status, 200,
                "round {index}: a removal that leaves {held} local resources is accepted, \
                 got {} with body {}",
                answer.status, answer.body
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "round {index}: the removal of the last local resource is refused, \
                 got {} with body {}",
                answer.status, answer.body
            );
        }
        let read = emulator.get_monitor("floor-one-at-a-time").await;
        assert_eq!(
            count_of(read.member("localResources")),
            held,
            "round {index}: expected {held} local resources in the store, got {:?}",
            read.member("localResources")
        );
    }
    assert_eq!(
        held, 1,
        "the list stops at the floor rather than passing it, got {held}"
    );
}
