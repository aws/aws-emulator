// SPDX-License-Identifier: CC0-1.0

//! The capacity a placement is held to when the revision states its reservation on its
//! CONTAINERS rather than on the task — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`] with the Amazon EC2 service mounted beside this one on ONE engine, so
//! the host every row places against is an instance launched through EC2's own `RunInstances`
//! and every number asserted is read back through `DescribeContainerInstances`, `RunTask` and
//! `ListTasks`.
//!
//! # The rule under test
//!
//! > `RunTask` is a placement request: a task is placed only on a container instance whose
//! > REMAINING registered resources cover what the task reserves, and what a task reserves
//! > when its revision states no task-level size is the sum of its containers' own
//! > reservations — `ContainerDefinition$memoryReservation`: "If you specify
//! > `memoryReservation`, then that value is subtracted from the available memory resources
//! > for the container instance where the container is placed. Otherwise, the value of
//! > `memory` is used", and `ContainerDefinition$cpu` the CPU units reserved for the
//! > container. A run no container instance of the cluster can take places NOTHING: it
//! > answers HTTP 200 with `tasks` empty and one `Failure` per candidate host, `Failure$arn`
//! > naming that host by its id alone and `Failure$reason` carrying the structured
//! > `RESOURCE:<name>` code of the resource that ran out (`Resource$name` being "the name of
//! > the resource, such as `CPU`, `MEMORY`, `PORTS`, `PORTS_UDP`, or a user-defined
//! > resource"). Such a refusal creates no task and consumes no capacity, and a placement
//! > that IS made takes what it reserves out of the host's remainder.
//!
//! # What the rows span
//!
//! Where the reservation is stated and how it is read: one container's hard `memory` limit,
//! one container's soft `memoryReservation`, a container stating BOTH (where the soft limit
//! is what the placement is weighed by, so a hard limit past the host's whole memory is
//! still placed), several containers whose limits SUM, and the CPU units a container
//! reserves — each in a row past what the host registered and a row within it, so every row
//! is a different (reservation, verdict) pair. The amounts are derived from what the launched
//! host REPORTS rather than written here, so a registration reporting some other machine's
//! figures cannot make a row pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until, string,
    ACCOUNT, SIGNED_REGION,
};

/// The cluster the host is launched into and every row places against.
const CLUSTER: &str = "containersized";

/// The AMI the launch boots. Well-formed, which is all a launch needs.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The instance type the capacity comes from — the amounts its registration reports are READ
/// BACK rather than written here.
const INSTANCE_TYPE: &str = "t3.micro";

/// The image every container below runs.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The two `Resource$name`s a registration reports an amount for, spelled out here rather
/// than imported so a wrong constant in the implementation cannot make a row pass.
const RESOURCE_MEMORY: &str = "MEMORY";
const RESOURCE_CPU: &str = "CPU";

/// `Failure$reason` of a placement a host had no room for: the structured `RESOURCE:<name>`
/// code over the resource's own name.
const MEMORY_RAN_OUT: &str = "RESOURCE:MEMORY";
const CPU_RAN_OUT: &str = "RESOURCE:CPU";

/// The capacity the one launched instance gave the cluster, as the cluster REPORTS it.
struct Host {
    /// The container-instance ARN `ListContainerInstances` reports, in the long form that
    /// carries the cluster.
    arn: String,
    /// The container-instance id alone: the last segment of [`Host::arn`].
    id: String,
    /// The MiB of memory and the CPU units the registration reported.
    memory: i64,
    cpu: i64,
}

impl Host {
    /// The ARN a FAILURE about this host names it by: the id alone under the resource type,
    /// with no cluster segment.
    fn failure_arn(&self) -> String {
        format!(
            "arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:container-instance/{}",
            self.id
        )
    }
}

/// Create the cluster and launch ONE instance into it the documented way — the agent's
/// `ECS_CLUSTER` assignment appended to its configuration file, base64 as a launch carries
/// it — then wait for the registration its agent makes and read the capacity back.
async fn launched_host(router: &MultiServiceRouter, case: &str) -> Host {
    use ::base64::Engine as _;

    create_cluster(router, CLUSTER, case).await;
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.95.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.95.0.0/20"),
                ("AvailabilityZone", format!("{SIGNED_REGION}a").as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", INSTANCE_TYPE),
            ("SubnetId", subnet.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;

    // The registration is the AGENT's and falls due on the clock, so the listing is polled
    // for the condition rather than waited on for a span.
    let listed = poll_until(
        case,
        "the launched instance to register as container-instance capacity",
        || {
            ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER }),
                case,
            )
        },
        |body| {
            body["containerInstanceArns"]
                .as_array()
                .is_some_and(|arns| arns.len() == 1)
        },
    )
    .await;
    let arn = list(&listed, "containerInstanceArns", case)
        .into_iter()
        .next()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected one container-instance ARN, got {listed}")
        });
    let described = described_host(router, &arn, case).await;
    let id = arn.rsplit('/').next().unwrap_or_default().to_string();
    Host {
        memory: amount(&described, "registeredResources", RESOURCE_MEMORY, case),
        cpu: amount(&described, "registeredResources", RESOURCE_CPU, case),
        arn,
        id,
    }
}

