// SPDX-License-Identifier: CC0-1.0

//! The NETWORK MODE a task's containers are created with, weighed against the
//! container-instance capabilities the revision requires — driven end to end over the shared
//! wire harness in [`crate::ecs_wire`] and read back through BOTH projections of the stored
//! revision (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a list rendered off
//! the request rather than off the record shows up as a difference between them.
//!
//! The rule under test:
//!
//! > `TaskDefinition$requiresAttributes` ("The container instance attributes required by your
//! > task") carries the container-runtime API version the task's containers are CREATED at,
//! > one container-agent capability per FEATURE the revision declares that
//! > only an instance publishing that capability can serve, and nothing a revision does not
//! > declare. The one further thing the network
//! > MODE
//! > contributes is the stack its containers are created on: `host` and `awsvpc` attach the
//! > task to the EC2 network stack ("The `host` and `awsvpc` network modes ... use the EC2
//! > network stack instead of the virtualized network stack provided by the `bridge` mode")
//! > — the API version both need and
//! > the agent capability that allocates an `awsvpc` task "an
//! > elastic network interface" of its own — while `bridge`, the documented default a
//! > revision declaring no mode runs under, and `none` ask for nothing further.
//!
//! The rows span what the rule generalises over: every value of the `NetworkMode` enum plus
//! the request that declares none (the documented default, "If no network mode is specified,
//! the default is `bridge`"), crossed with the features a container declares — none at all, a
//! mount only one API version carries, a log configuration, namespaced kernel parameters, a
//! probe, and elevated privileges — so each feature's own attributes are asserted under every
//! mode. The capability names are spelled out here rather than imported, so a wrong name in
//! the implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service};

/// An image every container here starts from, which needs no principal to pull: no row is
/// about the registry.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:1.27";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_22: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.22";
const DOCKER_1_24: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.24";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const TASK_ENI: &str = "ecs.capability.task-eni";
const DRIVER_SPLUNK: &str = "com.amazonaws.ecs.capability.logging-driver.splunk";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const PRIVILEGED_CONTAINER: &str = "com.amazonaws.ecs.capability.privileged-container";

/// One container of a registration: the members every row carries, plus what the row declares.
fn container(declared: &Value) -> Value {
    let mut definition = json!({ "name": "app", "image": IMAGE, "memory": 128 });
    for (member, value) in declared.as_object().into_iter().flatten() {
        definition[member.as_str()] = value.clone();
    }
    definition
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

/// One mode column: the `networkMode` the registration declares (`None` declares none), and
/// the attributes the network stack that mode creates the task's containers on contributes
/// — the EC2 stack's floor for `host`, that floor and the interface capability for `awsvpc`,
/// and nothing further for the container runtime's own virtualized stack.
struct ModeColumn {
    case: &'static str,
    declared: Option<&'static str>,
    networking: &'static [&'static str],
}

/// Every value of the `NetworkMode` enum, plus the request that declares none.
const MODES: &[ModeColumn] = &[
    ModeColumn {
        case: "no networkMode at all",
        declared: None,
        networking: &[],
    },
    ModeColumn {
        case: "bridge",
        declared: Some("bridge"),
        networking: &[],
    },
    ModeColumn {
        case: "none",
        declared: Some("none"),
        networking: &[],
    },
    ModeColumn {
        case: "host",
        declared: Some("host"),
        networking: &[DOCKER_1_18],
    },
    ModeColumn {
        case: "awsvpc",
        declared: Some("awsvpc"),
        networking: &[DOCKER_1_18, TASK_ENI],
    },
];

/// One feature row: what the container declares beyond its name, image and memory, the
/// attributes that feature contributes before the ones the revision as a whole needs, in order,
/// and the ones it contributes AFTER them (the runtime API version a probe is carried by is
/// derived last).
struct FeatureRow {
    case: &'static str,
    declares: fn() -> Value,
    attributes: &'static [&'static str],
    trailing: &'static [&'static str],
}

/// A container that declares nothing an instance has to publish a capability for.
fn plain() -> Value {
    json!({})
}

/// A container that mounts a `tmpfs` — the member "maps to the `--tmpfs` option to docker
/// run", which that runtime's API serves from 1.22 on.
fn tmpfs_mount() -> Value {
    json!({ "linuxParameters": { "tmpfs": [{ "containerPath": "/run", "size": 64 }] } })
}

/// A container that names a log driver and passes it no options: `logConfiguration` "requires
/// version 1.18 of the Docker Remote API or greater on your container instance", beside the
/// attribute of the driver it names.
fn log_configuration() -> Value {
    json!({ "logConfiguration": { "logDriver": "splunk" } })
}

/// A container that sets a namespaced kernel parameter of its own IPC namespace
/// (`SystemControl$namespace`, "maps to `Sysctls` in the docker container create command").
fn system_control() -> Value {
    json!({ "systemControls": [{ "namespace": "kernel.shmmax", "value": "68719476736" }] })
}

/// A container the agent PROBES: the shape's required `command` and nothing else. The probe a
/// container is created with needs the runtime API version that carries it too
/// ([`DOCKER_1_29`]), beside the capability the agent publishes for probing at all.
fn health_check() -> Value {
    json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } })
}

