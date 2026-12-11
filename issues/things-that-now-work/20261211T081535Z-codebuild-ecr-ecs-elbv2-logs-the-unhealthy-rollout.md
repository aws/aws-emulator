Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_poll_until#2|Timeout|last = probe()
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# codebuild__ecr__ecs__elbv2__logs: the unhealthy-rollout negative control reaches no verdict — no link of the CodeBuild→ECR→ECS→ALB chain settles within the check budget

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
One net-new root cause, grounded in the single surviving failing check of the `codebuild__ecr__ecs__elbv2__logs` suite. The suite's other check in this group (cicdchain-alb-body-tracks-the-latest-codebuild-image) is marked OWNED by open issue 20261206T232043Z-codebuild-ecr-ecs-elbv2-logs-both-ci-cd.md; that issue describes the neighbouring symptom of the same chain but does not carry the replay key this check fails with today, so it is filed here and that issue is named rather than duplicated. Open issues 20261206T172155Z-codebuild-ecr-ecs-elbv2-logs-the-ci-cd.md (unserved `.elb.localhost` DNSName), 20261206T014832Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri-on-an-unserved-registryid-dkr.md (unserved repositoryUri) and 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md (circuit-breaker rollback) likewise describe adjacent symptoms of this chain; none of them covers this check.

Cause 1 of 1: the CodeBuild→ECR→ECS→ALB chain produces no observable step, so the "a build whose image fails the ALB health check must be rolled back while the ALB keeps serving the previous build's bytes" safety property is unverifiable.

AWS: Smithy CodeBuild `StartBuild` returns a `Build`; `BatchGetBuilds` (input `ids`, output `builds`/`buildsNotFound`) reports that build with a `buildStatus` drawn from StatusType = IN_PROGRESS | SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED, and the build advances through BuildPhaseType = SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED, i.e. it SETTLES to a terminal status rather than staying IN_PROGRESS forever. The image that build pushed is then readable through ECR `DescribeImages` with an `imageDigest` of the form `sha256:<64 hex>` and `imageSizeInBytes > 0`; an ECS service on a task definition pinned to that digest registers its task ENI address as an ELBv2 target that reaches `healthy`, so a GET on the load balancer's published `DNSName` returns the bytes baked into that image; and per the ECS deployment-circuit-breaker behavior a rollout whose tasks never become healthy does not reach COMPLETED while the load balancer keeps serving the previous revision's bytes. Each of those links is an observable step with a definite response. Recorded behavior only for the circuit-breaker rollback itself (no Smithy constraint states it).

Emulator: the check ends with `Error: Check timed out after 60.0s`. No link of the chain yields a result the check can assert on: there is no settled `buildStatus` from BatchGetBuilds, no ECR image digest with a non-zero size, no body served through the load balancer's published DNSName, and therefore no rollout/rollback verdict at all. Every poll loop in the check (the build wait, the RUNNING-task wait, the target-health wait, the HTTP-200 wait) runs until the budget kills the check. Hypothesis: one early link never settles — a build left permanently IN_PROGRESS, or an image never registered for the pushed tag — and all later waits are then unreachable.

Why: a client that uses the emulator to exercise a container CI/CD pipeline and its rollback guard gets no signal whatsoever. A caller waiting on `buildStatus`, on `DescribeImages`, on target health, or on the load balancer's response waits forever, and the negative control that a BAD build must not take over production traffic can never be observed — code that depends on that guard would pass review against the emulator while being untested.

Fix: the chain's settlement path — CodeBuild's build lifecycle (StartBuild/BatchGetBuilds must drive a build to a terminal `buildStatus` and populate its phases), the ECR image state a succeeded build must leave for `DescribeImages`, and the ECS→ELBv2 target registration/health that makes a deployed task the thing the load balancer serves, including the deployment circuit breaker's rollback.

Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

## Evidence
Expected: `BatchGetBuilds` reports the started build with a terminal `buildStatus` (SUCCEEDED for the good and the deliberately-broken build alike, since both build successfully); ECR `DescribeImages` reports each pushed tag with `imageDigest` matching `sha256:<64 hex>` and `imageSizeInBytes > 0`, and the two builds' digests differ; the ECS service reaches 1 RUNNING task whose ENI address becomes a `healthy` target in the target group; a GET on the load balancer's published `DNSName` returns 200 with the body baked into the good image (the check's marker token, the build id and the version tag); and the unhealthy rollout does not reach COMPLETED while that same body is still served.

Actual: `Error: Check timed out after 60.0s` — no build status, no image digest, no registered/healthy target, no HTTP body and no rollout verdict is ever observed, so the check reaches no assertion. (Per-run values — generated repository/project/cluster/service names, build ids, image digests, the marker token and the loopback port — are not part of the requirement; the requirement is that each link settles to an observable result.)

## Steps to Reproduce
1. ECR CreateRepository; Logs CreateLogGroup (build log group and task log group); IAM CreateRole for the CodeBuild service role.
2. CodeBuild CreateProject against that repository/registry, then StartBuild for a build that bakes a marker body and pushes an image tagged `good1`.
3. Poll BatchGetBuilds with that build id: observe it never reaches a terminal `buildStatus` within the check budget.
4. Call ECR DescribeImages for tag `good1`: no `sha256:<hex>` digest with `imageSizeInBytes > 0` is available.
5. Create the VPC/subnets/security groups, an ELBv2 target group, load balancer and listener; RegisterTaskDefinition pinned to the image digest and CreateService on Fargate behind the target group.
6. Poll ECS for 1 RUNNING task, then DescribeTargetHealth for its ENI address, then GET `http://<LoadBalancer DNSName>/`: none of these ever produces a result.
7. StartBuild a second time for the deliberately unhealthy image, update the service to it, and look for the circuit-breaker rollback: no COMPLETED/failed rollout verdict is observable and the previous build's bytes are never served.
