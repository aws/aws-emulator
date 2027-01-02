Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository ecr.cross-repository-blob-mount-falls-back-to-a-full-upload ecr.e2e-pull-through-cache-validate-and-use ecr.ecr-docker-registry-api-round-trip ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere ecr.get-authorization-token-ttl-expiry ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length ecr.registry-v2-basic-credential-under-a-username-other-than-aws-rejected ecr.registry-v2-blob-get-returns-the-exact-layer-bytes ecr.registry-v2-cancelled-upload-session-is-dead-and-leaves-no-blob ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected ecr.registry-v2-image-index-accept-negotiation-and-child-sizes ecr.registry-v2-manifest-delete-by-digest-removes-only-that-image ecr.registry-v2-manifest-get-serves-the-pushed-manifest-byte-identically ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body ecr.registry-v2-nested-namespace-repository-round-trips ecr.registry-v2-push-is-visible-through-the-aws-api ecr.registry-v2-request-without-credentials-rejected-authenticated-request-succeeds ecr.registry-v2-root-on-the-published-proxy-endpoint-answers-the-basic-token ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository ecr.repository-name-led-by-a-digit-is-created-and-serves-registry-pulls ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works ecr.deploy-registry-scanning-configuration-enforced ecr.pull-through-cache-rule-create-defaults-and-describe-pagination
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository|run#10|PublishedUrlRejected|registry = ctx.endpoint_url(auth["proxyEndpoint"]).rstrip("/")
Issue-Key: ecr.cross-repository-blob-mount-falls-back-to-a-full-upload|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.e2e-pull-through-cache-validate-and-use|_trigger_upstream_manifest_pull#12|PublishedUrlRejected|url = f"{ctx.endpoint_url(proxy_endpoint)}/v2/{repo_path}/manifests/{tag}"
Issue-Key: ecr.ecr-docker-registry-api-round-trip|run#8|PublishedUrlRejected|registry = ctx.endpoint_url(proxy_endpoint).rstrip("/")
Issue-Key: ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.get-authorization-token-ttl-expiry|_ping_registry#20|PublishedUrlRejected|url = ctx.endpoint_url(proxy_endpoint.rstrip("/")) + "/v2/"
Issue-Key: ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length|run#6|AssertionError|assert not (p := ctx.published_url_mismatch(auth["proxyEndpoint"])), p
Issue-Key: ecr.registry-v2-basic-credential-under-a-username-other-than-aws-rejected|run#10|AssertionError|assert not (p := ctx.published_url_mismatch(auth["proxyEndpoint"])), p
Issue-Key: ecr.registry-v2-blob-get-returns-the-exact-layer-bytes|run#11|PublishedUrlRejected|registry = ctx.endpoint_url(proxy.rstrip("/"))
Issue-Key: ecr.registry-v2-cancelled-upload-session-is-dead-and-leaves-no-blob|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected|run#6|PublishedUrlRejected|base = ctx.endpoint_url(base)
Issue-Key: ecr.registry-v2-image-index-accept-negotiation-and-child-sizes|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-manifest-delete-by-digest-removes-only-that-image|run#9|AssertionError|assert not (p := ctx.published_url_mismatch(auth["proxyEndpoint"])), p
Issue-Key: ecr.registry-v2-manifest-get-serves-the-pushed-manifest-byte-identically|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-nested-namespace-repository-round-trips|run#8|PublishedUrlRejected|registry = ctx.endpoint_url(auth_data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-push-is-visible-through-the-aws-api|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-request-without-credentials-rejected-authenticated-request-succeeds|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.registry-v2-root-on-the-published-proxy-endpoint-answers-the-basic-token|run#3|AssertionError|assert not (p := ctx.published_url_mismatch(auth["proxyEndpoint"])), p
Issue-Key: ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.repository-name-led-by-a-digit-is-created-and-serves-registry-pulls|run#18|AssertionError|assert not (p := ctx.published_url_mismatch(auth["proxyEndpoint"])), p
Issue-Key: ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works|_registry_host#2|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/"))
Issue-Key: ecr.deploy-registry-scanning-configuration-enforced|run#11|AssertionError|assert scan_status == expected, f"expected imageScanStatus {expected!r}, got {scan_status!r}"
Issue-Key: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination|run#7|AssertionError|assert "upstreamRegistry" not in created, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4fb64ab8b8753ab014a8dae185579d096a2eb33c

