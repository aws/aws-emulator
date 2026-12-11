Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-train-host-and-invoke-xgboost-model
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-train-host-and-invoke-xgboost-model
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeEndpoint|2xx->2xx|$.ProductionVariants[*].DeployedImages[*].ResolvedImage
Issue-Commit: 83b664dc59408fdd38eb4ffb05ac4c474c196e1c

# sagemaker DescribeEndpoint publishes a real-AWS ECR registry host in DeployedImages.ResolvedImage

> _Note: this issue was identified against the code base at commit `83b664dc59408fdd38eb4ffb05ac4c474c196e1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoint

## Description
Cause 1 of 1: DescribeEndpoint resolves a hosted variant's container image to a registry host the emulator does not serve.

AWS: Smithy (com.amazonaws.sagemaker) — DescribeEndpoint output -> ProductionVariants (ProductionVariantSummary) -> DeployedImages (list of DeployedImage{SpecifiedImage, ResolvedImage, ResolutionTime}); ResolvedImage targets ContainerImage with @length min 0 max 255 and @pattern ^[\S]+$. DeployedImage's documentation: "Gets the Amazon EC2 Container Registry path of the docker image of the model that is hosted in this ProductionVariant... If you used the registry/repository[:tag] form to specify the image path of the primary container when you created the model..., the path resolves to a path of the form registry/repository[@digest]", and ResolvedImage is "The specific digest path of the image hosted in this ProductionVariant". So the requirement is: the registry named in ResolvedImage is the registry that is actually hosting the running image for the caller, and the caller can resolve and pull it, with the digest form appended to the repository the caller named in CreateModel.

Emulator: for a hosted endpoint the emulator answers HTTP 200 (status matches) but $.ProductionVariants[0].DeployedImages[0].ResolvedImage names a real-AWS Elastic Container Registry host of the general form <account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest> — a host the emulator neither serves nor is reached on. The replay verdict for the field is host_not_own. Note that the emitted string is byte-identical to the recorded one, so this is not a value mismatch: the emulator is reproducing/carrying through a real-AWS registry hostname rather than resolving the image against the registry endpoint it itself answers on (the same checkout serves an ECR surface, and the fixture creates/pushes the training image through it earlier in the run). The account id, region, repository name and digest in any one recording are per-environment values and are not themselves the requirement.

Why: a client that relies on ResolvedImage is pointed out of the sandbox. Pulling or inspecting the digest path reaches real AWS ECR (or, in a sandbox with no egress and no AWS credentials, resolves/pulls nothing); pinning a deployment to the returned digest pins an artifact the emulator never hosted; and a provenance check that asserts the deployed image came from the registry the emulator serves for this account/region fails even though the deploy itself succeeded. The same defect class is already filed for other services' endpoint-publishing operations (20261109T122953Z-iot-3-net-new-causes-describeendpoint-publishes-real.md and 20261117T055822Z-dynamodb-describeendpoints-publishes-a-bare-loopback-host-port.md); neither covers sagemaker DescribeEndpoint, which is why this is filed separately.

Fix: belongs in the DescribeEndpoint handler's response assembly together with the hosted-endpoint state that records DeployedImages — at deploy time, resolve the model's PrimaryContainer image (SpecifiedImage) against the container-registry host the emulator itself serves for the request's account and region, store that resolution plus a ResolutionTime, and serialize ResolvedImage from it, instead of emitting a registry hostname belonging to real AWS.

## Evidence
Fixture sagemaker-train-host-and-invoke-xgboost-model, step task#11, operation DescribeEndpoint (service sagemaker).
Expected status 200, actual status 200 — the divergence is the field value's host.
Divergence key: service=sagemaker|DescribeEndpoint|status=200->200|keys=$.ProductionVariants[0].DeployedImages[0].ResolvedImage
Replay detail: $.ProductionVariants[0].DeployedImages[0].ResolvedImage: host_not_own (expected '433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost@sha256:0c8f830ac408e6dee08445fb60392e9c3f05f790a4b3c07ec22327c08f75bcbf', got '433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost@sha256:0c8f830ac408e6dee08445fb60392e9c3f05f790a4b3c07ec22327c08f75bcbf').
Expected (AWS/requirement): ResolvedImage is a registry/repository@sha256:<digest> path on the container registry that actually hosts the variant's image for the caller — in the emulator, the registry host the emulator serves.
Actual (emulator): a real-AWS ECR hostname of the form <account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest>, which the emulator does not serve and is not reached on (verdict host_not_own). The account id, region, repository and digest shown above are this recording's values filling that template, not requirements.
affected_count 1; the cluster's only member is the representative step above.

## Resolution

Closed as NOT A DEFECT — the cause is DECLINED, and the behaviour it asks to change is
pinned by tests instead.

`DeployedImage` states the resolution in so many words: an image path specified in the
`registry/repository[:tag]` form "resolves to a path of the form
`registry/repository[@digest]`", and `ResolvedImage` is "The specific digest path of the
image hosted in this `ProductionVariant`". So the registry and repository components of
`ResolvedImage` are the ones the create specified — echoed client input from
`CreateModel`'s `PrimaryContainer.Image` — and only the digest is the emulator's to
compute. The emitted value is byte-identical to the recorded AWS response, and the
opposite behaviour (substituting the emulator's own registry address) was implemented
here once and filed as a defect in its own right:
`20261207T101521Z-sagemaker-describeendpoint-s-deployedimages-resolvedimage-reports-the-emulator.md`,
where a client auditing a deployment checks that `ResolvedImage` starts with
`SpecifiedImage` without its tag plus `@sha256:`.

The replay's `host_not_own` verdict on this field therefore stays, and the issue's key
remains reported as failing by the trace sweep.

What this issue did change is the evidence: the published digest path is resolvable
INSIDE the emulator, which the report assumed it was not. Amazon ECR of this emulator
serves the Docker Registry v2 path space whatever host a request arrives on, so a client
that splits `ResolvedImage` on its first `/` and asks that authority for the repository's
manifest by that digest is served the manifest the push stored. That is now asserted end
to end, over a table of registry spellings and reference forms, in
`services/service-com-amazonaws-sagemaker-sagemaker/tests/all/deployed_image_path_resolves_in_the_served_registry.rs`
(beside `deployed_image_registry_is_served.rs`, which pins the path's own composition).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1): replay_wire_corpus().
3. Look at fixture sagemaker-train-host-and-invoke-xgboost-model, step task#11 — the DescribeEndpoint call made after the XGBoost model is created and the endpoint reaches InService.
4. Equivalently by hand: CreateModel with a PrimaryContainer.Image of the form <registry-host>/<repository>:<tag>, CreateEndpointConfig over that model, CreateEndpoint, wait for InService, then call DescribeEndpoint.
5. Inspect ProductionVariants[0].DeployedImages[0].ResolvedImage: it carries a real-AWS <account-id>.dkr.ecr.<region>.amazonaws.com registry host instead of the container-registry host the emulator serves, so the digest path cannot be resolved or pulled inside the sandbox.
