// SPDX-License-Identifier: CC0-1.0

//! What becomes of a rollout whose tasks the LOAD BALANCER never returns a healthy status for.
//!
//! RULE under test: **for a service that uses a load balancer, a task is successfully running
//! only once the target group has returned a healthy status for its registration — so a rollout
//! whose tasks the group never returns one for reaches no steady state, the deployment circuit
//! breaker counts each of those tasks as one of the failures it tolerates, and at its threshold
//! the rollout FAILS and the breaker's rollback puts the previous revision back, with the client
//! served that revision's bytes throughout.**
//!
//! `DeploymentConfiguration$minimumHealthyPercent` states what "successfully running" is for such
//! a service: "if a task has no essential containers with a health check defined, the service
//! scheduler will wait for the load balancer target group health check to return a healthy status
//! before counting the task towards the minimum healthy percent total", and where such a
//! container does declare one, "the service scheduler will wait for both the task to reach a
//! healthy status and the load balancer target group health check to return a healthy status".
//! `DeploymentCircuitBreaker$resetOnHealthyTask` is keyed on that same state — "a task that
//! reaches a healthy state resets the failure count to `0`", whose "default is `true`" — and
//! `Deployment$failedTasks` counts the other side: "a task is considered a failure if the service
//! scheduler can't launch the task, the task doesn't transition to a `RUNNING` state, or if it
//! fails any of its defined health checks and is stopped". So a task that is merely KEPT running
//! while the group reports it anything but healthy is neither successfully running nor a reset:
//! it is the failure the breaker counts, which is what gives such a rollout the terminal `FAILED`
//! of `Deployment$rolloutState` ("if the service fails to reach a steady state and circuit
//! breaker is turned on, the deployment transitions to a `FAILED` state") and the service the
//! rollback `DeploymentCircuitBreaker$rollback` describes ("the service is rolled back to the
//! last deployment that completed successfully").
//!
//! The threshold those failures are counted against is the documented default:
//! `ThresholdConfiguration$type` "By default, the threshold configuration uses a type of
//! `BOUNDED_PERCENT` with a value of 50", whose product with a desired count clamps "to a minimum
//! of `3`" — so a one-task service's rollout fails only after THREE launches it could not keep,
//! which is what a count reset by every replacement can never reach.
//!
//! Three crates have to agree for the rule to hold, which is why this suite lives here: Amazon
//! EC2 owns the network the tasks are placed in, Elastic Load Balancing v2 owns the registrations
//! and the checks that decide them, and Amazon ECS places the tasks and runs the rollouts. The
//! topology is the fixture suite's ([`crate::ecs_alb_serves_its_awsvpc_tasks_container`], whose
//! own header invites a suite standing it up for another rule to call it), so this suite holds no
//! second copy of the network or of the calls that reach those services; its own target group is
//! the one thing it does not borrow, because this rule turns on the group's checks rather than on
//! the cadence that fixture configures for its own.
//!
//! The rows differ along what the rule generalises over: WHY the group's checks never return
//! healthy — a revision whose server answers the checked path with a status the group's
//! `Matcher` does not admit, and one whose server listens on another port, so nothing answers
//! the port the checks connect to — beside the control row, a revision whose container does
//! serve that port, which completes and is served.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_alb_serves_its_awsvpc_tasks_container::{
    ecs_ok, elbv2, get, reported_health, seed_network, serving_command, Network, CLUSTER,
    CONTAINER, HEALTHY,
};
use crate::query_wire::opt_element;

/// The port the target group forwards to and checks, which is the `containerPort` every row's
/// binding names.
const PORT: i64 = 80;

/// The port the row whose server is listening somewhere else listens on: one the group neither
/// forwards to nor checks.
const OTHER_PORT: i64 = 8080;

/// The family every revision below is registered under, so the rollouts are successive revisions
/// of one deployable.
const FAMILY: &str = "lbverdict";

/// The service the rows roll out, and the marker its documents open with.
const SERVICE: &str = "lbverdictsvc";
const MARKER: &str = "LB-VERDICT-SERVED";

/// `Deployment$rolloutState`: the two ends of the state machine this suite reads.
const ROLLOUT_COMPLETED: &str = "COMPLETED";
const ROLLOUT_FAILED: &str = "FAILED";

