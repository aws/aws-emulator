// SPDX-License-Identifier: CC0-1.0

//! The container CI/CD chain on the emulator a client STARTS: CodeBuild builds and pushes an
//! image, Amazon ECR holds it, Amazon ECS deploys it behind an Application Load Balancer, and
//! the client reads the bytes that build baked in at the address the load balancer published —
//! the built binary, on its own port, with request authentication on, reached over TLS with
//! SigV4-signed calls and over plain HTTP at the address it published.
//!
//! RULE under test: **every step of the chain reaches an observable result on the emulator a
//! client runs: the build leaves `IN_PROGRESS` for a terminal `buildStatus`, the registry
//! resolves the tag the push uploaded to a `sha256:` manifest digest of non-zero size, the
//! service places one RUNNING task whose `awsvpc` address is inside its VPC and becomes the
//! one healthy target of the group, the address the load balancer published answers that
//! task's bytes, and a rollout onto a later build's digest settles on `COMPLETED` with the
//! newer bytes served.**
//!
//! [`crate::cicd_chain_rollout_settles_on_its_built_image`] and
//! [`crate::cicd_chain_documented_push_workflow`] pin the same chain over a router assembled
//! inside the test process, with authentication off. The emulator a client runs is a different
//! configuration of the same code, and three things only exist there: the addresses the
//! registry and the load balancer publish are SOCKETS this process opened, every call is
//! signed and verified, and every transition the clock owes is materialised by work that
//! outlives the request which armed it. This suite is the one that pins the chain THERE, so a
//! chain that settles in process and not on the started emulator is a failure a test reports
//! rather than one only a client sees.
//!
//! The network is the one a client writes by hand with no route table of its own: the subnets
//! are implicitly associated with the VPC's MAIN route table, which is where the route to the
//! internet gateway is put — "a subnet can be explicitly associated with a route table, or
//! implicitly or explicitly associated with the main route table" (Amazon VPC User Guide,
//! "Route tables") — so the path a task's image fetch takes is the one that table gives it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::query_wire::{element, elements, items_of, opt_element, target_health_of};

/// The Region every call below is signed for — the one [`Started`] signs with.
const REGION: &str = "us-east-1";

/// Amazon EC2's and Elastic Load Balancing v2's form-wire API versions, and the `X-Amz-Target`
/// prefixes of the JSON services this chain spans.
const EC2_API_VERSION: &str = "2016-11-15";
const ELBV2_API_VERSION: &str = "2015-12-01";
const IAM_API_VERSION: &str = "2010-05-08";
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";
const ECR_TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";
const CODEBUILD_TARGET_PREFIX: &str = "CodeBuild_20161006";
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";
const JSON_1_1: &str = "application/x-amz-json-1.1";

/// The names the chain's own resources are created under.
const REPOSITORY: &str = "startedchain-app";
const PROJECT: &str = "startedchain";
const BUILD_LOG_GROUP: &str = "startedchain-build-logs";
const TASK_LOG_GROUP: &str = "startedchain-task-logs";
const CLUSTER: &str = "startedchain";
const SERVICE: &str = "startedchainsvc";
const FAMILY: &str = "startedchain";
const CONTAINER: &str = "app";

/// The network the tasks are placed in.
const VPC_CIDR: &str = "10.70.0.0/16";
const SUBNET_CIDRS: [(&str, &str); 2] = [("10.70.1.0/24", "a"), ("10.70.2.0/24", "b")];

/// The port the container serves on, which is the target group's port and the `containerPort`
/// the service binds.
const PORT: i64 = 80;

/// The marker the build bakes into the image, with the build's own id and the tag after it.
const TOKEN: &str = "STARTED-CHAIN";

/// `StatusType` of a build that has settled the way one whose commands succeeded does.
const SUCCEEDED: &str = "SUCCEEDED";

/// `TargetHealthStateEnum`'s verdict for a registration the load balancer sends requests to.
const HEALTHY: &str = "healthy";

/// `DeploymentRolloutState` of a rollout that reached its steady state.
const ROLLOUT_COMPLETED: &str = "COMPLETED";

