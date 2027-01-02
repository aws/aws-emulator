// SPDX-License-Identifier: CC0-1.0

//! The entries a load-balanced service's event stream carries about its TARGETS, driven end to
//! end over HTTP across Amazon ECS, Amazon EC2 and Elastic Load Balancing v2 on one engine.
//!
//! RULE: `Service$events` is "The event stream for your service", and the scheduler's account of
//! the load-balancer side of its work goes there: when it registers the tasks of a service in the
//! target group the service's `loadBalancers` bind — "When a task from this service is placed ...
//! the container instance and port combination is registered as a target in the target group
//! that's specified here" (`CreateService$loadBalancers`) — the stream carries
//! `(service <name>) registered <n> targets in (target-group <arn>)`, and when it takes those
//! targets out again it carries the `deregistered` twin beside
//! `(service <name>, taskSet <id>) has begun draining connections on <n> tasks.`, since a
//! deregistered target leaves its group through a drain. The service name, the task set, the
//! count and the target-group ARN are the service's own, and the entries stand beside the ones
//! naming the tasks themselves (`has started <n> tasks`, `has stopped <n> running tasks`) and
//! BEFORE the ones the rollout earns once those targets serve, since a rollout completes only
//! once the load balancer reports a healthy status for the tasks it placed.
//!
//! The entries are RECORDED behaviour: `ServiceEvent` models only `id`, `createdAt` and
//! `message`, so the model fixes no sentence — which is why every count and every ARN asserted
//! below is read off the resources the suite itself created and never a value copied out of one
//! recording.
//!
//! The rows differ along what the rule generalises over: how many targets one registration
//! accounts for (one task and two), and the port the binding registers them on — so neither the
//! count nor the port of any one case is part of the template.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{elb_ok, emulator, gatewayed_vpc, security_group};
use crate::ecs_wire::{count, create_cluster, ec2_form, list, ok, string, POLL_BUDGET, POLL_INTERVAL};
use crate::load_balancer_target_groups::first_text;

/// The one container every row's revision declares, and the image it runs: a public image whose
/// own command serves, so a registered task is one the load balancer can reach.
const CONTAINER: &str = "web";
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// One row: the service it builds and what its registration accounts for.
struct Row {
    case: &'static str,
    /// The name its cluster, service, family, target group and load balancer are built from, so
    /// two rows never collide in the stores that hold them.
    label: &'static str,
    /// The blocks its own network is built over.
    vpc_cidr: &'static str,
    subnet_cidrs: [&'static str; 2],
    /// `Service$desiredCount`, which is how many targets the registration accounts for.
    desired: i64,
    /// `LoadBalancer$containerPort`, which its revision declares a mapping for.
    container_port: i64,
    /// Whether the load balancer can reach a HEALTHY verdict about its tasks — which is what a
    /// rollout waits for before it completes, and so what makes this row one the ordering of the
    /// rollout's own entries can be read off. A binding on a port nothing behind the task is
    /// listening on never reaches one.
    serves: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "one task registered behind a target group",
        label: "tgevents-one",
        vpc_cidr: "10.81.0.0/16",
        subnet_cidrs: ["10.81.1.0/24", "10.81.2.0/24"],
        desired: 1,
        container_port: 80,
        serves: true,
    },
    Row {
        case: "two tasks behind one target group",
        label: "tgevents-two",
        vpc_cidr: "10.82.0.0/16",
        subnet_cidrs: ["10.82.1.0/24", "10.82.2.0/24"],
        desired: 2,
        container_port: 80,
        serves: true,
    },
    Row {
        case: "a task registered on a container port of its own",
        label: "tgevents-port",
        vpc_cidr: "10.83.0.0/16",
        subnet_cidrs: ["10.83.1.0/24", "10.83.2.0/24"],
        desired: 1,
        container_port: 8080,
        serves: false,
    },
];

/// Every event the service of `row` reports, as the API reports them.
async fn service_event_records(router: &MultiServiceRouter, row: &Row) -> Vec<Value> {
    let case = row.case;
    let service = described_service(router, row).await;
    list(&service, "events", case)
}

/// The messages of those events, in the order the answer carries them.
async fn service_events(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let case = row.case;
    service_event_records(router, row)
        .await
        .iter()
        .map(|event| string(event, "message", case))
        .collect()
}

/// The instant the first event of `records` whose message contains `needle` was triggered
/// (`ServiceEvent$createdAt`), as epoch seconds.
fn instant_of(records: &[Value], needle: &str, case: &str) -> f64 {
    records
        .iter()
        .find(|event| string(event, "message", case).contains(needle))
        .and_then(|event| event["createdAt"].as_f64())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an event mentioning {needle:?}, got {records:?}")
        })
}

/// The service of `row` as `DescribeServices` reports it, for the counts asserted beside the
/// events.
async fn described_service(router: &MultiServiceRouter, row: &Row) -> Value {
    let case = row.case;
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": row.label, "services": [row.label] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {body}"))
}

