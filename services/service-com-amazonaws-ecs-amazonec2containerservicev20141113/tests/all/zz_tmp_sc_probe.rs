// SPDX-License-Identifier: CC0-1.0

//! WHAT a container's own HTTP client reports for a request to a server it reached — whichever
//! documented SHAPE the probe that made it is written in.
//!
//! RULE under test: **the status a server answered is reported to a container's program in every
//! shape the clients it ships state that request in. The options that decide HOW the transfer
//! would be made — the retry policy, the proxying, the protocol version, the connection's
//! buffering and the operand terminator — change nothing about what a server answers, so a
//! request naming one is made exactly as the same request without it is; and a probe that reads
//! the status off the response's own HEADERS is given them, on the client's output (`-i`, `-I`),
//! in the file `-D` names, or among the downloader's own diagnostics (`-S`).**
//!
//! The grounds are the two clients' own documentation: "-w, --write-out <format>" ("`http_code`
//! The numerical response code ... in a 3-digit form"), "-i, --include — Include the HTTP
//! response headers in the output", "-I, --head — fetch the headers only", "-D, --dump-header
//! <filename> — Write the received protocol headers to the specified file", "-S,
//! --server-response — print the headers sent by HTTP servers" (the GNU Wget manual), and the
//! POSIX Utility Syntax Guidelines' operand terminator ("the first `--` ... shall be accepted as
//! the delimiter indicating the end of options").
//!
//! It matters because a probe is how a client of this emulator LEARNS that a workload answered:
//! a shape whose status comes back empty reads as a server that never answered, however well the
//! request itself travelled.
//!
//! Driven end to end over the real operations on ONE shared engine: the network through Amazon
//! EC2's own API, the log group through CloudWatch Logs' own, and both workloads through
//! `CreateService` — the server is reached by the name its Service Connect namespace publishes
//! ([`crate::service_connect_namespace_reachability`] pins that half), so what this suite varies
//! is the probe alone. Every status asserted is read back out of the client's own `awslogs`
//! stream with that service's own `GetLogEvents`.
//!
//! The rows differ along what the rule generalises over: where the status is read from (a
//! write-out format, the response's headers on the output, the headers in a file, the
//! downloader's diagnostics), and the connection-level options a probe written to wait for a
//! server carries (the retry policy, the proxy exclusion, the protocol version, the
//! buffering, the operand terminator).
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and each deadline is
//! generous: nothing here asserts on how long anything took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_form, iam, list, logs, ok, poll_until, ACCOUNT, SIGNED_REGION,
};

/// The cluster both services below run in, and the namespace they are in.
const CLUSTER: &str = "scprobes";
const NAMESPACE: &str = "probemesh";

/// The log group both containers deliver to, and the prefix their streams are named under.
const LOG_GROUP: &str = "/emulator/ecs/probe-shapes";
const STREAM_PREFIX: &str = "probe";

/// The image both revisions start from: what each container does is its own program's doing.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The network they are placed in.
const VPC_CIDR: &str = "10.80.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.80.1.0/24", "10.80.2.0/24"];

/// The one container of each revision, and the execution role each names.
const CONTAINER: &str = "app";
const EXECUTION_ROLE: &str = "probeShapesExecutionRole";

/// The SERVER: its service name, the name of its port mapping, the port its program listens on,
/// the directory it serves, the document it serves there, and the discovery name its Service
/// Connect entry publishes — which is what every probe below addresses.
const SERVER_SERVICE: &str = "scprobesrv";
const PORT_NAME: &str = "web";
const PORT: i64 = 8080;
const ROOT: &str = "/srv/app";
const BODY: &str = "PROBE-SHAPES-BODY";
const DISCOVERY: &str = "probed";

/// The CLIENT service that runs every shape.
const CLIENT_SERVICE: &str = "scprobecli";

/// The status the server answers, and the last line the client writes once every shape has run.
const SERVED_STATUS: &str = "200";
const SENTINEL: &str = "probe-shapes-finished";

/// One row: how the probe is written, and the text its line must carry.
struct Shape {
    case: &'static str,
    /// The shell text that writes `<label>=<status>`, given the address the probe asks for.
    probe: fn(&str) -> String,
}

