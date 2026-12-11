Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|_poll_until#2|Timeout|last = probe()
Issue-Commit: fd0608a27f2d0002676ad6435d569b890f045f55

# codebuild__ecr__ecs__elbv2__logs: the CodeBuild→ECR→ECS→ALB roll-forward chain never produces an observable step, so the ALB never serves the body the latest build baked in

> _Note: this issue was identified against the code base at commit `fd0608a27f2d0002676ad6435d569b890f045f55`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
One net-new root cause, grounded in the one surviving failing behavioral check of the `codebuild__ecr__ecs__elbv2__logs` suite. NOTE: open issue 20261206T232043Z-codebuild-ecr-ecs-elbv2-logs-both-ci-cd.md describes the same chain and even lists this check among its trace ids, but it does NOT carry the replay key this check fails with today (its key pins the timeout to `_poll_until#2`), so the failure below is not covered by it; open issues 20261207T053635Z-codebuild-ecr-ecs-elbv2-logs-the-unhealthy-build.md and 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md describe the negative-control/rollback siblings of the same chain, not this happy-path roll-forward.

Cause 1 of 1: the container CI/CD roll-forward chain settles no step, so the ALB never serves the body CodeBuild baked into the image and the second revision's rollout never reaches a verdict. Failing check: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image.

AWS: each link of this chain has a definite, observable settlement. Smithy CodeBuild `StartBuild` returns a `Build`; its `buildStatus` (StatusType: IN_PROGRESS | SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED) leaves IN_PROGRESS for a terminal value once the buildspec's commands have run, and `BatchGetBuilds` reports that terminal value. ECR `DescribeImages` then reports the tag the build pushed with an `imageDigest` of the form `sha256:<64 hex>` and `imageSizeInBytes > 0`, and a second build of different content yields a different manifest digest. ECS `RegisterTaskDefinition` pinned to `<repositoryUri>@<digest>` returns an incrementing `revision`; `CreateService` behind an ELBv2 target group places a RUNNING task whose awsvpc ENI address is inside the service's VPC CIDR and registers that address as a target, which ELBv2 `DescribeTargetHealth` reports as `healthy`; a GET on the load balancer's published `DNSName` (ELBv2: "The public DNS name of the load balancer") then returns the bytes the image serves. After `UpdateService` to the newer revision, ECS Smithy `Deployment.rolloutState` (DeploymentRolloutState: COMPLETED | FAILED | IN_PROGRESS) "begins in an IN_PROGRESS state... when the service reaches a steady state, the deployment transitions to a COMPLETED state", the PRIMARY deployment's `taskDefinition` is the new revision, `runningCount == desiredCount`, and the target group holds exactly one healthy target — the replacement task's address — while the ALB now serves the second image's bytes.

Emulator: the check ends with `Error: Check timed out after 60.0s`. No link of the chain settles into something the check can assert on: no terminal `buildStatus`, no `sha256:` digest with a non-zero size for the pushed tag, no HTTP body served through the load balancer's published DNSName, and no PRIMARY-deployment rolloutState verdict after the update to revision 2. Every poll loop in the check therefore runs until the per-check budget kills the run, so not one of the chain's assertions is ever reached. Hypothesis: one of the links never leaves its initial state (a build left IN_PROGRESS, an ECR tag never registered by the push, or an ECS task that is never registered as a serving ELBv2 target), and each downstream wait inherits that stall.

Why: a client using the emulator to exercise a container CI/CD pipeline gets no signal at all. It cannot learn whether a build succeeded, cannot resolve the digest it must pin a task definition to, never receives the artifact's bytes from the load balancer, and never sees a rollout complete — so "the running service tracks the newest successful build" is unverifiable and any caller that waits on build completion, image availability, target health or rollout state waits forever.

Fix: the settlement path of each link in the chain — CodeBuild's build lifecycle (StartBuild/BatchGetBuilds must drive a build to a terminal buildStatus), the ECR repository state a succeeded build's push must leave behind for DescribeImages (tag → manifest digest and size), and the ECS→ELBv2 wiring that makes a service's task an address-registered, health-reported target the load balancer serves, including the UpdateService rollout bookkeeping that retires revision 1's target and settles the PRIMARY deployment to COMPLETED on revision 2.

Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image.

## Evidence
Expected (per check): BatchGetBuilds reports buildStatus=SUCCEEDED for build #1; DescribeImages for tag v1 reports imageDigest matching `sha256:<hex>` with imageSizeInBytes > 0; RegisterTaskDefinition pins that digest and CreateService brings one RUNNING task whose ENI address lies in the VPC CIDR; DescribeTargetHealth reports that address healthy; a GET on the ALB's published DNSName returns 200 with the body the build baked in (`<token> <build-id> v1` — the token and build id are per-run values supplied by the request/state, the shape is the requirement); after a second build and UpdateService to revision 2, the ALB serves `<token> <build-id-2> v2`, the PRIMARY deployment reports rolloutState=COMPLETED on revision 2 with runningCount == desiredCount == 1, and the target group holds exactly one healthy target, the replacement task's address.

