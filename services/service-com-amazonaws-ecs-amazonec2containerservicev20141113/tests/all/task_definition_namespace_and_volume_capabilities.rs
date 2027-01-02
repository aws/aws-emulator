// SPDX-License-Identifier: CC0-1.0

//! The container-instance attributes a revision requires for the NAMESPACES its containers are
//! created in and the VOLUMES its task is given, driven end to end over the shared wire harness
//! in [`crate::ecs_wire`] and read back through BOTH projections of the stored revision
//! (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a list rendered off the request
//! rather than off the record shows up as a difference between them.
//!
//! The rules under test:
//!
//! > 1. `TaskDefinition$requiresAttributes` ("The container instance attributes required by
//! >    your task") reports FIRST the container-runtime API version the NAMESPACES the task's
//! >    containers are created in are set at, where the revision sets one: the version
//! >    that carries the IPC namespace such a task's containers share
//! >    (`TaskDefinition$ipcMode`, "maps to `IpcMode` in the docker container create command")
//! >    where the revision sets one, else the version that carries their PROCESS namespace
//! >    (`$pidMode`) where it sets that, and no such version at all where it sets
//! >    neither. A revision that sets either namespace also requires the agent capability that
//! >    arranges them, and one that sets neither requires nothing of the kind.
//! > 2. A task given a DOCKER volume requires the runtime API version the agent creates one
//! >    through and, where the volume names a DRIVER (`DockerVolumeConfiguration$driver`, whose
//! >    value "must match the driver name provided by Docker because it is used for task
//! >    placement"), the version that carries that create-call option and the capability of
//! >    that PLUGIN, completed by the driver's own name — volume
//! >    by volume, in the order the revision declares them, once per capability. A volume that
//! >    is a plain bind mount of a host path asks for neither.
//!
//! The rows span what the rules generalise over: every value `pidMode` and `ipcMode` publish
//! (`smithy_query(query="shape", shape="com.amazonaws.ecs#PidMode")` -> `host`, `task`;
//! `#IpcMode` -> `host`, `task`, `none`), the two members set together, the KIND of volume a
//! revision declares (a bind mount, a Docker volume naming a driver, one naming none), WHICH
//! driver it names, HOW MANY volumes it declares, and the two rules crossed on one revision.
//!
//! The capability names are spelled out here rather than imported, so a wrong name in the
//! implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service};

/// An image Amazon ECR Public serves to anyone, so no row needs a pull capability.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_24: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.24";
const DOCKER_1_25: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.25";
const DOCKER_1_32: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.32";
const PID_IPC_NAMESPACE_SHARING: &str = "ecs.capability.pid-ipc-namespace-sharing";
const DOCKER_PLUGIN_LOCAL: &str = "ecs.capability.docker-plugin.local";
const DOCKER_PLUGIN_REXRAY_EBS: &str = "ecs.capability.docker-plugin.rexray/ebs";

/// One container declaring nothing an instance has to publish a capability for, so every entry
/// a row asserts on comes from the members the row itself declares.
fn containers() -> Value {
    json!([{ "name": "app", "image": IMAGE, "memory": 128 }])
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
    request["containerDefinitions"] = containers();
    request["networkMode"] = json!("bridge");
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

/// One row: what the registration declares beyond its family, containers and network mode, and
/// the WHOLE list of attributes the revision it stores requires, in order.
struct Row {
    case: &'static str,
    /// The members the registration declares beyond the ones every row carries.
    declares: fn() -> Value,
    expected: &'static [&'static str],
}

/// A revision that leaves both namespaces to the instance's own runtime.
fn no_namespace() -> Value {
    json!({})
}

/// The process namespace confined to the task.
fn pid_mode_task() -> Value {
    json!({ "pidMode": "task" })
}

/// The process namespace of the instance itself.
fn pid_mode_host() -> Value {
    json!({ "pidMode": "host" })
}

/// The IPC namespace confined to the task.
fn ipc_mode_task() -> Value {
    json!({ "ipcMode": "task" })
}

/// The IPC namespace of the instance itself.
fn ipc_mode_host() -> Value {
    json!({ "ipcMode": "host" })
}

/// The private IPC namespace, "not shared with other containers in a task or on the container
/// instance".
fn ipc_mode_none() -> Value {
    json!({ "ipcMode": "none" })
}

/// Both namespaces set at once: the later version carries them both.
fn both_namespaces() -> Value {
    json!({ "pidMode": "task", "ipcMode": "task" })
}

/// A volume that is a plain bind mount of a path on the instance.
fn bind_mount() -> Value {
    json!({ "volumes": [{ "name": "state", "host": { "sourcePath": "/var/lib/app" } }] })
}

/// A Docker volume created through the driver Docker ships itself.
fn docker_volume_local() -> Value {
    json!({
        "volumes": [{
            "name": "shared",
            "dockerVolumeConfiguration": { "scope": "task", "driver": "local" },
        }],
    })
}

