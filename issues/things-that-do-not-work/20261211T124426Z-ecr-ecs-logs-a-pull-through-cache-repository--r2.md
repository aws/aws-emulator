Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
Issue-Key: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task|_pull_through_cache_repo#4|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Key: ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull|_pull_through_cache_repo#3|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 16f8a7c638580c83d2c1a6d5e56cebce400c5d0c

# ecr__ecs__logs: a pull-through-cache repository's repositoryUri is the emulator's bare host:port, so the derived private image URI is not an ECR registry URI and no container-pull workflow can start

> _Note: this issue was identified against the code base at commit `16f8a7c638580c83d2c1a6d5e56cebce400c5d0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1: the `repositoryUri` the emulator serves for a pull-through-cache ECR repository is the emulator's own listening socket address plus the repository name, so the private image URI a client composes from it (`<repositoryUri>/<upstreamPath>:<tag>`) contains no `.dkr.ecr.<region>` registry authority. Both cross-service container-pull checks of this service fail in setup on that single value, before any ECS or CloudWatch Logs assertion is reached. Failing checks: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task, ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) `Repository$repositoryUri` — "The URI for the repository. You can use this URI for container image `push` and `pull` operations." A pull-through-cache repository is an ordinary private ECR repository whose name is `<cachePrefix>/<upstreamPath>`, so AWS composes its URI exactly like any other: `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>`. FIXED parts of that template: the label ordering and the literal `dkr` and `ecr` labels in the positions `<registryId>.dkr.ecr.<region>.`, no port component, and a path equal exactly to `Repository$repositoryName`. VARIABLE parts, taken from the request and the registry state: `registryId` (the 12-digit account id owning the registry), `region` (the region of the call), `repositoryName`. The structural rule is the requirement, not one run's account, region, name or DNS suffix; the checks accept any served DNS suffix, so `amazonaws.com` specifically is not required. No status or error code diverges — the CreateRepository/DescribeRepositories call is a 200 whose body is wrong.

Emulator: the repository is created and read back with HTTP 200 and `repositoryUri` == the emulator's bare socket plus the name, so the composed private image URI is e.g. `127.0.0.1:41895/sim2real-xsvc-ptc-0e3fd4b5d836/docker/library/busybox:latest` (and `127.0.0.1:38087/sim2real-xsvc-ptc-ec1213a4bbfe/docker/library/busybox:latest` in the second check). The substring `.dkr.ecr.` is absent: there is no registry-id label, no `dkr`/`ecr` labels, no region label, and a port is present.

Why: a client doing the documented thing — hand that URI to an ECS task definition's `image` so the task pulls through the cache — addresses the emulator's control-plane socket instead of a registry, so the pull cannot be attributed to ECR at all. Everything downstream is lost with it: the cache repository is never populated (DescribeImages finds no `latest` tag, no digest, no imageSizeInBytes), the container never runs, and its stdout never reaches CloudWatch Logs via awslogs. The negative arm is equally unobservable: a task whose execution role lacks `ecr:GetAuthorizationToken` can no longer be shown to fail with ResourceInitializationError (vs CannotPullContainerError/403 when the repository actions are missing), because the task never gets as far as an ECR pull. A consumer that parses the authority to recover the registry id and region also cannot.

Fix: the ECR `Repository` serializer / the component that computes `repositoryUri` from state (registry id, region, repository name) — shared by CreateRepository, DescribeRepositories and the pull-through-cache creation path — must emit a registry DNS authority of the documented shape, and the authority it announces must be one the emulator actually answers on: publish the registry-DNS form AND serve that host (e.g. via a host alias), not one traded for the other. This field's fix history shows exactly that trade being made instead: previously-fixed issues alternate between a bare host:port (20261208T134304Z-ecr-ecs-logs-createrepository-s-repositoryuri-is-the--r3.md, 20261206T172155Z-ecr-ecs-logs-createrepository-returns-repositoryuri-as-the.md, 20261205T155244Z-ecr-ecs-logs-createrepository-answers-a-repositoryuri-that.md, 20261111T010150Z-ecr-ecs-logs-ecr-pull-through-cache-repository-uri-is-not.md) and an unserved `.localhost` authority.

Traces: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task (assertion at check_ecr__ecs__logs_ecr_pull_through_cache_image_pulled_by_ecs_task.py line 122, reached from run line 27); ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull (assertion at check_ecr__ecs__logs_ecs_exec_role_without_ecr_auth_cannot_pull.py line 215, reached from run line 29).

## Evidence
Suite: service `ecr__ecs__logs` scored 0/2 (0%), 2 failed; neither is owned by an open issue.

[mismatch] ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task
  check_ecr__ecs__logs_ecr_pull_through_cache_image_pulled_by_ecs_task.py line 122, in _pull_through_cache_repo:
    assert ".dkr.ecr." in uri, uri
  AssertionError: 127.0.0.1:41895/sim2real-xsvc-ptc-0e3fd4b5d836/docker/library/busybox:latest

[mismatch] ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
  check_ecr__ecs__logs_ecs_exec_role_without_ecr_auth_cannot_pull.py line 215, in _pull_through_cache_repo:
    assert ".dkr.ecr." in uri, uri
  AssertionError: 127.0.0.1:38087/sim2real-xsvc-ptc-ec1213a4bbfe/docker/library/busybox:latest

Expected (AWS): HTTP 200 and the pull-through-cache repository's `repositoryUri` == `<registryId>.dkr.ecr.<region>.<dns-suffix>/<cachePrefix>/<upstreamPath>` — first label the 12-digit registry id, then `dkr`, `ecr`, the request region and at least one suffix label; no port; path == repositoryName. The composed private image URI therefore contains `.dkr.ecr.`.
Actual (emulator): HTTP 200 and `repositoryUri` == `<emulator-host>:<emulator-port>/<repositoryName>`, so the composed image URI contains no `.dkr.ecr.` at all.

Both failures are the same single value, asserted in each check's shared setup helper; the ECS- and Logs-side assertions in both checks are never reached. The host, port, generated cache prefix and `docker/library/busybox` upstream path of the recorded runs are per-run/per-check values filling the template, not requirements. No status, error code or error message diverges.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Point an AWS client at the emulator's ECR endpoint and create a pull-through cache rule for an upstream public registry, then create/describe the cache repository `<cachePrefix>/<upstreamPath>`.
3. Read `repositoryUri` from that repository and compose the private image URI `<repositoryUri>:<tag>`.
   -> AWS: the authority is `<registryId>.dkr.ecr.<region>.<dns-suffix>` with no port; the URI contains `.dkr.ecr.` and its first label is the registry id.
   -> Emulator: the authority is the emulator's bare `127.0.0.1:<port>`; `.dkr.ecr.` is absent.
4. Register an ECS task definition using that image URI with an awslogs log configuration and RunTask: the pull cannot be attributed to ECR, so the cache repository is never populated and no log stream/marker appears; the execution-role negative arm cannot distinguish ResourceInitializationError from CannotPullContainerError (403).
5. Re-replay ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull to confirm the fix.
