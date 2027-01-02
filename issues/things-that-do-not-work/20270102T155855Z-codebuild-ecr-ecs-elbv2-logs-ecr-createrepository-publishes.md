Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 7f3683c12b943ee20669b47ffae9b74de3824cba

# codebuild__ecr__ecs__elbv2__logs: ECR CreateRepository publishes repositoryUri on the unserved <registryId>.dkr.ecr.<region>.localhost:<port> authority, so the whole CodeBuild→ECR→ECS/ALB chain cannot start

> _Note: this issue was identified against the code base at commit `7f3683c12b943ee20669b47ffae9b74de3824cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
1 net-new root cause, grounded in both failing checks of this service. Neither check is marked ALREADY FILED nor OWNED in the replay report, so neither is covered by an existing issue's replay key.

Cause 1 of 1: the repositoryUri that ECR CreateRepository publishes names a host the emulator does not serve, and both container-CI/CD chain checks now abort on their very first assertion (line 44 / line 46 of the respective check), before any build, push, task or ALB request is attempted.

AWS: Smithy (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921): CreateRepository -> CreateRepositoryResponse.repository: Repository; Repository.repositoryUri is documented as "The URI for the repository. You can use this URI for container image push and pull operations." Its authority is the caller's registry DNS name <registryId>.dkr.ecr.<region>.amazonaws.com and its path is /<repositoryName>. The FIXED text of that template is the '.dkr.ecr.' label and the partition DNS suffix '.amazonaws.com'; the VARIABLE parts are the registryId (the account of the call), the region, and the repositoryName taken from the request. Because the model documents the URI as usable for push and pull, it must simultaneously carry that registry identity AND be an address the serving endpoint actually answers on. Status/shape are unchanged here: CreateRepository answers 200 in both AWS and the emulator; the divergence is purely the value of repository.repositoryUri.

Emulator: CreateRepository answers 200 with repository.repositoryUri whose authority is '<registryId>.dkr.ecr.<region>.localhost:<port>' — i.e. the '.localhost' zone plus a per-run port, which is not one of the emulator's own hosts. The replay harness reports: "the emulator published https://<registryId>.dkr.ecr.<region>.localhost:<port>/<repositoryName>: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://<loopback>:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". (The concrete registry id, region, repository name and port in the replay output are per-run values, not part of the requirement.)

Why: a client that does exactly what the model documents — take repositoryUri from the create response and hand it to a container client for docker login/push/pull, to CodeBuild as the image repository to push to, or pin it as an ECS task-definition container image — gets a name that resolves to no registry. The call succeeded, so there is no error to react to; the failure surfaces later as a name-resolution/connect failure. For this service that means the entire CodeBuild→ECR→ECS/Fargate→ALB chain (build the image, push it, register a task definition pinned by digest, roll it out behind a target group, GET the ALB body) is unreachable from its first step, and the roll-forward and circuit-breaker-rollback behaviours it is supposed to exercise can never be observed.

Fix: the ECR registry-URI construction shared by every Repository serializer — the CreateRepository handler/serializer and whatever computes the registry host for the account/region — together with the listener/host advertisement, so the published registry authority is a host the emulator answers on. Both properties are required at once: replacing the authority with a bare host:port restores reachability but destroys the registry identity, which is the opposite divergence recorded by 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md and 20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md.

Relation to earlier issues: 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md describes the same '.localhost' authority but is a WIRE issue keyed on ecr fixture steps and does not carry these two check ids; the four open codebuild__ecr__ecs__elbv2__logs issues (20261105T082918Z, 20261227T055939Z, 20261228T203020Z, 20270101T190058Z) describe the chain reaching no observable step, a later failure mode than this first-assertion abort. None of them owns these checks.

Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image and codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator: 451/567 passed. Service codebuild__ecr__ecs__elbv2__logs: 0/2 (0%), 2 failed — both with the same assertion.

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
  check_..._cicdchain_alb_body_tracks_the_latest_codebuild_image.py, line 44, in run
    assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
  AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:33337/sim2real-xsvc-ecr-c2b5ec5543a6: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42223/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
  check_..._cicdchain_unhealthy_build_rollout_rejected_and_old_bytes_still_served.py, line 46, in run
    assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
  AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:40329/sim2real-xsvc-ecr-186e02b72029: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:43633/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected (AWS): CreateRepository 200 with repository.repositoryUri = <registryId>.dkr.ecr.<region>.amazonaws.com/<repositoryName> — an authority that both names the caller's registry and is answered on, since the model documents the URI as usable for push and pull.

Actual (emulator): CreateRepository 200 with repository.repositoryUri = <registryId>.dkr.ecr.<region>.localhost:<port>/<repositoryName> — the '.localhost' zone, on which the emulator serves nothing.

Fixed vs variable: the requirement is the '.dkr.ecr.' label plus the partition DNS suffix in the authority and /<repositoryName> as the path, on a host the serving endpoint answers on. The registry id 000000000000, the region us-west-2, the repository names sim2real-xsvc-ecr-* and the ports 33337/40329/42223/43633 above are per-run values from the request and environment, not part of the requirement.

## Steps to Reproduce
1. Point an AWS client at the emulator and note the host:port it is actually reached on.
2. Call ecr:CreateRepository with a fresh repositoryName in us-west-2 and read repository.repositoryUri from the 200 response.
   -> AWS: authority is <registryId>.dkr.ecr.us-west-2.amazonaws.com, path /<repositoryName>.
   -> Emulator: authority is <registryId>.dkr.ecr.us-west-2.localhost:<port> — wrong zone, and nothing listens on it.
3. Resolve/connect to that authority, or use it as AWS documents (docker login/push/pull, a CodeBuild ECR push target, an ECS task-definition image reference) -> the name resolves to no registry.
4. Re-replay the two bundled behavioral checks to confirm the fix:
   - codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
   - codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
   Each must get past its first assertion (ctx.published_url_mismatch on https://<repositoryUri>) and then drive the full build -> push -> task-definition -> rollout -> ALB GET chain.
