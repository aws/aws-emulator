// SPDX-License-Identifier: CC0-1.0

//! Two members Amazon ECS DERIVES rather than echoes, each pinned to what the request
//! actually declared:
//!
//! 1. `TaskDefinition$requiresAttributes` ("The container instance attributes required by
//!    your task") carries the container-runtime API version the task's containers are
//!    CREATED at, one container-agent capability per FEATURE the revision declares
//!    and the attributes the network stack
//!    its containers are created on needs (that stack's own version for `host`, that version
//!    and the interface capability for `awsvpc`, nothing further for the virtualized stack
//!    `bridge`, the documented default, and `none` give it) — and NOTHING else, so a revision
//!    that
//!    declares no such feature on the virtualized stack requires the create version alone. A
//!    revision
//!    whose containers accept fault-injection requests
//!    (`RegisterTaskDefinition$enableFaultInjection`: "Enables fault injection ... and
//!    allows for fault injection requests to be accepted from the task's containers") needs
//!    the agent capability that serves them, and a revision that leaves the feature off does
//!    not.
//! 2. `Service$availabilityZoneRebalancing` is settled by the create and kept by an update
//!    that names no value
//!    (`smithy_query(query="doc", shape="Service", member="availabilityZoneRebalancing")`:
//!    "For create service requests, when no value is specified for
//!    AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED. For update
//!    service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon
//!    ECS defaults to the existing service's AvailabilityZoneRebalancing value."), so an
//!    update that names no value reports the value the service already carries.
//!
//! The rows span what each rule generalises over: for the attributes, the network mode the
//! revision runs in (every member of `NetworkMode` plus the registration that declares none,
//! the documented default) and WHICH single feature the revision declares (none, a Secrets
//! Manager secret, a privileged container, an image a registry serves only to an
//! authenticated principal, fault injection); for the rebalancing value, which call names a
//! value and which of the two the enum declares
//! (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")` = [ENABLED,
//! DISABLED]), and what the update carries instead.
//!
//! The capability names are spelled out here rather than imported, so a wrong name in the
//! implementation cannot make a test pass, and every case goes through the shared wire
//! harness in [`crate::ecs_wire`], the same front door a client uses.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ok, register_definition, service, string, ACCOUNT};
use crate::task_lifecycle::container;

/// An image Amazon ECR Public serves to anyone, so no row needs a pull capability unless it
/// asks for one.
const PUBLIC_IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them.
const ECR_AUTH: &str = "com.amazonaws.ecs.capability.ecr-auth";
const PRIVILEGED: &str = "com.amazonaws.ecs.capability.privileged-container";
const SECRETS_ASM_ENVIRONMENT: &str = "ecs.capability.secrets.asm.environment-variables";
const FAULT_INJECTION: &str = "ecs.capability.fault-injection";
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// The two values `AvailabilityZoneRebalancing` declares.
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// A task size Fargate publishes, for the rows whose revision runs with its own interface.
const TASK_CPU: &str = "512";
/// See [`TASK_CPU`].
const TASK_MEMORY: &str = "1024";

/// One row of the capability table: what the registration declares, and the WHOLE list of
/// attributes the revision it stores must require.
struct AttributeRow {
    case: &'static str,
    /// The `networkMode` the registration declares, or `None` for the documented default.
    network_mode: Option<&'static str>,
    /// What the one container declares beyond its name, image and memory.
    declares: fn() -> Value,
    /// Whether the registration names an `executionRoleArn`, which a container reading a
    /// secret has to be given ("When you are specifying container secrets, you must also
    /// specify a value for 'executionRoleArn'").
    execution_role: bool,
    /// Whether the registration turns fault injection on.
    fault_injection: bool,
    /// The attribute names the revision must require, in order.
    expected: &'static [&'static str],
}

/// A container that declares nothing an instance has to publish a capability for.
fn plain() -> Value {
    json!({})
}

/// A container that reads a Secrets Manager secret into an environment variable
/// (`Secret$valueFrom`: "the full ARN of the Secrets Manager secret").
fn asm_secret() -> Value {
    json!({
        "secrets": [{
            "name": "DB_PASSWORD",
            "valueFrom": format!("arn:aws:secretsmanager:us-west-2:{ACCOUNT}:secret:db-AbCdEf"),
        }],
    })
}