# ecr: 3 causes — GetAuthorizationToken announces proxyEndpoint on an unserved <registryId>.dkr.ecr.<region>.localhost:<port> host (whole registry v2 data plane unreachable), an unsupported-image scan description is reworded, and CreatePullThroughCacheRule echoes an upstreamRegistry the request never supplied

> _Note: this issue was identified against the code base at commit `4fb64ab8b8753ab014a8dae185579d096a2eb33c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Three net-new root causes in the ECR emulator, all grounded in failing behavioral checks of the `ecr` suite.

=== Cause 1 of 3: GetAuthorizationToken publishes a registry endpoint the emulator does not serve, so the OCI/Docker Registry v2 data plane is unreachable ===

AWS: Smithy (com.amazonaws.ecr) AuthorizationData.proxyEndpoint -> ProxyEndpoint, documented as "The registry URL to use for this authorization token in a docker login command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com". On AWS that authority resolves and answers the registry API (GET /v2/, POST /v2/<name>/blobs/uploads/, PATCH/PUT of an upload session, GET/PUT/DELETE /v2/<name>/manifests/<ref>, GET /v2/<name>/tags/list) using the Basic credentials decoded from authorizationData[0].authorizationToken (user:password, user fixed as `AWS`). The requirement is the invariant, not a literal host: the authority the emulator announces must be one the emulator itself answers on — its own host:port, or a per-resource listener it serves — and the /v2/<repository path> under it must route.

Emulator: GetAuthorizationToken returns proxyEndpoint "https://<12-digit registryId>.dkr.ecr.<region>.localhost:<ephemeral port>" while the emulator is actually reached on 127.0.0.1:<its own port>. That announced host is served by nothing, so the harness refuses the published URL before any registry request leaves: `simparity.published.PublishedUrlRejected: endpoint_url was given https://<registryId>.dkr.ecr.<region>.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. Checks that assert on the published value directly fail with `AssertionError: the emulator published https://<registryId>.dkr.ecr.<region>.localhost:<port>: its host is not one of the emulator's own hosts ...`. (Host, registryId and port are per-run values; the defect is that the announced authority is not one the emulator serves.)

Why: a client that does exactly what the ECR documentation prescribes — `docker login` to proxyEndpoint, then push/pull — cannot reach the registry at all. Every blob upload (monolithic, chunked, cross-repository mount, cancelled session), every manifest PUT/GET/DELETE, tag listing, image-index Accept negotiation, pull-through-cache first pull, immutable-tag re-push refusal, repository-policy deny on a pull, and every AWS-API assertion that is only observable after a push is unexercisable, even though all control-plane calls answer 200.

Fix: the ECR handler that builds AuthorizationData.proxyEndpoint, and the registry-host helper it shares with the registry v2 listener, must publish the address the emulator actually serves this registry on, and that address must route the /v2/... paths for the repository. Related open issues name the same root cause under other service headings and do NOT cover these `ecr` checks: 20270102T041540Z-cloudformation-ecr-ecr-getauthorizationtoken-publishes-proxyendpoint-on-an.md, 20270102T014647Z-cloudwatch-ecr-getauthorizationtoken-announces-proxyendpoint-on-registryid-dkr.md, 20270102T014647Z-cloudwatch-ecr-ecs-getauthorizationtoken-announces-proxyendpoint-on-an.md, 20270102T030844Z-cloudformation-ecr-lambda-sqs-ecr-getauthorizationtoken-announces-proxyendpoint.md, 20270102T005941Z-sagemaker-image-version-lifecycle-is-blocked-by-ecr.md; the repositoryUri variants (20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md, 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md) are the same host-derivation helper seen from the control plane. Fixing the shared derivation should close them together, but the checks listed here must be re-replayed to confirm.

