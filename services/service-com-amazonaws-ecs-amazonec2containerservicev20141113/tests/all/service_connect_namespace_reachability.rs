// SPDX-License-Identifier: CC0-1.0

//! A task of a SERVICE CONNECT namespace reaches another service of that namespace BY NAME.
//!
//! RULE under test: **a service that uses Service Connect publishes, for each `services[]`
//! entry, the name each of its `clientAliases` states on that alias's own port — and, where an
//! entry states no alias, `discoveryName.namespace` on the port the named `portMapping`
//! declares — and every task of a Service Connect service in the SAME namespace reaches those
//! names, by the published name or by its short form, at a task of the publishing service,
//! which answers on the port that mapping's containers listen on. A name the namespace
//! publishes nothing for, a port it publishes nothing on, and a task of another namespace
//! reach nothing.**
//!
//! The grounds are the members' own documentation.
//! `ServiceConnectConfiguration` is "the configuration for this service to discover and
//! connect to services, and be discovered by, and connected from, other services within a
//! namespace"; `ServiceConnectClientAlias` is "a fully-qualified name and port number that
//! other tasks (\"clients\") can use to connect to this service", whose `port` is "the
//! listening port number for the Service Connect proxy. This port is available inside of all
//! of the tasks within the same namespace"; `ServiceConnectClientAlias$dnsName` is "the name
//! that you use in the applications of client tasks to connect to this service", and "if this
//! parameter isn't specified, the default value of `discoveryName.namespace` is used. If the
//! `discoveryName` isn't specified, the port mapping name from the task definition is used in
//! `portName.namespace`"; `ServiceConnectService$portName` "must match the name of one of the
//! `portMappings` from all the containers in the task definition of this Amazon ECS service";
//! and tasks "that run in a namespace can use short names to connect to services in the
//! namespace. Tasks can connect to services across all of the clusters in the namespace"
//! (`ServiceConnectConfiguration`). Sources:
//! `smithy_query(query="shape",shape="ServiceConnectConfiguration,ServiceConnectService,ServiceConnectClientAlias")`.
//!
//! Driven end to end over the real operations on ONE shared engine: the network through Amazon
//! EC2's own API — the security groups the traffic between two tasks is admitted by are that
//! service's own records — the log group through CloudWatch Logs' own, and every workload
//! through `CreateService`, because "only the tasks that Amazon ECS services create are
//! supported with Service Connect". What each client OBSERVED is read back out of its own
//! `awslogs` stream with CloudWatch Logs' `GetLogEvents`: the document the server's own
//! program served, which is the client's own report of what came back. Nothing here reads a
//! store by hand.
//!
//! The rows differ along what the rule generalises over: the FORM of the name a client
//! addresses (the short form of the default name, that name qualified with the namespace, and
//! an alias's own `dnsName`), whether the port it dials is the one the mapping declares or an
//! alias port that has to be translated to it, WHICH of two publishing services answers, and
//! the three ways a name reaches nothing (a name the namespace publishes nothing for, a port
//! it publishes nothing on, and a client of another namespace).
//!
//! Every clock-owed move — the interface each task is allocated, the task's own start, the
//! delivery its container's run makes — is POLLED for until it holds, never slept for, and the
//! deadlines are generous: nothing here asserts on how long anything took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_form, iam, list, logs, ok, poll_until, ACCOUNT, SIGNED_REGION,
};

/// The cluster every service below runs in.
const CLUSTER: &str = "scmesh";

/// The Cloud Map namespace the services that reach each other are in, and a second namespace
/// whose tasks are outside it.
const NAMESPACE: &str = "mesh";
const OTHER_NAMESPACE: &str = "othermesh";

/// The log group every container delivers its output to, and the `awslogs-stream-prefix` its
/// stream is named under.
const LOG_GROUP: &str = "/emulator/ecs/service-connect";
const STREAM_PREFIX: &str = "sc";

/// The image every revision starts from: what each container does is its own program's doing.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The network every task is placed in.
const VPC_CIDR: &str = "10.74.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.74.1.0/24", "10.74.2.0/24"];

/// The first publishing service: the name of its port mapping, the port its program listens
/// on, the directory it serves, the document it serves there and the discovery name its
/// Service Connect entry states — with no `clientAliases`, so the name it publishes is the
/// `discoveryName.namespace` default on the port the mapping declares.
const WEB_SERVICE: &str = "scweb";
const WEB_PORT_NAME: &str = "web";
const WEB_PORT: i64 = 8080;
const WEB_ROOT: &str = "/srv/web";
const WEB_BODY: &str = "SERVICE-CONNECT-WEB-BODY";
const WEB_DISCOVERY: &str = "server";

