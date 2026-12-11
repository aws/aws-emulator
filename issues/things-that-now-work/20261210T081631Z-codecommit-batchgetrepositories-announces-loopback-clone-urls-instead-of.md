Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-repository-lifecycle-and-metadata
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-repository-lifecycle-and-metadata
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|BatchGetRepositories|2xx->2xx|$.repositories[*].cloneUrlHttp
Issue-Key: codecommit|BatchGetRepositories|2xx->2xx|$.repositories[*].cloneUrlSsh
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 62eca8dcef7fea96f11ee35ffba50018c05ec9f4

# CodeCommit BatchGetRepositories announces loopback clone URLs instead of the AWS git-codecommit clone-URL form

> _Note: this issue was identified against the code base at commit `62eca8dcef7fea96f11ee35ffba50018c05ec9f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetRepositories

## Description
Cause 1 of 1: the RepositoryMetadata projection BatchGetRepositories answers derives cloneUrlHttp/cloneUrlSsh from the emulator's own git listener origin, so every entry of `repositories[]` announces a loopback URL rather than a CodeCommit clone URL.

AWS: BatchGetRepositories answers 200 with `repositories[]` of RepositoryMetadata (Smithy: BatchGetRepositories output member `repositories` -> RepositoryMetadataList; RepositoryMetadata.cloneUrlHttp doc "The URL to use for cloning the repository over HTTPS", cloneUrlSsh the SSH equivalent). AWS derives both values from the service endpoint and the repository name, in the fixed git-codecommit clone-URL form: `https://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>` and `ssh://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>`. Only `<region>` and `<repositoryName>` vary; the host (`git-codecommit.<region>.amazonaws.com`), the `/v1/repos/` path prefix and the schemes are fixed text. BatchGetRepositories reports the SAME projection for a repository that GetRepository reports.

Emulator: for each repository found, it answers the host:port of its own listener instead of a git-codecommit host — `https://<emulator-host>:<port>/v1/repos/<repositoryName>` and `ssh://<emulator-host>:<port>/v1/repos/<repositoryName>`. The recorded replay shows both members of both returned repositories diverging that way (expected `https://git-codecommit.us-west-2.amazonaws.com/v1/repos/<name>` / `ssh://git-codecommit.us-west-2.amazonaws.com/v1/repos/<name>`, got `https://127.0.0.1:39567/v1/repos/<name>` / `ssh://127.0.0.1:39567/v1/repos/<name>`). The specific host and port are per-run values and are not the requirement; the defect is that the announced value is not of the git-codecommit clone-URL form at all, and that the `/v1/repos/<name>` suffix is the only part that matches.

Why: a client that reads these fields gets a value that is not a CodeCommit clone URL. Anything that parses the URL to recover the region or to recognise a CodeCommit remote, anything that stores or hands the URL to another machine (a pipeline definition, an inventory record, a `git remote add` on a different host), and anything that compares BatchGetRepositories' projection with GetRepository's or with a recorded expectation sees a host that AWS never announces, so the value is unusable off the emulator host and fails host-shape assertions on the spot.

Fix: the clone-URL derivation behind the RepositoryMetadata projection — `crate::state::ServingEndpoint` / `Repository::metadata` in the codecommit crate's state, as called by this operation's handler — should render the AWS clone-URL form from the request's region and the repository name for the metadata fields, independently of whichever local address the git transport is actually served on.

Related, not covering: the resolved issue "CodeCommit repositoryMetadata clone URLs announce the emulator's loopback endpoint instead of the AWS git-codecommit clone-URL form" (20261129T071117Z) is closed and does not cover this step; the open git-transport issues (20261025T040000Z, 20261124T051640Z, 20261204T022059Z) are about the announced URL being reachable/trusted by a git client, not about the form of the value BatchGetRepositories reports.

## Evidence
Fixture codecommit-repository-lifecycle-and-metadata, step task#10 (BatchGetRepositories), expected status 200, actual status 200, verdict mismatch:
- $.repositories[0].cloneUrlHttp: expected 'https://git-codecommit.us-west-2.amazonaws.com/v1/repos/sim2real-probe-codecommit-repo2-e8526d35', got 'https://127.0.0.1:39567/v1/repos/sim2real-probe-codecommit-repo2-e8526d35'
- $.repositories[0].cloneUrlSsh: expected 'ssh://git-codecommit.us-west-2.amazonaws.com/v1/repos/sim2real-probe-codecommit-repo2-e8526d35', got 'ssh://127.0.0.1:39567/v1/repos/sim2real-probe-codecommit-repo2-e8526d35'
- $.repositories[1].cloneUrlHttp: expected 'https://git-codecommit.us-west-2.amazonaws.com/v1/repos/sim2real-probe-codecommit-repo-renamed-e8526d35', got 'https://127.0.0.1:39567/v1/repos/sim2real-probe-codecommit-repo-renamed-e8526d35'
- $.repositories[1].cloneUrlSsh: expected 'ssh://git-codecommit.us-west-2.amazonaws.com/v1/repos/sim2real-probe-codecommit-repo-renamed-e8526d35', got 'ssh://127.0.0.1:39567/v1/repos/sim2real-probe-codecommit-repo-renamed-e8526d35'

Code path: services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/batch_get_repositories.rs lines 181-184 ("The clone URLs this reports name the address this emulator serves the git transport at") and lines 210-215 / 258-261, which build the endpoint from `ServingEndpoint::from_request(...).serving_git_at(store.git_endpoint...origin)` and pass it to `repository.metadata(&endpoint)`. The same derivation is used by src/ops/get_repository.rs lines 167-185.

Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json): BatchGetRepositories output members repositories/repositoriesNotFound/errors; RepositoryMetadata.cloneUrlHttp = "The URL to use for cloning the repository over HTTPS."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture codecommit-repository-lifecycle-and-metadata.
2. Equivalently, by hand against the emulator's codecommit endpoint: CreateRepository two repositories, then call BatchGetRepositories with both names.
3. Read repositories[].cloneUrlHttp and repositories[].cloneUrlSsh in the 200 response.
4. Observed: both are built on the emulator's own listener origin (e.g. https://127.0.0.1:<port>/v1/repos/<name>). Expected: the AWS clone-URL form https://git-codecommit.<region>.amazonaws.com/v1/repos/<name> and ssh://git-codecommit.<region>.amazonaws.com/v1/repos/<name>.
