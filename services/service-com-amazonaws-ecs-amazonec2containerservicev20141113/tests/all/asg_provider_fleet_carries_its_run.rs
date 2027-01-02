// SPDX-License-Identifier: CC0-1.0

//! How MUCH capacity an Auto Scaling group behind a capacity provider gives the cluster it is
//! associated with, and how many tasks one `RunTask` through that provider's strategy places on
//! it — driven end to end over the shared wire harness in [`crate::ecs_wire`] with Amazon EC2 and
//! Amazon EC2 Auto Scaling mounted beside this service on one engine, so every host is a machine
//! those services launched through their OWN APIs.
//!
//! # The rule under test
//!
//! `AutoScalingGroupProvider$autoScalingGroupArn` is the binding onto the group that runs a
//! provider's capacity, `CapacityProviderStrategyItem` is about "capacity providers that are
//! already associated with a cluster", `ListContainerInstances` answers "a list of container
//! instances in a specified cluster", `ContainerInstance$runningTasksCount` is "the number of
//! tasks on the container instance that are in the `RUNNING` status", and `RunTask$count` is "the
//! number of instantiations of the specified task to place on your cluster". So:
//!
//! > **Every machine the associated group holds is one `ACTIVE`, agent-connected container
//! > instance of that cluster, and a `RunTask` naming the provider in its
//! > `capacityProviderStrategy` places as many tasks as its `count` asks for on those machines**:
//! > each task settles at `RUNNING` with `launchType` `EC2` and a `containerInstanceArn` of one of
//! > them, and the hosts' own `runningTasksCount` adds up to exactly that `count`.
//!
//! # What the rows span
//!
//! [`crate::asg_backed_provider_capacity_runs_a_task`] spans WHAT the group's launch says about
//! the cluster and the SHAPE of the strategy, and
//! [`crate::asg_provider_capacity_on_a_busy_account`] spans how much OTHER capacity the account is
//! already running — both at one machine carrying one task. What these rows span is the pair the
//! rule generalises over and neither of those tables varies: how many machines the group holds
//! (one, two, three) and how many tasks one run asks for (one, three, four), in both directions —
//! several tasks onto one machine, one task onto a fleet of three, and a run spread over two. Each
//! row's hosts must number exactly the group's machines and together account for exactly the run's
//! tasks, so neither count may be a constant.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, count, create_cluster, ec2_form, emulator_with_ec2, list,
    ok, poll_until, register_definition, string, xml_elements, SIGNED_REGION,
};

/// The AMI every group launches from. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs; which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000004";

/// The instance type every machine runs as. One revision of [`register_definition`] reserves
/// 128 MiB, so every row's tasks fit on one machine of this type.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a host that "can accept tasks".
const ACTIVE: &str = "ACTIVE";

/// `Task$launchType` of a task placed on a container instance of the cluster.
const LAUNCH_TYPE_EC2: &str = "EC2";

/// `Task$lastStatus` of a task that started.
const RUNNING: &str = "RUNNING";

/// One row: how big the group is, and how many tasks the run through its provider asks for.
struct Row {
    case: &'static str,
    /// The prefix every resource of the row is named from.
    prefix: &'static str,
    /// The group's `MinSize`/`MaxSize`/`DesiredCapacity`, which is how many machines it holds.
    machines: usize,
    /// `RunTask$count`.
    tasks: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "one machine carries the one task the run asks for",
        prefix: "asgfleet-single",
        machines: 1,
        tasks: 1,
    },
    Row {
        case: "one machine carries every task of a three-task run",
        prefix: "asgfleet-stacked",
        machines: 1,
        tasks: 3,
    },
    Row {
        case: "three machines are three hosts, and the run's one task lands on one of them",
        prefix: "asgfleet-trio",
        machines: 3,
        tasks: 1,
    },
    Row {
        case: "two machines carry a four-task run between them",
        prefix: "asgfleet-pair",
        machines: 2,
        tasks: 4,
    },
];

