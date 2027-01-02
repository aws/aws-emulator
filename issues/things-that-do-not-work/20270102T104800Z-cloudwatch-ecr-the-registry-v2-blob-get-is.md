Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls
Issue-Key: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls|_get#10|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 0790260f2b3e8d55d6f4b455b53d6266ca08134c

# cloudwatch__ecr: the registry v2 blob GET is unrouted and answers 404 with the listener's plain-text root notice, so no image pull can complete and AWS/ECR RepositoryPullCount is never driven

> _Note: this issue was identified against the code base at commit `0790260f2b3e8d55d6f4b455b53d6266ca08134c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDownloadUrlForLayer

## Description
REOPENS 20261217T001232Z-ecr-the-oci-distribution-registry-v2-endpoint-refuses.md: its fix left the call refused. That issue's Cause 5 was "blob GET serves the bytes inline with 200 instead of a 307 redirect"; it is marked fixed, but GET /v2/<name>/blobs/<digest> now answers HTTP 404 instead of serving the blob at all.

Cause 1 of 1: on the registry authority the emulator announces and now routes (GET /v2/<name>/manifests/<tag> on that same authority answers 200 with the exact manifest bytes), the blob route is not wired: GET /v2/<name>/blobs/sha256:<hex> falls through to the listener's root handler and is answered HTTP 404 with the plain-text body "This address serves the registry API of this registry.\n".

Failing check for this cause: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls.

AWS: GET /v2/<name>/blobs/<digest> on the ECR registry answers 307 Temporary Redirect with a Location header naming a presigned object URL, and following that URL yields exactly the pushed blob bytes with a Content-Length equal to the size the manifest declares for that descriptor (recorded behavior; this is the contract the cited fixed issue recorded and was fixed against). The AWS-API analogue is modeled in com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921: GetDownloadUrlForLayer(repositoryName required @length 2-256 @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$, layerDigest required @pattern ^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$) -> downloadUrl + layerDigest, with errors LayersNotFoundException 400, LayerInaccessibleException 400, RepositoryNotFoundException 400, InvalidParameterException 400, UnableToGetUpstreamLayerException 400, ServerException 500 — i.e. a blob the registry does not hold is a modeled refusal, never a route miss. A /v2 refusal on AWS is the registry's own error document, not a plain-text notice from the listener. Because each completed pull (manifest + every blob it references) is what AWS meters, ECR publishes AWS/ECR RepositoryPullCount under the RepositoryName dimension alone for the pulled repository and publishes nothing for an identically pushed repository that is never pulled from.

Emulator: the manifest GET of the just-pushed tag succeeds (HTTP 200, body byte-identical to what PutImage was given), then the very first descriptor fetch — GET <proxyEndpoint>/v2/<repository>/blobs/sha256:<hex> with the Basic credential from GetAuthorizationToken — returns HTTP 404 and the body b'This address serves the registry API of this registry.\n'. That body is the registry listener's generic root notice: it is not JSON, carries no registry error code (no BLOB_UNKNOWN/UNAUTHORIZED document), and is the response of an unmatched route rather than of the blob handler. No Location header and no bytes are served.

Why: a pull that cannot fetch its blobs is not a pull. Every client that does what the ECR docs say — `docker login` at proxyEndpoint, then `docker pull <repositoryUri>:<tag>` — gets the manifest and then fails on the first layer, so no image can be consumed from the emulated registry by docker/containerd/skopeo/crane/oras or by any ECS/Lambda image launch. A client also cannot distinguish "this registry has no such blob" from "this is not a registry endpoint", because the plain-text 404 carries no error code. Downstream, the data-plane-derived ECR telemetry is unobservable: AWS/ECR RepositoryPullCount can never reach the pull count (the check drives 6 complete pulls and expects Sum 6 under Dimensions=[{RepositoryName}] with a CloudWatch StandardUnit, plus no datapoint at all for the never-pulled twin repository), because no pull ever completes.

Fix: the registry v2 blob-GET route in the ECR registry listener (the handler that should answer with the presigned download URL GetDownloadUrlForLayer composes) — the /v2/<name>/blobs/<digest> path must be routed on the same authority that already serves /v2/<name>/manifests/<reference> — together with that listener's fallback serializer, which must answer an unmatched or unknown /v2 resource with the registry error document rather than the plain-text root notice; and the pull-metering hook that publishes AWS/ECR RepositoryPullCount once per completed pull under the RepositoryName dimension.

Related open issues that do NOT cover this: 20270102T014647Z-cloudwatch-ecr-getauthorizationtoken-announces-proxyendpoint-on-registryid-dkr.md carries this same check's id but was filed for an UNDIALABLE proxyEndpoint host; the announced authority now routes (the manifest GET returns 200), and the failure has moved to the unrouted blob path, which that issue does not describe. 20270102T092034Z-ecr-3-causes-getauthorizationtoken-announces-proxyendpoint-on-an.md and 20261213T235953Z-ecr-a-20-mib-chunked-patch-to-a.md concern the announced host and a 413 on a 20 MiB PATCH respectively, not a 404 on blob GET.

Traces: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls.

## Evidence
Expected: GET <proxyEndpoint>/v2/<repositoryName>/blobs/sha256:<hex> with Authorization: Basic <authorizationToken> answers 307 with a Location naming a presigned object URL whose body is the exact blob bytes (len(body) == the manifest descriptor's `size`), so a complete pull (manifest + config blob + layer blob) succeeds; after 6 such pulls, GetMetricStatistics(Namespace='AWS/ECR', MetricName='RepositoryPullCount', Dimensions=[{'Name':'RepositoryName','Value':<pulled repo>}], Period=60, Statistics=['Sum',...]) settles at Sum 6 with a single CloudWatch StandardUnit and ListMetrics reports the dimension set ('RepositoryName',) only, while the identically pushed but never-pulled twin repository has no datapoint.

Actual: AssertionError "Docker Registry v2 GET https://<registry authority>/v2/<repository>/blobs/sha256:<hex> failed: HTTP 404 b'This address serves the registry API of this registry.\n'" raised from the blob loop of the pull (the preceding manifest GET returned 200). Fixed text of the divergence: status 404 where AWS serves the blob, and a plain-text body that is neither the blob nor a registry error document with a code member; the host, port, repository name and digest in that line are per-run values. No RepositoryPullCount assertion is ever reached.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ECR CreateRepository for two repositories; push a minimal schema-2 image (one config blob, one layer blob, tag v1) to each via InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload + PutImage.
3. GetAuthorizationToken and take authorizationData[0].proxyEndpoint and authorizationToken.
4. GET <proxyEndpoint>/v2/<repo>/manifests/v1 with Authorization: Basic <token> and Accept: application/vnd.docker.distribution.manifest.v2+json.
   Observe HTTP 200 and the manifest body (so the announced authority is routed).
5. For the manifest's config descriptor, GET <proxyEndpoint>/v2/<repo>/blobs/<digest> with the same credential.
   Expected: 307 to a presigned URL that serves the blob bytes (descriptor `size` bytes).
   Actual: HTTP 404 with body b'This address serves the registry API of this registry.\n'.
6. Repeat the complete pull 6 times, then read AWS/ECR RepositoryPullCount for Dimensions=[{RepositoryName: <pulled repo>}] over the last 25 minutes with Period=60: expected Sum 6 and no datapoint for the never-pulled twin.
7. Replay cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls to confirm.