/// The second publishing service, whose entry states a `clientAlias` naming BOTH a name and a
/// port of its own: clients dial that port, and the request arrives at the port the mapping
/// declares.
const STORE_SERVICE: &str = "scstore";
const STORE_PORT_NAME: &str = "api";
const STORE_PORT: i64 = 8081;
const STORE_ROOT: &str = "/srv/store";
const STORE_BODY: &str = "SERVICE-CONNECT-STORE-BODY";
const STORE_DISCOVERY: &str = "api";
const STORE_ALIAS: &str = "store";
const STORE_ALIAS_PORT: i64 = 9090;

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The IAM role every revision names as its task execution role — "the task execution role
/// that grants the Amazon ECS container agent permission to make Amazon Web Services API calls
/// on your behalf" (`TaskDefinition$executionRoleArn`), which a Fargate revision delivering
/// through the `awslogs` driver carries.
const EXECUTION_ROLE: &str = "serviceConnectExecutionRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to
/// do it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The path every client asks for, and the file each client saves what it fetched in.
const SERVED_PATH: &str = "/index.html";
const BODY_FILE: &str = "/tmp/body";

/// The last line every client writes, whatever came back: it is what says the client's program
/// ran its request to an end, so a row that asserts an ABSENT body is not asserting about a
/// program that never got that far.
const SENTINEL: &str = "probe-finished";

/// How a client reports the STATUS its request came to, which is the other half of what a probe
/// written against a name reads: `-o /dev/null -w '%{http_code}'` writes the status and nothing
/// else, and `000` is the status of a request nothing answered.
const STATUS_LINE: &str = "probe-status=";
const SERVED_STATUS: &str = "200";

/// How many times a client asks again before it gives up, and the wait between two attempts.
///
/// A client is started beside the servers rather than after them, so its first attempts can
/// fall before the server's own program is listening — the shape every probe is written in.
/// The ceiling is the CLIENT's own, so a row whose name reaches nothing still writes its last
/// line instead of asking for the lifetime of its task.
const ATTEMPTS: i64 = 8;
const RETRY_SECONDS: i64 = 1;

/// How long one request of a client waits for an answer, in the seconds its own option names.
const REQUEST_TIMEOUT_SECONDS: i64 = 5;

/// One row: the client service it stands up, the name and port that client addresses, the
/// namespace the client's own service is in, and the document its request must come back with
/// — `None` for a row whose name reaches nothing at all.
struct Row {
    case: &'static str,
    service: &'static str,
    namespace: &'static str,
    host: &'static str,
    port: i64,
    reaches: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the short form of the default name, which the namespace's search domain \
               qualifies",
        service: "scclientshort",
        namespace: NAMESPACE,
        host: WEB_DISCOVERY,
        port: WEB_PORT,
        reaches: Some(WEB_BODY),
    },
    Row {
        case: "the default name qualified with the namespace",
        service: "scclientqualified",
        namespace: NAMESPACE,
        host: "server.mesh",
        port: WEB_PORT,
        reaches: Some(WEB_BODY),
    },
    Row {
        case: "a client alias's own dnsName on the alias port, forwarded to the container port",
        service: "scclientalias",
        namespace: NAMESPACE,
        host: STORE_ALIAS,
        port: STORE_ALIAS_PORT,
        reaches: Some(STORE_BODY),
    },
    Row {
        case: "the alias name on a port the namespace publishes nothing on",
        service: "scclientwrongport",
        namespace: NAMESPACE,
        host: STORE_ALIAS,
        port: STORE_PORT,
        reaches: None,
    },
    Row {
        case: "a name no service of the namespace publishes",
        service: "scclientabsent",
        namespace: NAMESPACE,
        host: "absent",
        port: WEB_PORT,
        reaches: None,
    },
    Row {
        case: "a client whose own service is in another namespace",
        service: "scclientother",
        namespace: OTHER_NAMESPACE,
        host: WEB_DISCOVERY,
        port: WEB_PORT,
        reaches: None,
    },
];

/// A router carrying Amazon ECS, Amazon EC2 — which owns the VPC, the subnet and the security
/// group the traffic between two tasks is admitted by — and CloudWatch Logs, which each
/// container's output is delivered to, over ONE shared engine, mounted the way the production
/// router mounts them.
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

