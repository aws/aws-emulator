Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__lambda.lambda-rejects-an-oci-image-index-and-runs-its-platform-child
Issue-Key: ecr__lambda.lambda-rejects-an-oci-image-index-and-runs-its-platform-child|run#10|AssertionError|assert problem is None, f"GetAuthorizationToken names proxyEndpoint {published!r}: {problem}"
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4fb64ab8b8753ab014a8dae185579d096a2eb33c

# ecr__lambda: GetAuthorizationToken names proxyEndpoint on an unserved <registryId>.dkr.ecr.<region>.localhost:<port> host, so an OCI image index can never be pushed and Lambda's index-vs-platform-child behavior is unreachable

> _Note: this issue was identified against the code base at commit `4fb64ab8b8753ab014a8dae185579d096a2eb33c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: ECR GetAuthorizationToken announces a registry endpoint on a host the emulator does not answer on, so the image push this scenario depends on cannot be made and Lambda's handling of an OCI image index (refuse the index, run its platform-specific child) is never exercised.

AWS: Smithy (com.amazonaws.ecr) AuthorizationData.proxyEndpoint -> ProxyEndpoint, documented as "The registry URL to use for this authorization token in a docker login command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com". On AWS that authority resolves and serves the registry v2 API, so a client can `docker login` to it with the Basic credentials decoded from authorizationToken and push an OCI image index plus its per-platform children; Lambda's CreateFunction/Invoke then refuses the multi-platform index and runs the child matching the function architecture. The requirement is the invariant, not a literal host: the authority the emulator announces must be one it actually serves, and the /v2/<repository path> under it must route.

Emulator: GetAuthorizationToken returns proxyEndpoint "https://<12-digit registryId>.dkr.ecr.<region>.localhost:<ephemeral port>" while the emulator is reached on 127.0.0.1:<its own port>. Nothing serves the announced name, so the check fails at the first use of the published value: `AssertionError: GetAuthorizationToken names proxyEndpoint 'https://<registryId>.dkr.ecr.<region>.localhost:<port>': the emulator published https://<registryId>.dkr.ecr.<region>.localhost:<port>: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. (registryId, host and ports are per-run values; the defect is that the announced authority is not one the emulator serves.)

Why: a client that follows the ECR documentation — log in to proxyEndpoint, push the image, point a container-image Lambda function at it — cannot reach the registry at all, so no container-image function can be built from a pushed artifact and the index/child selection contract is unusable even though every control-plane call answers 200.

Fix: the ECR handler that builds AuthorizationData.proxyEndpoint, together with the registry-host helper shared with the registry v2 listener, must publish the address the emulator actually serves the registry on, and that address must route the /v2/... paths. Related open issues name the same root cause under other service headings and do NOT cover this check: 20270102T041540Z-cloudformation-ecr-ecr-getauthorizationtoken-publishes-proxyendpoint-on-an.md, 20270102T014647Z-cloudwatch-ecr-getauthorizationtoken-announces-proxyendpoint-on-registryid-dkr.md, 20270102T030844Z-cloudformation-ecr-lambda-sqs-ecr-getauthorizationtoken-announces-proxyendpoint.md, 20270102T005941Z-sagemaker-image-version-lifecycle-is-blocked-by-ecr.md. A fix to the shared host derivation should close them together, but this check must be re-replayed to confirm.

Traces: ecr__lambda.lambda-rejects-an-oci-image-index-and-runs-its-platform-child (mismatch).

## Evidence
Expected: authorizationData[0].proxyEndpoint is a registry URL the emulator answers on (AWS form https://<aws_account_id>.dkr.ecr.<region>.amazonaws.com), so the OCI image index and its amd64/arm64 children can be pushed under it and a container-image Lambda function created from the resulting image URI refuses the index while running the platform child.
Actual: `AssertionError: GetAuthorizationToken names proxyEndpoint 'https://000000000000.dkr.ecr.us-west-2.localhost:37203': the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:37203: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40275/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener` (registryId/host/ports are per-run; the announced host is served by nothing). No push is attempted, so the index-vs-child assertions never run.

## Steps to Reproduce
1. ecr:CreateRepository for the image repository.
2. ecr:GetAuthorizationToken and read authorizationData[0].proxyEndpoint plus authorizationToken.
3. Take proxyEndpoint verbatim as the registry base and push an OCI image index with per-platform children to <proxyEndpoint>/v2/<name>/ using the Basic credentials decoded from authorizationToken.
4. Observe the announced host is <registryId>.dkr.ecr.<region>.localhost:<port>, which the emulator does not serve (it answers on 127.0.0.1:<its port>): the push never reaches a registry, so lambda:CreateFunction over the index URI and the subsequent refuse-index / run-platform-child assertions can never be reached.
Replay: ecr__lambda.lambda-rejects-an-oci-image-index-and-runs-its-platform-child
