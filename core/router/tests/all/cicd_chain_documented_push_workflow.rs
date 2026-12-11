// SPDX-License-Identifier: CC0-1.0

//! The container CI/CD chain driven by the commands AWS DOCUMENTS for pushing an image to
//! Amazon ECR, in the forms a client really writes them in.
//!
//! RULE under test: **a build whose commands build and push a container image leaves that
//! image in the registry — the tag resolves to a `sha256:` manifest digest whose
//! `imageSizeInBytes` is the content the registry holds — and a container of it serves the
//! bytes the build baked in, whichever documented FORM the buildspec writes those commands
//! in.**
//!
//! The rows differ along what the rule generalises over: which address the push ADDRESSES
//! (the registry host AWS publishes for an account and Region, and the authority a published
//! `Repository$repositoryUri` carries), how the Dockerfile REACHES the working tree (a
//! `printf` of the document, a here-document, a decoded variable), whether the push goes to
//! the reference `docker build` tagged or to one `docker tag` added afterwards, and which
//! base image provides the server that serves the result.
//!
//! Seven crates have to agree for that to hold, which is why this suite lives here: IAM holds
//! the role the build runs as and the one the task pulls as, CodeBuild runs the build,
//! Amazon ECR holds the image the push uploads, CloudWatch Logs holds the build's own account
//! of itself, Amazon EC2 owns the network the task is placed in, Amazon ECS places the task,
//! and Elastic Load Balancing v2 answers the client. Everything is driven through the real
//! operations over ONE shared engine, through the fixtures the suites that own the chain
//! ([`crate::cicd_chain_rollout_settles_on_its_built_image`]) and the load-balanced `awsvpc`
//! topology ([`crate::ecs_alb_serves_its_awsvpc_tasks_container`]) already keep, so this suite
//! holds no second copy of the network or the front door.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cicd_chain_rollout_settles_on_its_built_image as chain;
use crate::ecs_alb_serves_its_awsvpc_tasks_container as topology;

/// The repository every build of this suite pushes to.
const REPOSITORY: &str = "chain-documented-push";

/// The project every build of this suite runs under, and the group its logs go to.
const PROJECT: &str = "chain-documented-push";
const BUILD_LOG_GROUP: &str = "chain-documented-push-logs";

/// The marker every row bakes into its image, with the build's own id and the tag after it —
/// the shape a client's own document carries so the bytes name the build that produced them.
const TOKEN: &str = "CHAIN-DOCUMENTED-PUSH";

/// The port every row's container serves on, which is the target group's port and the
/// `containerPort` the service binds.
const PORT: i64 = 80;

/// One row: the buildspec form, and the base image whose server serves the result.
struct Row {
    case: &'static str,
    /// The row's own name: its tag, family, service, target group and load balancer.
    name: &'static str,
    /// The buildspec the project is run with for this row.
    buildspec: &'static str,
    /// Whether the build addresses the registry by the host AWS publishes for the account and
    /// Region (`<account>.dkr.ecr.<region>.amazonaws.com`) rather than by the authority the
    /// published `Repository$repositoryUri` carries.
    aws_published_host: bool,
    /// Whether this row goes on to ROLL FORWARD: a second build of its own, deployed by its
    /// own digest, which is what says the client is served the newest build rather than
    /// whichever one happened to be deployed first. One row carries it, because what decides a
    /// rollout is the same for every form the build was written in.
    rolls_forward: bool,
}

/// The buildspec of the container build AWS's own CodeBuild sample writes: the login takes the
/// password Amazon ECR issues, the image is built under a bare repository name and then given
/// the registry-qualified reference by `docker tag`, and the push addresses that reference.
const SAMPLE_BUILDSPEC: &str = r#"version: 0.2
phases:
  pre_build:
    commands:
      - echo Logging in to Amazon ECR...
      - aws ecr get-login-password --region $AWS_DEFAULT_REGION | docker login --username AWS --password-stdin $REGISTRY
  build:
    commands:
      - echo Build started on `date`
      - printf 'FROM public.ecr.aws/nginx/nginx:1.27-alpine\nRUN echo "%s" > /usr/share/nginx/html/index.html\n' "$TOKEN $CODEBUILD_BUILD_ID $IMAGE_TAG" > Dockerfile
      - docker build -t $IMAGE_REPO_NAME:$IMAGE_TAG .
      - docker tag $IMAGE_REPO_NAME:$IMAGE_TAG $REGISTRY/$IMAGE_REPO_NAME:$IMAGE_TAG
  post_build:
    commands:
      - echo Pushing the Docker image...
      - docker push $REGISTRY/$IMAGE_REPO_NAME:$IMAGE_TAG