/// How long one step of the chain is waited for before it is called stalled, and how long the
/// suite leaves before looking again.
///
/// Generous on purpose: every wait ends on the CONDITION, and the deadline is only here so a
/// step that never settles FAILS the test instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// The trust policies the chain's two roles carry, and the actions they allow.
const CODEBUILD_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
    "Principal":{"Service":"codebuild.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
const ECS_TASKS_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
    "Principal":{"Service":"ecs-tasks.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
const ROLE_ACTIONS: [&str; 12] = [
    "logs:CreateLogStream",
    "logs:PutLogEvents",
    "logs:CreateLogGroup",
    "ecr:GetAuthorizationToken",
    "ecr:InitiateLayerUpload",
    "ecr:UploadLayerPart",
    "ecr:CompleteLayerUpload",
    "ecr:PutImage",
    "ecr:BatchCheckLayerAvailability",
    "ecr:BatchGetImage",
    "ecr:GetDownloadUrlForLayer",
    "ecr:DescribeImages",
];

/// The buildspec the chain's build runs: the commands AWS documents for pushing an image to
/// Amazon ECR, with the document the image is to serve written by the build itself.
const BUILDSPEC: &str = r#"version: 0.2
phases:
  pre_build:
    commands:
      - echo Logging in to Amazon ECR...
      - aws ecr get-login-password --region $AWS_DEFAULT_REGION | docker login --username AWS --password-stdin $REGISTRY
  build:
    commands:
      - printf 'FROM public.ecr.aws/nginx/nginx:1.27-alpine\nRUN echo "%s" > /usr/share/nginx/html/index.html\n' "$TOKEN $CODEBUILD_BUILD_ID $IMAGE_TAG" > Dockerfile
      - docker build -t "$REPO_URI:$IMAGE_TAG" .
  post_build:
    commands:
      - echo Pushing the Docker image...
      - docker push "$REPO_URI:$IMAGE_TAG"
"#;

/// One JSON RPC call that must answer 200.
fn rpc(emulator: &Started, case: &str, signing_name: &str, target: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(signing_name, target, JSON_1_1, body);
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {target}, got {status} with {parsed}; the log:\n{}",
        emulator.log()
    );
    parsed
}

fn ecs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "ecs",
        &format!("{ECS_TARGET_PREFIX}.{operation}"),
        body,
    )
}

fn ecr(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "ecr",
        &format!("{ECR_TARGET_PREFIX}.{operation}"),
        body,
    )
}

fn codebuild(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "codebuild",
        &format!("{CODEBUILD_TARGET_PREFIX}.{operation}"),
        body,
    )
}

/// One form-wire call that must answer 200, answered with its XML body.
fn form(
    emulator: &Started,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = emulator.form_call(signing_name, version, action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {signing_name} {action}, got {status} with {body}; the \
         log:\n{}",
        emulator.log()
    );
    body
}

fn ec2(emulator: &Started, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    form(emulator, case, "ec2", EC2_API_VERSION, action, params)
}

fn elbv2(emulator: &Started, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    form(
        emulator,
        case,
        "elasticloadbalancing",
        ELBV2_API_VERSION,
        action,
        params,
    )
}

/// Create the role `name`, trusted by `trust`, whose one inline policy allows the chain's
/// actions, and answer its ARN.
fn role(emulator: &Started, case: &str, name: &str, trust: &str) -> String {
    let created = form(
        emulator,
        case,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
    );
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": ROLE_ACTIONS, "Resource": "*"}],
    })
    .to_string();
    form(
        emulator,
        case,
        "iam",
        IAM_API_VERSION,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "chain-permissions"),
            ("PolicyDocument", &document),
        ],
    );
    element(&created, "Arn")
}

/// The network the service's tasks are placed in: a VPC whose MAIN route table carries the
/// route to its internet gateway, two subnets implicitly associated with that table, and the
/// security groups the load balancer and the tasks are placed in.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    load_balancer_group: String,
    task_group: String,
}

