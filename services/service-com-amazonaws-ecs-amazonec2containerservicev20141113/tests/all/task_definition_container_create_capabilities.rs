// SPDX-License-Identifier: CC0-1.0

//! The container-runtime API versions a registered revision requires for the FEATURES that
//! need them, driven end to end over the shared wire harness in [`crate::ecs_wire`] and read
//! back through BOTH projections of the stored revision (`RegisterTaskDefinition` and
//! `DescribeTaskDefinition`), so a list rendered off the request rather than off the record
//! shows up as a difference between them.
//!
//! The rules under test:
//!
//! > 1. `TaskDefinition$requiresAttributes` ("The container instance attributes required by
//! >    your task") carries the container-runtime API version the task's containers are
//! >    CREATED at, then one entry per capability a FEATURE the revision declares
//! >    needs, and NOTHING else: a container-runtime API version beyond the create version
//! >    is required only where a field
//! >    the runtime's create call carries from that version on is declared (the namespaced
//! >    kernel parameters a container sets), and nothing at
//! >    all is required of a revision for the CAPACITY it may be placed on,
//! >    whatever its network mode.
//! > 2. A container the agent PROBES (`ContainerDefinition$healthCheck` "maps to
//! >    `HealthCheck` in the docker container create command") needs the API version that
//! >    carries the probe it is created with beside the capability the agent publishes for
//! >    probing at all — the same version a container whose start or stop waits on another
//! >    container of the task needs, derived once per revision and reported last.
//!
//! The rows span what the rules generalise over: every value of the `NetworkMode` enum plus
//! the registration that declares none, the launch types a registration pins, how MANY
//! containers the revision declares, which of them is probed, and the other features of the
//! same revision that contribute versions of their own — so the ORDER and the ONE-ENTRY-PER
//! -VERSION rule are read too. The capability names are spelled out here rather than imported,
//! so a wrong name in the implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service};

/// An image Amazon ECR Public serves to anyone, so no row needs a pull capability.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_24: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.24";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const CONTAINER_ORDERING: &str = "ecs.capability.container-ordering";
const CONTAINER_RESTART_POLICY: &str = "ecs.capability.container-restart-policy";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// A Fargate task size, from `RegisterTaskDefinition$memory`'s documented cpu/memory pairs, for
/// the rows whose task runs with an interface of its own.
const TASK_CPU: &str = "512";
/// See [`TASK_CPU`].
const TASK_MEMORY: &str = "1024";

/// One container: the members every row carries, plus what the row declares.
fn container(name: &str, declared: Value) -> Value {
    let mut definition = json!({ "name": name, "image": IMAGE, "memory": 128 });
    crate::ecs_wire::with_members(&mut definition, declared);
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

/// The same registration with no `networkMode` member at all ("If no network mode is
/// specified, the default is `bridge`").
fn plain_default_mode() -> Value {
    json!({ "containerDefinitions": [container("app", json!({}))] })
}

/// A task attached to the instance's own network stack.
fn plain_host() -> Value {
    json!({ "networkMode": "host", "containerDefinitions": [container("app", json!({}))] })
}

/// A task with no external connectivity.
fn plain_none() -> Value {
    json!({ "networkMode": "none", "containerDefinitions": [container("app", json!({}))] })
}

/// A task allocated an elastic network interface of its own, pinned to Fargate.
fn plain_awsvpc_fargate() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// Three containers, none of which declares a feature: the version is reported once for the
/// revision, not once per container.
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

/// A container setting a namespaced kernel parameter of its own IPC namespace, which needs a
/// LATER version of the same API — both entries are reported, one per version.
fn system_control() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "systemControls": [{ "namespace": "kernel.shmmax", "value": "68719476736" }] }),
        )],
    })
}

/// A container the agent may restart in place, which needs its own capability beside the
/// version.
fn restart_policy() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "restartPolicy": { "enabled": true, "restartAttemptPeriod": 60 } }),
        )],
    })
}

/// A container that reserves a SOFT memory limit (`ContainerDefinition$memoryReservation`
/// "maps to `MemoryReservation` in the docker container create command"), a member the create
/// call carries and no instance publishes a capability of its own for. Below the hard limit
/// every container here carries ("If you specify both, `memory` must be greater than
/// `memoryReservation`").
fn memory_reservation() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container("app", json!({ "memoryReservation": 64 }))],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "bridge, with no feature declared",
        request: plain_bridge,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "no networkMode member at all",
        request: plain_default_mode,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "host, whose task uses the instance's own network stack",
        request: plain_host,
        expected: &[DOCKER_1_21, DOCKER_1_18],
    },
    Row {
        case: "none, whose task has no external connectivity",
        request: plain_none,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "awsvpc pinned to Fargate, whose task has an interface of its own",
        request: plain_awsvpc_fargate,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "three containers declaring nothing require the create version once",
        request: three_plain_containers,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "a soft memory limit, a create-call member needing no capability of its own",
        request: memory_reservation,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "a namespaced kernel parameter, which needs its own version of the API",
        request: system_control,
        expected: &[DOCKER_1_21, DOCKER_1_24],
    },
    Row {
        case: "a container the agent may restart in place",
        request: restart_policy,
        expected: &[DOCKER_1_21, CONTAINER_RESTART_POLICY],
    },
];