/// Create the task execution role every revision names, through IAM's OWN API, with a trust
/// policy that lets Amazon ECS assume it and the two grants its log delivery needs — the driver
/// creates the stream it delivers to and writes each line into it — and answer its ARN.
async fn create_execution_role(router: &MultiServiceRouter, case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": [ECS_TASKS_PRINCIPAL] },
            "Action": [ASSUME_ROLE],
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

/// The network every task of this suite is placed in: the VPC and subnets built through Amazon
/// EC2's own API, and one security group whose inbound rule names the group ITSELF — "allow
/// all inbound traffic from network interfaces ... that are assigned to the same security
/// group" is the rule a VPC's own default group carries, and it is what lets the traffic
/// between two tasks of a namespace arrive.
struct Network {
    subnet: String,
    group: String,
}

/// Build that network, and answer it.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let (vpc, subnets) =
        crate::default_network_alb_service::gatewayed_vpc(router, case, VPC_CIDR, SUBNET_CIDRS)
            .await;
    let group = crate::default_network_alb_service::security_group(
        router,
        &vpc,
        "scmesh-tasks",
        "the group every task of the namespace is in",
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

/// Create the log group both halves deliver to, through CloudWatch Logs' own API.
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

/// The `logConfiguration` every container below delivers through.
fn log_configuration() -> Value {
    json!({
        "logDriver": "awslogs",
        "options": {
            "awslogs-group": LOG_GROUP,
            "awslogs-region": SIGNED_REGION,
            "awslogs-stream-prefix": STREAM_PREFIX,
        },
    })
}

/// Register one `awsvpc`, Fargate-compatible revision whose single container runs `command`,
/// declares the named port mappings `ports` and delivers its output through the `awslogs`
/// driver — and answer the family it was registered under.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    command: String,
    ports: Value,
    execution_role: &str,
    case: &str,
) -> String {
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
                "logConfiguration": log_configuration(),
            }],
        }),
        case,
    )
    .await;
    family.to_string()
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
                    // "Whether the task's elastic network interface receives a public IP
                    // address" (`AwsVpcConfiguration$assignPublicIp`) — what the images of a
                    // task in a public subnet are pulled over.
                    "assignPublicIp": "ENABLED",
                },
            },
            "serviceConnectConfiguration": service_connect,
        }),
        case,
    )
    .await;
}

/// The program one PUBLISHING container runs: it writes the document it serves and then runs
/// the interpreter's own HTTP server module over that directory, which is a server that does
/// not return — so the container stays up and its task stays `RUNNING`.
fn server_program(root: &str, body: &str, port: i64) -> String {
    format!(
        "mkdir -p {root} && echo {body} > {root}{SERVED_PATH} && \
         python3 -m http.server {port} --directory {root}"
    )
}

/// The program one CLIENT container runs: it asks `host` on `port` for the document, saving
/// what came back, retrying until it gets an answer or its own ceiling is spent, and then
/// reports the STATUS one such request comes to, the document it saved and its last line
/// ([`SENTINEL`]).
fn client_program(host: &str, port: i64) -> String {
    let url = format!("http://{host}:{port}{SERVED_PATH}");
    format!(
        ": > {BODY_FILE}; N=0; \
         while [ \"$N\" -lt {ATTEMPTS} ]; do \
         curl -s -o {BODY_FILE} --max-time {REQUEST_TIMEOUT_SECONDS} {url} && break; \
         N=$((N+1)); sleep {RETRY_SECONDS}; \
         done; \
         echo \"{STATUS_LINE}$(curl -s -o /dev/null -w '%{{http_code}}' \
         --max-time {REQUEST_TIMEOUT_SECONDS} {url})\"; \
         cat {BODY_FILE}; echo {SENTINEL}"
    )
}

/// The one named port mapping a publishing revision declares.
fn port_mappings(name: &str, port: i64) -> Value {
    json!([{
        "containerPort": port,
        "name": name,
        // "The application protocol that's used for the port mapping. This parameter only
        // applies to Service Connect" (`PortMapping$appProtocol`).
        "appProtocol": "http",
    }])
}