/// The user data a launch carries, base64 as a launch carries it: the documented shell line that
/// writes the agent's `ECS_CLUSTER` setting.
fn user_data(cluster: &str) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// Bring the row's group up at its own desired capacity, through Amazon EC2's and Amazon EC2 Auto
/// Scaling's own APIs, and answer the instance ids it reports for the machines it launched, sorted.
async fn launched_machines(
    router: &MultiServiceRouter,
    row: &Row,
    cluster: &str,
    group: &str,
) -> Vec<String> {
    let template = format!("{group}-lt");
    let encoded = user_data(cluster);
    ec2_form(
        router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
            ("LaunchTemplateData.UserData", encoded.as_str()),
        ],
        row.case,
    )
    .await;
    let size = row.machines.to_string();
    let zone = format!("{SIGNED_REGION}a");
    auto_scaling(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("MinSize", size.as_str()),
            ("MaxSize", size.as_str()),
            ("DesiredCapacity", size.as_str()),
            ("AvailabilityZones.member.1", zone.as_str()),
        ],
        row.case,
    )
    .await;
    let described = auto_scaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
        row.case,
    )
    .await;
    let mut ids = xml_elements(&described, "InstanceId");
    ids.sort();
    assert_eq!(
        ids.len(),
        row.machines,
        "case {:?}: expected the group to hold {} machine(s), got {described}",
        row.case,
        row.machines
    );
    ids
}

/// The `ACTIVE` container instances of `cluster`, as a client reads them: the listing, then the
/// description of everything it named.
async fn described_hosts(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<Value> {
    let listing = ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster, "status": ACTIVE }),
        case,
    )
    .await;
    let arns: Vec<String> = list(&listing, "containerInstanceArns", case)
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    if arns.is_empty() {
        return Vec::new();
    }
    let body = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": cluster, "containerInstances": arns }),
        case,
    )
    .await;
    list(&body, "containerInstances", case)
}

