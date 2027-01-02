// SPDX-License-Identifier: CC0-1.0

//! WHICH container-runtime API versions a registered revision requires, and for WHAT — driven
//! end to end over the shared wire
//! harness in [`crate::ecs_wire`] and read back through BOTH projections of the stored
//! revision (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a list rendered off
//! the request rather than off the record shows up as a difference between them.
//!
//! The rule under test:
//!
//! > `TaskDefinition$requiresAttributes` is "the container instance attributes required by
//! > your task", so EVERY entry stands for something the revision DECLARES: nothing is
//! > required of it for the CAPACITY it may be placed on, nor for the bare fact that its
//! > containers have to be CREATED. A revision whose fields need no
//! > capability requires NOTHING, whichever launch types it is validated
//! > against, and a container-runtime API version two of its fields are carried by is
//! > required ONCE — a container's own host entries (`ContainerDefinition$extraHosts`, which
//! > "maps to `ExtraHosts` in the docker container create command") being one such field.
//!
//! The rows span what the rule generalises over: pinning
//! nothing, pinning each launch type that places on instances
//! (`smithy_query(query="shape", shape="com.amazonaws.ecs#Compatibility")` -> `EC2`,
//! `FARGATE`, `EXTERNAL`, `MANAGED_INSTANCES`), pinning Fargate alone, and pinning Fargate
//! BESIDE the caller's own capacity — crossed with the network mode the task runs in and with
//! the features its containers declare, so the
//! POSITION each attribute is reported at is read
//! too.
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
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const PRIVILEGED_CONTAINER: &str = "com.amazonaws.ecs.capability.privileged-container";
const FAULT_INJECTION: &str = "ecs.capability.fault-injection";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// A task size Fargate publishes, from `RegisterTaskDefinition$memory`'s documented cpu/memory
/// pairs, for the rows a Fargate compatibility is validated against.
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

/// A registration that pins no launch type, in the documented default network mode ("If no
/// network mode is specified, the default is `bridge`"): the minimal revision an instance runs.
fn pinned_to_nothing() -> Value {
    json!({ "containerDefinitions": [container("app", json!({}))] })
}

/// The same, with the default mode spelled out and one container declaring a feature of its
/// own, so each attribute's POSITION behind the container's capabilities is read.
fn bridge_with_a_feature() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container("app", json!({ "privileged": true }))],
    })
}

/// A revision pinned to the caller's own capacity, on the instance's own network stack, with a
/// probed container — the one feature whose API version is derived LAST.
fn pinned_to_ec2() -> Value {
    json!({
        "networkMode": "host",
        "requiresCompatibilities": ["EC2"],
        "containerDefinitions": [container(
            "app",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        )],
    })
}

/// One pinned to the on-premises instances the external launch type places on.
fn pinned_to_external() -> Value {
    json!({
        "networkMode": "bridge",
        "requiresCompatibilities": ["EXTERNAL"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// One pinned to the capacity Amazon ECS provisions and operates for a cluster, whose tasks run
/// on instances registered to it.
fn pinned_to_managed_instances() -> Value {
    json!({
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["MANAGED_INSTANCES"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// One pinned to the capacity Amazon Web Services operates itself.
fn pinned_to_fargate() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// The same pinned to that capacity AND to the caller's own, which an instance can still run.
fn pinned_to_fargate_and_ec2() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE", "EC2"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A Fargate-pinned revision whose container declares a feature of its own, so a container's
/// own capabilities and its network stack's are read apart from each other.
fn pinned_to_fargate_with_a_feature() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({ "privileged": true }))],
    })
}

/// A revision whose container is created with HOST ENTRIES of its own, the container field the
/// runtime's create call carries only from API version 1.21 on, declared TWICE over two
/// containers so the version is read once.
fn bridge_with_host_entries() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [
            container(
                "app",
                json!({ "extraHosts": [{ "hostname": "db.internal", "ipAddress": "10.0.0.8" }] }),
            ),
            container(
                "sidecar",
                json!({ "extraHosts": [{ "hostname": "cache.internal", "ipAddress": "10.0.0.9" }] }),
            ),
        ],
    })
}

/// A revision whose containers accept fault-injection requests, which the same API version
/// serves, on the instance's own network stack.
fn host_with_fault_injection() -> Value {
    json!({
        "networkMode": "host",
        "enableFaultInjection": true,
        "containerDefinitions": [container("app", json!({}))],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "no launch type pinned, in the documented default mode",
        request: pinned_to_nothing,
        expected: &[],
    },
    Row {
        case: "no launch type pinned, with one privileged container",
        request: bridge_with_a_feature,
        expected: &[PRIVILEGED_CONTAINER],
    },
    Row {
        case: "pinned to the EC2 launch type, with a probed container on the host stack",
        request: pinned_to_ec2,
        expected: &[CONTAINER_HEALTH_CHECK, DOCKER_1_18, DOCKER_1_29],
    },
    Row {
        case: "pinned to the external launch type",
        request: pinned_to_external,
        expected: &[],
    },
    Row {
        case: "pinned to the capacity Amazon ECS operates for a cluster",
        request: pinned_to_managed_instances,
        expected: &[DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "pinned to Fargate alone",
        request: pinned_to_fargate,
        expected: &[DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "pinned to Fargate beside the caller's own capacity",
        request: pinned_to_fargate_and_ec2,
        expected: &[DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "pinned to Fargate alone, with one privileged container",
        request: pinned_to_fargate_with_a_feature,
        expected: &[PRIVILEGED_CONTAINER, DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "two containers created with host entries of their own",
        request: bridge_with_host_entries,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "a revision whose containers accept fault-injection requests",
        request: host_with_fault_injection,
        expected: &[FAULT_INJECTION, DOCKER_1_18],
    },
];

/// RULE: every attribute a revision requires stands for a field it DECLARES — so no revision
/// requires an API version for the capacity it may be placed on or for creating its containers
/// at all, and a version two of its fields need is required once.
#[tokio::test]
async fn the_required_api_versions_follow_the_fields_the_revision_declares() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("instancefloor{index}");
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
            let carried = actual.iter().filter(|name| *name == DOCKER_1_21).count();
            assert!(
                carried <= 1,
                "case {case:?}: {source} expected {DOCKER_1_21} at most once, got {carried} in \
                 {definition}"
            );
        }
    }
}