fn seed_network(emulator: &Started, case: &str) -> Network {
    let vpc = element(&ec2(emulator, case, "CreateVpc", &[("CidrBlock", VPC_CIDR)]), "vpcId");
    let gateway = element(
        &ec2(emulator, case, "CreateInternetGateway", &[]),
        "internetGatewayId",
    );
    ec2(
        emulator,
        case,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
    );
    // The route to the internet gateway goes on the table the VPC came with — "your VPC
    // automatically comes with a main route table" — which every subnet of it that has no
    // association of its own uses.
    let tables = ec2(
        emulator,
        case,
        "DescribeRouteTables",
        &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &vpc)],
    );
    let main = items_of(&tables)
        .into_iter()
        .find_map(|item| elements(item, "routeTableId").into_iter().next())
        .unwrap_or_else(|| panic!("case {case:?}: the VPC came with a main route table: {tables}"));
    ec2(
        emulator,
        case,
        "CreateRoute",
        &[
            ("RouteTableId", &main),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway),
        ],
    );
    let mut subnets = Vec::new();
    for (cidr, zone) in SUBNET_CIDRS {
        let zone = format!("{REGION}{zone}");
        subnets.push(element(
            &ec2(
                emulator,
                case,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", &zone),
                ],
            ),
            "subnetId",
        ));
    }
    let group = |name: &str, description: &str| {
        let created = ec2(
            emulator,
            case,
            "CreateSecurityGroup",
            &[
                ("GroupName", name),
                ("GroupDescription", description),
                ("VpcId", &vpc),
            ],
        );
        element(&created, "groupId")
    };
    let load_balancer_group = group("startedchain-lb", "the group of the load balancer");
    let task_group = group("startedchain-task", "the group the tasks are placed in");
    ec2(
        emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &task_group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", &PORT.to_string()),
            ("IpPermissions.1.ToPort", &PORT.to_string()),
            ("IpPermissions.1.Groups.1.GroupId", &load_balancer_group),
        ],
    );
    ec2(
        emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &load_balancer_group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", &PORT.to_string()),
            ("IpPermissions.1.ToPort", &PORT.to_string()),
            ("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
        ],
    );
    Network {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    }
}

/// Start one build of the chain for `tag`, wait it out, and answer its id with the digest the
/// registry resolved for the tag it pushed.
fn built_image(
    emulator: &Started,
    case: &str,
    repository_uri: &str,
    registry: &str,
    tag: &str,
) -> (String, String) {
    let started = codebuild(
        emulator,
        case,
        "StartBuild",
        &json!({
            "projectName": PROJECT,
            "environmentVariablesOverride": [
                { "name": "REGISTRY", "value": registry, "type": "PLAINTEXT" },
                { "name": "REPO_URI", "value": repository_uri, "type": "PLAINTEXT" },
                { "name": "IMAGE_TAG", "value": tag, "type": "PLAINTEXT" },
                { "name": "TOKEN", "value": TOKEN, "type": "PLAINTEXT" },
            ],
        }),
    );
    let build_id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start reports a build id: {started}"))
        .to_string();
    let deadline = Instant::now() + DEADLINE;
    let build = loop {
        let read = codebuild(emulator, case, "BatchGetBuilds", &json!({"ids": [build_id]}));
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            break build;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the build {build_id} to leave IN_PROGRESS for a terminal \
             buildStatus, it last reported {build}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    assert_eq!(
        build["buildStatus"].as_str(),
        Some(SUCCEEDED),
        "case {case:?}: every command of this build is one the build environment performs, so the \
         build succeeds; it reported {build}"
    );
    let described = ecr(
        emulator,
        case,
        "DescribeImages",
        &json!({
            "repositoryName": REPOSITORY,
            "imageIds": [{ "imageTag": tag }],
        }),
    );
    let detail = described["imageDetails"][0].clone();
    let digest = detail["imageDigest"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the registry resolves the pushed tag {tag:?}: {described}")
        })
        .to_string();
    assert!(
        digest.starts_with("sha256:")
            && digest.len() == "sha256:".len() + 64
            && digest
                .trim_start_matches("sha256:")
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit()),
        "case {case:?}: expected a sha256 manifest digest for {tag:?}, got {digest:?}"
    );
    assert!(
        detail["imageSizeInBytes"].as_i64().unwrap_or_default() > 0,
        "case {case:?}: expected the size of the content the registry holds for {tag:?}: {detail}"
    );
    (build_id, digest)
}

/// Register one `awsvpc`, Fargate-compatible revision pinned to `image`, which overrides
/// neither the entry point nor the command, and answer its ARN.
fn pinned_revision(emulator: &Started, case: &str, image: &str, execution_role: &str) -> String {
    let registered = ecs(
        emulator,
        case,
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": image,
                "essential": true,
                "portMappings": [{ "containerPort": PORT, "protocol": "tcp" }],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": TASK_LOG_GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": "ecs",
                    },
                },
            }],
        }),
    );
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the registration answers an ARN: {registered}"))
        .to_string()
}