/// The counts the entries of `messages` that account for targets of `service` in `group` carry,
/// for the entry `verb` names (`registered` or `deregistered`).
///
/// Every entry naming that verb has to match the WHOLE template, which is what the returned list
/// being as long as [`mentioning`] asserts at each call site: an entry that names the verb and
/// nothing else of the sentence is an entry this reads nothing out of.
fn target_counts(messages: &[String], service: &str, verb: &str, group: &str) -> Vec<i64> {
    let prefix = format!("(service {service}) {verb} ");
    let suffix = format!(" targets in (target-group {group})");
    messages
        .iter()
        .filter_map(|message| {
            let rest = message.strip_prefix(&prefix)?;
            rest.strip_suffix(&suffix)?.parse::<i64>().ok()
        })
        .collect()
}

/// The `(the task set it names, the count it carries)` of the DRAINING entries of `messages`
/// for `service`.
fn draining_entries(messages: &[String], service: &str) -> Vec<(String, i64)> {
    let prefix = format!("(service {service}, taskSet ");
    messages
        .iter()
        .filter_map(|message| {
            let rest = message.strip_prefix(&prefix)?;
            let (task_set, rest) = rest.split_once(") has begun draining connections on ")?;
            let count = rest.strip_suffix(" tasks.")?.parse::<i64>().ok()?;
            Some((task_set.to_string(), count))
        })
        .collect()
}

/// How many entries of `messages` mention `needle` at all — what the template match above is
/// checked against, so an entry worded differently cannot pass unnoticed.
fn mentioning(messages: &[String], needle: &str) -> usize {
    messages
        .iter()
        .filter(|message| message.contains(needle))
        .count()
}