/// A container that runs with elevated privileges (`ContainerDefinition$privileged`).
fn privileged() -> Value {
    json!({ "privileged": true })
}

/// A container whose image a registry serves only to an authenticated principal.
fn ecr_image() -> Value {
    json!({ "image": format!("{ACCOUNT}.dkr.ecr.us-west-2.amazonaws.com/app:1") })
}

const ATTRIBUTE_ROWS: &[AttributeRow] = &[
    AttributeRow {
        case: "the documented default network mode, with no feature declared",
        network_mode: None,
        declares: plain,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21],
    },
    AttributeRow {
        case: "bridge, with no feature declared",
        network_mode: Some("bridge"),
        declares: plain,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21],
    },
    AttributeRow {
        case: "none, with no feature declared",
        network_mode: Some("none"),
        declares: plain,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21],
    },
    AttributeRow {
        case: "host, whose task is attached to the instance's own network stack",
        network_mode: Some("host"),
        declares: plain,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21, DOCKER_1_18],
    },
    AttributeRow {
        case: "awsvpc, whose task is allocated an interface of its own",
        network_mode: Some("awsvpc"),
        declares: plain,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    AttributeRow {
        case: "one Secrets Manager secret and nothing else",
        network_mode: Some("bridge"),
        declares: asm_secret,
        execution_role: true,
        fault_injection: false,
        expected: &[DOCKER_1_21, SECRETS_ASM_ENVIRONMENT],
    },
    AttributeRow {
        case: "one privileged container and nothing else",
        network_mode: Some("bridge"),
        declares: privileged,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21, PRIVILEGED],
    },
    AttributeRow {
        case: "an image a registry serves only to an authenticated principal",
        network_mode: Some("bridge"),
        declares: ecr_image,
        execution_role: false,
        fault_injection: false,
        expected: &[DOCKER_1_21, ECR_AUTH],
    },
    AttributeRow {
        case: "fault injection on a task attached to the instance's own network stack",
        network_mode: Some("host"),
        declares: plain,
        execution_role: false,
        fault_injection: true,
        expected: &[DOCKER_1_21, FAULT_INJECTION, DOCKER_1_18],
    },
    AttributeRow {
        case: "fault injection on a task with an interface of its own",
        network_mode: Some("awsvpc"),
        declares: plain,
        execution_role: false,
        fault_injection: true,
        expected: &[DOCKER_1_21, FAULT_INJECTION, DOCKER_1_18, TASK_ENI],
    },
];