/// A container given elevated privileges on the instance it runs on.
fn privileged() -> Value {
    json!({ "privileged": true })
}

/// The features, each legal under every mode above, so the same row is read in all five.
const FEATURES: &[FeatureRow] = &[
    FeatureRow {
        case: "no feature at all",
        declares: plain,
        attributes: &[],
        trailing: &[],
    },
    FeatureRow {
        case: "a tmpfs mount",
        declares: tmpfs_mount,
        attributes: &[DOCKER_1_22],
        trailing: &[],
    },
    FeatureRow {
        case: "a log configuration naming a driver",
        declares: log_configuration,
        attributes: &[DRIVER_SPLUNK, DOCKER_1_18],
        trailing: &[],
    },
    FeatureRow {
        case: "a namespaced kernel parameter",
        declares: system_control,
        attributes: &[DOCKER_1_24],
        trailing: &[],
    },
    FeatureRow {
        case: "a probed container",
        declares: health_check,
        attributes: &[CONTAINER_HEALTH_CHECK],
        trailing: &[DOCKER_1_29],
    },
    FeatureRow {
        case: "a privileged container",
        declares: privileged,
        attributes: &[PRIVILEGED_CONTAINER],
        trailing: &[],
    },
];

/// RULE: the stack a task's containers are created on is the one thing the mode contributes,
/// so one revision's list is the same under every mode but for that stack — the EC2 one
/// `host` and `awsvpc` attach the task to — and a revision that declares no feature at all on
/// the virtualized stack requires the API version its containers are created at and nothing
/// else.
#[tokio::test]
async fn the_network_mode_contributes_the_stack_its_containers_are_created_on() {
    let router = service();

    for (mode_index, mode) in MODES.iter().enumerate() {
        for (feature_index, feature) in FEATURES.iter().enumerate() {
            let case = &format!("{} with {}", mode.case, feature.case);
            let mut request = json!({ "containerDefinitions": [container(&(feature.declares)())] });
            if let Some(declared) = mode.declared {
                request["networkMode"] = json!(declared);
            }
            // The WHOLE list: the version the revision's containers are CREATED at, then what
            // the container's feature needs, then what the
            // task's own network stack needs, and
            // last the version a probe is carried by — one entry per capability, in that order.
            let mut expected: Vec<&str> = vec![DOCKER_1_21];
            for name in feature
                .attributes
                .iter()
                .chain(mode.networking)
                .chain(feature.trailing)
            {
                if !expected.contains(name) {
                    expected.push(name);
                }
            }

            let family = format!("modecap{mode_index}x{feature_index}");
            for (source, definition) in register_and_read(&router, &family, request, case).await {
                let actual = required_attributes(&definition, case);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: {source} expected requiresAttributes {expected:?}, got \
                     {actual:?} in {definition}"
                );
            }
        }
    }
}

/// RULE, from the other side: a member the container runtime's CREATE call carries for a
/// container asks for no API version beyond the one that container is CREATED at — neither the
/// hosts-file
/// entries one container is created with (`ContainerDefinition$extraHosts` "maps to
/// `ExtraHosts` in the docker container create command") nor the soft memory limit it
/// is reserved (`$memoryReservation` "maps to `MemoryReservation`" in the same command), for
/// which no instance publishes a capability at all — so the list is the same under every mode
/// but for the stack that mode attaches the task to.
#[tokio::test]
async fn create_call_members_contribute_only_the_api_version_they_need() {
    let router = service();

    // `extraHosts` is the task's own under `awsvpc` ("This parameter isn't supported for ...
    // tasks that use the `awsvpc` network mode"), so that row names the modes it is legal
    // under; the soft limit is legal under every one.
    let rows: &[(&str, Value, &[&str], &[&str])] = &[
        (
            "hosts-file entries appended to one container",
            json!({ "extraHosts": [{ "hostname": "db", "ipAddress": "10.0.0.8" }] }),
            &["bridge", "host", "none"],
            &[DOCKER_1_21],
        ),
        (
            "the soft memory limit one container is reserved",
            json!({ "memoryReservation": 64 }),
            &["bridge", "host", "none", "awsvpc"],
            &[],
        ),
    ];

    for (row_index, (case, declares, modes, feature_attributes)) in rows.iter().enumerate() {
        for mode in *modes {
            let case = &format!("{case} under networkMode={mode}");
            let request = json!({
                "networkMode": mode,
                "containerDefinitions": [container(declares)],
            });
            let mut expected: Vec<&str> = vec![DOCKER_1_21];
            for name in feature_attributes.iter() {
                if !expected.contains(name) {
                    expected.push(name);
                }
            }
            // Beside it, only what the task's own network stack needs.
            for name in MODES
                .iter()
                .find(|column| column.declared == Some(*mode))
                .map(|column| column.networking)
                .unwrap_or(&[])
            {
                if !expected.contains(name) {
                    expected.push(name);
                }
            }

            let family = format!("featurecap121r{row_index}{mode}");
            for (source, definition) in
                register_and_read(&router, &family, request, case).await
            {
                let actual = required_attributes(&definition, case);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: {source} expected requiresAttributes {expected:?}, got \
                     {actual:?} in {definition}"
                );
            }
        }
    }
}
