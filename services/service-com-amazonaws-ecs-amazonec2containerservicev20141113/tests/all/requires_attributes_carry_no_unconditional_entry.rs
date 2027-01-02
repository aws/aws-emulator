// SPDX-License-Identifier: CC0-1.0

//! WHICH container-runtime API versions a registered revision requires of the instance it may
//! be placed on — driven end to end over the shared wire harness in [`crate::ecs_wire`] and
//! read back through BOTH projections of the stored revision (`RegisterTaskDefinition` and
//! `DescribeTaskDefinition`), so a list rendered off the request rather than off the stored
//! record shows up as a difference between them.
//!
//! The rule under test:
//!
//! > `TaskDefinition$requiresAttributes` ("The container instance attributes required by your
//! > task ... These attributes are used when determining task placement for tasks hosted on
//! > Amazon EC2 instances") carries one entry per capability a FIELD of the revision needs, so
//! > a `com.amazonaws.ecs.capability.docker-remote-api.<version>` entry is required only where
//! > a field the container runtime's create call carries from that version on is DECLARED —
//! > never for the bare fact that the task's containers have to be created, and never for the
//! > capacity the task may be placed on. A revision that declares no such field requires no
//! > such version, and one that declares no capability-implying field at all requires NOTHING.
//!
//! The rows span what the rule generalises over: WHICH field is declared (a container's own
//! member, a task-level member, a volume's, the network mode), the KIND of capability it
//! contributes (a runtime API version, an agent capability, both, none), the NUMBER of
//! containers declaring it, and the launch type the registration pins — each row naming the
//! WHOLE list in the order the derivation reports it, so an entry no field of the row asks for
//! fails it wherever in the list it is placed.
//!
//! The capability names are spelled out here rather than imported, so a wrong name in the
//! implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service, ACCOUNT, SIGNED_REGION};

/// An image Amazon ECR Public serves to anyone, so a row needs a pull capability only where it
/// asks for one.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The prefix every attribute naming a container-runtime API version carries, as the agent
/// publishes its versions — the text whose PRESENCE this suite reads for a revision that
/// declares no field such a version carries.
const DOCKER_REMOTE_API_PREFIX: &str = "com.amazonaws.ecs.capability.docker-remote-api.";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_24: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.24";
const DOCKER_1_25: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.25";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const DOCKER_PLUGIN_LOCAL: &str = "ecs.capability.docker-plugin.local";
const PID_IPC_NAMESPACE_SHARING: &str = "ecs.capability.pid-ipc-namespace-sharing";
const PRIVILEGED_CONTAINER: &str = "com.amazonaws.ecs.capability.privileged-container";
const ECR_AUTH: &str = "com.amazonaws.ecs.capability.ecr-auth";
const EXECUTION_ROLE_ECR_PULL: &str = "ecs.capability.execution-role-ecr-pull";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// A task size Fargate publishes, from `RegisterTaskDefinition$memory`'s documented cpu/memory
/// pairs, for the rows the registration pins to that capacity.
const TASK_CPU: &str = "512";
/// See [`TASK_CPU`].
const TASK_MEMORY: &str = "1024";

/// One container: the members every row carries, plus what the row declares.
fn container(name: &str, declared: Value) -> Value {
    let mut definition = json!({ "name": name, "image": IMAGE, "memory": 128 });
    crate::ecs_wire::with_members(&mut definition, declared);
    definition
}

/// An image a registry serves only to an authenticated principal, for the pull rows.
fn ecr_image() -> String {
    format!("{ACCOUNT}.dkr.ecr.{SIGNED_REGION}.amazonaws.com/app:1")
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
) -> Vec<(&'static str, Value)> {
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
            registered["taskDefinition"].clone(),
        ),
        ("DescribeTaskDefinition", described["taskDefinition"].clone()),
    ]
}

/// One row: what the registration declares beyond its family, and the WHOLE list of attributes
/// the revision it stores requires, in order.
struct Row {
    case: &'static str,
    /// The registration body, without `family`.
    request: fn() -> Value,
    expected: &'static [&'static str],
}

/// A single container declaring nothing an instance has to publish a capability for.
fn plain_bridge() -> Value {
    json!({ "networkMode": "bridge", "containerDefinitions": [container("app", json!({}))] })
}

/// Three such containers: however many a revision declares, none of them asks for a version.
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

/// The same, pinned to the capacity Amazon Web Services operates itself, where no container
/// instance of the caller's runs the task at all.
fn plain_fargate() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A container with elevated privileges: an agent capability with no API version of its own.
fn privileged() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container("app", json!({ "privileged": true }))],
    })
}

