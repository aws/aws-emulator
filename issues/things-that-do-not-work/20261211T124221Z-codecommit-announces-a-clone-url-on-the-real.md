Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.branch-name-is-tag-name-rejected codecommit.branch-protection-policy-denies-a-real-git-push-to-main codecommit.get-blob-over-six-mib-pushed-by-git-rejected codecommit.get-file-on-git-pushed-file-over-six-mib-rejected codecommit.git-branch-delete-with-credentials-removes-ref codecommit.git-clone-push-without-git-credentials-refused codecommit.git-clone-reads-api-seeded-content codecommit.git-credential-helper-clone-push-roundtrip codecommit.git-credentials-with-wrong-password-refused codecommit.git-fetch-after-api-commit-advances-local codecommit.git-push-annotated-tag-visible-via-api codecommit.git-push-deny-without-the-null-reference-guard-blocks-every-branch codecommit.git-push-new-branch-appears-via-api codecommit.git-push-non-fast-forward-refused-by-the-server codecommit.git-push-over-https-is-readable-through-the-api codecommit.git-transport-after-credential-deleted-refused codecommit.git-transport-with-forged-sigv4-refused codecommit.merge-branch-tag-name-rejected codecommit.smart-http-receive-pack-push-advances-branch-tip codecommit.smart-http-receive-pack-without-valid-login-rejected codecommit.unauthenticated-branch-delete-refused
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.branch-name-is-tag-name-rejected|run#11|PublishedUrlRejected|clone_url, clone_headers = ctx.endpoint_route(
Issue-Key: codecommit.branch-protection-policy-denies-a-real-git-push-to-main|run#13|PublishedUrlRejected|clone_url, route_headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.get-blob-over-six-mib-pushed-by-git-rejected|run#17|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.get-file-on-git-pushed-file-over-six-mib-rejected|run#18|PublishedUrlRejected|url, extra = ctx.endpoint_route(created["cloneUrlHttp"])
Issue-Key: codecommit.git-branch-delete-with-credentials-removes-ref|run#10|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-clone-push-without-git-credentials-refused|run#9|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(clone_url)
Issue-Key: codecommit.git-clone-reads-api-seeded-content|run#10|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-credential-helper-clone-push-roundtrip|run#7|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-credentials-with-wrong-password-refused|run#15|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-fetch-after-api-commit-advances-local|run#9|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-push-annotated-tag-visible-via-api|run#9|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-push-deny-without-the-null-reference-guard-blocks-every-branch|run#13|PublishedUrlRejected|clone_url, route_headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-push-new-branch-appears-via-api|run#9|PublishedUrlRejected|target_url, headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-push-non-fast-forward-refused-by-the-server|run#18|PublishedUrlRejected|clone_url, route_headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-push-over-https-is-readable-through-the-api|run#19|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(clone_url)
Issue-Key: codecommit.git-transport-after-credential-deleted-refused|run#17|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.git-transport-with-forged-sigv4-refused|run#7|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(meta["cloneUrlHttp"])
Issue-Key: codecommit.merge-branch-tag-name-rejected|run#26|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(clone_url)
Issue-Key: codecommit.smart-http-receive-pack-push-advances-branch-tip|run#8|PublishedUrlRejected|base = ctx.endpoint_url(meta["cloneUrlHttp"])
Issue-Key: codecommit.smart-http-receive-pack-without-valid-login-rejected|run#9|PublishedUrlRejected|base = ctx.endpoint_url(meta["cloneUrlHttp"])
Issue-Key: codecommit.unauthenticated-branch-delete-refused|run#10|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(clone_url)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 471132eb520a51ab5f5cab978c10a41a4d5bfa3e

# CodeCommit announces a clone URL on the real AWS git-codecommit host, which is not an address the emulator answers on, so the entire git data plane (21 behavioral checks) is unreachable

> _Note: this issue was identified against the code base at commit `471132eb520a51ab5f5cab978c10a41a4d5bfa3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRepository

## Description
REOPENS 20261129T071117Z-codecommit-repositorymetadata-clone-urls-announce-the-emulator-s.md: its fix left the call refused. That report asked the shared RepositoryMetadata builder to stop composing clone URLs from the emulator's own listener and emit the literal AWS template instead; it now emits a hostname the emulator does not own, and every consumer of the announced URL is refused before a single byte of git protocol is exchanged.

Cause 1 of 1: `repositoryMetadata.cloneUrlHttp` / `cloneUrlSsh` are composed as a literal real-AWS address, `https://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>` and `ssh://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>`, for every repository, on every operation that projects RepositoryMetadata (CreateRepository, GetRepository, BatchGetRepositories, UpdateRepositoryName). The announced host is not one of the emulator's own hosts, so the URL names no endpoint the emulator serves git smart-HTTP on and cannot be used by any client of the emulator.

AWS: Smithy com.amazonaws.codecommit#CodeCommit_20150413, `RepositoryMetadata.cloneUrlHttp` — "The URL to use for cloning the repository over HTTPS."; `cloneUrlSsh` — "The URL to use for cloning the repository over SSH." The model constrains neither beyond String, so the requirement that matters here is recorded/documented behavior only: the announced clone URL is an address the service ITSELF answers git smart-HTTP on. On real AWS, `git clone <cloneUrlHttp>` with CodeCommit git credentials completes, `git push` is accepted or refused by receive-pack (non-fast-forward, branch-protection policy, missing/revoked credentials, forged SigV4), and refs pushed over that transport are then visible through the control-plane API. The fixed text of the announced value is the scheme, the host prefix `git-codecommit.`, the suffix `.amazonaws.com` and the path prefix `/v1/repos/`; the variable parts are the signing region and the repositoryName from state. In an emulator, the invariant AWS's clients actually depend on is that the announced authority is answered by the service that announced it — a literal `*.amazonaws.com` authority satisfies the textual template while violating that invariant.