/// Look again at the service's events until one of them mentions `needle`, and answer every
/// event it then reports.
async fn records_mentioning(
    router: &MultiServiceRouter,
    row: &Row,
    needle: &str,
) -> Vec<Value> {
    let case = row.case;
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let records = service_event_records(router, row).await;
        if records
            .iter()
            .any(|event| string(event, "message", case).contains(needle))
        {
            return records;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stream to carry {needle:?}, got {records:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again at the service's events until the entries `verb` names account for `wanted`
/// targets, and answer every message it then reports.
async fn events_accounting_for(
    router: &MultiServiceRouter,
    row: &Row,
    group: &str,
    verb: &str,
    wanted: i64,
) -> Vec<String> {
    let case = row.case;
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let messages = service_events(router, row).await;
        if target_counts(&messages, row.label, verb, group)
            .iter()
            .sum::<i64>()
            == wanted
        {
            return messages;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stream to account for {wanted} {verb} target(s) in \
             {group}, got {messages:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Build one row's network, target group and service, and drive its registration and its
/// deregistration.
async fn one_row(row: &Row) {
    let case = row.case;
    let router = emulator();
    let (vpc, subnets) = gatewayed_vpc(&router, case, row.vpc_cidr, row.subnet_cidrs).await;
    // One group for the load balancer and the tasks, admitting a connection from itself on every
    // port — so nothing a row asserts turns on a rule that kept a health check from arriving.
    let group_security = security_group(&router, &vpc, row.label, "the shared group", case).await;
    ec2_form(
        &router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &group_security),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "0"),
            ("IpPermissions.1.ToPort", "65535"),
            ("IpPermissions.1.Groups.1.GroupId", &group_security),
        ],
        case,
    )
    .await;
    let port = row.container_port.to_string();
    let group = first_text(
        &elb_ok(
            &router,
            "CreateTargetGroup",
            &[
                ("Name", row.label),
                ("Protocol", "HTTP"),
                ("Port", &port),
                ("TargetType", "ip"),
                ("VpcId", &vpc),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", "/"),
                // The shortest cadence and the fewest consecutive checks the members admit
                // ("the range is 5-300", "the range is 2-10"), so a verdict this row waits for
                // is a run of checks rather than a wait on the defaults.
                ("HealthCheckIntervalSeconds", "5"),
                ("HealthyThresholdCount", "2"),
                ("UnhealthyThresholdCount", "2"),
            ],
            case,
        )
        .await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the create answers the group's ARN"));
    let balancer = first_text(
        &elb_ok(
            &router,
            "CreateLoadBalancer",
            &[
                ("Name", row.label),
                ("Subnets.member.1", &subnets[0]),
                ("Subnets.member.2", &subnets[1]),
                ("SecurityGroups.member.1", &group_security),
            ],
            case,
        )
        .await,
        "LoadBalancerArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the create answers the balancer's ARN"));
    // A target group no load balancer forwards to cannot be bound to a service at all, so the
    // forwarding is in place before the create below.
    elb_ok(
        &router,
        "CreateListener",
        &[
            ("LoadBalancerArn", &balancer),
            ("Protocol", "HTTP"),
            ("Port", &port),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &group),
        ],
        case,
    )
    .await;

    create_cluster(&router, row.label, case).await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": row.label,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "portMappings": [{ "containerPort": row.container_port, "protocol": "tcp" }],
            }],
        }),
        case,
    )
    .await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": row.label,
            "serviceName": row.label,
            "taskDefinition": row.label,
            "desiredCount": row.desired,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": subnets,
                    "securityGroups": [&group_security],
                    // The task's own public address, which is what makes the internet gateway
                    // its subnet routes through a path to the image's registry.
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": &group,
                "containerName": CONTAINER,
                "containerPort": row.container_port,
            }],
        }),
        case,
    )
    .await;

    // The registration the scheduler owes its tasks, and the entry that accounts for it.
    let messages = events_accounting_for(&router, row, &group, "registered", row.desired).await;
    let registered = target_counts(&messages, row.label, "registered", &group);
    assert_eq!(
        registered.len(),
        mentioning(&messages, " registered "),
        "case {case:?}: every registration entry names the service, the count and the target \
         group, got {messages:?}"
    );
    assert!(
        registered.iter().all(|count| *count >= 1),
        "case {case:?}: a registration entry accounts for at least one target, got {registered:?}"
    );
    assert_eq!(
        mentioning(&messages, " deregistered "),
        0,
        "case {case:?}: nothing has been taken out of the group yet, got {messages:?}"
    );
    assert_eq!(
        mentioning(&messages, "has begun draining connections on"),
        0,
        "case {case:?}: nothing is draining yet, got {messages:?}"
    );
    // Beside the entry naming the tasks themselves, which is the other half of the account.
    assert!(
        mentioning(&messages, &format!("(service {}) has started ", row.label)) >= 1,
        "case {case:?}: the registration entry stands beside the started-tasks entry, got \
         {messages:?}"
    );
    // And BEFORE the entries the rollout earns once those targets are serving: a rollout
    // completes when the tasks it placed are up and the load balancer has a healthy status for
    // them, so its entries are triggered after the registration they waited on.
    if row.serves {
        let records = records_mentioning(&router, row, "has reached a steady state.").await;
        let registered_at = instant_of(&records, " registered ", case);
        for later in ["deployment completed.", "has reached a steady state."] {
            let at = instant_of(&records, later, case);
            assert!(
                registered_at <= at,
                "case {case:?}: expected {later:?} to be triggered after the registration at \
                 {registered_at}, got {at} in {records:?}"
            );
        }
    }

    // Scaled to zero, the scheduler retires those tasks and their targets leave the group.
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": row.label,
            "service": row.label,
            "desiredCount": 0,
        }),
        case,
    )
    .await;
    let messages = events_accounting_for(&router, row, &group, "deregistered", row.desired).await;
    let deregistered = target_counts(&messages, row.label, "deregistered", &group);
    assert_eq!(
        deregistered.len(),
        mentioning(&messages, " deregistered "),
        "case {case:?}: every deregistration entry names the service, the count and the target \
         group, got {messages:?}"
    );
    let drained = draining_entries(&messages, row.label);
    assert_eq!(
        drained.len(),
        mentioning(&messages, "has begun draining connections on"),
        "case {case:?}: every draining entry names the service, its task set and the tasks it \
         drains, got {messages:?}"
    );
    assert_eq!(
        drained.iter().map(|(_, count)| *count).sum::<i64>(),
        row.desired,
        "case {case:?}: the draining entries account for the tasks taken out of the group, got \
         {messages:?}"
    );
    let service = described_service(&router, row).await;
    // The task set those entries name is the deployment that placed the drained tasks, which is
    // the one the service is running.
    let deployment = list(&service, "deployments", case)
        .into_iter()
        .next()
        .map(|deployment| string(&deployment, "id", case))
        .unwrap_or_else(|| panic!("case {case:?}: expected the service's deployment, got {service}"));
    assert!(
        drained.iter().all(|(task_set, _)| *task_set == deployment),
        "case {case:?}: expected the draining entries to name the deployment {deployment}, got \
         {drained:?}"
    );
    // The registration entries are still the ones the scale-up wrote: an entry is written where
    // the work is done, so no later pass writes it again.
    assert_eq!(
        target_counts(&messages, row.label, "registered", &group)
            .iter()
            .sum::<i64>(),
        row.desired,
        "case {case:?}: the registration is accounted for once, got {messages:?}"
    );
    let service = described_service(&router, row).await;
    assert_eq!(
        count(&service, "desiredCount", case),
        0,
        "case {case:?}: the service was scaled to zero, got {service}"
    );
}

/// RULE: the registration and the deregistration of a load-balanced service's targets are
/// accounted for on that service's own event stream, with its name, the number of targets and
/// the target group the registration was made in.
#[tokio::test]
async fn a_load_balanced_service_accounts_for_its_target_registrations() {
    // The rows share nothing — each builds its own engine, network and cluster — so they run
    // CONCURRENTLY: every one of them waits out the spans its tasks are owed, and waiting them
    // out one after another would be the sum of those spans.
    tokio::join!(one_row(&ROWS[0]), one_row(&ROWS[1]), one_row(&ROWS[2]));
}