/// The status a control-plane call answers, and the one the served document is answered with.
const OK: u16 = 200;

/// The smallest number of failed launches the documented default threshold tolerates before the
/// breaker fails a rollout: `ThresholdConfiguration$type` clamps the `BOUNDED_PERCENT` product
/// "to a minimum of `3`".
const MINIMUM_THRESHOLD: i64 = 3;

/// How long a clock-owed move of this topology is waited for before a row calls it stalled, and
/// how long the row leaves before looking again.
///
/// Generous on purpose: every wait here ends on the CONDITION, and the deadline is only so a step
/// that never settles FAILS the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// One rollout: the image its revision's container runs, what that container runs, and the
/// terminal `rolloutState` that rollout is therefore owed.
struct Rollout {
    case: &'static str,
    /// The marker body the container writes into the document root it serves.
    body: &'static str,
    /// The image the container runs — the server it starts is the image's own or the one its
    /// command invokes.
    image: &'static str,
    /// The program the container runs, as the revision's `command`.
    command: fn(&str) -> Vec<String>,
    terminal: &'static str,
}

/// The image whose own server this suite's serving row runs, and the one whose small server the
/// rows that invoke it by hand run.
const WEB_SERVER_IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";
const SMALL_SERVER_IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The container that serves the checked port AT the path the checks request: the fixture's own
/// serving command, which writes its document into the image's document root.
fn serves_the_checked_path(body: &str) -> Vec<String> {
    serving_command(body)
}

/// The container whose server serves the checked port but holds NO document at the path the
/// checks request, so every check of it is answered with a status the group's `Matcher` does not
/// admit.
fn answers_the_checked_path_with_a_mismatch(body: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!(
            "mkdir -p /www && printf '%s\\n' {body} > /www/not-the-health-check-path.txt && httpd \
             -f -v -p {PORT} -h /www"
        ),
    ]
}

/// The container whose server listens on ANOTHER port: a port the group neither forwards to nor
/// checks, so nothing answers the port a check connects to.
fn serves_another_port(body: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!(
            "mkdir -p /www && printf '%s\\n' {body} > /www/index.html && httpd -f -v -p \
             {OTHER_PORT} -h /www"
        ),
    ]
}

const ROLLOUTS: [Rollout; 3] = [
    Rollout {
        case: "the revision in service, whose container serves the path the checks request",
        body: "in-service",
        image: WEB_SERVER_IMAGE,
        command: serves_the_checked_path,
        terminal: ROLLOUT_COMPLETED,
    },
    Rollout {
        case: "a revision whose server answers the checked path outside the group's matcher",
        body: "no-document-at-the-checked-path",
        image: SMALL_SERVER_IMAGE,
        command: answers_the_checked_path_with_a_mismatch,
        terminal: ROLLOUT_FAILED,
    },
    Rollout {
        case: "a revision whose server listens on another port",
        body: "listening-elsewhere",
        image: SMALL_SERVER_IMAGE,
        command: serves_another_port,
        terminal: ROLLOUT_FAILED,
    },
];

/// Register one `awsvpc`, Fargate-compatible revision of [`FAMILY`] whose single container runs
/// `image` with `command` and receives traffic on [`PORT`], and answer its ARN.
///
/// The fixture suite's own registration pins ONE image
/// ([`crate::ecs_alb_serves_its_awsvpc_tasks_container::register_revision`]); this rule turns on
/// WHICH server a revision's container runs, so the image is this suite's own parameter.
async fn register_revision(router: &MultiServiceRouter, image: &str, command: &[&str]) -> String {
    let registered = ecs_ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": image,
                "memory": 128,
                "portMappings": [{ "containerPort": PORT }],
                "command": command,
            }],
        }),
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the registration must answer an ARN, got {registered}"))
        .to_string()
}

