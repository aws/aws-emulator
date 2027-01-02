Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-image-version-alias-listing
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-image-version-alias-listing sagemaker-image-version-create-list-delete sagemaker-image-version-listing-order-and-pages sagemaker-image-version-update-metadata-and-aliases sagemaker-compilation-job-lifecycle sagemaker-generic-job-error-paths sagemaker-generic-job-lifecycle sagemaker-space-describe-list-delete sagemaker-space-settings-update
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ContainerImage
Issue-Key: sagemaker|DescribeCompilationJob|2xx->2xx|$.InferenceImage
Issue-Key: sagemaker|DeleteJob|4xx->4xx|$.Message
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.Url
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 466a77cff7f28004cb73cab58e56eb505444df79

# sagemaker: 4 net-new causes — Describe responses publish emulator-local registry/Studio hosts and DeleteJob drops the wrapped-SDK message suffix

> _Note: this issue was identified against the code base at commit `466a77cff7f28004cb73cab58e56eb505444df79`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImageVersion, DescribeCompilationJob, DeleteJob, DescribeSpace

## Description
FOUR net-new root causes from the wire replay of trace set simparity-wire-aws-v1, all on service `sagemaker`, none marked ALREADY FILED (no stub_path) and none OWNED by an open issue. A fixer must close all four before submitting.