"#;

/// The same workflow with the Dockerfile written by a HERE-DOCUMENT and the push addressing
/// the authority the published `Repository$repositoryUri` carries.
const HEREDOC_BUILDSPEC: &str = r#"version: 0.2
phases:
  pre_build:
    commands:
      - aws ecr get-login-password --region $AWS_REGION | docker login --username AWS --password-stdin $REGISTRY
  build:
    commands:
      - |
        cat > Dockerfile <<EOF
        FROM public.ecr.aws/docker/library/nginx:alpine
        RUN echo "$TOKEN $CODEBUILD_BUILD_ID $IMAGE_TAG" > /usr/share/nginx/html/index.html
        EOF
      - docker build -t "$REPO_URI:$IMAGE_TAG" .
  post_build:
    commands:
      - docker push "$REPO_URI:$IMAGE_TAG"
"#;

/// The same workflow over a base whose server reads another document root, with the document
/// written into the build's context and `COPY`ed into the image.
const CONTEXT_BUILDSPEC: &str = r#"version: 0.2
phases:
  pre_build:
    commands:
      - aws ecr get-login-password --region $AWS_REGION | docker login --username AWS --password-stdin $REGISTRY
  build:
    commands:
      - echo "$TOKEN $CODEBUILD_BUILD_ID $IMAGE_TAG" > index.html
      - printf 'FROM public.ecr.aws/docker/library/busybox:1.36\nRUN mkdir -p /www\nCOPY index.html /www/index.html\nEXPOSE 80\nCMD ["httpd","-f","-p","80","-h","/www"]\n' > Dockerfile
      - docker build -t "$REPO_URI:$IMAGE_TAG" .
  post_build:
    commands:
      - docker push "$REPO_URI:$IMAGE_TAG"
"#;

const ROWS: [Row; 3] = [
    Row {
        case: "the documented sample's commands, addressing the registry host AWS publishes",
        name: "sample",
        buildspec: SAMPLE_BUILDSPEC,
        aws_published_host: true,
        rolls_forward: true,
    },
    Row {
        case: "a here-document Dockerfile, pushed to the published repository URI",
        name: "heredoc",
        buildspec: HEREDOC_BUILDSPEC,
        aws_published_host: false,
        rolls_forward: false,
    },
    Row {
        case: "a document written into the build's context and copied into the image",
        name: "context",
        buildspec: CONTEXT_BUILDSPEC,
        aws_published_host: false,
        rolls_forward: false,
    },
];

/// The account and the Region the registry holding a repository belongs to, read off the
/// MEMBERS modelled for that identity rather than off the published address: `Repository`
/// carries `registryId` ("The Amazon Web Services account ID associated with the registry")
/// and `repositoryArn`, whose Region is the registry's own.
fn registry_identity(repository: &Value) -> (String, String) {
    let account = repository["registryId"]
        .as_str()
        .unwrap_or_else(|| panic!("the repository reports a registryId: {repository}"))
        .to_string();
    let arn = repository["repositoryArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the repository reports a repositoryArn: {repository}"));
    let region = arn
        .split(':')
        .nth(3)
        .unwrap_or_else(|| panic!("the repository ARN names a Region: {arn}"))
        .to_string();
    (account, region)
}