/// A container the agent PROBES, which needs the version that carries the probe it is created
/// with beside the capability for probing at all.
fn probed() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        )],
    })
}

/// A container created with HOST ENTRIES of its own (`ContainerDefinition$extraHosts` "maps to
/// `ExtraHosts` in the docker container create command").
fn extra_hosts() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "extraHosts": [{ "hostname": "db.internal", "ipAddress": "10.0.0.8" }] }),
        )],
    })
}

/// A container setting a NAMESPACED KERNEL PARAMETER, carried by a later version of the same
/// API than the host entries above.
fn system_controls() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "systemControls": [{ "namespace": "kernel.shmmax", "value": "68719476736" }] }),
        )],
    })
}

/// A revision whose task's containers share the PROCESS namespace, which that version carries.
fn pid_mode() -> Value {
    json!({
        "networkMode": "bridge",
        "pidMode": "task",
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A task given a DOCKER volume created through the driver Docker ships.
fn docker_volume_with_driver() -> Value {
    json!({
        "networkMode": "bridge",
        "volumes": [{
            "name": "shared",
            "dockerVolumeConfiguration": { "scope": "task", "driver": "local" },
        }],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// The same volume naming NO driver, so the create-call option that names one is not declared.
fn docker_volume_without_driver() -> Value {
    json!({
        "networkMode": "bridge",
        "volumes": [{ "name": "shared", "dockerVolumeConfiguration": { "scope": "task" } }],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A Fargate revision pulling an image as its execution role: agent capabilities beside the
/// attributes the network stack its task runs on asks for.
fn fargate_ecr_image_with_execution_role() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/ecsTaskExecutionRole"),
        "containerDefinitions": [container("app", json!({ "image": ecr_image() }))],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "a bridge revision declaring no capability-implying field",
        request: plain_bridge,
        expected: &[],
    },
    Row {
        case: "three such containers, none of which asks for a version",
        request: three_plain_containers,
        expected: &[],
    },
    Row {
        case: "the same pinned to the capacity Amazon Web Services operates",
        request: plain_fargate,
        expected: &[DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "a privileged container, an agent capability with no version of its own",
        request: privileged,
        expected: &[PRIVILEGED_CONTAINER],
    },
    Row {
        case: "a probed container, whose probe the create call carries from 1.29 on",
        request: probed,
        expected: &[CONTAINER_HEALTH_CHECK, DOCKER_1_29],
    },
    Row {
        case: "hosts-file entries, which the create call carries from 1.21 on",
        request: extra_hosts,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "a namespaced kernel parameter, which it carries from 1.24 on",
        request: system_controls,
        expected: &[DOCKER_1_24],
    },
    Row {
        case: "a shared process namespace, set at the version that carries it",
        request: pid_mode,
        expected: &[DOCKER_1_24, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "a Docker volume created through a driver",
        request: docker_volume_with_driver,
        expected: &[DOCKER_1_21, DOCKER_PLUGIN_LOCAL, DOCKER_1_25],
    },
    Row {
        case: "a Docker volume naming no driver",
        request: docker_volume_without_driver,
        expected: &[DOCKER_1_25],
    },
    Row {
        case: "an image pulled as the execution role of a Fargate revision",
        request: fargate_ecr_image_with_execution_role,
        expected: &[ECR_AUTH, EXECUTION_ROLE_ECR_PULL, DOCKER_1_18, TASK_ENI],
    },
];

/// RULE: the WHOLE list a revision requires is the capabilities its own fields need — so a
/// revision that declares none requires nothing at all, and no runtime API version is required
/// of it for creating its containers or for the capacity it may be placed on.
#[tokio::test]
async fn no_api_version_is_required_of_a_revision_that_declares_no_field_carried_by_one() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("nobasecap{index}");
        for (source, definition) in
            register_and_read(&router, &family, (row.request)(), case).await
        {
            let actual = required_attributes(&definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
            // The same rule read as a PRESENCE: a row that names no runtime API version
            // carries no attribute of that vocabulary, wherever in the list it would sit.
            let versions: Vec<&String> = actual
                .iter()
                .filter(|name| name.starts_with(DOCKER_REMOTE_API_PREFIX))
                .collect();
            let wanted: Vec<&&str> = row
                .expected
                .iter()
                .filter(|name| name.starts_with(DOCKER_REMOTE_API_PREFIX))
                .collect();
            assert_eq!(
                versions.len(),
                wanted.len(),
                "case {case:?}: {source} expected {} runtime API version(s) {wanted:?}, got \
                 {versions:?} in {definition}",
                wanted.len()
            );
        }
    }
}
