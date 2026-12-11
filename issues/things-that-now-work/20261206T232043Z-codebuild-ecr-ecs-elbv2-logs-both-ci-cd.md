Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Commit: 218b7cc94d822c7e3dcca44975848e243a26449c

# codebuild__ecr__ecs__elbv2__logs: both CI/CD-chain checks reach no verdict — the CodeBuild→ECR→ECS→ALB chain produces no observable step within the 60 s check budget

> _Note: this issue was identified against the code base at commit `218b7cc94d822c7e3dcca44975848e243a26449c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
One net-new root cause, grounded in both failing behavioral checks of the `codebuild__ecr__ecs__elbv2__logs` suite. NOTE: open issues 20261206T172155Z-codebuild-ecr-ecs-elbv2-logs-the-ci-cd.md (unserved `.elb.localhost` DNSName), 20261206T014832Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri-on-an-unserved-registryid-dkr.md (unserved repositoryUri) and 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md (circuit-breaker rollback) describe neighbouring symptoms of the same chain, but none carries the replay key these two checks fail with today: both are now killed at the per-check budget before any step of the chain is observable, rather than refused on a published address.

Cause 1 of 1: the CodeBuild→ECR→ECS→ALB chain never produces an observable step, so neither the happy-path rollout nor the unhealthy-rollout negative control reaches a verdict.

AWS: Smithy CodeBuild `StartBuild` returns a `Build` whose `buildStatus` settles to `SUCCEEDED` (BuildStatusType: IN_PROGRESS | SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED) once the build's commands have run; the image the build pushed is then readable through ECR `DescribeImages` with an `imageDigest` of the form `sha256:<64 hex>` and a non-zero `imageSizeInBytes`; an ECS service updated to a task definition pinned to that digest reaches a steady state and its tasks become healthy ELBv2 targets, so a `GET` on the load balancer's published `DNSName` (Smithy: "The public DNS name of the load balancer") returns the bytes baked into the image; and a rollout whose new tasks never become healthy is rejected — the deployment does not reach COMPLETED and the ALB keeps serving the previous revision's bytes. Each of those is an observable step with a definite response.

Emulator: both checks end with `Error: Check timed out after 60.0s`. No step of the chain produces a result the check can assert on within its budget: there is no settled `buildStatus`, no image digest, no served ALB body and no rollout verdict. Hypothesis: one of the chain's links never settles (a build that stays IN_PROGRESS, an ECR image that is never registered for the pushed tag, or an ECS task that never becomes a serving ALB target), and every subsequent poll loop in the check therefore runs to the end of the budget.

Why: a client using the emulator to exercise a container CI/CD pipeline gets no signal at all — a build never completes, an image never appears, and the load balancer never serves the deployed artifact. Both the positive rollout and the "a bad build must not take over the traffic" safety property are unverifiable, and a caller that waits on any of these settles forever.

Fix: the chain's settlement path — CodeBuild's build lifecycle (StartBuild/BatchGetBuilds must settle a build to a terminal `buildStatus`), the ECR image state a succeeded build must leave behind for `DescribeImages`, and the ECS→ELBv2 target registration/health that makes a deployed task the thing the load balancer serves.

Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

## Evidence
Expected: `BatchGetBuilds` reports `buildStatus=SUCCEEDED` for the started build; ECR `DescribeImages` reports the pushed tag with `imageDigest` matching `sha256:<hex>` and `imageSizeInBytes > 0`; a GET on the ALB's published DNSName returns the body the build baked in (the check's marker token plus the build id and version); and for the second check the unhealthy rollout does not reach COMPLETED while the ALB keeps serving the previous build's bytes.

Actual: `Error: Check timed out after 60.0s` for both checks — no build status, no image digest, no HTTP body and no rollout verdict is ever observed, so no assertion is reached. (Generated repository/build/cluster names and the loopback port are per-run values; the requirement is that each step settles to an observable result.)

## Resolution

Cause 1 — the chain's last link, the bytes the load balancer answers with — is closed for the one
state of it that was silently wrong.

Driven end to end over the socket the built binary serves, every state this chain's own polls wait
on settles in seconds (the VPC, the subnet, the attached gateway, the load balancer's `active`
state, the build's terminal `buildStatus` and its log, the pushed tag's `sha256:` digest and size,
the task's `RUNNING` status and its container's health, the registration's `healthy` verdict, the
bytes the published address answers, the `PRIMARY` deployment's `COMPLETED` rollout on the second
revision, and the whole teardown of the network) — about 17 s for two builds, two rollouts and the
teardown. What did NOT hold was WHICH bytes the address answered for one ordinary image shape: a
container of an image whose document set a `WORKDIR` ran at `/` rather than in that directory, so
the server its own command starts with no directory of its own — the interpreter's own HTTP server
module, which serves the directory it was started in — listed an empty root instead of answering
the document the build baked. A client polling for the body the build put in the image therefore
polls forever, and the same container reads every RELATIVE path at the root.

A container now runs where its image was built to run: `config.WorkingDir` is read off the image's
configuration by the registry that holds it
(`…-ecr-…/src/state/image_program.rs`, beside the program the same object declares), recorded on
the container by the pull and used wherever the container's program, its probe and an exec session
resolve a path (`…-ecs-…/src/state/container_runtime.rs`'s `container_working_directory`), with
`ContainerDefinition$workingDirectory` the override the model says it is. Pinned by
`core/router/tests/all/ecs_container_runs_in_its_images_working_directory.rs` (four rows: an image's
own directory, a definition that overrides it, an image declaring none, and a deeper one — each
asserted through the directory the container's program reports and the relative read it makes, plus
the document the published address answers).

STILL FAILING, and not reproducible from this report: both recorded checks continue to exhaust the
harness's 60 s budget inside one of their own polls, with no step captured, so the replay can place
the failure on no cause. What their own images and polls are remains unknown here.

## Steps to Reproduce
1. CreateRepository (ECR), CreateLogGroup (Logs), create the CodeBuild service role, CreateProject, then StartBuild for a project that builds and pushes an image tagged v1.
2. Poll BatchGetBuilds for that build id: observe it never reaches a terminal buildStatus within the check budget.
3. Call DescribeImages for tag v1: no sha256 digest with a non-zero size is available.
4. RegisterTaskDefinition pinned to the image digest, CreateService behind an ALB target group and listener, then GET the load balancer's published DNSName: no body is ever served, and a second (unhealthy) build's rollout produces no COMPLETED/failed verdict.