Traces (27 failing checks): ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob, ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository, ecr.cross-repository-blob-mount-falls-back-to-a-full-upload, ecr.e2e-pull-through-cache-validate-and-use, ecr.ecr-docker-registry-api-round-trip, ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere, ecr.get-authorization-token-ttl-expiry, ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable, ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull, ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time, ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length, ecr.registry-v2-basic-credential-under-a-username-other-than-aws-rejected, ecr.registry-v2-blob-get-returns-the-exact-layer-bytes, ecr.registry-v2-cancelled-upload-session-is-dead-and-leaves-no-blob, ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected, ecr.registry-v2-image-index-accept-negotiation-and-child-sizes, ecr.registry-v2-manifest-delete-by-digest-removes-only-that-image, ecr.registry-v2-manifest-get-serves-the-pushed-manifest-byte-identically, ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body, ecr.registry-v2-nested-namespace-repository-round-trips, ecr.registry-v2-push-is-visible-through-the-aws-api, ecr.registry-v2-request-without-credentials-rejected-authenticated-request-succeeds, ecr.registry-v2-root-on-the-published-proxy-endpoint-answers-the-basic-token, ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag, ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository, ecr.repository-name-led-by-a-digit-is-created-and-serves-registry-pulls, ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works.

=== Cause 2 of 3: the FAILED image-scan description for an image whose OS/package manager cannot be scanned is reworded ===

AWS: Smithy (com.amazonaws.ecr) ImageScanStatus.status -> ScanStatus (enum) and ImageScanStatus.description -> ScanStatusDescription ("The description of the image scan status"); the model does not enumerate the description text, so this is recorded behavior only. When ECR basic scanning cannot scan an image because its base layers expose no supported operating system or package manager, DescribeImages/DescribeImageScanFindings report imageScanStatus.status = "FAILED" with description "UnsupportedImageError: The operating system and/or package manager are not supported." — the whole string is fixed text for this error class (`UnsupportedImageError: ` prefix plus that sentence); it carries no values from the request or from emulator state.

Emulator: the same push, against a registry scanning configuration that selects the repository, yields status "FAILED" with description "UnsupportedImageError: The image is not supported." — the correct error class prefix but a different, shorter sentence.

Why: clients and operators branch on, log and surface this description verbatim (it is the only thing distinguishing "nothing scannable in this image" from other scan failures). Tooling that matches the documented sentence — dashboards, scan-gating CI steps, suppression lists keyed on the unsupported-OS text — sees an unknown description and treats the scan failure as an unclassified error.

Fix: the ECR image-scan state transition (the component that stamps ImageScanStatus when a scanOnPush/registry-scanning-configuration scan cannot classify the image) must emit AWS's sentence for the UnsupportedImageError class.

Traces: ecr.deploy-registry-scanning-configuration-enforced (mismatch).

=== Cause 3 of 3: CreatePullThroughCacheRule echoes an upstreamRegistry value the request never supplied ===

AWS: Smithy (com.amazonaws.ecr) CreatePullThroughCacheRuleRequest.upstreamRegistry -> UpstreamRegistry (optional enum: ecr, ecr-public, ecr-public-premium, quay, k8s, docker-hub, github-container-registry, azure-container-registry, gitlab-container-registry, chainguard) and CreatePullThroughCacheRuleResponse.upstreamRegistry -> the same optional enum. When a rule is created with only ecrRepositoryPrefix and upstreamRegistryUrl, AWS returns no upstreamRegistry member at all: the response echoes what the request set (prefix, upstreamRegistryUrl, registryId, createdAt, and upstreamRepositoryPrefix only when supplied), and does not infer the enum from the URL.

Emulator: CreatePullThroughCacheRule for upstreamRegistryUrl "registry.k8s.io" with no upstreamRegistry in the request returns the member anyway, derived from the URL — the response body carries upstreamRegistry = "k8s" alongside ecrRepositoryPrefix/upstreamRegistryUrl/createdAt/registryId. The check asserts the key is absent and fails: `AssertionError: expected no upstreamRegistry key on Create when none was given`.

Why: an added, server-inferred member changes the response representation. Clients that round-trip the create response into a later Create/Update, diff Describe output against the create result, or assert on the exact key set (SDK response-shape snapshots, CDK/Terraform-style drift detection) see a field that AWS never sets, and a consumer reading upstreamRegistry as "the value I chose" gets a value it did not choose. The same inference also pollutes DescribePullThroughCacheRules — see open issue 20261103T040949Z-ecr-control-plane-representation-diverges-describerepositories-deduplicates-repeated.md, which owns a different check and does NOT cover this one.