/// The task id of the one task `service` has placed, waited for until the service has placed
/// one.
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
    let arn = arns
        .first()
        .and_then(|arn| arn.as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected a task of {service}, got {listed}"));
    arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// The messages CloudWatch Logs holds in the stream one container of one task delivers to —
/// `<prefix>/<container name>/<task id>`, the naming the driver's own `awslogs-stream-prefix`
/// documentation states, spelled out here rather than imported so a wrong naming in the
/// implementation cannot make this suite pass.
async fn delivered(router: &MultiServiceRouter, task_id: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}"),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The lines one client wrote, waited for until its last line is among them.
async fn observed(router: &MultiServiceRouter, task_id: &str, case: &str) -> Vec<String> {
    let settled = poll_until(
        case,
        "the client to deliver what it observed, and its last line, to its own log stream",
        || async { json!({ "delivered": delivered(router, task_id).await }) },
        |body| {
            body["delivered"].as_array().is_some_and(|lines| {
                lines
                    .iter()
                    .filter_map(|line| line.as_str())
                    .any(|line| line == SENTINEL)
            })
        },
    )
    .await;
    settled["delivered"]
        .as_array()
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: every task of a Service Connect namespace reaches the names that namespace's services
/// publish — on the port each of them is published at — and reaches nothing else.
#[tokio::test]
async fn a_task_reaches_the_services_of_its_namespace_by_the_names_they_publish() {
    let case = "the namespace's published names";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    create_log_group(&router, case).await;
    let execution_role = create_execution_role(&router, case).await;

    // The two PUBLISHING services. The first states no `clientAliases`, so what it publishes is
    // the `discoveryName.namespace` default on the port its mapping declares; the second states
    // an alias naming a name and a port of its own, so clients dial that port and the request
    // arrives at the mapping's.
    let web = register(
        &router,
        WEB_SERVICE,
        server_program(WEB_ROOT, WEB_BODY, WEB_PORT),
        port_mappings(WEB_PORT_NAME, WEB_PORT),
        &execution_role,
        case,
    )
    .await;
    create_service(
        &router,
        &network,
        WEB_SERVICE,
        &web,
        json!({
            "enabled": true,
            "namespace": NAMESPACE,
            "services": [{ "portName": WEB_PORT_NAME, "discoveryName": WEB_DISCOVERY }],
        }),
        case,
    )
    .await;
    let store = register(
        &router,
        STORE_SERVICE,
        server_program(STORE_ROOT, STORE_BODY, STORE_PORT),
        port_mappings(STORE_PORT_NAME, STORE_PORT),
        &execution_role,
        case,
    )
    .await;
    create_service(
        &router,
        &network,
        STORE_SERVICE,
        &store,
        json!({
            "enabled": true,
            "namespace": NAMESPACE,
            "services": [{
                "portName": STORE_PORT_NAME,
                "discoveryName": STORE_DISCOVERY,
                "clientAliases": [{ "port": STORE_ALIAS_PORT, "dnsName": STORE_ALIAS }],
            }],
        }),
        case,
    )
    .await;
    // The configuration is the service's own from the moment it is created: it reads back on
    // the deployment that rolls it out ("the Service Connect configuration ... for the
    // deployment", `Deployment$serviceConnectConfiguration`), which is what every client of the
    // namespace is resolved against.
    let described = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [WEB_SERVICE] }),
        case,
    )
    .await;
    let reported = &described["services"][0]["deployments"][0]["serviceConnectConfiguration"];
    assert_eq!(
        reported["namespace"].as_str(),
        Some(NAMESPACE),
        "case {case:?}: the service reports the namespace it was created in, got {described}"
    );
    assert_eq!(
        reported["services"][0]["discoveryName"].as_str(),
        Some(WEB_DISCOVERY),
        "case {case:?}: the service reports the discovery name it publishes, got {described}"
    );

    // Every client is created BEFORE any of them is read: their requests are made in the one
    // emulator at the same time, so this suite waits for the slowest of them rather than for
    // their sum. Each client retries, so one started before the servers are listening still
    // reaches them.
    let mut probing: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let family = register(
            &router,
            row.service,
            client_program(row.host, row.port),
            json!([]),
            &execution_role,
            row.case,
        )
        .await;
        create_service(
            &router,
            &network,
            row.service,
            &family,
            // A client of a namespace publishes nothing of its own: "this field is not required
            // for a \"client\" Amazon ECS service that's a member of a namespace only to
            // connect to other services within the namespace" (`ServiceConnectConfiguration`).
            json!({ "enabled": true, "namespace": row.namespace }),
            row.case,
        )
        .await;
        probing.push((row, placed_task(&router, row.service, row.case).await));
    }

    for (row, task_id) in &probing {
        let case = row.case;
        let lines = observed(&router, task_id, case).await;
        let status = lines
            .iter()
            .find_map(|line| line.strip_prefix(STATUS_LINE))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the client to report a status, got {lines:?}")
            });
        match row.reaches {
            Some(body) => {
                assert!(
                    lines.iter().any(|line| line == body),
                    "case {case:?}: expected the client to write the document {body:?} it \
                     fetched, got {lines:?}"
                );
                assert_eq!(
                    status, SERVED_STATUS,
                    "case {case:?}: expected the request to the published name to come to \
                     {SERVED_STATUS}, got {status:?} in {lines:?}"
                );
            }
            None => {
                assert!(
                    !lines
                        .iter()
                        .any(|line| line == WEB_BODY || line == STORE_BODY),
                    "case {case:?}: expected the client to come back with no document at all, \
                     got {lines:?}"
                );
                assert_ne!(
                    status, SERVED_STATUS,
                    "case {case:?}: expected a request to a name the namespace publishes \
                     nothing for to come to no served status, got {status:?} in {lines:?}"
                );
            }
        }
    }
}