Emulator: the announced value is rejected at the egress guard, which reports for every git-transport check: `simparity.published.PublishedUrlRejected: endpoint_url was given https://git-codecommit.us-west-2.amazonaws.com/v1/repos/<repositoryName> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The loopback host and the per-run port in that message are this run's listener address and are not the requirement; the defect is that the published authority belongs to real AWS and not to the emulator. Because the URL is refused before connecting, 21 checks never reach the behavior they test at all: tag-vs-branch ref refusals, branch-protection denial of a push to main, the >6 MiB GetBlob/GetFile refusals that need a git-pushed blob, branch delete over git, credential-helper clone/push round-trip, wrong-password / deleted-credential / forged-SigV4 refusals, fetch-after-API-commit, annotated-tag visibility, the null-reference-guard deny rule, new-branch visibility, non-fast-forward refusal, smart-HTTP receive-pack push, and unauthenticated branch delete.

Why: a client that does the documented thing — read `repositoryMetadata.cloneUrlHttp` and hand it to git — is sent to the real AWS endpoint instead of the emulator. Against an emulator that address is unreachable (or, worse, would leave the emulator's sandbox); nothing the client pushes or clones ever touches emulator state, and every server-side git behavior CodeCommit only exposes over that transport (tags, fast-forward checks, approval/branch policies on push, credential authentication) is unobservable. There is no API-only substitute: CodeCommit has no operation that creates a tag or performs a push.

Fix: the shared RepositoryMetadata clone-URL composition in the CodeCommit crate's state/metadata builder (used by CreateRepository, GetRepository, BatchGetRepositories and UpdateRepositoryName), together with the git smart-HTTP transport it is supposed to advertise. The composed value must name an authority the emulator itself answers on for `/v1/repos/<repositoryName>` — the emulator's own announced host and port — so a client of the emulator can reach it; satisfying the AWS textual template must not be done by emitting a hostname the emulator does not serve. If both requirements are to hold, the AWS-form host has to be one the emulator actually owns/answers for, not a literal pointer at real AWS.

Traces: the 21 codecommit checks listed in trace_ids, all failing with the same PublishedUrlRejected on the announced cloneUrlHttp. Related open issues concern the TRANSPORT behind the announced URL, not the authority announced, and do not cover this: 20261025T040000Z-codecommit-announced-clone-url-is-served-with-an-untrusted-certificate.md, 20261124T051640Z-codecommit-credential-helper-git-transport-the-announced-cloneurlhttp.md, 20261204T022059Z-codecommit-git-smart-http-push-to-the-announced.md.

## Evidence
Representative failure, `codecommit.branch-name-is-tag-name-rejected` [mismatch]:

  File "context.py", line 708, in endpoint_route
  File "context.py", line 724, in _published_target
  simparity.published.PublishedUrlRejected: endpoint_url was given https://git-codecommit.us-west-2.amazonaws.com/v1/repos/sim2real-cc-repo-eff63c6c3ade (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:34581/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The identical refusal, differing only in repository name and per-run port, is reported for all 21 checks in trace_ids (ports 33039, 33095, 34581, 35303, 36459, 36607, 36731, 36887, 37567, 39623, 39755, 39849, 39945, 40117, 41415, 41901, 42253, 42569, 43811, 45131, 46217 — per-run values, not requirements).

Expected (real AWS): `repositoryMetadata.cloneUrlHttp` is an HTTPS address the announcing service answers git smart-HTTP on under `/v1/repos/<repositoryName>`; `git clone`/`git fetch`/`git push` against it complete, and pushed refs become visible via GetBranch / GetReferences / GetCommit.

Actual (emulator): `cloneUrlHttp` = `https://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>` and `cloneUrlSsh` = `ssh://git-codecommit.<region>.amazonaws.com/v1/repos/<repositoryName>` — an authority the emulator does not own and does not serve, so the URL is unusable and the git data plane is entirely unexercised. Status of GetRepository itself is 200; the diverging values are the two clone-URL members.

## Steps to Reproduce
1. `meta = cc.create_repository(repositoryName=R)['repositoryMetadata']` against the emulator.
2. Inspect `meta['cloneUrlHttp']` and `meta['cloneUrlSsh']`: observe `https://git-codecommit.<region>.amazonaws.com/v1/repos/R` and `ssh://git-codecommit.<region>.amazonaws.com/v1/repos/R` — an authority that is not any host the emulator listens on.
3. Hand that URL to a client of the emulator (`git clone <meta['cloneUrlHttp']>`, or any harness that validates published URLs): the address does not resolve to the emulator; the behavioral harness refuses it with `PublishedUrlRejected: ... its host is not one of the emulator's own hosts`.
4. Confirm the same composition from GetRepository and BatchGetRepositories for the same repository, showing the fault is in the shared metadata builder.
5. Re-replay the 21 check ids in trace_ids; each must get past the published-URL check and complete its git clone/push against the announced URL.