/// One build of `row`, waited out, with the digest the registry resolved for the tag it pushed.
async fn built_image(
    router: &MultiServiceRouter,
    row: &Row,
    repository_uri: &str,
    registry: &str,
    tag: &str,
) -> (String, String) {
    let case = row.case;
    let started = chain::codebuild_ok(
        router,
        case,
        "StartBuild",
        &json!({
            "projectName": PROJECT,
            "buildspecOverride": row.buildspec,
            "environmentVariablesOverride": [
                { "name": "REGISTRY", "value": registry, "type": "PLAINTEXT" },
                { "name": "REPO_URI", "value": repository_uri, "type": "PLAINTEXT" },
                { "name": "IMAGE_REPO_NAME", "value": REPOSITORY, "type": "PLAINTEXT" },
                { "name": "IMAGE_TAG", "value": tag, "type": "PLAINTEXT" },
                { "name": "TOKEN", "value": TOKEN, "type": "PLAINTEXT" },
            ],
        }),
    )
    .await;
    let build_id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start reports a build id, got {started}"))
        .to_string();
    let build = chain::settled_build(router, case, &build_id).await;
    assert_eq!(
        build["buildStatus"].as_str(),
        Some(chain::SUCCEEDED),
        "case {case:?}: every command of this build is one the build environment performs, so \
         the build succeeds; it reported {build}"
    );
    let described = chain::ecr_ok(
        router,
        case,
        "DescribeImages",
        &json!({
            "repositoryName": REPOSITORY,
            "imageIds": [{ "imageTag": tag }],
        }),
    )
    .await;
    let detail = described["imageDetails"][0].clone();
    let digest = detail["imageDigest"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the registry resolves the tag {tag:?} the push uploaded, got \
                 {described}"
            )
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
        "case {case:?}: expected the size of the content the registry holds for {tag:?}, got \
         {detail}"
    );
    (build_id, digest)
}

/// Register one `awsvpc`, Fargate-compatible revision of `family` pinned to `image`, which
/// overrides neither the entry point nor the command: what the container runs is the image's
/// own program.
async fn pinned_revision(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
    image: &str,
    execution_role: &str,
) -> String {
    let registered = topology::ecs_ok(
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
                "name": topology::CONTAINER,
                "image": image,
                "essential": true,
                "portMappings": [{ "containerPort": PORT, "protocol": "tcp" }],
            }],
        }),
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the registration answers an ARN, got {registered}"))
        .to_string()
}

/// Look again at `group` until exactly ONE of its registrations is reported healthy and none of
/// them is still waiting for a verdict, and answer the address that one registration holds.
///
/// A registration being taken out of service is reported `draining` — "the load balancer is
/// draining connections to the target" — for the whole deregistration delay, so a rollout that
/// replaced one task with another leaves such an entry listed beside the one serving: what the
/// rule is about is that exactly one registration is HEALTHY, which is the one the load
/// balancer sends the client's request to.
async fn one_healthy_target(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let deadline = Instant::now() + chain::DEADLINE;
    loop {
        let reported = topology::health(router, group).await;
        let healthy: Vec<&(String, String)> = reported
            .iter()
            .filter(|(_, state)| state == topology::HEALTHY)
            .collect();
        if healthy.len() == 1 && reported.iter().all(|(_, state)| state != INITIAL) {
            return healthy[0].0.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the group to hold exactly one healthy registration and none \
             without a verdict, it last reported {reported:?}"
        );
        tokio::time::sleep(chain::POLL).await;
    }
}

/// `TargetHealthStateEnum`'s state of a registration the load balancer has not decided on yet —
/// "the load balancer is still sending the target the minimum number of health checks required
/// to determine its health status".
const INITIAL: &str = "initial";

