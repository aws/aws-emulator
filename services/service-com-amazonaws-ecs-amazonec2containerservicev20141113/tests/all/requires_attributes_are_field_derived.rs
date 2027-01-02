// SPDX-License-Identifier: CC0-1.0

//! Where every attribute a registered revision requires COMES FROM, driven end to end over
//! the shared wire harness in [`crate::ecs_wire`] and read back through BOTH projections of
//! the stored revision (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a list
//! rendered off the request rather than off the record shows up as a difference between them.
//!
//! The rule under test:
//!
//! > `TaskDefinition$requiresAttributes` ("The container instance attributes required by your
//! > task ... These attributes are used when determining task placement for tasks hosted on
//! > Amazon EC2 instances") is derived from the FIELDS the registration submitted and from
//! > nothing else: every entry is the container-agent capability a declared feature needs, or
//! > the container-runtime API version a declared field is carried by, or one the network
//! > stack the task's containers are created on asks for — and nothing is required of a
//! > revision for the CAPACITY it may be placed on. So dropping the field an entry is
//! > derived from drops that entry and leaves the rest of the list as it was, and a revision
//! > whose fields need nothing requires the version its containers are CREATED at and
//! > nothing else.
//!
//! The first table reads the rule as a DIFFERENCE: each row registers the same revision with
//! and without one field and names the attributes that field contributes, so an entry the
//! emulator carries for a revision that declares nothing fails every row it is not derived
//! from. The rows span what the rule generalises
//! over: which field is declared
//! (a container's own members, a member of its log configuration, a task-level member, the
//! network mode), the KIND of field (a number, a string, a list, a map, a structure, a
//! boolean), how many containers declare it, and the capability kinds it contributes (an
//! agent capability, a runtime API version, several at once, none at all).
//!
//! The second table reads the same rule as the WHOLE list a class of revisions requires, in
//! order, so the POSITION each attribute is reported at is read too.
//!
//! The capability names are spelled out here rather than imported, so a wrong name in the
//! implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service, ACCOUNT, SIGNED_REGION};

/// An image Amazon ECR Public serves to anyone, so a row needs a pull capability only where it
/// asks for one.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_17: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.17";
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_19: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.19";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_22: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.22";
const DOCKER_1_24: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.24";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const CONTAINER_ORDERING: &str = "ecs.capability.container-ordering";
const PRIVILEGED_CONTAINER: &str = "com.amazonaws.ecs.capability.privileged-container";
const DRIVER_SPLUNK: &str = "com.amazonaws.ecs.capability.logging-driver.splunk";
const ECR_AUTH: &str = "com.amazonaws.ecs.capability.ecr-auth";
const EXECUTION_ROLE_ECR_PULL: &str = "ecs.capability.execution-role-ecr-pull";
const EXECUTION_ROLE_AWSLOGS: &str = "ecs.capability.execution-role-awslogs";
const DRIVER_AWSLOGS: &str = "com.amazonaws.ecs.capability.logging-driver.awslogs";
const FAULT_INJECTION: &str = "ecs.capability.fault-injection";
const TASK_IAM_ROLE: &str = "com.amazonaws.ecs.capability.task-iam-role";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// A task size Fargate publishes, from `RegisterTaskDefinition$memory`'s documented cpu/memory
/// pairs, for the rows whose task is sized at the task level.
const TASK_CPU: &str = "512";
/// See [`TASK_CPU`].
const TASK_MEMORY: &str = "1024";

/// One container: a name, the image and the hard memory limit every row carries, plus what the
/// row declares.
fn container(name: &str, declared: Value) -> Value {
    let mut definition = json!({ "name": name, "image": IMAGE, "memory": 128 });
    crate::ecs_wire::with_members(&mut definition, declared);
    definition
}

/// A registration in the documented default network mode whose one container declares
/// `declared` and nothing else.
fn bridge(declared: Value) -> Value {
    json!({ "networkMode": "bridge", "containerDefinitions": [container("app", declared)] })
}

/// An image held in a repository of this account's Amazon ECR registry, whose registry URI is
/// `<account>.dkr.ecr.<region>.amazonaws.com` — a registry that serves a pull only to an
/// authenticated principal.
fn ecr_image() -> String {
    format!("{ACCOUNT}.dkr.ecr.{SIGNED_REGION}.amazonaws.com/app:1")
}

/// The ARN of a role of this account, as IAM renders one.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The `name` of every attribute a projection's `requiresAttributes` carries, in the order it
/// reports them, and the empty list where the member is ABSENT.
fn required_attributes(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "requiresAttributes", case)
        .iter()
        .map(|attribute| {
            attribute["name"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a named attribute, got {attribute}")
                })
                .to_string()
        })
        .collect()
}

