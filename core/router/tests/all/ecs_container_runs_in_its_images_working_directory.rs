// SPDX-License-Identifier: CC0-1.0

//! The DIRECTORY a container's program runs in, and what follows from it: the relative paths it
//! reads and the directory a server it starts serves.
//!
//! RULE under test: **a container's program runs in the directory its definition names —
//! `ContainerDefinition$workingDirectory`, "the working directory to run commands inside the
//! container in" — and, where the definition names none, in the one its IMAGE declares: the
//! `config.WorkingDir` of the image's configuration, which is what a `WORKDIR` instruction of the
//! document the image was built from sets. So a RELATIVE path the program reads resolves against
//! that directory, and a static server the program starts with no directory of its own serves it
//! — the document the image holds there is what a client of that server is answered with. An
//! image declaring none leaves the root, and nothing is invented for it.**
//!
//! The grounds. `ContainerOverride$command` calls an image's own vector "the default command from
//! the Docker image", so an image states how its container is to be run; the image-configuration
//! specifications put `WorkingDir` ("the current working directory of the entrypoint process in
//! the container") in the same `config` object as that vector, and the Dockerfile reference makes
//! `WORKDIR` "the working directory for any `RUN`, `CMD`, `ENTRYPOINT`, `COPY` and `ADD`
//! instructions that follow it". A container of such an image therefore runs where the image was
//! built to run, and the interpreter's own HTTP server module — which "serves the current
//! directory" when its invocation names no other — serves exactly that directory.
//!
//! Four crates have to agree for that to hold, which is why this suite lives here: CodeBuild
//! BUILDS the image (its `WORKDIR` is the document's), Amazon ECR holds the configuration that
//! declares the directory, Amazon ECS runs the container in it, and Elastic Load Balancing v2
//! carries the request that reads what the container's server then answers. Everything is driven
//! through the real operations over ONE shared engine, through the fixtures the suites that own
//! this chain and this topology already keep, so nothing here is a second copy of the network, the
//! registry or the build.
//!
//! The rows differ along what the rule generalises over: whether the image declares a directory at
//! all, how deep the one it declares is, and whether the container's own definition overrides it.
//!
//! Every clock-owed move — the build's settlement, the task's start, the delivery of what its
//! program wrote — is POLLED for until it holds, never slept for, and each deadline is generous: a
//! row asserts that the move HAPPENS, not how fast this host runs.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The chain's own fixtures: the emulator carrying these services over one engine, the senders,
// the roles a build and a pull are made as, and the buildspec that builds and pushes an image
// ([`crate::cicd_chain_rollout_settles_on_its_built_image`], which owns them).
use crate::cicd_chain_rollout_settles_on_its_built_image::{
    codebuild_ok, ecr_ok, emulator, role_allowing, rpc_ok, settled_build, BUILDSPEC,
    BUILD_ACTIONS, BUILD_LOG_GROUP, CODEBUILD_TRUST, DEADLINE, ECS_TASKS_TRUST, OK, POLL,
    PROJECT, PULL_ACTIONS, REPOSITORY, SUCCEEDED,
};
// And the topology's: the network a task is placed in, the cluster it runs in, the front door a
// client reads through and the registration it waits on
// ([`crate::ecs_alb_serves_its_awsvpc_tasks_container`], which owns those).
use crate::ecs_alb_serves_its_awsvpc_tasks_container::{
    ecs_ok, front_door, get, healthy_target, seed_network, CLUSTER, CONTAINER,
};

/// The group the containers below deliver their output to, created through CloudWatch Logs'
/// own API before any of them runs.
const TASK_LOG_GROUP: &str = "working-directory-task-logs";

/// The port every container below serves on, which is its binding's `containerPort`.
const PORT: i64 = 80;

/// The directory the override row points its container at, which every image below holds a
/// document of its own in — so a row that ran in it is told apart from one that ran in the
/// image's own directory by what the relative read found.
const ANOTHER_DIRECTORY: &str = "/opt/other";

/// The marker every document below opens with, so a body nothing of these images wrote fails
/// the row.
const MARKER: &str = "IMAGE-WORKDIR";

/// The `Task$healthStatus` and `lastStatus` a row waits for.
const RUNNING: &str = "RUNNING";