=== Cause 1 of 4: DescribeImageVersion's ContainerImage registry path has its registry domain rewritten to the emulator's own endpoint authority (fixture sagemaker-image-version-alias-listing, step task#14) ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeImageVersion output member ContainerImage targets ImageContainerImage (@length 1..255), documented "The registry path of the container image that contains this image version."; the only modelled error is ResourceNotFound (HTTP 400). The model does not state the host, so the address form is recorded behavior only: the registry path is an ECR registry path for the account and region in the caller-supplied base image — `<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest>` — i.e. the registry hostname the image version was created from, echoed unchanged, with NO port. The requirement is that shape: the account id, region, repository name and digest of any one run fill the template and are no part of it.
Emulator: DescribeImageVersion answers HTTP 200 (status matches) but serves the registry path with the `amazonaws.com` suffix replaced by the host:port the emulator is reached on — `<account-id>.dkr.ecr.<region>.<emulator-host>:<port>/<repository>@sha256:<digest>` — so the first labels of the ECR name survive while its registry domain is swapped for the emulator's data-listener authority, port included. Everything else in the response matches; only ContainerImage diverges, on 9 steps across 4 fixtures.
Why: a client that does what the member exists for — feed the registry path to a container runtime, or parse `<account>.dkr.ecr.<region>` out of it to discover which registry/region holds the image — gets a hostname that is not a registry anywhere and that no `docker pull`/`ecr get-login` flow can use, because an authority with an embedded port is not a DNS name the ECR name grammar admits. Account- or region-derived routing read off the image name also breaks.
Fix: the DescribeImageVersion response projection/serializer and the state that records an image version's resolved container image, which must echo the registry domain of the base image it resolved instead of substituting the emulator's endpoint authority. Open issue 20261212T115324Z-sagemaker-describeendpoint-s-deployedimages-resolvedimage-reports-the-emulator--r2.md describes the same substitution mechanism for DescribeEndpoint's DeployedImages.ResolvedImage; this replay step was not marked owned by it, so it is filed here and should be closed together with it.
Traces: sagemaker-image-version-alias-listing#task#14 (also task#16, task#23), sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14 and #task#16, sagemaker-image-version-update-metadata-and-aliases#task#14, #task#16, #task#19.

=== Cause 2 of 4: DescribeCompilationJob's InferenceImage carries the same rewritten registry authority (fixture sagemaker-compilation-job-lifecycle, step task#3) ===
AWS: Smithy: DescribeCompilationJob output member InferenceImage (@length 0..256), documented "The inference image to use when compiling a model. Specify an image only if the target device is a cloud instance."; modelled error ResourceNotFound (HTTP 400). The recorded response does not assert the literal value, so the requirement is the shape, recorded behavior only: the inference image is a registry path on a real registry hostname — for ECR, `<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>` — not an address owned by the emulator's own data listener.
Emulator: HTTP 200 with `$.InferenceImage` = `<account-id>.dkr.ecr.<region>.<emulator-host>:<port>/<image>`, flagged host_not_own: the registry domain is again replaced by the host and port the emulator answers on. Same defect class as Cause 1 but a different operation and a different response projection, so closing Cause 1 alone does not close this.
Why: a client that pulls the inference image produced by a compilation job cannot resolve the registry, and the image name no longer identifies the registry/region it came from.
Fix: the DescribeCompilationJob handler/response projection and the state field holding the job's inference image — it must carry the registry path as supplied/resolved, with no endpoint rewriting.
Traces: sagemaker-compilation-job-lifecycle#task#3.

=== Cause 3 of 4: DeleteJob's not-found refusal drops the wrapped downstream-SDK suffix AWS carries inside the message (fixture sagemaker-generic-job-error-paths, step task#2) ===
AWS: Smithy: DeleteJob input = JobName (required, @length 1..63, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) and JobCategory (required enum); errors = ResourceInUse (HTTP 400), ResourceNotFound (HTTP 400). The model does not fix the message text, so the wording is recorded behavior only: deleting a job that does not exist is refused HTTP 400 with a message that wraps the downstream service's own SDK error — fixed text `RFT job not found for key: `, then the job's ARN composed from the request (`arn:aws:sagemaker:<region>:<account-id>:job/<JobCategory>/<JobName>`), then the fixed parenthesised suffix ` (Service: SageMakerDuplo, Status Code: 404, Request ID: <request-id>) (SDK Attempt Count: 1)`. Fixed text: `RFT job not found for key: `, `(Service: SageMakerDuplo, Status Code: 404, Request ID: `, `) (SDK Attempt Count: 1)`. Variable parts filled from the request and from the run: the ARN (region, account, JobCategory, JobName) and the request id — the concrete uuid in any one recording is a per-run value filling the template, not part of it.
Emulator: answers the right status (400) and the right prefix but truncates the message to `RFT job not found for key: <arn>` — the entire wrapped-SDK suffix, including the downstream status code 404 and the `(SDK Attempt Count: 1)` tail, is absent. The divergence is message text only (`$.Message`), expected 400 / actual 400.
Why: AWS's message is the only place the inner 404 is exposed — the outer refusal is a 400 — so a client (or an operator's log triage) that distinguishes "the downstream job store says not found" from a generic validation refusal by reading the Service/Status Code out of the message cannot do so, and any assertion on the refusal's wording fails.
Fix: the DeleteJob handler's not-found refusal path (the message it composes for ResourceNotFound); it must emit the wrapped downstream-SDK suffix with the per-run request id filled in, not just the bare prefix. Open issue 20261113T114936Z-cloudformation-sagemaker-a-resource-handler-s-failure-reason.md reports the same dropped SDK service/status/request-id suffix on a CloudFormation handler's failure reason — a different surface that does not cover this operation.
Traces: sagemaker-generic-job-error-paths#task#2, sagemaker-generic-job-lifecycle#task#2.