/// Register `request` under `family` and read the revision back, answering both projections of
/// the same stored revision.
async fn register_and_read(
    router: &MultiServiceRouter,
    family: &str,
    mut request: Value,
    case: &str,
) -> Vec<(&'static str, Vec<String>)> {
    request["family"] = json!(family);
    let registered = ok(router, "RegisterTaskDefinition", request, case).await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    vec![
        (
            "RegisterTaskDefinition",
            required_attributes(&registered["taskDefinition"], case),
        ),
        (
            "DescribeTaskDefinition",
            required_attributes(&described["taskDefinition"], case),
        ),
    ]
}

/// One row of the difference table: the same revision with and without ONE field, and the
/// attributes that field contributes.
struct DifferenceRow {
    case: &'static str,
    /// The registration that declares the field, without `family`.
    declared: fn() -> Value,
    /// The same registration with that field dropped.
    dropped: fn() -> Value,
    /// The attribute names the field contributes, in the order they are reported.
    contributes: &'static [&'static str],
}

/// A container reserving a SOFT memory limit, below the hard limit every container here
/// carries ("If you specify both, `memory` must be greater than `memoryReservation`").
fn with_memory_reservation() -> Value {
    bridge(json!({ "memoryReservation": 64 }))
}

/// Hosts-file entries appended to one container.
fn with_extra_hosts() -> Value {
    bridge(json!({ "extraHosts": [{ "hostname": "db", "ipAddress": "10.0.0.8" }] }))
}

/// A namespaced kernel parameter set in the container's own namespace.
fn with_system_controls() -> Value {
    bridge(json!({ "systemControls": [{ "namespace": "kernel.shmmax", "value": "68719476736" }] }))
}

/// A `tmpfs` mounted into the container.
fn with_tmpfs() -> Value {
    bridge(json!({ "linuxParameters": { "tmpfs": [{ "containerPath": "/run", "size": 64 }] } }))
}

/// A container given a NAME of its own.
fn with_hostname() -> Value {
    bridge(json!({ "hostname": "app-1" }))
}

/// A container given elevated privileges on the instance it runs on.
fn with_privileged() -> Value {
    bridge(json!({ "privileged": true }))
}

/// A container the agent PROBES: the shape's required `command` and nothing else.
fn with_health_check() -> Value {
    bridge(json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }))
}

/// A container naming a log driver, passed no options.
fn with_log_driver() -> Value {
    bridge(json!({ "logConfiguration": { "logDriver": "splunk" } }))
}

/// The same driver, passed options of its own.
fn with_log_driver_options() -> Value {
    bridge(json!({
        "logConfiguration": {
            "logDriver": "splunk",
            "options": { "splunk-url": "https://127.0.0.1:8088" },
        },
    }))
}

/// A container declaring nothing: the baseline every single-container row is read against.
fn plain_bridge() -> Value {
    bridge(json!({}))
}

/// Two containers, one probed and one whose start waits for that probe to pass.
fn with_depends_on() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [
            container("db", json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } })),
            container(
                "app",
                json!({ "dependsOn": [{ "containerName": "db", "condition": "HEALTHY" }] }),
            ),
        ],
    })
}

/// The same two containers with the wait dropped.
fn without_depends_on() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [
            container("db", json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } })),
            container("app", json!({})),
        ],
    })
}

/// Three containers, two of which set a namespaced kernel parameter of their own.
fn two_of_three_set_kernel_parameters() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [
            container(
                "app",
                json!({ "systemControls": [{ "namespace": "kernel.shmmax", "value": "1024" }] }),
            ),
            container("sidecar", json!({})),
            container(
                "logger",
                json!({ "systemControls": [{ "namespace": "net.core.somaxconn", "value": "64" }] }),
            ),
        ],
    })
}

/// The same three containers, none of them setting one.
fn three_plain_containers() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [
            container("app", json!({})),
            container("sidecar", json!({})),
            container("logger", json!({})),
        ],
    })
}

/// A task attached to the EC2 network stack with an interface of its own.
fn awsvpc() -> Value {
    json!({ "networkMode": "awsvpc", "containerDefinitions": [container("app", json!({}))] })
}

/// One attached to the instance's own network stack.
fn host_mode() -> Value {
    json!({ "networkMode": "host", "containerDefinitions": [container("app", json!({}))] })
}