// ---------------------------------------------------------------------------
// RULE: the documented push workflow leaves the image in the registry, and the deployed
// container serves the bytes the build baked into it — in every form the workflow is written.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_documented_form_of_the_push_workflow_lands_the_image_the_client_is_served() {
    let router = chain::emulator();
    let setup = "the chain's own resources";
    let network = topology::seed_network(&router).await;
    topology::ecs_ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": topology::CLUSTER }),
    )
    .await;
    let created = chain::ecr_ok(
        &router,
        setup,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    let repository_uri = created["repository"]["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: the create reports a repositoryUri: {created}"))
        .to_string();
    let published_registry = repository_uri
        .split('/')
        .next()
        .unwrap_or(&repository_uri)
        .to_string();
    let (account, region) = registry_identity(&created["repository"]);
    let aws_registry = format!("{account}.dkr.ecr.{region}.amazonaws.com");

    let mut actions: Vec<&str> = chain::BUILD_ACTIONS.to_vec();
    actions.extend(chain::PULL_ACTIONS);
    let build_role = chain::role_allowing(
        &router,
        "chain-documented-build",
        chain::CODEBUILD_TRUST,
        &actions,
    )
    .await;
    let execution_role = chain::role_allowing(
        &router,
        "chain-documented-task",
        chain::ECS_TASKS_TRUST,
        &actions,
    )
    .await;
    chain::rpc_ok(
        &router,
        setup,
        "logs",
        "Logs_20140328",
        "CreateLogGroup",
        &json!({ "logGroupName": BUILD_LOG_GROUP }),
    )
    .await;
    chain::codebuild_ok(
        &router,
        setup,
        "CreateProject",
        &json!({
            "name": PROJECT,
            "serviceRole": build_role,
            "source": { "type": "NO_SOURCE", "buildspec": SAMPLE_BUILDSPEC },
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

    for row in &ROWS {
        let case = row.case;
        let registry = if row.aws_published_host {
            aws_registry.clone()
        } else {
            published_registry.clone()
        };
        let tag = format!("{}1", row.name);
        let (build_id, digest) =
            built_image(&router, row, &repository_uri, &registry, &tag).await;

        // The revision pinned to the digest the registry resolved, behind a front door of this
        // row's own.
        let revision = pinned_revision(
            &router,
            case,
            row.name,
            &format!("{repository_uri}@{digest}"),
            &execution_role,
        )
        .await;
        let (group, dns_name) = topology::front_door(
            &router,
            &network,
            case,
            row.name,
            &format!("{}-lb", row.name),
            PORT,
        )
        .await;
        chain::create_service(&router, &network, row.name, &revision, &group).await;

        // The one thing the chain is for: the client is served the bytes this build baked.
        let body = format!("{TOKEN} {build_id} {tag}");
        chain::served_document(&router, case, &dns_name, &body).await;
        let address = one_healthy_target(&router, case, &group).await;
        assert!(
            !address.is_empty(),
            "case {case:?}: the healthy registration holds the task's own address"
        );

        // And a LATER build of the same chain, rolled out by its own digest, is what the
        // client is served next: the rollout settles and the body tracks the newest image.
        if !row.rolls_forward {
            continue;
        }
        let next_tag = format!("{}2", row.name);
        let (next_build_id, next_digest) =
            built_image(&router, row, &repository_uri, &registry, &next_tag).await;
        assert_ne!(
            next_digest, digest,
            "case {case:?}: a build of different content composes a different manifest"
        );
        let next_revision = pinned_revision(
            &router,
            case,
            row.name,
            &format!("{repository_uri}@{next_digest}"),
            &execution_role,
        )
        .await;
        topology::ecs_ok(
            &router,
            "UpdateService",
            json!({
                "cluster": topology::CLUSTER,
                "service": row.name,
                "taskDefinition": next_revision,
            }),
        )
        .await;
        let (deployment, state) =
            chain::settled_rollout(&router, case, row.name, &next_revision).await;
        assert_eq!(
            state,
            chain::ROLLOUT_COMPLETED,
            "case {case:?}: a rollout whose task serves reaches a steady state, it reported \
             {deployment}"
        );
        let next_body = format!("{TOKEN} {next_build_id} {next_tag}");
        chain::served_document(&router, case, &dns_name, &next_body).await;
        chain::settled_on(&router, case, row.name, &next_revision).await;
        let replacement = one_healthy_target(&router, case, &group).await;
        assert!(
            !replacement.is_empty(),
            "case {case:?}: the group holds exactly one healthy registration after the rollout"
        );
    }
}
