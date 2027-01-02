Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob ecr.cross-repository-blob-mount-falls-back-to-a-full-upload ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time ecr.registry-v2-blob-get-returns-the-exact-layer-bytes ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected ecr.registry-v2-nested-namespace-repository-round-trips ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob|_fetch_blob#20|AssertionError|assert dl_status == 200, f"presigned blob download for {digest} answered {dl_status!r}"
Issue-Key: ecr.cross-repository-blob-mount-falls-back-to-a-full-upload|_fetch_blob#22|AssertionError|assert dl_status == 200, f"presigned blob download for {digest} answered {dl_status!r}"
Issue-Key: ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere|_fetch_blob#23|AssertionError|assert dl_status == 200, f"presigned blob download for {digest} answered {dl_status!r}"
Issue-Key: ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable|_fetch_blob#35|AssertionError|assert dl_status == 200, f"presigned blob download for {digest} answered {dl_status!r}"
Issue-Key: ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull|_fetch_blob#42|AssertionError|assert dl_status == 200, f"presigned blob download for {digest} answered {dl_status!r}"
Issue-Key: ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time|_real_pull#11|AssertionError|assert d_status == 200, f"the presigned blob URL returned {d_status!r}: {blob[:200]!r}"
Issue-Key: ecr.registry-v2-blob-get-returns-the-exact-layer-bytes|run#20|AssertionError|assert dl_status == 200, (
Issue-Key: ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected|run#33|AssertionError|assert s3_status == 200, f"presigned S3 GET returned {s3_status}, expected 200"
Issue-Key: ecr.registry-v2-nested-namespace-repository-round-trips|run#43|AssertionError|assert dl_status == 200, f"the presigned layer download answered {dl_status!r}"
Issue-Key: ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works|run#22|AssertionError|assert _sha256_digest(baseline_blob) == layer_digest, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 29c5ade93056e2e6bb48d1f499d885ecdd37e258

# ecr: the presigned blob-download URL the registry v2 blob GET redirects to is unserved — following the 307 Location answers HTTP 404 with the listener's plain-text root notice, so no layer or config blob can ever be downloaded

> _Note: this issue was identified against the code base at commit `29c5ade93056e2e6bb48d1f499d885ecdd37e258`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDownloadUrlForLayer

## Description
REOPENS 20261217T001232Z-ecr-the-oci-distribution-registry-v2-endpoint-refuses.md: its fix left the call refused. That issue's blob cause was "the registry v2 endpoint serves blob GETs inline instead of redirecting"; it is marked fixed and GET /v2/<name>/blobs/<digest> now does answer 307 with a Location that carries an X-Amz-Signature query parameter — but the URL that Location names is not served at all, so the download that the redirect exists to enable is now refused 404 instead of returning the blob.

Cause 1 of 1: the presigned blob-download URL minted for a layer/config descriptor is never routed. The 307 from GET /v2/<name>/blobs/sha256:<hex> is well-formed (status 307, Location is an http(s) URL with a netloc and a SigV4 X-Amz-Signature query parameter — both of those assertions pass), but a credential-free GET of that Location answers HTTP 404 with the plain-text body "This address serves the registry API of this registry.\n" — the registry listener's generic root notice, i.e. the response of an unmatched route rather than of an object handler. The same 404 is observed whether the blob was pushed through the ECR API (InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload), through the registry v2 chunked upload (POST/PATCH/PUT ?digest=), or materialised by a pull-through cache, and in a nested-namespace repository ("a/b/c"). One check follows the redirect without asserting status first and therefore reports the consequence instead: the body it gets back does not hash to the requested digest.

Failing checks for this cause: ecr.registry-v2-blob-get-returns-the-exact-layer-bytes; ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected; ecr.registry-v2-nested-namespace-repository-round-trips; ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob; ecr.cross-repository-blob-mount-falls-back-to-a-full-upload; ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere; ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable; ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull; ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time; ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works.

AWS: GET /v2/<name>/blobs/<digest> on an ECR registry answers 307 Temporary Redirect with a Location naming a presigned object URL, and a GET of that URL WITHOUT an Authorization header answers HTTP 200 with exactly the stored blob bytes — the body hashes to the requested digest, its length equals the descriptor's declared size, and Content-Type is application/octet-stream (recorded behavior; the redirect-then-fetch contract is what the cited fixed issue recorded and was fixed against). The AWS-API analogue is modeled in com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921: GetDownloadUrlForLayer(repositoryName required @length 2-256 @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$, layerDigest required @pattern ^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$) -> downloadUrl:Url + layerDigest, errors LayersNotFoundException 400, LayerInaccessibleException 400, RepositoryNotFoundException 400, InvalidParameterException 400, UnableToGetUpstreamLayerException 400, ServerException 500. A downloadUrl AWS hands out is a URL that serves the layer; a blob the registry does not hold is a modeled refusal (LayersNotFoundException / distribution error document with a `code` member), never a route miss answered as plain text.