/// The `(address, state)` of every registration of `group`, as `DescribeTargetHealth` reports
/// them.
fn health(emulator: &Started, case: &str, group: &str) -> Vec<(String, String)> {
    let reported = elbv2(
        emulator,
        case,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
    );
    crate::query_wire::members_of(&reported)
        .into_iter()
        .filter_map(|description| {
            let address = opt_element(description, "Id")?;
            let state = opt_element(target_health_of(description), "State")?;
            Some((address, state))
        })
        .collect()
}

/// The private address of every RUNNING task of the service, which is what Amazon ECS registers
/// for an `awsvpc` task.
fn running_task_addresses(emulator: &Started, case: &str) -> Vec<String> {
    let listed = ecs(
        emulator,
        case,
        "ListTasks",
        &json!({ "cluster": CLUSTER, "serviceName": SERVICE, "desiredStatus": "RUNNING" }),
    );
    let arns: Vec<Value> = listed["taskArns"].as_array().cloned().unwrap_or_default();
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ecs(
        emulator,
        case,
        "DescribeTasks",
        &json!({ "cluster": CLUSTER, "tasks": arns }),
    );
    described["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|task| task["lastStatus"].as_str() == Some("RUNNING"))
        .filter_map(|task| {
            task["attachments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|attachment| attachment["details"].as_array())
                .flatten()
                .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
                .and_then(|detail| detail["value"].as_str())
                .map(str::to_string)
        })
        .collect()
}

/// Look again at the address the load balancer published until it answers `document`, over
/// plain HTTP the way a client that was handed that address fetches it.
fn served_document(emulator: &Started, case: &str, dns_name: &str, document: &str) {
    let deadline = Instant::now() + DEADLINE;
    let mut last;
    loop {
        let answered = emulator
            .client()
            .get(format!("http://{dns_name}/"))
            .send();
        match answered {
            Ok(response) => {
                let status = response.status().as_u16();
                let body = response.text().unwrap_or_default();
                if status == 200 && body.trim() == document {
                    return;
                }
                last = format!("{status} with {body:?}");
            }
            Err(error) => last = format!("no answer: {error}"),
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the published address {dns_name} to answer 200 with \
             {document:?}, it last answered {last}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

// ---------------------------------------------------------------------------
// RULE: every step of the container CI/CD chain reaches an observable result on the emulator a
// client starts, and the address the load balancer published answers the bytes of the newest
// build that was rolled out.
// ---------------------------------------------------------------------------

#[test]
fn the_container_cicd_chain_settles_and_serves_its_newest_build_on_a_started_emulator() {
    let emulator = Started::start();
    let case = "the chain on a started emulator";

    // The registry the build pushes to, and the address this emulator published for it.
    let created = ecr(
        &emulator,
        case,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    );
    let repository_uri = created["repository"]["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a repositoryUri: {created}"))
        .to_string();
    let registry = repository_uri
        .split('/')
        .next()
        .unwrap_or(&repository_uri)
        .to_string();

    let build_role = role(&emulator, case, "startedchain-build", CODEBUILD_TRUST);
    let execution_role = role(&emulator, case, "startedchain-task", ECS_TASKS_TRUST);
    rpc(
        &emulator,
        case,
        "logs",
        &format!("{LOGS_TARGET_PREFIX}.CreateLogGroup"),
        &json!({ "logGroupName": BUILD_LOG_GROUP }),
    );
    rpc(
        &emulator,
        case,
        "logs",
        &format!("{LOGS_TARGET_PREFIX}.CreateLogGroup"),
        &json!({ "logGroupName": TASK_LOG_GROUP }),
    );
    codebuild(
        &emulator,
        case,
        "CreateProject",
        &json!({
            "name": PROJECT,
            "serviceRole": build_role,
            "source": { "type": "NO_SOURCE", "buildspec": BUILDSPEC },
            "artifacts": { "type": "NO_ARTIFACTS" },
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/amazonlinux2-x86_64-standard:5.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "privilegedMode": true,
            },
            "logsConfig": { "cloudWatchLogs": {
                "status": "ENABLED",
                "groupName": BUILD_LOG_GROUP,
            }},
        }),
    );

    // The first build, and the image the registry holds for it.
    let (build_id, digest) = built_image(&emulator, case, &repository_uri, &registry, "v1");

    // The network, the front door and the service the chain ends in.
    let network = seed_network(&emulator, case);
    let group = element(
        &elbv2(
            &emulator,
            case,
            "CreateTargetGroup",
            &[
                ("Name", "startedchain"),
                ("Protocol", "HTTP"),
                ("Port", &PORT.to_string()),
                ("TargetType", "ip"),
                ("VpcId", &network.vpc),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", "/"),
                // The schedule AWS documents as a target group's own defaults, written out the
                // way a client that wants to see them written does: "the default is 30 seconds"
                // (`HealthCheckIntervalSeconds`), five consecutive successes for `healthy`
                // (`HealthyThresholdCount`) and two failures for `unhealthy`
                // (`UnhealthyThresholdCount`).
                ("HealthCheckIntervalSeconds", "30"),
                ("HealthyThresholdCount", "5"),
                ("UnhealthyThresholdCount", "2"),
            ],
        ),
        "TargetGroupArn",
    );
    let balanced = elbv2(
        &emulator,
        case,
        "CreateLoadBalancer",
        &[
            ("Name", "startedchain-lb"),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", &network.subnets[0]),
            ("Subnets.member.2", &network.subnets[1]),
            ("SecurityGroups.member.1", &network.load_balancer_group),
        ],
    );
    let load_balancer = element(&balanced, "LoadBalancerArn");
    let dns_name = element(&balanced, "DNSName");
    elbv2(
        &emulator,
        case,
        "CreateListener",
        &[
            ("LoadBalancerArn", &load_balancer),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &group),
        ],
    );
    ecs(&emulator, case, "CreateCluster", &json!({ "clusterName": CLUSTER }));
    let revision = pinned_revision(
        &emulator,
        case,
        &format!("{repository_uri}@{digest}"),
        &execution_role,
    );
    ecs(
        &emulator,
        case,
        "CreateService",
        &json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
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
    );

    // One RUNNING task, at an address inside the VPC it was placed in.
    let deadline = Instant::now() + DEADLINE;
    let address = loop {
        let addresses = running_task_addresses(&emulator, case);
        if let [address] = &addresses[..] {
            break address.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to run the one task it wants, it last held \
             {addresses:?}; the service reports {}; the log:\n{}",
            ecs(
                &emulator,
                case,
                "DescribeServices",
                &json!({ "cluster": CLUSTER, "services": [SERVICE] })
            ),
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    let prefix = VPC_CIDR.split_once('.').map(|(first, _)| first).unwrap_or("10");
    assert!(
        address.starts_with(&format!("{prefix}.")),
        "case {case:?}: expected the task's address inside {VPC_CIDR}, got {address:?}"
    );

    // That address, reported healthy by the group the service registered it in.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = health(&emulator, case, &group);
        if reported
            .iter()
            .filter(|(_, state)| state == HEALTHY)
            .count()
            == 1
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected one healthy registration of {address}, the group last \
             reported {reported:?}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }

    // What the client is served at the address the load balancer published: the bytes this
    // build baked into the image.
    served_document(
        &emulator,
        case,
        &dns_name,
        &format!("{TOKEN} {build_id} v1"),
    );

    // And a LATER build, rolled out by its own digest: the rollout settles and the client is
    // served the newer bytes.
    let (next_build_id, next_digest) =
        built_image(&emulator, case, &repository_uri, &registry, "v2");
    assert_ne!(
        next_digest, digest,
        "case {case:?}: a build of different content composes a different manifest"
    );
    let next_revision = pinned_revision(
        &emulator,
        case,
        &format!("{repository_uri}@{next_digest}"),
        &execution_role,
    );
    ecs(
        &emulator,
        case,
        "UpdateService",
        &json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": next_revision,
        }),
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ecs(
            &emulator,
            case,
            "DescribeServices",
            &json!({ "cluster": CLUSTER, "services": [SERVICE] }),
        );
        let service = read["services"][0].clone();
        let primary = service["deployments"][0].clone();
        let settled = primary["taskDefinition"].as_str() == Some(next_revision.as_str())
            && primary["rolloutState"].as_str() == Some(ROLLOUT_COMPLETED)
            && service["runningCount"].as_i64() == service["desiredCount"].as_i64();
        if settled {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the rollout of {next_revision} to settle on \
             {ROLLOUT_COMPLETED} with the tasks it wants running, the service last reported \
             {service}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
    served_document(
        &emulator,
        case,
        &dns_name,
        &format!("{TOKEN} {next_build_id} v2"),
    );
    let reported = health(&emulator, case, &group);
    assert_eq!(
        reported
            .iter()
            .filter(|(_, state)| state == HEALTHY)
            .count(),
        1,
        "case {case:?}: expected the group to hold one healthy registration after the rollout, it \
         reported {reported:?}"
    );
}
