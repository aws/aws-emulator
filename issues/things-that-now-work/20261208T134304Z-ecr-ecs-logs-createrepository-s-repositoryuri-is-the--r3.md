Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
Issue-Key: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task|_pull_through_cache_repo#4|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Key: ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull|_pull_through_cache_repo#3|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Commit: 7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9

# ecr__ecs__logs: CreateRepository's repositoryUri is the emulator's bare host:port, so a pull-through-cache image URI carries no <registryId>.dkr.ecr.<region> registry authority (both container-image-pull checks)

> _Note: this issue was identified against the code base at commit `7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
One net-new cause, grounded in both failing checks under the suite heading `ecr__ecs__logs` (neither is marked ALREADY FILED or OWNED).

Cause 1 of 1: the `repositoryUri` the ECR repository shape serves is the emulator's own listening socket address plus the repository path, instead of an ECR registry DNS authority, so every image reference these two checks build from it (`<repositoryUri>/docker/library/busybox:latest` for a pull-through-cache repository) is not an ECR registry URI and the ECS pull legs that depend on it cannot even be set up. Failing checks: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) `Repository$repositoryUri` — "The URI for the repository. You can use this URI for container image `push` and `pull` operations." AWS composes it as `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>`. FIXED: the label ordering with the literal labels `dkr` and `ecr` in the positions `<registryId>.dkr.ecr.<region>.`, no port component, and a path equal exactly to `Repository$repositoryName`. VARIABLE, from state and the request: the 12-digit `registryId` (equal to the calling account and to `Repository$registryId` in the same body), the region of the call, and the repository name. For a pull-through-cache rule the private image reference is that same URI with the upstream path appended (`<repositoryUri>/docker/library/busybox:latest` for the Docker Hub upstream), so the `.dkr.ecr.` labels are present in every such reference. The structural rule — not any one run's account, region, name or DNS suffix — is the requirement; the checks only assert that `.dkr.ecr.` appears in the authority, so no particular suffix is required. No status or error-code divergence is involved: CreateRepository/DescribeRepositories answer HTTP 200 with a wrong field value.

Emulator: the created repository's `repositoryUri` is the bare socket plus the name, so the derived private image is `127.0.0.1:37001/sim2real-xsvc-ptc-6c7b50080d66/docker/library/busybox:latest` (first check) and `127.0.0.1:36577/sim2real-xsvc-ptc-b724d4c04127/docker/library/busybox:latest` (second). There is no registry-id label, no `dkr`/`ecr` labels and no region label, and an explicit port is present. Both checks abort in their shared `_pull_through_cache_repo` helper on `assert ".dkr.ecr." in uri`, so everything downstream is ungraded: that an ECS task off a private pull-through-cache URI reaches RUNNING and populates the cache repository while its stdout reaches CloudWatch Logs via awslogs, and that an execution role missing `ecr:GetAuthorizationToken` stops the task with ResourceInitializationError and no log stream while one missing the repository actions stops it with CannotPullContainerError (403) — each leg asserting the absence of the other's error class.

Why: the field is the documented input to `docker login`/`push`/`pull` and to every consumer that builds a container image reference from it (an ECS task definition `image`, an EKS pod image, a Lambda `ImageUri`, a buildspec push target). A client given the emulator's control-plane socket addresses no registry, and a client that parses the authority to recover the registry id and region — for cross-account/cross-region checks, resource-policy conditions, or IaC assertions that an image belongs to this account — recovers neither. Because the authority is the per-run socket, anything derived from the API's own answer is also not reproducible across runs.

Fix: the ECR `Repository` serializer / the component that computes `repositoryUri` from state (registry id, region, repository name), shared by CreateRepository and DescribeRepositories and by the pull-through-cache repository path, must emit a registry DNS authority of the documented shape, and the authority it announces must be one the emulator actually answers on — both halves together (publish the registry-DNS form AND serve that host, e.g. via a host alias), not one traded for the other.

Traces: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task (assert at check_ecr__ecs__logs_ecr_pull_through_cache_image_pulled_by_ecs_task.py line 122) and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull (same assert, line 215). Note for a fixer: the resolved 20261206T172155Z-ecr-ecs-logs-createrepository-returns-repositoryuri-as-the.md and 20261205T155244Z-ecr-ecs-logs-createrepository-answers-a-repositoryuri-that.md claimed this field for these same checks; the assertion still does not hold at this commit.

## Evidence
Suite: service `ecr__ecs__logs` scored 0/2 (0%), 2 failed, neither owned.

[mismatch] ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task
  check_..._ecr_pull_through_cache_image_pulled_by_ecs_task.py line 122: assert ".dkr.ecr." in uri
  AssertionError: 127.0.0.1:37001/sim2real-xsvc-ptc-6c7b50080d66/docker/library/busybox:latest

[mismatch] ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
  check_..._ecs_exec_role_without_ecr_auth_cannot_pull.py line 215: assert ".dkr.ecr." in uri
  AssertionError: 127.0.0.1:36577/sim2real-xsvc-ptc-b724d4c04127/docker/library/busybox:latest

Expected (AWS): HTTP 200 and `repositoryUri` == `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>` (no port, `dkr` and `ecr` as the second and third labels, first label the 12-digit registry id), hence a pull-through-cache image reference `<that>/docker/library/busybox:latest` containing `.dkr.ecr.`.
Actual (emulator): HTTP 200 and `repositoryUri` == `<emulator-host>:<emulator-port>/<repositoryName>`, hence an image reference with no registry labels and an explicit port.

The recorded ports, account, region and generated repository names are per-run values filling the template, not requirements. Both checks fail in the same shared helper on the same field, so this is one serializer defect, not two.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreatePullThroughCacheRule for the Docker Hub upstream with an ecrRepositoryPrefix, then CreateRepository for `<prefix>/docker/library/busybox` (or read the repository back with DescribeRepositories).
3. Read `repositoryUri` from the response and append the upstream image path to form the private image reference.
   -> AWS: `<registryId>.dkr.ecr.<region>.<dns-suffix>/<prefix>/docker/library/busybox:latest` — the authority contains `.dkr.ecr.` and no port.
   -> Emulator: `127.0.0.1:<port>/<prefix>/docker/library/busybox:latest`.
4. Continue past that point to exercise the ungraded remainder: RunTask a Fargate task whose container image is that reference with a fully permitted execution role (task reaches RUNNING/exit 0, the cache repository is populated, and the container's stdout appears in the awslogs log stream `ecs/app/<task-id>`), then repeat with an execution role missing `ecr:GetAuthorizationToken` (ResourceInitializationError, no log stream) and with one missing the repository actions (CannotPullContainerError, 403).
5. Re-replay checks ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull to confirm the fix.