Actual: `Error: Check timed out after 60.0s`. No terminal buildStatus, no image digest, no served HTTP body and no rolloutState verdict is ever observed, so none of the above assertions is reached. (Generated repository/project/cluster/service names, build ids, task ENI addresses and the emulator's host:port are per-run values and are not part of the requirement; the requirement is that each step settles to an observable result.)

## Steps to Reproduce
1. ECR CreateRepository; Logs CreateLogGroup for the build log group and the task log group; IAM create the CodeBuild service role and the ECS task-execution role.
2. CodeBuild CreateProject, then StartBuild for a build that builds and pushes an image tagged v1 serving a body of `<token> <build-id> v1`.
3. Poll BatchGetBuilds on that build id — observe no terminal buildStatus.
4. ECR DescribeImages for tag v1 — observe no `sha256:` imageDigest with imageSizeInBytes > 0.
5. EC2 create a public VPC/subnets and the ALB + task security groups; ELBv2 CreateTargetGroup, CreateLoadBalancer, CreateListener.
6. ECS RegisterTaskDefinition pinned to `<repositoryUri>@<digest>`, CreateCluster, CreateService (Fargate, awsvpc, behind the target group); poll ListTasks/DescribeTasks for one RUNNING task and DescribeTargetHealth for a healthy target.
7. GET `http://<load-balancer DNSName>/` — observe no 200 with the baked body.
8. StartBuild a second time for tag v2, RegisterTaskDefinition revision 2 on the new digest, UpdateService to it, then poll DescribeServices for PRIMARY rolloutState=COMPLETED on revision 2 and DescribeTargetHealth for exactly one healthy target — observe neither; the check is killed at its 60 s budget.

## Resolution

Cause 1 of 1 — the roll-forward chain settling no step a client can assert on — is closed on the
link that was really broken: **the bytes a build bakes into its image.**

What was wrong: a `RUN` of a `docker build` ran over an EMPTY filesystem rather than over the one
the image is built ON, so a document written into a directory only the base provides (the document
root of the server image the build is `FROM`) landed nowhere. The build still exited 0 and the push
still uploaded a manifest, so every control-plane step looked settled while the deployed container
served the page its BASE ships — never `<token> <build-id> <tag>`. The Dockerfile reference is the
rule: `RUN` "will execute any commands in a new layer ON TOP OF the current image", and a layer is
"a changeset of the filesystem" (the OCI image specification). So the base's filesystem is now
seeded into the session a `RUN` performs — the files a HELD base's own layers carry
(`…-codebuild-…/src/state/build_tools/container_image.rs`, `LocalImage::carried_files`), and for a
base this environment holds no image of, the files that reference is known to ship, read from the
one catalog the compute service starting such a container reads
(`services/common/src/static_web_servers.rs`, `image_shipped_documents`) — and the layer the build
adds carries what the run CHANGED there.

Three suites hold the chain end to end, over the real operations of seven crates:
`core/router/tests/all/cicd_chain_documented_push_workflow.rs` drives three documented forms of the
ECR push workflow (the registry host AWS publishes and the published `repositoryUri`; a `printf`,
a here-document and a context `COPY`; `docker tag` and a direct tag) through to the body the load
balancer serves; `core/router/tests/all/started_cicd_chain_serves_its_newest_build.rs` drives the
whole chain on the emulator a client STARTS — signed calls over TLS, the registry and the load
balancer reached at the sockets they published, the network on the VPC's main route table, `awslogs`
on the task — and asserts the terminal `buildStatus`, the `sha256:` digest with a non-zero size, the
one RUNNING task inside the VPC, the one healthy target, the body served at the published address,
and a rollout onto a later build's digest settling on `COMPLETED` with the newer bytes served; and
the unit rows in `container_image.rs` pin the layer a `RUN` over a base composes.

STILL FAILING, and not placed on any cause: the recorded check is killed at the harness's own 60 s
budget with no step captured, so the replay can place the failure on no cause and no step
(`bound_step` is empty, and the key names only the poll frame the kill landed in). The chain itself
settles in 16 s in process and in 31 s on a started emulator with the health-check schedule AWS
documents as a target group's default, so what the recorded check does differently is not visible
from here: a next fixer should look for a step that differs from the two suites above (the
buildspec's own commands, the project's compute/fleet selection, or a cadence that puts a target's
verdict further out) rather than for a link that settles nowhere.