/// One created through a driver installed as a plugin, so the capability is completed by the
/// name the volume carries rather than by one driver's.
fn docker_volume_plugin() -> Value {
    json!({
        "volumes": [{
            "name": "shared",
            "dockerVolumeConfiguration": { "scope": "shared", "driver": "rexray/ebs" },
        }],
    })
}

/// A Docker volume naming NO driver: created through no plugin.
fn docker_volume_without_driver() -> Value {
    json!({ "volumes": [{ "name": "shared", "dockerVolumeConfiguration": { "scope": "task" } }] })
}

/// Two Docker volumes naming different drivers, and a bind mount between them.
fn two_docker_volumes() -> Value {
    json!({
        "volumes": [
            {
                "name": "shared",
                "dockerVolumeConfiguration": { "scope": "task", "driver": "local" },
            },
            { "name": "state", "host": { "sourcePath": "/var/lib/app" } },
            {
                "name": "blocks",
                "dockerVolumeConfiguration": { "scope": "shared", "driver": "rexray/ebs" },
            },
        ],
    })
}

/// The same driver named by two volumes: one capability between them.
fn same_driver_twice() -> Value {
    json!({
        "volumes": [
            {
                "name": "shared",
                "dockerVolumeConfiguration": { "scope": "task", "driver": "local" },
            },
            {
                "name": "cache",
                "dockerVolumeConfiguration": { "scope": "task", "driver": "local" },
            },
        ],
    })
}

/// A Docker volume on a revision that also shares a namespace: the namespace's version comes
/// first, and the volume's capabilities follow it.
fn docker_volume_with_pid_mode() -> Value {
    json!({
        "pidMode": "task",
        "volumes": [{
            "name": "shared",
            "dockerVolumeConfiguration": { "scope": "task", "driver": "local" },
        }],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "neither namespace member, so no version is required for one",
        declares: no_namespace,
        expected: &[],
    },
    Row {
        case: "the process namespace confined to the task",
        declares: pid_mode_task,
        expected: &[DOCKER_1_24, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "the process namespace of the instance itself",
        declares: pid_mode_host,
        expected: &[DOCKER_1_24, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "the IPC namespace confined to the task",
        declares: ipc_mode_task,
        expected: &[DOCKER_1_32, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "the IPC namespace of the instance itself",
        declares: ipc_mode_host,
        expected: &[DOCKER_1_32, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "the private IPC namespace",
        declares: ipc_mode_none,
        expected: &[DOCKER_1_32, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "both namespaces, which the later version carries",
        declares: both_namespaces,
        expected: &[DOCKER_1_32, PID_IPC_NAMESPACE_SHARING],
    },
    Row {
        case: "a volume that is a plain bind mount of a host path",
        declares: bind_mount,
        expected: &[],
    },
    Row {
        case: "a Docker volume created through the driver Docker ships",
        declares: docker_volume_local,
        expected: &[DOCKER_1_21, DOCKER_PLUGIN_LOCAL, DOCKER_1_25],
    },
    Row {
        case: "a Docker volume created through an installed plugin",
        declares: docker_volume_plugin,
        expected: &[DOCKER_1_21, DOCKER_PLUGIN_REXRAY_EBS, DOCKER_1_25],
    },
    Row {
        case: "a Docker volume naming no driver at all",
        declares: docker_volume_without_driver,
        expected: &[DOCKER_1_25],
    },
    Row {
        case: "two Docker volumes with a bind mount between them, in the declared order",
        declares: two_docker_volumes,
        expected: &[
            DOCKER_1_21,
            DOCKER_PLUGIN_LOCAL,
            DOCKER_1_25,
            DOCKER_PLUGIN_REXRAY_EBS,
        ],
    },
    Row {
        case: "the same driver named by two volumes is one capability",
        declares: same_driver_twice,
        expected: &[DOCKER_1_21, DOCKER_PLUGIN_LOCAL, DOCKER_1_25],
    },
    Row {
        case: "a Docker volume on a revision that shares the process namespace",
        declares: docker_volume_with_pid_mode,
        expected: &[
            DOCKER_1_24,
            DOCKER_1_21,
            DOCKER_PLUGIN_LOCAL,
            DOCKER_1_25,
            PID_IPC_NAMESPACE_SHARING,
        ],
    },
];

/// RULES 1 and 2: the version a revision requires for the namespaces it sets follows those
/// members, and its volumes contribute the capabilities the agent needs to create them — read
/// back through BOTH projections of the stored revision.
#[tokio::test]
async fn namespace_and_volume_capabilities_follow_the_members_the_registration_declared() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("nsvolcap{index}");
        for (source, definition) in
            register_and_read(&router, &family, (row.declares)(), case).await
        {
            let actual = required_attributes(&definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
            for name in &actual {
                let carried = actual.iter().filter(|other| *other == name).count();
                assert_eq!(
                    carried, 1,
                    "case {case:?}: {source} expected {name} once, got {carried} in {definition}"
                );
            }
        }
    }
}