/// The registration, as `DescribeContainerInstances` reports it now.
async fn described_host(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let described = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": [arn] }),
        case,
    )
    .await;
    list(&described, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the registration back, got {described}"))
}

/// The amount a named resource reports, out of the named resource list of a registration.
fn amount(instance: &Value, list_member: &str, name: &str, case: &str) -> i64 {
    instance[list_member]
        .as_array()
        .into_iter()
        .flatten()
        .find(|resource| resource["name"].as_str() == Some(name))
        .and_then(|resource| resource["integerValue"].as_i64())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {list_member} to report {name}, got {instance}")
        })
}

/// What a container instance reports as LEFT of a named resource.
async fn remaining(router: &MultiServiceRouter, host: &Host, name: &str, case: &str) -> i64 {
    amount(
        &described_host(router, &host.arn, case).await,
        "remainingResources",
        name,
        case,
    )
}

/// One container definition: the `cpu` units it reserves, and whichever memory limits the row
/// states — the hard `memory`, the soft `memoryReservation`, or both.
fn container(name: &str, memory: Option<i64>, reservation: Option<i64>, cpu: i64) -> Value {
    let mut definition = json!({ "name": name, "image": IMAGE, "cpu": cpu });
    if let Some(memory) = memory {
        definition["memory"] = json!(memory);
    }
    if let Some(reservation) = reservation {
        definition["memoryReservation"] = json!(reservation);
    }
    definition
}

/// Register one `EC2`-compatible `bridge` revision of `family` stating NO task-level `cpu` or
/// `memory`, so what a task of it reserves is what its containers state.
async fn register_revision(
    router: &MultiServiceRouter,
    family: &str,
    containers: &[Value],
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": containers,
        }),
        case,
    )
    .await;
}

/// One `RunTask` of `family` onto the cluster's own capacity, answered with the whole body.
async fn run_task(router: &MultiServiceRouter, family: &str, case: &str) -> Value {
    ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "count": 1,
            "launchType": "EC2",
        }),
        case,
    )
    .await
}

/// The task ARNs of `family` this cluster holds, which is what says whether a placement left
/// a task behind.
async fn tasks_of_family(router: &MultiServiceRouter, family: &str, case: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "family": family }),
        case,
    )
    .await;
    list(&listed, "taskArns", case)
}