const SHAPES: &[Shape] = &[
    Shape {
        case: "a write-out format, the shape every status-only probe is written in",
        probe: |url| format!("curl -s -o /dev/null -w '%{{http_code}}' {url}"),
    },
    Shape {
        case: "the response's own headers on the client's output",
        probe: |url| format!("curl -s -i {url} | head -n 1 | cut -d' ' -f2"),
    },
    Shape {
        case: "a headers-only request, whose whole answer they are",
        probe: |url| format!("curl -s --head {url} | head -n 1 | cut -d' ' -f2"),
    },
    Shape {
        case: "the headers written to a file the probe then reads",
        probe: |url| {
            format!(
                "curl -s -o /dev/null -D /tmp/head {url}; head -n 1 /tmp/head | cut -d' ' -f2"
            )
        },
    },
    Shape {
        case: "the downloader asked to report the server's response among its diagnostics",
        probe: |url| format!("wget -S -O /dev/null {url} 2>&1 | head -n 1 | cut -d' ' -f2"),
    },
    Shape {
        case: "a probe written to wait for the server, with its retry policy",
        probe: |url| {
            format!(
                "curl -s -o /dev/null -w '%{{http_code}}' --retry 3 --retry-delay 1 \
                 --retry-connrefused --retry-all-errors {url}"
            )
        },
    },
    Shape {
        case: "a probe that excludes the proxy and names the protocol version",
        probe: |url| {
            format!(
                "curl -s -o /dev/null -w '%{{http_code}}' --noproxy '*' --http1.1 \
                 --no-keepalive --tcp-nodelay {url}"
            )
        },
    },
    Shape {
        case: "a probe that ends its options before the address",
        probe: |url| format!("curl -s -o /dev/null -w '%{{http_code}}' -- {url}"),
    },
];

/// A router carrying Amazon ECS, Amazon EC2 — which owns the network the traffic between the
/// two tasks is admitted by — IAM, which holds the execution role the launch assumes, and
/// CloudWatch Logs, which each container's output is delivered to, over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The subnet both tasks are placed in and the security group whose inbound rule names itself,
/// which is what lets one task's request reach the other.
struct Network {
    subnet: String,
    group: String,
}

/// Build it through Amazon EC2's own API.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let (vpc, subnets) =
        crate::default_network_alb_service::gatewayed_vpc(router, case, VPC_CIDR, SUBNET_CIDRS)
            .await;
    let group = crate::default_network_alb_service::security_group(
        router,
        &vpc,
        "scprobes-tasks",
        "the group both tasks are in",
        case,
    )
    .await;
    ec2_form(
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "1"),
            ("IpPermissions.1.ToPort", "65535"),
            ("IpPermissions.1.Groups.1.GroupId", &group),
        ],
        case,
    )
    .await;
    Network {
        subnet: subnets
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the network holds a subnet")),
        group,
    }
}

/// Create the log group, through CloudWatch Logs' own API.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// Create the task execution role both revisions name, through IAM's own API, and answer its
/// ARN: a Fargate revision delivering through the `awslogs` driver carries one.
async fn create_execution_role(router: &MultiServiceRouter, case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ["ecs-tasks.amazonaws.com"] },
            "Action": ["sts:AssumeRole"],
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let delivery = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyName", "log-delivery".to_string()),
            ("PolicyDocument", delivery),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// Register one `awsvpc`, Fargate-compatible revision whose single container runs `command`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    command: String,
    ports: Value,
    execution_role: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["/bin/sh", "-c", command],
                "portMappings": ports,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
}

/// Create one service of `family` with `service_connect` as its Service Connect configuration.
async fn create_service(
    router: &MultiServiceRouter,
    network: &Network,
    name: &str,
    family: &str,
    service_connect: Value,
    case: &str,
) {
    ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": family,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnet],
                    "securityGroups": [network.group],
                    "assignPublicIp": "ENABLED",
                },
            },
            "serviceConnectConfiguration": service_connect,
        }),
        case,
    )
    .await;
}