Emulator: the push path and the manifest path work — CompleteLayerUpload/PutImage succeed and GET /v2/<name>/manifests/<tag> returns 200 with byte-identical manifest bytes — and the blob GET returns 307 with a signed-looking Location. Following that Location returns HTTP 404 and the body b'This address serves the registry API of this registry.\n'. Reported as: "the presigned blob URL returned 404: b'This address serves the registry API of this registry.\n'" (ecr.registry-v2-blob-get-returns-the-exact-layer-bytes, ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time), "presigned blob download for sha256:<hex> answered 404" (the five _fetch_blob checks), "presigned S3 GET returned 404, expected 200" (ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected), and "the baseline blob does not hash to its digest" (ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works, which follows the Location before checking status and so hashes the notice body). The fixed text of the divergence is the 404 status and that plain-text body; the host, port, repository name and digest in those lines are per-run values.

Why: a pull that cannot fetch its blobs is not a pull. Every client that does what the ECR docs say — `docker login` at proxyEndpoint, then `docker pull <repositoryUri>:<tag>` — gets the manifest, gets the 307, and then fails on the first descriptor, so docker/containerd/skopeo/crane/oras, and any ECS task or Lambda function launching from an emulated image, can never consume an image from this registry. Nothing downstream of a successful blob download can be observed either: blob identity after concurrent same-digest uploads, cross-repository mount fallback, blob survival after a force-delete of another repository, digest pullability after an immutable-tag repush rejection, pull-through-cache hydration, pull-time recording, and the repository-policy Deny positive control all depend on actually receiving the bytes. A client also cannot distinguish "this registry has no such blob" from "this is not a registry endpoint", because the plain-text 404 carries no registry error document and no error code.

Fix: the object-serving route for the presigned download URL that the registry v2 blob-GET handler and GetDownloadUrlForLayer compose — the URL minted in the 307 Location / downloadUrl must be a path the emulator actually serves, answering 200 with the stored blob bytes and Content-Type application/octet-stream to a request carrying no Authorization header — together with that listener's fallback serializer, which must answer an unmatched or unknown /v2 resource with the registry error document (JSON with a `code` member) instead of the plain-text root notice.

Related open issue that does NOT cover these checks: 20270102T104800Z-cloudwatch-ecr-the-registry-v2-blob-get-is.md describes the blob GET itself answering 404 with no Location for check cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls; here the blob GET answers 307 correctly and the failure has moved to the redirect TARGET, and that issue carries none of the ten ecr check ids listed above.

Traces: the ten failing ecr checks listed above; representative assertions quoted under Evidence.

## Evidence
Expected (AWS): GET <proxyEndpoint>/v2/<repositoryName>/blobs/sha256:<hex> with Authorization: Basic <authorizationToken> -> 307 with Location naming a presigned object URL; GET of that Location with NO Authorization header -> HTTP 200, Content-Type application/octet-stream, body whose sha256 equals the requested digest and whose length equals the manifest descriptor's `size` (and which gunzips to the uploaded tar for a rootfs layer).

Actual (emulator): the 307 and its Location are correct (scheme+netloc present, X-Amz-Signature present in the query), but GET of that Location -> HTTP 404 with body b'This address serves the registry API of this registry.\n'.
Raised as:
- ecr.registry-v2-blob-get-returns-the-exact-layer-bytes: AssertionError: the presigned blob URL returned 404: b'This address serves the registry API of this registry.\n'
- ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time: AssertionError: the presigned blob URL returned 404: b'This address serves the registry API of this registry.\n'
- ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected: AssertionError: presigned S3 GET returned 404, expected 200
- ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob / ecr.cross-repository-blob-mount-falls-back-to-a-full-upload / ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere / ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable / ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull: AssertionError: presigned blob download for sha256:<hex> answered 404 (raised from _fetch_blob, immediately after its `assert status == 307` on the blob GET passed)
- ecr.registry-v2-nested-namespace-repository-round-trips: AssertionError: the presigned layer download answered 404
- ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works: AssertionError: the baseline blob does not hash to its digest: 'sha256:<hex>' (this check follows the Location before asserting its status, so it hashes the 404 notice body)

Fixed text of the divergence: HTTP status 404 where AWS serves 200 with the blob, and a plain-text body that is neither the blob nor a registry error document carrying a `code` member. Host, port, repository name, digest and signature values are per-run.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ECR CreateRepository, then push a minimal schema-2 image: InitiateLayerUpload / UploadLayerPart / CompleteLayerUpload for one gzip(tar) layer blob and one image-config blob, then PutImage with imageTag v1.
3. GetAuthorizationToken; take authorizationData[0].proxyEndpoint and authorizationToken.
4. GET <proxyEndpoint>/v2/<repo>/manifests/v1 with Authorization: Basic <token> and Accept: application/vnd.docker.distribution.manifest.v2+json. Observe 200 and the exact manifest bytes (so the announced authority is routed).
5. GET <proxyEndpoint>/v2/<repo>/blobs/<layerDigest> with the same Basic credential, WITHOUT following redirects. Observe 307 and a Location carrying X-Amz-Signature.
6. GET that Location with NO Authorization header.
   Expected: 200, Content-Type application/octet-stream, body hashing to <layerDigest> and of the descriptor's declared length.
   Actual: HTTP 404, body b'This address serves the registry API of this registry.\n'.
7. Repeat step 5-6 for a blob pushed via the registry v2 chunked upload (POST /v2/<repo>/blobs/uploads/, PATCH chunks, PUT ?digest=) and for a repository whose name has embedded '/' segments: same 404.
8. Also call GetDownloadUrlForLayer(repositoryName=<repo>, layerDigest=<layerDigest>) and GET the returned downloadUrl with no credentials: same 404.
9. Replay the ten ecr checks in trace_ids to confirm.