/// A revision whose containers accept fault-injection requests, on a mode that serves them.
fn with_fault_injection() -> Value {
    json!({
        "networkMode": "host",
        "enableFaultInjection": true,
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A revision naming the role its containers assume.
fn with_task_role() -> Value {
    json!({
        "networkMode": "bridge",
        "taskRoleArn": role_arn("appTaskRole"),
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A container running an image a registry serves only to an authenticated principal.
fn with_ecr_image() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [json!({
            "name": "app",
            "image": ecr_image(),
            "memory": 128,
        })],
    })
}

const DIFFERENCE_ROWS: &[DifferenceRow] = &[
    DifferenceRow {
        case: "the soft memory limit one container is reserved, which needs no capability",
        declared: with_memory_reservation,
        dropped: plain_bridge,
        contributes: &[],
    },
    DifferenceRow {
        case: "two of three containers setting a kernel parameter report it once",
        declared: two_of_three_set_kernel_parameters,
        dropped: three_plain_containers,
        contributes: &[DOCKER_1_24],
    },
    DifferenceRow {
        case: "hosts-file entries appended to one container",
        declared: with_extra_hosts,
        dropped: plain_bridge,
        contributes: &[],
    },
    DifferenceRow {
        case: "a namespaced kernel parameter",
        declared: with_system_controls,
        dropped: plain_bridge,
        contributes: &[DOCKER_1_24],
    },
    DifferenceRow {
        case: "a tmpfs mount",
        declared: with_tmpfs,
        dropped: plain_bridge,
        contributes: &[DOCKER_1_22],
    },
    DifferenceRow {
        case: "a container given a name of its own",
        declared: with_hostname,
        dropped: plain_bridge,
        contributes: &[DOCKER_1_17],
    },
    DifferenceRow {
        case: "a privileged container",
        declared: with_privileged,
        dropped: plain_bridge,
        contributes: &[PRIVILEGED_CONTAINER],
    },
    DifferenceRow {
        case: "a probed container",
        declared: with_health_check,
        dropped: plain_bridge,
        contributes: &[CONTAINER_HEALTH_CHECK, DOCKER_1_29],
    },
    DifferenceRow {
        case: "a log configuration naming a driver",
        declared: with_log_driver,
        dropped: plain_bridge,
        contributes: &[DRIVER_SPLUNK, DOCKER_1_18],
    },
    DifferenceRow {
        case: "options passed to that same driver",
        declared: with_log_driver_options,
        dropped: with_log_driver,
        contributes: &[DOCKER_1_19],
    },
    DifferenceRow {
        case: "a container whose start waits on another container of the task",
        declared: with_depends_on,
        dropped: without_depends_on,
        contributes: &[CONTAINER_ORDERING],
    },
    DifferenceRow {
        case: "a task allocated an elastic network interface of its own",
        declared: awsvpc,
        dropped: plain_bridge,
        contributes: &[DOCKER_1_18, TASK_ENI],
    },
    DifferenceRow {
        case: "a task attached to the instance's own network stack",
        declared: host_mode,
        dropped: plain_bridge,
        contributes: &[DOCKER_1_18],
    },
    DifferenceRow {
        case: "fault-injection requests accepted from the task's containers",
        declared: with_fault_injection,
        dropped: host_mode,
        contributes: &[FAULT_INJECTION],
    },
    DifferenceRow {
        case: "the role the task's containers assume",
        declared: with_task_role,
        dropped: plain_bridge,
        contributes: &[TASK_IAM_ROLE],
    },
    DifferenceRow {
        case: "an image a registry serves only to an authenticated principal",
        declared: with_ecr_image,
        dropped: plain_bridge,
        contributes: &[ECR_AUTH],
    },
];

/// RULE: an attribute is there because a FIELD needs it — dropping that field drops exactly
/// the attributes it contributes and leaves the rest of the list as it was, so the only entry
/// a revision carries without declaring anything is the API version its containers are created
/// at.
#[tokio::test]
async fn every_attribute_is_derived_from_a_field_the_registration_declared() {
    let router = service();

    for (index, row) in DIFFERENCE_ROWS.iter().enumerate() {
        let case = row.case;
        let declared_lists =
            register_and_read(&router, &format!("fieldcapon{index}"), (row.declared)(), case).await;
        let dropped_lists =
            register_and_read(&router, &format!("fieldcapoff{index}"), (row.dropped)(), case).await;
        for ((source, declared), (_, dropped)) in declared_lists.iter().zip(dropped_lists.iter()) {
            for name in row.contributes {
                assert!(
                    declared.iter().any(|carried| carried == name),
                    "case {case:?}: {source} expected the declared revision to require \
                     {name}, got {declared:?}"
                );
                assert!(
                    !dropped.iter().any(|carried| carried == name),
                    "case {case:?}: {source} expected the revision without the field to \
                     require no {name}, got {dropped:?}"
                );
            }
            let remainder: Vec<String> = declared
                .iter()
                .filter(|name| !row.contributes.contains(&name.as_str()))
                .cloned()
                .collect();
            assert_eq!(
                &remainder, dropped,
                "case {case:?}: {source} expected dropping the field to leave \
                 {dropped:?}, got {declared:?} without {:?}",
                row.contributes
            );
            for name in declared {
                let carried = declared.iter().filter(|other| *other == name).count();
                assert_eq!(
                    carried, 1,
                    "case {case:?}: {source} expected {name} once, got {carried} in \
                     {declared:?}"
                );
            }
        }
    }
}

/// One row of the whole-list table: a registration, and every attribute the revision it stores
/// requires, in the order it reports them.
struct ListRow {
    case: &'static str,
    /// The registration body, without `family`.
    request: fn() -> Value,
    expected: &'static [&'static str],
}

/// An `awsvpc` revision sized at the task level whose container declares nothing: the
/// rendered-defaults class, whose list is its network stack's attributes alone.
fn awsvpc_task_sized() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// The same class running an image only an authenticated principal may pull, with the role the
/// pull is made as.
fn awsvpc_ecr_image_with_execution_role() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "executionRoleArn": role_arn("ecsTaskExecutionRole"),
        "containerDefinitions": [json!({
            "name": "app",
            "image": ecr_image(),
        })],
    })
}