=== Cause 4 of 4: DescribeSpace's Url is published on the bare endpoint host with the domain id in the path instead of in the domain's own Studio zone (fixture sagemaker-space-describe-list-delete, step task#9) ===
AWS: Smithy: DescribeSpace output member Url targets String1024 (@length 0..1024), documented "Returns the URL of the space... users can navigate to the URL after appending the respective redirect parameter for the application type to be federated through IAM Identity Center" with the supported suffixes `&redirect=JupyterServer`, `&redirect=JupyterLab`, `&redirect=CodeEditor`. The model does not fix the host, so the address form is recorded behavior only: the space URL is published in the domain's own Studio zone — a host of three or more DNS labels (`<...>.studio.<region>.sagemaker.aws`) with no port — so that appending a `&redirect=<app>` parameter lands the browser in that same zone. The requirement is that shape; the concrete host, port, domain id and space name of a run fill it.
Emulator: DescribeSpace answers HTTP 200 with `$.Url` = `https://<emulator-host>:<port>/_aws/sagemaker/domain/<domain-id>/studio?spaceName=<space-name>` — a single-label host carrying a port, with the domain id moved into an `_aws/...` path, and no Studio zone at all. 4 steps across 2 fixtures.
Why: a client that does what the member exists for — append `&redirect=JupyterLab` and open the result — never reaches an address in the space's Studio zone, and nothing keyed on the host works: a per-domain host allowlist, a cookie/origin or CSP scope for the Studio zone, or reading the domain off the hostname. The domain is only discoverable by parsing the emulator's private path layout.
Fix: the state helper that mints Studio addresses (the same publishing mechanism as `crate::state::presigned_session_url` / `crate::state::studio_domain_url`) as consumed by the DescribeSpace response projection; the URL must be published on a host of the domain's Studio zone the emulator also claims and serves. Open issues 20261226T160419Z-sagemaker-a-freshly-minted-createpresigneddomainurl-authorizedurl-is-served.md and 20261127T083948Z-sagemaker-2-net-new-causes-the-studio-domain.md describe the same mechanism for CreatePresignedDomainUrl's AuthorizedUrl and the domain URL; this replay step was marked owned by neither, so it is filed here and should be closed together with them.
Traces: sagemaker-space-describe-list-delete#task#9, sagemaker-space-settings-update#task#9, #task#12, #task#14.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200; 290 fixtures replayed, 2132 steps, 1989 passed, score 93.3%). The four clusters below are the net-new ones for `sagemaker` (stub_path empty, owned_by empty); the other eight divergence clusters in this run are already owned by open issues and are not re-filed here.

Cause 1 — DescribeImageVersion (expected 200, actual 200), cluster key `service=sagemaker|DescribeImageVersion|status=200->200|keys=$.ContainerImage`, 9 affected steps:
  $.ContainerImage: host_not_own (expected '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-smimg-f3570f86-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713', got '000000000000.dkr.ecr.us-west-2.localhost:34845/sim2real-probe-smimg-f3570f86-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713')
  Fixed text of the requirement: the `<account>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest>` registry-path form. The account id 000000000000, region us-west-2, repository name, digest, host `localhost` and port 34845 are this run's values and no part of it. Affected: sagemaker-image-version-alias-listing#task#14/#task#16/#task#23, sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14/#task#16, sagemaker-image-version-update-metadata-and-aliases#task#14/#task#16/#task#19.

Cause 2 — DescribeCompilationJob (expected 200, actual 200), cluster key `service=sagemaker|DescribeCompilationJob|status=200->200|keys=$.InferenceImage`, 1 affected step:
  $.InferenceImage: host_not_own (expected '<shaped-not-asserted>', got '000000000000.dkr.ecr.us-west-2.localhost:35851/xgboost-inference')
  The recording does not assert the literal, so the requirement is the registry-path shape; the port 35851 is this run's.
  Affected: sagemaker-compilation-job-lifecycle#task#3.

Cause 3 — DeleteJob (expected 400, actual 400), cluster key `service=sagemaker|DeleteJob|status=400->400|keys=$.Message`, 2 affected steps:
  $.Message: value_mismatch (expected 'RFT job not found for key: arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/sim2real-probe-sagemaker-agent-job-07b477f2 (Service: SageMakerDuplo, Status Code: 404, Request ID: 875b73e4-1201-4905-a44a-90ae958d0481) (SDK Attempt Count: 1)', got 'RFT job not found for key: arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/sim2real-probe-sagemaker-agent-job-07b477f2')
  Expected HTTP status 400 and the emulator's 400 agree; only the message diverges. Fixed text: 'RFT job not found for key: ' + '(Service: SageMakerDuplo, Status Code: 404, Request ID: ' + ') (SDK Attempt Count: 1)'. Values from the request/state: the job ARN (region us-west-2, account 000000000000, JobCategory AgentRFT, JobName sim2real-probe-sagemaker-agent-job-07b477f2). Per-run value: the request id 875b73e4-1201-4905-a44a-90ae958d0481.
  Affected: sagemaker-generic-job-error-paths#task#2, sagemaker-generic-job-lifecycle#task#2.

Cause 4 — DescribeSpace (expected 200, actual 200), cluster key `service=sagemaker|DescribeSpace|status=200->200|keys=$.Url`, 4 affected steps:
  $.Url: value_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:36111/_aws/sagemaker/domain/d-825d87af75de/studio?spaceName=sim2real-probe-sagemaker-sp-6d3497cf')
  The host `localhost`, the port 36111, the domain id d-825d87af75de and the space name are this run's values; the requirement is that the URL be published in the domain's Studio zone (three or more DNS labels, no port, no `_aws/` path) so that appending '&redirect=JupyterLab' federates into that zone.
  Affected: sagemaker-space-describe-list-delete#task#9, sagemaker-space-settings-update#task#9/#task#12/#task#14.

Smithy citations (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeImageVersion.ContainerImage -> ImageContainerImage @length 1..255, doc "The registry path of the container image that contains this image version.", errors [ResourceNotFound 400]; DescribeCompilationJob.InferenceImage -> InferenceImage @length 0..256, doc "The inference image to use when compiling a model...", errors [ResourceNotFound 400]; DeleteJob input JobName (required) + JobCategory (required enum), errors [ResourceInUse 400, ResourceNotFound 400]; DescribeSpace.Url -> String1024 @length 0..1024 with the documented `&redirect=JupyterServer|JupyterLab|CodeEditor` federation suffixes, errors [ResourceNotFound 400].

## Steps to Reproduce
Boot the emulator from this checkout and drive it with an AWS SDK signed for the harness's region/account.

Cause 1 (DescribeImageVersion, replay sagemaker-image-version-alias-listing#task#14):
1. CreateImage(ImageName=<img>, RoleArn=<sagemaker role>), then CreateImageVersion(ImageName=<img>, BaseImage='<account>.dkr.ecr.<region>.amazonaws.com/<repo>:<tag>').
2. DescribeImageVersion(ImageName=<img>, Version=1).
   Expected: ContainerImage is the ECR registry path of the base image — '<account>.dkr.ecr.<region>.amazonaws.com/<repo>@sha256:<digest>', no port.
   Observed: '<account>.dkr.ecr.<region>.<emulator host>:<port>/<repo>@sha256:<digest>' — the registry domain replaced by the emulator's endpoint authority.

Cause 2 (DescribeCompilationJob, replay sagemaker-compilation-job-lifecycle#task#3):
1. CreateCompilationJob for a cloud-instance TargetDevice/TargetPlatform and wait for it to settle.
2. DescribeCompilationJob(CompilationJobName=<job>).
   Expected: InferenceImage is a registry path on a resolvable registry host ('<account>.dkr.ecr.<region>.amazonaws.com/<image>').
   Observed: '<account>.dkr.ecr.<region>.<emulator host>:<port>/<image>'.

Cause 3 (DeleteJob, replay sagemaker-generic-job-error-paths#task#2):
1. DeleteJob(JobName=<a name no job was created under>, JobCategory='AgentRFT').
   Expected: HTTP 400 with Message 'RFT job not found for key: arn:aws:sagemaker:<region>:<account>:job/AgentRFT/<JobName> (Service: SageMakerDuplo, Status Code: 404, Request ID: <this response's request id>) (SDK Attempt Count: 1)'.
   Observed: HTTP 400 with Message 'RFT job not found for key: arn:aws:sagemaker:<region>:<account>:job/AgentRFT/<JobName>' — the wrapped-SDK suffix is missing.

Cause 4 (DescribeSpace, replay sagemaker-space-describe-list-delete#task#9):
1. CreateDomain(...) and poll to InService; CreateSpace(DomainId=<id>, SpaceName=<space>) and poll to InService.
2. DescribeSpace(DomainId=<id>, SpaceName=<space>).
   Expected: Url is in the domain's Studio zone — a host of three or more DNS labels ending '.studio.<region>.sagemaker.aws', with no port — so that appending '&redirect=JupyterLab' federates into that zone.
   Observed: 'https://<emulator host>:<port>/_aws/sagemaker/domain/<DomainId>/studio?spaceName=<space>' — a single-label host with a port and the domain id in the path.