/// One row: the `WORKDIR` the image declares, the directory the container's definition names,
/// and what the program therefore reports and reads.
struct Row {
    case: &'static str,
    tag: &'static str,
    /// The `WORKDIR` instruction the image's document carries, and `None` for an image whose
    /// document carries none.
    workdir: Option<&'static str>,
    /// `ContainerDefinition$workingDirectory`, for the row whose definition overrides the
    /// image's own.
    names: Option<&'static str>,
    /// The directory the program must report it ran in.
    runs_in: &'static str,
    /// The document a RELATIVE read of `index.html` must find there.
    reads: &'static str,
}

/// The rows, in the order they are driven. Each pushes an image of its own, so each tag names a
/// different image of the same repository.
const ROWS: [Row; 4] = [
    Row {
        case: "an image declaring a directory, whose container's definition names none",
        tag: "workdir-own",
        workdir: Some("/srv/app"),
        names: None,
        runs_in: "/srv/app",
        reads: "IMAGE-WORKDIR workdir-own",
    },
    Row {
        case: "the same image, whose container's definition names a directory of its own",
        tag: "workdir-overridden",
        workdir: Some("/srv/app"),
        names: Some(ANOTHER_DIRECTORY),
        runs_in: ANOTHER_DIRECTORY,
        reads: "IMAGE-WORKDIR elsewhere",
    },
    Row {
        case: "an image declaring no directory at all, which leaves the root",
        tag: "workdir-none",
        workdir: None,
        names: None,
        runs_in: "/",
        reads: "IMAGE-WORKDIR workdir-none",
    },
    Row {
        case: "an image whose declared directory is several segments deep",
        tag: "workdir-deep",
        workdir: Some("/opt/site/deep"),
        names: None,
        runs_in: "/opt/site/deep",
        reads: "IMAGE-WORKDIR workdir-deep",
    },
];

/// The document the image of `row` holds at the directory it declares — the one a relative read
/// of `index.html` finds when the program runs there.
fn document(row: &Row) -> String {
    format!("{MARKER} {}", row.tag)
}

/// The Dockerfile of one row: the build argument is written into the directory the document
/// declares (RELATIVE, so the instruction's own resolution is what places it), and a second
/// document is placed at [`ANOTHER_DIRECTORY`] so a container told to run there reads something
/// else.
///
/// The image also declares the server its own command starts with no directory of its own, which
/// is the half the second test below reads.
fn dockerfile(row: &Row) -> String {
    let workdir = match row.workdir {
        Some(directory) => format!("WORKDIR {directory}\n"),
        None => String::new(),
    };
    format!(
        "FROM public.ecr.aws/docker/library/python:3.12-alpine\nARG BODY\n{workdir}RUN echo \
         \"$BODY\" > index.html\nRUN mkdir -p {ANOTHER_DIRECTORY} && echo \"{MARKER} elsewhere\" \
         > {ANOTHER_DIRECTORY}/index.html\nEXPOSE {PORT}\nCMD [\"python3\", \"-m\", \
         \"http.server\", \"{PORT}\"]\n"
    )
}

