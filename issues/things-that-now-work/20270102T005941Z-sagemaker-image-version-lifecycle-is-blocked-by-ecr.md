Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.image-version-create-delete-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.image-version-create-delete-lifecycle|_push_minimal_base_image#7|PublishedUrlRejected|base = ctx.endpoint_url(data["proxyEndpoint"]).rstrip("/")
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 0cbd2dba7342fed095966d7103c7967cb153d699

# sagemaker image-version lifecycle is blocked by ECR GetAuthorizationToken publishing proxyEndpoint on <account>.dkr.ecr.<region>.localhost, a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `0cbd2dba7342fed095966d7103c7967cb153d699`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
REOPENS 20261118T005003Z-ecr-getauthorizationtoken-publishes-a-proxyendpoint-on-a-host.md: its fix left the call refused. That issue is marked fixed and claimed to make GetAuthorizationToken announce a registry address the emulator actually serves; the announced address is still refused, on exactly the '<accountId>.dkr.ecr.<region>.localhost:<port>' host shape it named. This is not reported as a new defect.

Cause 1 of 1: the registry address GetAuthorizationToken announces in authorizationData[].proxyEndpoint is not an address the emulator answers on, so the Docker Registry v2 data plane cannot be reached through the API's own published endpoint. (The failing check is listed by the suite under the `sagemaker` heading — it is a SageMaker CreateImage/CreateImageVersion lifecycle check — but the value that diverges is served by ECR GetAuthorizationToken, which the check calls to push the real, pullable BaseImage that CreateImageVersion requires.)

AWS: GetAuthorizationToken returns authorizationData[] of AuthorizationData{authorizationToken, expiresAt, proxyEndpoint}. Smithy: ECR AuthorizationData$proxyEndpoint is documented as "The registry URL to use for this authorization token in a `docker login` command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com" — i.e. the value is the address that actually serves the registry v2 API for that account and region, and it is the same authority the service reports in Repository$repositoryUri. Status 200 on success. In an emulator the account id, region, host and port inside that URL are per-environment values and are not the requirement; the requirement is only that the announced host:port is one the emulator itself serves, so that GET <proxyEndpoint>/v2/... with the returned authorizationToken as HTTP Basic credentials reaches the registry.

Emulator: GetAuthorizationToken answers 200 but publishes a proxyEndpoint whose host is a synthesized AWS-shaped registry name the emulator does not serve. The fixed part of the template is '<scheme>://<accountId>.dkr.ecr.<region>.localhost:<port>'; the account id, region and port are per-run values from the emulator's own state/config, and the '<...>.dkr.ecr.<...>.localhost' host shape is the defect. The replay refuses the announced address before any HTTP call is made: "endpoint_url was given https://<accountId>.dkr.ecr.<region>.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". Because the registry base is unusable, the check never gets to push the blobs and manifest, so SageMaker CreateImageVersion is never exercised and the whole image/image-version lifecycle (DescribeImageVersion reporting Version 1 and ImageVersionStatus CREATED, then the ResourceNotFound refusals after DeleteImageVersion/DeleteImage) reaches no verdict.

Why: every client that does what AWS documents — feed proxyEndpoint to `docker login`, or derive the push/pull base URL from it — is sent to a hostname that is not served by the emulator. Authentication appears to succeed (a token and an expiry come back) and then every blob upload, manifest PUT, pull and push fails at connection time, so no container image can be placed in the emulated registry. Anything downstream that needs a real, pullable image — SageMaker CreateImageVersion resolving BaseImage against ECR being the case here — cannot be driven against the emulator at all even though both control planes answer.

Fix: the ECR GetAuthorizationToken handler and the announced-registry-endpoint composer it calls (the published-endpoint helper in the ECR service crate's state/serializer module used by get_authorization_token). It must emit the emulator's own registry listener host and port — the address the caller reached the emulator on, or the per-resource registry listener — instead of composing an '<accountId>.dkr.ecr.<region>.localhost' hostname, and the registry v2 data plane must answer for that address (blob upload session POST -> 202 with a Location, PUT with ?digest= -> 201, manifest PUT -> 201). Related open issue 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md covers the same member from the WIRE corpus and asks for the AWS-shaped '...amazonaws.com' authority; it does not carry this behavioral check's replay key and does not cover this failure.

Traces: sagemaker.image-version-create-delete-lifecycle.

## Evidence
Failing check: sagemaker.image-version-create-delete-lifecycle (verdict: mismatch).

The check creates an ECR repository, calls ECR GetAuthorizationToken, and takes the published registry base from authorizationData[0].proxyEndpoint (check helper _push_minimal_base_image: `base = ctx.endpoint_url(data["proxyEndpoint"]).rstrip("/")`). The harness refuses the published URL:

  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given https://000000000000.dkr.ecr.us-west-2.localhost:42895 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40795/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected: GetAuthorizationToken returns 200 with authorizationData[0].proxyEndpoint whose host:port is one the emulator serves, so that `<proxyEndpoint>/v2/<repositoryName>/blobs/uploads/` answers 202, the digest-completing PUT answers 201 and the manifest PUT answers 201 — after which SageMaker CreateImageVersion can resolve BaseImage and DescribeImageVersion reports Version 1 / ImageVersionStatus CREATED, and DescribeImageVersion / DescribeImage after deletion are refused with code ResourceNotFound and messages "ImageVersion with ARN <version arn> does not exist" / "Image with ARN <image arn> does not exist" (fixed text; the ARNs are values from the request and the emulator's state).

Actual: proxyEndpoint is 'https://<accountId>.dkr.ecr.<region>.localhost:<port>' — a host the emulator does not serve. The specific account id 000000000000, region us-west-2 and ports 42895/40795 in this run are per-environment values and are not the requirement; the '.dkr.ecr.<region>.localhost' host that is not one of the emulator's own hosts is. No registry HTTP call is ever made, and the SageMaker image-version assertions downstream are never reached.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Re-replay the behavioral check sagemaker.image-version-create-delete-lifecycle.
3. Or by hand: call ECR CreateRepository for a fresh repository, then ECR GetAuthorizationToken, and read authorizationData[0].proxyEndpoint. Observe the host is an '<accountId>.dkr.ecr.<region>.localhost' name rather than the emulator's own listener host:port.
4. POST <proxyEndpoint>/v2/<repositoryName>/blobs/uploads/ with 'Authorization: Basic <authorizationToken>' and observe nothing answers at that address; against AWS this opens an upload session (202 with a Location header).
5. Consequently SageMaker CreateImageVersion with BaseImage '<repositoryUri>:latest' is never reachable with a real pullable image, and the create/delete lifecycle assertions (DescribeImageVersion Version 1 / CREATED, then ResourceNotFound after DeleteImageVersion and DeleteImage) are never evaluated.