/// The task id of the one task `service` placed, waited for until it has placed one.
async fn placed_task(router: &MultiServiceRouter, service: &str, case: &str) -> String {
    let listed = poll_until(
        case,
        &format!("the service {service} to place a task"),
        || {
            ok(
                router,
                "ListTasks",
                json!({ "cluster": CLUSTER, "serviceName": service }),
                case,
            )
        },
        |body| {
            body["taskArns"]
                .as_array()
                .is_some_and(|arns| !arns.is_empty())
        },
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    arns.first()
        .and_then(|arn| arn.as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected a task of {service}, got {listed}"))
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The lines the client wrote, waited for until its last line is among them.
async fn observed(router: &MultiServiceRouter, task_id: &str, case: &str) -> Vec<String> {
    let stream = format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}");
    let settled = poll_until(
        case,
        "the client to deliver every shape's status, and its last line, to its own log stream",
        || async {
            let (status, body) = logs(
                router,
                "GetLogEvents",
                json!({
                    "logGroupName": LOG_GROUP,
                    "logStreamName": stream,
                    "startFromHead": true,
                }),
            )
            .await;
            if status == 200 {
                body
            } else {
                json!({ "events": [] })
            }
        },
        |body| {
            body["events"].as_array().is_some_and(|events| {
                events
                    .iter()
                    .filter_map(|event| event["message"].as_str())
                    .any(|line| line == SENTINEL)
            })
        },
    )
    .await;
    settled["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: every documented shape of a probe reports the status the server answered.
#[tokio::test]
async fn every_probe_shape_reports_the_status_the_server_answered() {
    let case = "the probe shapes";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    create_log_group(&router, case).await;
    let execution_role = create_execution_role(&router, case).await;

    // The SERVER: its program writes the document it serves and then runs the interpreter's own
    // HTTP server module over that directory, which does not return — so the task stays RUNNING
    // — and its service publishes the name every probe addresses.
    register(
        &router,
        SERVER_SERVICE,
        format!(
            "mkdir -p {ROOT} && echo {BODY} > {ROOT}/index.html && \
             python3 -m http.server {PORT} --directory {ROOT}"
        ),
        json!([{ "containerPort": PORT, "name": PORT_NAME, "appProtocol": "http" }]),
        &execution_role,
        case,
    )
    .await;
    create_service(
        &router,
        &network,
        SERVER_SERVICE,
        SERVER_SERVICE,
        json!({
            "enabled": true,
            "namespace": NAMESPACE,
            "services": [{ "portName": PORT_NAME, "discoveryName": DISCOVERY }],
        }),
        case,
    )
    .await;

    // The CLIENT: one program that runs every shape against that name, each labelled with its
    // row's position, and waits for the server first — a probe started before the server is
    // listening is the shape every one of them is written for, so the wait is part of the
    // program rather than of this suite.
    let url = format!("http://{DISCOVERY}:{PORT}/index.html");
    let mut lines: Vec<String> = vec![format!(
        "N=0; while [ \"$N\" -lt 10 ]; do \
         curl -s -o /dev/null --max-time 5 {url} && break; N=$((N+1)); sleep 1; done"
    )];
    for (index, shape) in SHAPES.iter().enumerate() {
        let probe = (shape.probe)(&url);
        lines.push(format!("echo \"shape{index}=$({probe})\""));
    }
    lines.push(format!("echo {SENTINEL}"));
    register(
        &router,
        CLIENT_SERVICE,
        lines.join("; "),
        json!([]),
        &execution_role,
        case,
    )
    .await;
    create_service(
        &router,
        &network,
        CLIENT_SERVICE,
        CLIENT_SERVICE,
        json!({ "enabled": true, "namespace": NAMESPACE }),
        case,
    )
    .await;
    let task_id = placed_task(&router, CLIENT_SERVICE, case).await;
    let written = observed(&router, &task_id, case).await;

    for (index, shape) in SHAPES.iter().enumerate() {
        let case = shape.case;
        let label = format!("shape{index}=");
        let reported = written
            .iter()
            .find_map(|line| line.strip_prefix(label.as_str()));
        assert_eq!(
            reported,
            Some(SERVED_STATUS),
            "case {case:?}: expected the probe to report {SERVED_STATUS}, got {reported:?} in \
             {written:?}"
        );
    }
}