/// Stand the chain up: the repository, the log groups, the roles and the project every build
/// below is started against. Answers `(the repository's URI, the registry's address, the
/// execution role)`.
async fn chain(router: &MultiServiceRouter) -> (String, String, String) {
    let created = ecr_ok(
        router,
        "setup",
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    let repository_uri = created["repository"]["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create reports a repositoryUri, got {created}"))
        .to_string();
    let registry = repository_uri
        .split('/')
        .next()
        .unwrap_or(&repository_uri)
        .to_string();
    let build_actions: Vec<&str> = BUILD_ACTIONS.to_vec();
    let build_role = role_allowing(router, "workdir-build", CODEBUILD_TRUST, &build_actions).await;
    // The role a TASK pulls as, which also initialises its container's log stream: the
    // `awslogs` driver creates the stream and delivers to it as this role, so the two log
    // actions AWS documents for that driver are on it beside the pull's own.
    let task_actions: Vec<&str> = PULL_ACTIONS
        .iter()
        .copied()
        .chain(["logs:CreateLogStream", "logs:PutLogEvents"])
        .collect();
    let execution_role = role_allowing(router, "workdir-task", ECS_TASKS_TRUST, &task_actions).await;
    for group in [BUILD_LOG_GROUP, TASK_LOG_GROUP] {
        rpc_ok(
            router,
            "setup",
            "logs",
            "Logs_20140328",
            "CreateLogGroup",
            &json!({ "logGroupName": group }),
        )
        .await;
    }
    codebuild_ok(
        router,
        "setup",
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
    )
    .await;
    ecs_ok(router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;
    (repository_uri, registry, execution_role)
}

/// Build and push the image of `row`, and answer the `<uri>@<digest>` reference a revision pins
/// it by — read back through Amazon ECR's own read of the tag the push addressed.
async fn built_image(
    router: &MultiServiceRouter,
    row: &Row,
    repository_uri: &str,
    registry: &str,
) -> String {
    let case = row.case;
    let started = codebuild_ok(
        router,
        case,
        "StartBuild",
        &json!({
            "projectName": PROJECT,
            "environmentVariablesOverride": [
                { "name": "REGISTRY", "value": registry, "type": "PLAINTEXT" },
                { "name": "REPO_URI", "value": repository_uri, "type": "PLAINTEXT" },
                { "name": "IMAGE_TAG", "value": row.tag, "type": "PLAINTEXT" },
                { "name": "BODY", "value": document(row), "type": "PLAINTEXT" },
                {
                    "name": "DOCKERFILE_B64",
                    "value": aws_smithy_types::base64::encode(dockerfile(row)),
                    "type": "PLAINTEXT",
                },
            ],
        }),
    )
    .await;
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start reports a build id, got {started}"))
        .to_string();
    let build = settled_build(router, case, &id).await;
    assert_eq!(
        build["buildStatus"].as_str(),
        Some(SUCCEEDED),
        "case {case:?}: every command of the build exited zero, so the build succeeded, got \
         {build}"
    );
    let described = ecr_ok(
        router,
        case,
        "DescribeImages",
        &json!({
            "repositoryName": REPOSITORY,
            "imageIds": [{ "imageTag": row.tag }],
        }),
    )
    .await;
    let digest = described["imageDetails"][0]["imageDigest"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the registry reports the pushed image's digest, got {described}")
        });
    format!("{repository_uri}@{digest}")
}

/// Register one `awsvpc`, Fargate-compatible revision pinned to `image` whose container
/// delivers its output to [`TASK_LOG_GROUP`] under the stream prefix `prefix`, running
/// `command` where the row names one and the IMAGE's own program where it does not, and answer
/// its ARN.
async fn revision_of(
    router: &MultiServiceRouter,
    row: &Row,
    image: &str,
    execution_role: &str,
    command: Option<Vec<&str>>,
) -> String {
    let mut container = json!({
        "name": CONTAINER,
        "image": image,
        "essential": true,
        "memory": 128,
        "portMappings": [{ "containerPort": PORT, "protocol": "tcp" }],
        "logConfiguration": { "logDriver": "awslogs", "options": {
            "awslogs-group": TASK_LOG_GROUP,
            "awslogs-stream-prefix": row.tag,
            "awslogs-region": "us-east-1",
        }},
    });
    if let Some(command) = command {
        container["command"] = json!(command);
    }
    if let Some(directory) = row.names {
        container["workingDirectory"] = json!(directory);
    }
    let registered = ecs_ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": format!("workdir{}", row.tag.replace('-', "")),
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [container],
        }),
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: the registration answers an ARN", row.case))
        .to_string()
}