/// The `name` of every attribute a projection's `requiresAttributes` carries, in the order it
/// reports them, and the empty list where the member is ABSENT.
fn required_attributes(definition: &Value, case: &str) -> Vec<String> {
    definition["requiresAttributes"]
        .as_array()
        .map(|attributes| {
            attributes
                .iter()
                .map(|attribute| string(attribute, "name", case))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE 1: every attribute a revision requires beyond the version its containers are CREATED
/// at is one a feature it declares needs or one the
/// network stack its containers are created on needs, and a revision that declares no such
/// feature requires the create version alone; read back through BOTH projections of the
/// stored revision.
#[tokio::test]
async fn a_revision_requires_the_capabilities_its_features_need_and_no_others() {
    let router = service();

    for (index, row) in ATTRIBUTE_ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("featurecap{index}");
        let mut definition = container("app", PUBLIC_IMAGE);
        for (member, value) in (row.declares)().as_object().into_iter().flatten() {
            definition[member.as_str()] = value.clone();
        }
        let mut request = json!({
            "family": family,
            "containerDefinitions": [definition],
            // A task size every row carries, so no row turns on the Fargate size rules.
            "cpu": TASK_CPU,
            "memory": TASK_MEMORY,
        });
        if let Some(mode) = row.network_mode {
            request["networkMode"] = json!(mode);
        }
        if row.fault_injection {
            request["enableFaultInjection"] = json!(true);
        }
        if row.execution_role {
            request["executionRoleArn"] =
                json!(format!("arn:aws:iam::{ACCOUNT}:role/ecsTaskExecutionRole"));
        }

        let registered = ok(&router, "RegisterTaskDefinition", request, case).await;
        let described = ok(
            &router,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": family }),
            case,
        )
        .await;
        for (source, definition) in [
            ("RegisterTaskDefinition", &registered["taskDefinition"]),
            ("DescribeTaskDefinition", &described["taskDefinition"]),
        ] {
            let actual = required_attributes(definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
        }
    }
}

/// One row of the rebalancing table.
struct RebalancingRow {
    case: &'static str,
    /// What the CREATE names, or `None` when it names none.
    created_with: Option<&'static str>,
    /// What the UPDATE names, or `None` when it names none.
    updated_with: Option<&'static str>,
    /// The member the update carries instead, so no row is about an empty patch alone.
    update_carries: Option<&'static str>,
    /// What the create, and a read before the update, must report.
    expect_created: &'static str,
    /// What the update, and every read after it, must report.
    expect_updated: &'static str,
}

const REBALANCING_ROWS: &[RebalancingRow] = &[
    RebalancingRow {
        case: "neither call names a value: the update keeps what the create settled",
        created_with: None,
        updated_with: None,
        update_carries: Some("desiredCount"),
        expect_created: ENABLED,
        expect_updated: ENABLED,
    },
    RebalancingRow {
        case: "neither call names a value, the update carrying nothing else either",
        created_with: None,
        updated_with: None,
        update_carries: None,
        expect_created: ENABLED,
        expect_updated: ENABLED,
    },
    RebalancingRow {
        case: "the create names the off position, which the update keeps",
        created_with: Some(DISABLED),
        updated_with: None,
        update_carries: Some("desiredCount"),
        expect_created: DISABLED,
        expect_updated: DISABLED,
    },
    RebalancingRow {
        case: "the update names the off position over the create's default",
        created_with: None,
        updated_with: Some(DISABLED),
        update_carries: None,
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    RebalancingRow {
        case: "the update names the on position over a create that named the off one",
        created_with: Some(DISABLED),
        updated_with: Some(ENABLED),
        update_carries: Some("desiredCount"),
        expect_created: DISABLED,
        expect_updated: ENABLED,
    },
];

/// The cluster the rebalancing rows' services live on.
const CLUSTER: &str = "derivedmembers";

/// The family those services run.
const FAMILY: &str = "derivedmembersfamily";

/// The `availabilityZoneRebalancing` one reported service record carries.
async fn described_rebalancing(
    router: &MultiServiceRouter,
    service_name: &str,
    case: &str,
) -> String {
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await;
    string(
        &read["services"][0],
        "availabilityZoneRebalancing",
        case,
    )
}

/// RULE 2: an update that names no `availabilityZoneRebalancing` leaves the member at the value
/// the service already carries, and the value it leaves is what every later read reports.
#[tokio::test]
async fn an_update_naming_no_rebalancing_keeps_the_value_the_service_carries() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;

    for (index, row) in REBALANCING_ROWS.iter().enumerate() {
        let case = row.case;
        let service_name = format!("derivedrebalance{index}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": FAMILY,
            // These rows are about the stored record, so no row asks for a task.
            "desiredCount": 0,
            "launchType": "EC2",
        });
        if let Some(requested) = row.created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let created = ok(&router, "CreateService", request, case).await;
        let on_create = string(&created["service"], "availabilityZoneRebalancing", case);
        assert_eq!(
            on_create, row.expect_created,
            "case {case:?}: expected the create to report availabilityZoneRebalancing {:?}, \
             got {on_create:?} in {created}",
            row.expect_created
        );

        let mut patch = json!({ "cluster": CLUSTER, "service": service_name });
        if let Some(requested) = row.updated_with {
            patch["availabilityZoneRebalancing"] = json!(requested);
        }
        if let Some(member) = row.update_carries {
            patch[member] = json!(0);
        }
        let updated = ok(&router, "UpdateService", patch, case).await;
        let on_update = string(&updated["service"], "availabilityZoneRebalancing", case);
        assert_eq!(
            on_update, row.expect_updated,
            "case {case:?}: expected the update to report availabilityZoneRebalancing {:?}, \
             got {on_update:?} in {updated}",
            row.expect_updated
        );

        let after = described_rebalancing(&router, &service_name, case).await;
        assert_eq!(
            after, row.expect_updated,
            "case {case:?}: expected the read after the update to report {:?}, got {after:?}",
            row.expect_updated
        );
    }
}