/// The `ip` target group this suite checks its registrations with, the load balancer in front of
/// it and the listener that forwards there — the group left at the health-check schedule
/// `CreateTargetGroup` settles from the members' own documented defaults, because what this rule
/// turns on is the VERDICT those checks reach rather than the cadence a caller asked for.
async fn front_door(router: &MultiServiceRouter, network: &Network) -> (String, String) {
    let group = opt_element(
        &elbv2(
            router,
            "CreateTargetGroup",
            &[
                ("Name", "lb-verdict"),
                ("Protocol", "HTTP"),
                ("Port", &PORT.to_string()),
                ("TargetType", "ip"),
                ("VpcId", network.vpc.as_str()),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", "/"),
            ],
        )
        .await,
        "TargetGroupArn",
    )
    .expect("the create answers a TargetGroupArn");
    let balanced = elbv2(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", "lb-verdict-lb"),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", network.subnets[0].as_str()),
            ("Subnets.member.2", network.subnets[1].as_str()),
            (
                "SecurityGroups.member.1",
                network.load_balancer_group.as_str(),
            ),
        ],
    )
    .await;
    let load_balancer = opt_element(&balanced, "LoadBalancerArn").expect("a LoadBalancerArn");
    let dns_name = opt_element(&balanced, "DNSName").expect("a DNSName");
    elbv2(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer.as_str()),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", group.as_str()),
        ],
    )
    .await;
    (group, dns_name)
}

/// The service as `DescribeServices` reports it now.
async fn describe_service(router: &MultiServiceRouter) -> Value {
    let described = ecs_ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [SERVICE] }),
    )
    .await;
    described["services"][0].clone()
}