/// RULE 1: a revision requires one attribute per capability a feature of it needs, and nothing
/// else.
#[tokio::test]
async fn a_revision_requires_only_what_its_features_need() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("createcap{index}");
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
            assert_no_repeats(&actual, case, source, &definition);
        }
    }
}

/// One capability is reported ONCE, at the position the feature that first needed it put it.
fn assert_no_repeats(actual: &[String], case: &str, source: &str, definition: &Value) {
    for name in actual {
        let carried = actual.iter().filter(|other| *other == name).count();
        assert_eq!(
            carried, 1,
            "case {case:?}: {source} expected {name} once, got {carried} in {definition}"
        );
    }
}

/// One row of the probe table: which containers declare a probe or a wait, and the WHOLE list
/// the revision requires.
struct ProbeRow {
    case: &'static str,
    containers: fn() -> Value,
    expected: &'static [&'static str],
}

/// A container that declares nothing: no probe, no wait.
fn unprobed() -> Value {
    json!([container("app", json!({}))])
}

/// A probed container, the shape's required `command` and nothing else.
fn probed() -> Value {
    json!([container(
        "app",
        json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
    )])
}

/// A probed container whose probe also carries the grace period before a failure counts
/// (`HealthCheck$startPeriod`), which asks for no further version.
fn probed_with_start_period() -> Value {
    json!([container(
        "app",
        json!({
            "healthCheck": {
                "command": ["CMD-SHELL", "exit 0"],
                "interval": 30,
                "timeout": 5,
                "retries": 3,
                "startPeriod": 60,
            },
        }),
    )])
}

/// Two probed containers: the version is reported once for the revision.
fn two_probed() -> Value {
    json!([
        container(
            "app",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        ),
        container(
            "sidecar",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        ),
    ])
}

/// A probed container and one whose start waits for it: two features needing the same version.
fn probed_and_waiting() -> Value {
    json!([
        container(
            "db",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        ),
        container(
            "app",
            json!({ "dependsOn": [{ "containerName": "db", "condition": "HEALTHY" }] }),
        ),
    ])
}

const PROBE_ROWS: &[ProbeRow] = &[
    ProbeRow {
        case: "a container that is neither probed nor waited on",
        containers: unprobed,
        expected: &[DOCKER_1_21],
    },
    ProbeRow {
        case: "a probed container",
        containers: probed,
        expected: &[DOCKER_1_21, CONTAINER_HEALTH_CHECK, DOCKER_1_29],
    },
    ProbeRow {
        case: "a probe that also carries its grace period",
        containers: probed_with_start_period,
        expected: &[DOCKER_1_21, CONTAINER_HEALTH_CHECK, DOCKER_1_29],
    },
    ProbeRow {
        case: "two probed containers report the version once",
        containers: two_probed,
        expected: &[DOCKER_1_21, CONTAINER_HEALTH_CHECK, DOCKER_1_29],
    },
    ProbeRow {
        case: "a probed container and one that waits for it to pass",
        containers: probed_and_waiting,
        expected: &[
            DOCKER_1_21,
            CONTAINER_HEALTH_CHECK,
            CONTAINER_ORDERING,
            DOCKER_1_29,
        ],
    },
];

/// One row of the no-feature table: a registration body, and whether its containers declare a
/// feature of their own (a row that declares none requires the version its containers are
/// CREATED at and its network stack's attributes ALONE).
struct BaseRow {
    case: &'static str,
    /// The registration body, without `family`.
    request: fn() -> Value,
    /// Whether any container of the revision declares a feature with a capability of its own.
    declares_a_feature: bool,
}

/// A revision pinned to the launch type the caller's own capacity serves.
fn pinned_to_ec2() -> Value {
    json!({
        "networkMode": "bridge",
        "requiresCompatibilities": ["EC2"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// One pinned to the on-premises instances of the external launch type.
fn pinned_to_external() -> Value {
    json!({
        "networkMode": "bridge",
        "requiresCompatibilities": ["EXTERNAL"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// One pinned to BOTH the capacity Amazon Web Services operates and the caller's own: a
/// container instance can still run it.
fn pinned_to_fargate_and_ec2() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE", "EC2"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A revision pinned to Fargate alone whose container declares a feature of its own, so the
/// features and the create version are read apart from each other.
fn fargate_probed() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": probed(),
    })
}

/// A revision sized at the TASK level, as a registration pinned to capacity Amazon ECS runs
/// itself is.
fn task_sized_awsvpc() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A revision whose only declared feature is an authorisation the agent needs against ANOTHER
/// service: the driver it ships one container's output to.
fn log_driver_only() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "logConfiguration": { "logDriver": "splunk" } }),
        )],
    })
}