/// The same class shipping one container's output to CloudWatch Logs under that role.
fn awsvpc_awslogs() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "executionRoleArn": role_arn("ecsTaskExecutionRole"),
        "containerDefinitions": [container(
            "app",
            json!({
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": { "awslogs-stream-prefix": "app" },
                },
            }),
        )],
    })
}

/// The same class with a probed container and one whose start waits for that probe.
fn awsvpc_probe_and_wait() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [
            container("db", json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } })),
            container(
                "app",
                json!({ "dependsOn": [{ "containerName": "db", "condition": "HEALTHY" }] }),
            ),
        ],
    })
}

/// An `awsvpc` revision the registration pinned to the caller's OWN capacity, where a
/// container instance runs the task.
fn awsvpc_pinned_to_ec2() -> Value {
    json!({
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["EC2"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

const LIST_ROWS: &[ListRow] = &[
    ListRow {
        case: "a task-sized awsvpc revision declaring nothing further",
        request: awsvpc_task_sized,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    ListRow {
        case: "an awsvpc revision pulling an image as its execution role",
        request: awsvpc_ecr_image_with_execution_role,
        expected: &[
            DOCKER_1_21,
            ECR_AUTH,
            EXECUTION_ROLE_ECR_PULL,
            DOCKER_1_18,
            TASK_ENI,
        ],
    },
    ListRow {
        case: "an awsvpc revision shipping one container's output with awslogs",
        request: awsvpc_awslogs,
        expected: &[
            DOCKER_1_21,
            DRIVER_AWSLOGS,
            EXECUTION_ROLE_AWSLOGS,
            DOCKER_1_19,
            DOCKER_1_18,
            TASK_ENI,
        ],
    },
    ListRow {
        case: "an awsvpc revision with a probed container and one that waits for it",
        request: awsvpc_probe_and_wait,
        expected: &[
            DOCKER_1_21,
            CONTAINER_HEALTH_CHECK,
            CONTAINER_ORDERING,
            DOCKER_1_18,
            TASK_ENI,
            DOCKER_1_29,
        ],
    },
    ListRow {
        case: "an awsvpc revision pinned to the caller's own capacity",
        request: awsvpc_pinned_to_ec2,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    ListRow {
        case: "a bridge revision whose only feature is a probe",
        request: with_health_check,
        expected: &[DOCKER_1_21, CONTAINER_HEALTH_CHECK, DOCKER_1_29],
    },
    ListRow {
        case: "a bridge revision declaring nothing at all",
        request: plain_bridge,
        expected: &[DOCKER_1_21],
    },
];

/// RULE, read as the WHOLE list: each attribute is reported at the position the derivation
/// puts it — the version the revision's containers are CREATED at first, then the
/// capabilities each container's own fields need, container by container,
/// then the revision's own, the network stack its containers are created on, and last the
/// runtime API version a probe and the startup-ordering feature are carried by.
#[tokio::test]
async fn the_derived_list_is_reported_in_the_order_the_derivation_takes_it() {
    let router = service();

    for (index, row) in LIST_ROWS.iter().enumerate() {
        let case = row.case;
        for (source, actual) in
            register_and_read(&router, &format!("listcap{index}"), (row.request)(), case).await
        {
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?}",
                row.expected
            );
        }
    }
}