/// The rule, row by row: the group's machines ARE the cluster's hosts, and one run through the
/// provider's strategy puts its whole `count` onto them.
#[tokio::test]
async fn the_groups_machines_host_every_task_one_run_asks_for() {
    for row in ROWS {
        let case = row.case;
        let cluster = format!("{}-cluster", row.prefix);
        let provider = format!("{}-cp", row.prefix);
        let group = format!("{}-asg", row.prefix);
        let family = format!("{}-task", row.prefix);

        // Each row stands up its own estate on an engine of its own, so what it reads can only
        // have come from the machines its own group launched.
        let router = emulator_with_ec2();
        create_cluster(&router, &cluster, case).await;
        let machines = launched_machines(&router, row, &cluster, &group).await;
        let group_arn = auto_scaling_group_arn(&router, &group, case).await;
        ok(
            &router,
            "CreateCapacityProvider",
            json!({
                "name": provider,
                "autoScalingGroupProvider": {
                    "autoScalingGroupArn": group_arn,
                    "managedScaling": { "status": "ENABLED", "targetCapacity": 100 },
                    "managedTerminationProtection": "DISABLED",
                },
            }),
            case,
        )
        .await;
        ok(
            &router,
            "PutClusterCapacityProviders",
            json!({
                "cluster": cluster,
                "capacityProviders": [provider],
                "defaultCapacityProviderStrategy": [
                    { "capacityProvider": provider, "weight": 1 },
                ],
            }),
            case,
        )
        .await;

        // Every machine of the group is capacity of the associated cluster. The registration is
        // the agent's own and owed by the CLOCK, so this waits for the CONDITION.
        let settled = poll_until(
            case,
            "every machine of the group to be an ACTIVE, agent-connected host of the cluster",
            || async {
                json!({ "containerInstances": described_hosts(&router, &cluster, case).await })
            },
            |body| {
                body["containerInstances"].as_array().is_some_and(|hosts| {
                    hosts.len() == row.machines
                        && hosts
                            .iter()
                            .all(|host| host["agentConnected"].as_bool() == Some(true))
                })
            },
        )
        .await;
        let hosts = list(&settled, "containerInstances", case);
        let mut reported_machines: Vec<String> = hosts
            .iter()
            .map(|host| string(host, "ec2InstanceId", case))
            .collect();
        reported_machines.sort();
        assert_eq!(
            reported_machines, machines,
            "case {case:?}: expected the cluster's hosts to be exactly the group's machines, got \
             {settled}"
        );
        let mut host_arns: Vec<String> = Vec::new();
        for host in &hosts {
            assert_eq!(
                (
                    string(host, "status", case),
                    string(host, "capacityProviderName", case),
                    host["agentConnected"].as_bool(),
                ),
                (ACTIVE.to_string(), provider.clone(), Some(true)),
                "case {case:?}: expected an ACTIVE, agent-connected host of the provider, got \
                 {host}"
            );
            host_arns.push(string(host, "containerInstanceArn", case));
        }

        // And the whole of what one run through that provider's strategy asks for.
        let definition = register_definition(&router, &family, case).await;
        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": cluster,
                "taskDefinition": definition,
                "count": row.tasks,
                "capacityProviderStrategy": [
                    { "capacityProvider": provider, "weight": 1 },
                ],
            }),
            case,
        )
        .await;
        assert_eq!(
            (
                list(&run, "failures", case).len(),
                list(&run, "tasks", case).len(),
            ),
            (0, row.tasks as usize),
            "case {case:?}: expected {} task(s) and no failure from the run, got {run}",
            row.tasks
        );
        let task_arns: Vec<String> = list(&run, "tasks", case)
            .iter()
            .map(|task| string(task, "taskArn", case))
            .collect();
        let reported = poll_until(
            case,
            "every task of the run to settle",
            || {
                ok(
                    &router,
                    "DescribeTasks",
                    json!({ "cluster": cluster, "tasks": task_arns.clone() }),
                    case,
                )
            },
            |body| {
                body["tasks"].as_array().is_some_and(|tasks| {
                    tasks.len() == row.tasks as usize
                        && tasks.iter().all(|task| {
                            matches!(task["lastStatus"].as_str(), Some(RUNNING) | Some("STOPPED"))
                        })
                })
            },
        )
        .await;
        for task in list(&reported, "tasks", case) {
            assert_eq!(
                (
                    string(&task, "lastStatus", case),
                    string(&task, "launchType", case),
                    string(&task, "capacityProviderName", case),
                    task["stoppedReason"].as_str(),
                ),
                (
                    RUNNING.to_string(),
                    LAUNCH_TYPE_EC2.to_string(),
                    provider.clone(),
                    None,
                ),
                "case {case:?}: expected the task RUNNING on the provider's capacity, got {task}"
            );
            let carrying = string(&task, "containerInstanceArn", case);
            assert!(
                host_arns.contains(&carrying),
                "case {case:?}: expected {carrying} to be one of the group's hosts {host_arns:?}, \
                 got {task}"
            );
        }

        // The hosts themselves account for those tasks: the run's whole count, read back off the
        // machines rather than off the run.
        let counted = poll_until(
            case,
            "the cluster's hosts to account for every task of the run",
            || async {
                json!({ "containerInstances": described_hosts(&router, &cluster, case).await })
            },
            |body| {
                body["containerInstances"].as_array().is_some_and(|hosts| {
                    hosts
                        .iter()
                        .filter_map(|host| host["runningTasksCount"].as_i64())
                        .sum::<i64>()
                        == row.tasks
                })
            },
        )
        .await;
        let carried: i64 = list(&counted, "containerInstances", case)
            .iter()
            .map(|host| count(host, "runningTasksCount", case))
            .sum();
        assert_eq!(
            carried, row.tasks,
            "case {case:?}: expected the cluster's hosts to carry {} running task(s) between \
             them, got {counted}",
            row.tasks
        );
    }
}