/// Look again until the task `task_arn` is RUNNING, and answer what it reports.
async fn running_task(router: &MultiServiceRouter, case: &str, task_arn: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ecs_ok(
            router,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        )
        .await;
        let task = read["tasks"][0].clone();
        if task["lastStatus"] == json!(RUNNING) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to reach {RUNNING}, it last reported {task}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Look again until the log group holds the lines the container of `row` wrote, and answer them
/// — delivered through CloudWatch Logs' own reads, so what is asserted is what that service
/// persisted.
async fn delivered_lines(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let case = row.case;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let streams = rpc_ok(
            router,
            case,
            "logs",
            "Logs_20140328",
            "DescribeLogStreams",
            &json!({
                "logGroupName": TASK_LOG_GROUP,
                "logStreamNamePrefix": row.tag,
            }),
        )
        .await;
        let named = streams["logStreams"][0]["logStreamName"]
            .as_str()
            .map(str::to_string);
        if let Some(stream) = named {
            let read = rpc_ok(
                router,
                case,
                "logs",
                "Logs_20140328",
                "GetLogEvents",
                &json!({
                    "logGroupName": TASK_LOG_GROUP,
                    "logStreamName": stream,
                }),
            )
            .await;
            let lines: Vec<String> = read["events"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect();
            if lines.len() >= 2 {
                return lines;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the container's own output in {TASK_LOG_GROUP}, the group \
             last reported {streams}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

// ---------------------------------------------------------------------------
// RULE: a container's program runs in the directory its definition names, else the one its image
// declares — so the directory it reports and the relative path it reads are both that one.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_containers_program_runs_in_the_directory_its_image_declares() {
    let router = emulator();
    let network = seed_network(&router).await;
    let (repository_uri, registry, execution_role) = chain(&router).await;

    for row in &ROWS {
        let case = row.case;
        let image = built_image(&router, row, &repository_uri, &registry).await;
        // The program reports the directory it runs in and then READS a relative path, so the
        // row sees both halves of the rule: where the program is, and what a path resolved
        // against that directory finds.
        let revision = revision_of(
            &router,
            row,
            &image,
            &execution_role,
            Some(vec!["/bin/sh", "-c", "pwd; cat index.html; sleep infinity"]),
        )
        .await;
        let run = ecs_ok(
            &router,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": revision,
                "launchType": "FARGATE",
                "networkConfiguration": { "awsvpcConfiguration": {
                    "subnets": [network.subnets[0]],
                    "securityGroups": [network.task_group],
                    "assignPublicIp": "ENABLED",
                }},
            }),
        )
        .await;
        let task_arn = run["tasks"][0]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: RunTask places one task, got {run}"))
            .to_string();
        let task = running_task(&router, case, &task_arn).await;
        assert!(
            task["stoppedReason"].is_null(),
            "case {case:?}: the task runs the image the revision pinned, got {task}"
        );
        let lines = delivered_lines(&router, row).await;
        assert_eq!(
            lines.first().map(String::as_str),
            Some(row.runs_in),
            "case {case:?}: expected the program to run in {:?}, its own output reports \
             {lines:?}",
            row.runs_in
        );
        assert_eq!(
            lines.get(1).map(String::as_str),
            Some(row.reads),
            "case {case:?}: expected a relative read in {:?} to find {:?}, its own output \
             reports {lines:?}",
            row.runs_in,
            row.reads
        );
    }
}

// ---------------------------------------------------------------------------
// RULE, the half a client sees: a server the image's OWN command starts with no directory of its
// own serves the directory the image declares, so the published address answers the document the
// image holds there.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_server_an_images_command_starts_serves_the_directory_the_image_declares() {
    let router = emulator();
    let network = seed_network(&router).await;
    let (repository_uri, registry, execution_role) = chain(&router).await;

    // The first row's image: its document is at the directory it declares, and its own command
    // starts the module with no directory of its own.
    let row = &ROWS[0];
    let case = row.case;
    let image = built_image(&router, row, &repository_uri, &registry).await;
    let revision = revision_of(&router, row, &image, &execution_role, None).await;
    let (group, dns_name) = front_door(
        &router,
        &network,
        case,
        "workdir-served",
        "workdir-served-lb",
        PORT,
    )
    .await;
    ecs_ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": "workdirserved",
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": { "awsvpcConfiguration": {
                "subnets": [network.subnets[0]],
                "securityGroups": [network.task_group],
                "assignPublicIp": "ENABLED",
            }},
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": PORT,
            }],
        }),
    )
    .await;
    healthy_target(&router, case, &group, "workdirserved").await;
    let deadline = Instant::now() + DEADLINE;
    let expected = document(row);
    loop {
        let answered = get(&router, &dns_name, "/").await;
        if answered.status == OK && answered.body.trim() == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the published address to answer {OK} with {expected:?} — the \
             document the image holds in the directory it declares — it last answered {} with \
             {:?}",
            answered.status,
            answered.body
        );
        ::tokio::time::sleep(POLL).await;
    }
}