/// What a row expects of its run.
enum Outcome {
    /// The run is placed, reserving this many MiB of memory and this many CPU units of the
    /// host it goes on.
    Placed { memory: i64, cpu: i64 },
    /// The run is refused on the cluster's one candidate host, short of the resource whose
    /// structured code this is.
    Refused(&'static str),
}

/// One row: the containers a revision declares, and what a run of it earns.
struct Row {
    case: &'static str,
    family: &'static str,
    containers: Vec<Value>,
    outcome: Outcome,
}

#[tokio::test]
async fn a_container_sized_run_is_placed_only_on_capacity_the_host_has_left() {
    let case = "container-sized capacity";
    let router = emulator_with_ec2();
    let host = launched_host(&router, case).await;
    assert!(
        host.memory > 0 && host.cpu > 0,
        "case {case:?}: expected the launched {INSTANCE_TYPE} host to register an amount of \
         {RESOURCE_MEMORY} and {RESOURCE_CPU}, got {} MiB and {} units",
        host.memory,
        host.cpu
    );

    // The rows are expressed over what the host REPORTED. The refused rows come first, while
    // the whole registration is still free: a refusal takes nothing, so each later row is
    // weighed against the remainder the placed rows before it left.
    let rows = vec![
        Row {
            case: "one container's hard limit past the host's whole memory",
            family: "ctrhard",
            containers: vec![container("app", Some(host.memory + 1), None, 128)],
            outcome: Outcome::Refused(MEMORY_RAN_OUT),
        },
        Row {
            case: "one container's soft limit past the host's whole memory",
            family: "ctrsoft",
            containers: vec![container("app", None, Some(host.memory + 1), 128)],
            outcome: Outcome::Refused(MEMORY_RAN_OUT),
        },
        Row {
            case: "two containers whose hard limits sum past it, each fitting alone",
            family: "ctrsum",
            containers: vec![
                container("app", Some(host.memory / 2 + 64), None, 64),
                container("sidecar", Some(host.memory / 2 + 64), None, 64),
            ],
            outcome: Outcome::Refused(MEMORY_RAN_OUT),
        },
        Row {
            case: "one container asking more CPU units than the host registered",
            family: "ctrcpu",
            containers: vec![container("app", Some(128), None, host.cpu + 1024)],
            outcome: Outcome::Refused(CPU_RAN_OUT),
        },
        Row {
            case: "a container whose soft limit fits though its hard limit does not",
            family: "ctrboth",
            containers: vec![container("app", Some(host.memory + 1), Some(128), 64)],
            outcome: Outcome::Placed {
                memory: 128,
                cpu: 64,
            },
        },
        Row {
            case: "one container's hard limit within the host",
            family: "ctrfits",
            containers: vec![container("app", Some(256), None, 128)],
            outcome: Outcome::Placed {
                memory: 256,
                cpu: 128,
            },
        },
        Row {
            case: "two containers whose hard limits sum within what is left",
            family: "ctrpair",
            containers: vec![
                container("app", Some(64), None, 32),
                container("sidecar", Some(64), None, 32),
            ],
            outcome: Outcome::Placed {
                memory: 128,
                cpu: 64,
            },
        },
    ];

    let mut reserved_memory = 0_i64;
    let mut reserved_cpu = 0_i64;
    // What the placed rows reserve between them, which the host has to have registered for the
    // table to be about the rule at all: a host smaller than that would refuse a row for its own
    // size rather than for what the row states.
    let (places_memory, places_cpu) =
        rows.iter()
            .fold((0_i64, 0_i64), |(memory, cpu), row| match row.outcome {
                Outcome::Placed {
                    memory: wanted,
                    cpu: units,
                } => (memory + wanted, cpu + units),
                Outcome::Refused(_) => (memory, cpu),
            });
    assert!(
        host.memory >= places_memory && host.cpu >= places_cpu,
        "case {case:?}: the rows place {places_memory} MiB and {places_cpu} {RESOURCE_CPU} units \
         between them, so the host has to register at least that; the launched {INSTANCE_TYPE} \
         registered {} MiB and {} units",
        host.memory,
        host.cpu
    );
    for row in &rows {
        let case = row.case;
        register_revision(&router, row.family, &row.containers, case).await;
        let answered = run_task(&router, row.family, case).await;
        let tasks = list(&answered, "tasks", case);
        let failures = list(&answered, "failures", case);

        match row.outcome {
            Outcome::Refused(reason) => {
                // 200 with nothing placed: the run was a placement request the cluster could
                // not satisfy, not a failed call.
                assert_eq!(
                    tasks,
                    Vec::<Value>::new(),
                    "case {case:?}: expected a run no host has the capacity for to place no \
                     task, got {answered}"
                );
                assert_eq!(
                    failures.len(),
                    1,
                    "case {case:?}: expected one failure for the cluster's one candidate host, \
                     got {answered}"
                );
                let failure = failures
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| panic!("case {case:?}: the list holds one failure"));
                assert_eq!(
                    failure["reason"].as_str(),
                    Some(reason),
                    "case {case:?}: expected the structured code {reason} of the resource that \
                     ran out, got {failure}"
                );
                assert_eq!(
                    failure["arn"].as_str(),
                    Some(host.failure_arn().as_str()),
                    "case {case:?}: expected the failure to name the host by its id alone as \
                     {}, got {failure}",
                    host.failure_arn()
                );

                // And it left no task behind: a refused placement mints no record, so nothing
                // of this family is in the cluster.
                let held = tasks_of_family(&router, row.family, case).await;
                assert_eq!(
                    held,
                    Vec::<Value>::new(),
                    "case {case:?}: expected a refused placement to record no task of \
                     {}, got {held:?}",
                    row.family
                );
            }
            Outcome::Placed { memory, cpu } => {
                assert_eq!(
                    failures,
                    Vec::<Value>::new(),
                    "case {case:?}: expected a run the host has room for to report no failure, \
                     got {answered}"
                );
                assert_eq!(
                    tasks.len(),
                    1,
                    "case {case:?}: expected exactly one placed task, got {answered}"
                );
                let task = tasks
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| panic!("case {case:?}: the list holds one task"));
                assert_eq!(
                    task["containerInstanceArn"].as_str(),
                    Some(host.arn.as_str()),
                    "case {case:?}: expected the task on the launched host {}, got {task}",
                    host.arn
                );

                // And the record is readable back under its own family.
                let held = tasks_of_family(&router, row.family, case).await;
                assert_eq!(
                    held,
                    vec![json!(string(&task, "taskArn", case))],
                    "case {case:?}: expected the cluster to hold the task {} the run placed, \
                     got {held:?}",
                    string(&task, "taskArn", case)
                );
                reserved_memory += memory;
                reserved_cpu += cpu;
            }
        }

        // Whatever the verdict, the host reports the capacity its tasks have taken and no
        // more: a refusal reserved nothing and a placement reserved what its containers state.
        let left_memory = remaining(&router, &host, RESOURCE_MEMORY, case).await;
        assert_eq!(
            left_memory,
            host.memory - reserved_memory,
            "case {case:?}: expected {} MiB of {RESOURCE_MEMORY} left of the host's {}, got \
             {left_memory}",
            host.memory - reserved_memory,
            host.memory
        );
        let left_cpu = remaining(&router, &host, RESOURCE_CPU, case).await;
        assert_eq!(
            left_cpu,
            host.cpu - reserved_cpu,
            "case {case:?}: expected {} {RESOURCE_CPU} units left of the host's {}, got \
             {left_cpu}",
            host.cpu - reserved_cpu,
            host.cpu
        );
    }
}