Fix: the CreatePullThroughCacheRule handler's response serializer (and the state it stores for the rule) must leave upstreamRegistry unset when the request omitted it, instead of inferring it from upstreamRegistryUrl.

Traces: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination (mismatch).

## Evidence
Cause 1 — Expected: authorizationData[0].proxyEndpoint is a registry URL the emulator answers on (AWS form: https://<aws_account_id>.dkr.ecr.<region>.amazonaws.com), so that `GET <proxyEndpoint>/v2/` with the Basic credentials from authorizationToken returns 200 and the blob/manifest/tag paths under it route.
Actual: proxyEndpoint = "https://000000000000.dkr.ecr.us-west-2.localhost:40733" while the emulator is reached on 127.0.0.1:40191 (values are per-run). The harness refuses the published URL: `simparity.published.PublishedUrlRejected: endpoint_url was given https://000000000000.dkr.ecr.us-west-2.localhost:40733 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40191/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. Direct-assertion variants report `AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:39145: its host is not one of the emulator's own hosts ...`. No registry request is ever issued, so the rest of each check is unexercised.

Cause 2 — Expected imageScanStatus {'status': 'FAILED', 'description': 'UnsupportedImageError: The operating system and/or package manager are not supported.'}
Actual   imageScanStatus {'status': 'FAILED', 'description': 'UnsupportedImageError: The image is not supported.'}
(from check_ecr_deploy_registry_scanning_configuration_enforced.py line 61). Fixed text for the class is the entire string; no part of it is request- or state-derived.

Cause 3 — Expected: CreatePullThroughCacheRule(ecrRepositoryPrefix=<prefix>, upstreamRegistryUrl='registry.k8s.io') returns a body with ecrRepositoryPrefix, upstreamRegistryUrl, registryId and createdAt and NO upstreamRegistry member.
Actual: the body also carries 'upstreamRegistry': 'k8s' — `AssertionError: expected no upstreamRegistry key on Create when none was given, got {'ecrRepositoryPrefix': '<prefix>', 'upstreamRegistryUrl': 'registry.k8s.io', 'createdAt': <ts>, 'registryId': '000000000000', 'upstreamRegistry': 'k8s', ...}` (HTTP 200; prefix/timestamp/registryId are per-run values).

## Steps to Reproduce
Cause 1:
1. ecr:CreateRepository for any repository name.
2. ecr:GetAuthorizationToken and read authorizationData[0].proxyEndpoint and authorizationToken.
3. Take proxyEndpoint verbatim as the registry base and issue `GET <proxyEndpoint>/v2/` with `Authorization: Basic <authorizationToken>`, then `POST <proxyEndpoint>/v2/<name>/blobs/uploads/`.
4. Observe the announced host is <registryId>.dkr.ecr.<region>.localhost:<port>, which the emulator does not serve (it answers on 127.0.0.1:<its port>): the request never reaches a registry, so no blob upload, manifest PUT/GET/DELETE, tag list, cross-repo mount, cancelled-session or policy-deny-on-pull behavior can be exercised.
Replay: the 27 ecr.* check ids listed under Cause 1.

Cause 2:
1. Put a registry scanning configuration (BASIC, scanOnPush) whose rule selects the repository prefix — e.g. via the AWS::ECR::RegistryScanningConfiguration stack the check deploys.
2. Push an image whose layers expose no supported operating system or package manager.
3. Poll ecr:DescribeImages (or DescribeImageScanFindings) until imageScanStatus.status is terminal.
4. Observe description 'UnsupportedImageError: The image is not supported.' instead of AWS's 'UnsupportedImageError: The operating system and/or package manager are not supported.'
Replay: ecr.deploy-registry-scanning-configuration-enforced

Cause 3:
1. Call ecr:CreatePullThroughCacheRule with ONLY ecrRepositoryPrefix and upstreamRegistryUrl='registry.k8s.io' (no upstreamRegistry, no upstreamRepositoryPrefix).
2. Inspect the response key set.
3. Observe an inferred 'upstreamRegistry': 'k8s' member that AWS does not return when the request omitted it.
Replay: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination
