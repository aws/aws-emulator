Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
Issue-Key: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task|_pull_through_cache_repo#4|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Key: ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull|_pull_through_cache_repo#3|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e46b4ef30872c36275463e228bee3965f9ec6535

# ecr__ecs__logs: CreateRepository serves Repository.repositoryUri as the emulator's bare host:port, so a pull-through-cache image URI carries no .dkr.ecr.<region> registry authority

> _Note: this issue was identified against the code base at commit `e46b4ef30872c36275463e228bee3965f9ec6535`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1: ECR mints Repository.repositoryUri without the ECR registry DNS authority, so every image reference derived from it names a host that is not an ECR registry. Failing checks: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task, ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.

AWS: CreateRepository (and DescribeRepositories) return Repository.repositoryUri, documented in the model as "The URI for the repository. You can use this URI for container image push and pull operations." (Smithy: ecr Repository$repositoryUri). AWS always composes that value as `<registryId>.dkr.ecr.<region>.amazonaws.com/<repositoryName>` — the authority is the caller's registry id (the 12-digit account) plus the literal label `.dkr.ecr.`, the region, and `amazonaws.com`; the path is exactly the `repositoryName` that was created, which for a pull-through-cache repository is `<ecrRepositoryPrefix>/<upstreamImagePath>`. The registry-DNS shape of the authority is the part that is a requirement; the account id and region are values taken from the request and the emulator's own identity. Recorded behavior: both checks assert `".dkr.ecr." in repositoryUri` immediately after CreateRepository succeeds.

Emulator: CreateRepository succeeds but returns repositoryUri as the emulator's bare listener authority with no registry labels at all — e.g. `127.0.0.1:44759/sim2real-xsvc-ptc-<suffix>/docker/library/busybox`. The host and port themselves are per-run values and are not the complaint; the defect is that the authority has no `<registryId>.dkr.ecr.<region>.amazonaws.com` form, so the substring `.dkr.ecr.` is absent and the registry id and region cannot be recovered from the URI.

Why: a client that composes a container image reference as `<repositoryUri>:<tag>` — an ECS task definition's containerDefinitions[].image, a `docker pull`, a CodeBuild buildspec, a CloudFormation template using GetAtt RepositoryUri — ends up naming a registry that is not ECR. Worse, the standard way to find which registry to authenticate against is to parse `<registryId>.dkr.ecr.<region>` out of the authority and call GetAuthorizationToken for it; with no such authority that parse fails, so pull-through-cache flows and execution-role-permission flows cannot even be started. Both failing checks abort at the first repository read, before any of the ECS/pull behavior they exist to exercise is reached.

Fix: the ECR CreateRepository/DescribeRepositories response serializer and the repository state that stores the URI — repositoryUri must be minted from the registry id and region in the registry-DNS form rather than echoing the server's bind address.

Related but not covering: open issues 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md, 20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md, 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md and 20261225T035842Z-cloudformation-cloudwatch-ecr-ecs-elbv2-logs-ecr-repositoryuri.md describe the same family of defect on other surfaces; none of them carries the two check ids below, and the replay report did not mark these checks as owned by any of them.

Traces: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task, ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.

## Evidence
Expected (AWS): CreateRepository(repositoryName="<prefix>/docker/library/busybox") -> repository.repositoryUri == "<registryId>.dkr.ecr.<region>.amazonaws.com/<prefix>/docker/library/busybox", i.e. the authority contains the literal `.dkr.ecr.`.

Actual (emulator):
  ecr-pull-through-cache-image-pulled-by-ecs-task:
    AssertionError: 127.0.0.1:44759/sim2real-xsvc-ptc-bc8af9a8f99c/docker/library/busybox:latest
    at `assert ".dkr.ecr." in uri, uri` in _pull_through_cache_repo, after `uri = repo["repositoryUri"] + ":latest"`.
  ecs-exec-role-without-ecr-auth-cannot-pull:
    AssertionError: 127.0.0.1:41181/sim2real-xsvc-ptc-0d20e8761cf1/docker/library/busybox:latest
    at the same assertion.

The repositoryName path component is correct; only the authority diverges. Both checks fail at the same line in the same helper, so this is one root cause.

## Steps to Reproduce
1. ecr.create_pull_through_cache_rule(ecrRepositoryPrefix="<prefix>", upstreamRegistryUrl="public.ecr.aws")
2. ecr.create_repository(repositoryName="<prefix>/docker/library/busybox")
3. Read repository.repositoryUri from the response (or from ecr.describe_repositories).
4. Observe the value is `<emulator-host>:<port>/<prefix>/docker/library/busybox`; AWS returns `<registryId>.dkr.ecr.<region>.amazonaws.com/<prefix>/docker/library/busybox`, so the substring `.dkr.ecr.` is missing.