/// A revision declaring SEVERAL features at once, across two containers.
fn several_features() -> Value {
    json!({
        "networkMode": "host",
        "containerDefinitions": [
            container(
                "app",
                json!({
                    "healthCheck": { "command": ["CMD-SHELL", "exit 0"] },
                    "systemControls": [{ "namespace": "net.core.somaxconn", "value": "1024" }],
                }),
            ),
            container("sidecar", json!({ "privileged": true })),
        ],
    })
}

const BASE_ROWS: &[BaseRow] = &[
    BaseRow {
        case: "bridge, declaring nothing",
        request: plain_bridge,
        declares_a_feature: false,
    },
    BaseRow {
        case: "no networkMode member at all",
        request: plain_default_mode,
        declares_a_feature: false,
    },
    BaseRow {
        case: "none, whose task has no external connectivity",
        request: plain_none,
        declares_a_feature: false,
    },
    BaseRow {
        case: "host, on the instance's own network stack",
        request: plain_host,
        declares_a_feature: false,
    },
    BaseRow {
        case: "awsvpc pinned to Fargate",
        request: plain_awsvpc_fargate,
        declares_a_feature: false,
    },
    BaseRow {
        case: "awsvpc pinned to Fargate beside the caller's own capacity",
        request: pinned_to_fargate_and_ec2,
        declares_a_feature: false,
    },
    BaseRow {
        case: "pinned to the EC2 launch type",
        request: pinned_to_ec2,
        declares_a_feature: false,
    },
    BaseRow {
        case: "pinned to the external launch type",
        request: pinned_to_external,
        declares_a_feature: false,
    },
    BaseRow {
        case: "sized at the task level",
        request: task_sized_awsvpc,
        declares_a_feature: false,
    },
    BaseRow {
        case: "three containers declaring nothing",
        request: three_plain_containers,
        declares_a_feature: false,
    },
    BaseRow {
        case: "one container the agent may restart in place",
        request: restart_policy,
        declares_a_feature: true,
    },
    BaseRow {
        case: "one container reserving a soft memory limit",
        request: memory_reservation,
        declares_a_feature: false,
    },
    BaseRow {
        case: "one probed container",
        request: probed_bridge,
        declares_a_feature: true,
    },
    BaseRow {
        case: "a probed container pinned to Fargate alone",
        request: fargate_probed,
        declares_a_feature: true,
    },
    BaseRow {
        case: "a log driver and nothing else",
        request: log_driver_only,
        declares_a_feature: true,
    },
    BaseRow {
        case: "several features across two containers",
        request: several_features,
        declares_a_feature: true,
    },
];

/// A single probed container in the documented default network mode.
fn probed_bridge() -> Value {
    json!({ "networkMode": "bridge", "containerDefinitions": probed() })
}

/// RULE 1, from the other side: NO attribute is required of a revision for the capacity it may
/// be placed on — every revision requires the container-runtime API version its containers are
/// CREATED at, ONCE and first — so a revision that declares no feature of
/// its own requires that version and the attributes its network stack asks for and nothing
/// else,
/// whichever network mode its task runs in, whichever launch type the registration pins and
/// however many containers it declares.
#[tokio::test]
async fn a_revision_requires_no_attribute_its_fields_do_not_need() {
    let router = service();

    for (index, row) in BASE_ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("basecap{index}");
        for (source, definition) in
            register_and_read(&router, &family, (row.request)(), case).await
        {
            let actual = required_attributes(&definition, case);
            assert_no_repeats(&actual, case, source, &definition);
            assert_eq!(
                actual.first().map(String::as_str),
                Some(DOCKER_1_21),
                "case {case:?}: {source} expected the runtime API version \
                 {DOCKER_1_21} its containers are created at first, got {actual:?} in \
                 {definition}",
            );
            if !row.declares_a_feature {
                assert_eq!(
                    actual,
                    required_without_features(&actual),
                    "case {case:?}: {source} expected a revision declaring no feature to \
                     require the create version and its network stack's \
                     attributes alone, got {actual:?} in {definition}"
                );
            }
        }
    }
}

/// What a revision declaring no feature of its own may require: the version its containers are
/// CREATED at and the attributes the network
/// stack its containers are created on asks for — nothing else.
fn required_without_features(actual: &[String]) -> Vec<String> {
    actual
        .iter()
        .filter(|name| [DOCKER_1_21, DOCKER_1_18, TASK_ENI].contains(&name.as_str()))
        .cloned()
        .collect()
}

/// RULE 2: a revision that declares a probe requires the version that carries it, once and
/// last, and a revision that declares none requires no such version.
#[tokio::test]
async fn a_probed_container_requires_the_api_version_that_carries_its_probe() {
    let router = service();

    for (index, row) in PROBE_ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("probecap{index}");
        let request = json!({
            "networkMode": "bridge",
            "containerDefinitions": (row.containers)(),
        });
        for (source, definition) in register_and_read(&router, &family, request, case).await {
            let actual = required_attributes(&definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
        }
    }
}