/// The deployment of `revision` the service reports, and `None` while it reports none.
fn deployment_of(service: &Value, revision: &str) -> Option<Value> {
    service["deployments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|deployment| deployment["taskDefinition"].as_str() == Some(revision))
}

/// Look again at the rollout of `revision` until its `rolloutState` is TERMINAL, and answer that
/// deployment with the state it reached — the bounded wait a client's own poll makes.
async fn settled_rollout(router: &MultiServiceRouter, case: &str, revision: &str) -> (Value, String) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let service = describe_service(router).await;
        if let Some(deployment) = deployment_of(&service, revision) {
            let state = deployment["rolloutState"].as_str().unwrap_or_default();
            if state == ROLLOUT_COMPLETED || state == ROLLOUT_FAILED {
                let state = state.to_string();
                return (deployment, state);
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the rollout of {revision} to leave IN_PROGRESS for \
             {ROLLOUT_COMPLETED} or {ROLLOUT_FAILED}, the service last reported {service}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Look again at the service until its PRIMARY deployment is a COMPLETED rollout of `revision`
/// running the one task it wants — the steady state a rollback puts it back into.
async fn settled_on(router: &MultiServiceRouter, case: &str, revision: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let service = describe_service(router).await;
        let primary = service["deployments"][0].clone();
        let settled = service["taskDefinition"].as_str() == Some(revision)
            && primary["taskDefinition"].as_str() == Some(revision)
            && primary["rolloutState"].as_str() == Some(ROLLOUT_COMPLETED)
            && service["runningCount"].as_i64() == Some(1);
        if settled {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to settle on {revision} with a \
             {ROLLOUT_COMPLETED} rollout running the one task it wants, it last reported {service}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Look again at the address the load balancer published until it answers `document` — the one
/// observation that says the client is being served the bytes of the revision in service.
async fn served_document(router: &MultiServiceRouter, case: &str, dns_name: &str, document: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = get(router, dns_name, "/").await;
        if answered.status == OK && answered.body.trim() == document {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the published address to answer {OK} with {document:?}, it \
             last answered {} with {:?}",
            answered.status,
            answered.body
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// The addresses of the service's RUNNING tasks, as `DescribeTasks` reports their attachments.
async fn running_task_addresses(router: &MultiServiceRouter) -> Vec<String> {
    let listed = ecs_ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": SERVICE, "desiredStatus": "RUNNING" }),
    )
    .await;
    let arns: Vec<Value> = listed["taskArns"].as_array().cloned().unwrap_or_default();
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ecs_ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
    )
    .await;
    described["tasks"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|task| {
            task["attachments"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
        })
        .flat_map(|attachment| {
            attachment["details"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
        })
        .filter(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
        .filter_map(|detail| detail["value"].as_str().map(str::to_string))
        .collect()
}

/// RULE: a rollout whose tasks the load balancer never returns a healthy status for reaches no
/// steady state — the breaker counts each of them, fails the rollout at its threshold and rolls
/// the service back to the revision that completed, which is the revision the client goes on
/// being served.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollout_the_load_balancer_never_finds_healthy_is_rejected() {
    let router = crate::ecs_alb_serves_its_awsvpc_tasks_container::emulator();
    let network = seed_network(&router).await;
    ecs_ok(&router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;
    let (group, dns_name) = front_door(&router, &network).await;

    // What the client is being served now, and by which revision: a rollout the breaker rejects
    // has to leave both exactly as they are.
    let mut in_service: Option<(String, String)> = None;

    for (index, row) in ROLLOUTS.iter().enumerate() {
        let case = row.case;
        let document = format!("{MARKER} {}", row.body);
        let command = (row.command)(&document);
        let arguments: Vec<&str> = command.iter().map(String::as_str).collect();
        let revision = register_revision(&router, row.image, &arguments).await;

        if index == 0 {
            ecs_ok(
                &router,
                "CreateService",
                json!({
                    "cluster": CLUSTER,
                    "serviceName": SERVICE,
                    "taskDefinition": revision,
                    "desiredCount": 1,
                    "launchType": "FARGATE",
                    "deploymentController": { "type": "ECS" },
                    // The breaker at its DOCUMENTED default threshold, rolling back — the
                    // configuration a client that wants the guard turns on.
                    "deploymentConfiguration": {
                        "deploymentCircuitBreaker": { "enable": true, "rollback": true },
                        "maximumPercent": 200,
                        "minimumHealthyPercent": 100,
                    },
                    "networkConfiguration": {
                        "awsvpcConfiguration": {
                            "subnets": [network.subnets[0]],
                            "securityGroups": [network.task_group],
                            "assignPublicIp": "ENABLED",
                        }
                    },
                    "loadBalancers": [{
                        "targetGroupArn": group,
                        "containerName": CONTAINER,
                        "containerPort": PORT,
                    }],
                }),
            )
            .await;
        } else {
            ecs_ok(
                &router,
                "UpdateService",
                json!({
                    "cluster": CLUSTER,
                    "service": SERVICE,
                    "taskDefinition": revision,
                }),
            )
            .await;
        }

        let (deployment, state) = settled_rollout(&router, case, &revision).await;
        assert_eq!(
            state, row.terminal,
            "case {case:?}: expected the rollout to end at {}, got {deployment}",
            row.terminal
        );

        if row.terminal == ROLLOUT_COMPLETED {
            // The control: the group DID return a healthy status for this revision's task, so
            // the rollout reached its steady state and the client is served its bytes.
            served_document(&router, case, &dns_name, &document).await;
            let reported = reported_health(&router, &group).await;
            assert!(
                reported.iter().any(|health| health.state == HEALTHY),
                "case {case:?}: the revision in service is a {HEALTHY} registration, got \
                 {reported:?}"
            );
            in_service = Some((revision, document));
            continue;
        }

        // The rollout the group never returned a healthy status for: the breaker counted the
        // launches it could not keep — at least as many as the documented minimum threshold,
        // which a count reset by every replacement could never reach — and says so.
        let failed = deployment["failedTasks"].as_i64().unwrap_or_default();
        assert!(
            failed >= MINIMUM_THRESHOLD,
            "case {case:?}: a task the group never returned healthy for resets no failure \
             count, so the breaker counted at least {MINIMUM_THRESHOLD} of them, got {deployment}"
        );
        let reason = deployment["rolloutStateReason"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            reason.to_lowercase().contains("circuit breaker"),
            "case {case:?}: a rollout the breaker failed reports the breaker as the reason, got \
             {reason:?}"
        );

        // And the rollback put the service back on the revision that completed, which is the
        // revision whose bytes the client goes on being served — through a registration the
        // group returns healthy for, never one of this rollout's own task addresses.
        let (restored, restored_document) = in_service
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: a rollout completed before this one"));
        settled_on(&router, case, &restored).await;
        served_document(&router, case, &dns_name, &restored_document).await;
        let serving = running_task_addresses(&router).await;
        let reported = reported_health(&router, &group).await;
        let healthy: Vec<String> = reported
            .iter()
            .filter(|health| health.state == HEALTHY)
            .map(|health| health.id.clone())
            .collect();
        assert!(
            !healthy.is_empty() && healthy.iter().all(|address| serving.contains(address)),
            "case {case:?}: every {HEALTHY} registration is an address the restored revision's \
             task holds ({serving:?}), got {reported:?}"
        );
    }
}
