Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-serverless-endpoint-listed
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-serverless-endpoint-listed sagemaker-serverless-endpoint-update-to-second-config sagemaker-train-host-and-invoke-xgboost-model
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeEndpoint|2xx->2xx|$.ProductionVariants[*].DeployedImages[*].ResolvedImage
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 6f9e1e494967479e2dad48138530142f7054ce7e

# sagemaker DescribeEndpoint publishes a DeployedImages ResolvedImage on an AWS ECR host the emulator does not serve

> _Note: this issue was identified against the code base at commit `6f9e1e494967479e2dad48138530142f7054ce7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoint

## Description
Cause 1 of 1: DescribeEndpoint resolves a hosted variant's container image to a registry authority that is not the emulator's, so the ResolvedImage it publishes names a host outside the emulator.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker) DescribeEndpoint -> ProductionVariantSummary$DeployedImages -> DeployedImage. DeployedImage$ResolvedImage is a ContainerImage (@length 0..255, @pattern ^[\S]+$) documented as "The specific digest path of the image hosted in this ProductionVariant": where the model's container image was given as registry/repository[:tag], the resolved value is the same image in registry/repository[@digest] form, i.e. the SAME registry authority the request named, re-pointed at a digest. SpecifiedImage/ResolutionTime accompany it. The model does not state which registry an emulated deployment must resolve against, so beyond the shape this is recorded behavior only: the fixture asserts the member's shape, not a literal, and the replay grader additionally requires that any host-bearing value the emulator serves be a host the emulator itself answers on.

Emulator: the DescribeEndpoint response for an in-service endpoint carries ProductionVariants[0].DeployedImages[0].ResolvedImage pointing at the public Amazon ECR authority for a real AWS account/region (verdict host_not_own; the replayed value was of the form <aws-account>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest> — the account id, repository and digest are per-run/per-request values, only the authority is the defect). Status is 200 and every other member of the variant summary matches, so the sole divergence is that the published registry host is one the emulator does not serve. The same resolution is served for a serverless endpoint, for an endpoint moved to a second endpoint config, and for an endpoint hosting a locally trained model, so it is the resolution step itself, not one fixture's input.

Why: ResolvedImage is the value a client uses to learn exactly which image artifact is running behind the endpoint — to pull it, to compare the digest against a build record, or to pin a redeploy. Against this emulator that value addresses a registry the emulator does not answer on, so the pull/inspection either egresses to real AWS from a run that is supposed to be self-contained (and fails or, worse, succeeds against production) or fails to resolve at all. A client that only reads the field still records provenance that points outside the emulated world, and no digest the emulator itself can serve is ever discoverable.

Fix: the DescribeEndpoint handler's variant-summary projection (the code that derives DeployedImages from the endpoint's endpoint-config/model state) must resolve the image against the registry authority the emulator actually serves, keeping the repository and digest/tag path and the registry/repository@digest form the model documents, and keeping SpecifiedImage as the image the CreateModel request named. The projection belongs with the endpoint state that records which model/config is deployed; the resolution must not copy a request-supplied public-AWS authority into a field published as reachable.

Traces: sagemaker-serverless-endpoint-listed#task#10 (representative), sagemaker-serverless-endpoint-update-to-second-config#task#14, sagemaker-train-host-and-invoke-xgboost-model#task#11 — all DescribeEndpoint, all 200 with only $.ProductionVariants[0].DeployedImages[0].ResolvedImage diverging. No open issue carries this step: the nearest open ones concern other services' registry URIs (20261208T131502Z-cloudwatch-ecr-ecs-2-causes-a-registered-ecs.md, 20261211T124426Z-ecr-ecs-logs-a-pull-through-cache-repository--r2.md, 20261211T001422Z-ec2-ecr-ecs-repositoryuri-carries-an-extra-registryid.md) and none of them covers SageMaker's DeployedImages resolution.

## Evidence
Replay of sagemaker-serverless-endpoint-listed step task#10 (DescribeEndpoint): expected status 200, got 200; field verdict host_not_own on $.ProductionVariants[0].DeployedImages[0].ResolvedImage — expected '<shaped-not-asserted>' (a value on a host the emulator serves), got a public AWS ECR authority of the form '<aws-account>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest>' (the replayed run served '246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost@sha256:33e9f25acfd0ac81e93a08918ea1d25b5344d0f05f05afecbcae4817e2d360dc'; the account, repository and digest are per-run values and are not themselves the requirement — the registry authority is). divergence_key service=sagemaker|DescribeEndpoint|status=200->200|keys=$.ProductionVariants[0].DeployedImages[0].ResolvedImage; affected_count 3 (sagemaker-serverless-endpoint-listed#task#10, sagemaker-serverless-endpoint-update-to-second-config#task#14, sagemaker-train-host-and-invoke-xgboost-model#task#11). Smithy: DeployedImage$ResolvedImage -> ContainerImage, @length 0..255, @pattern ^[\S]+$, documented form registry/repository[@digest].

## Steps to Reproduce
1. CreateModel with a PrimaryContainer image and an execution role, then CreateEndpointConfig naming that model (serverless or instance-backed) and CreateEndpoint; wait for EndpointStatus InService.
2. Call DescribeEndpoint on that endpoint and read ProductionVariants[0].DeployedImages[0].ResolvedImage.
3. Observe the value names a public Amazon ECR authority (<account>.dkr.ecr.<region>.amazonaws.com/...) rather than the registry authority the emulator serves, so the digest path cannot be resolved against the emulator.
4. Same via replay: replay fixture sagemaker-serverless-endpoint-listed step task#10 (also sagemaker-serverless-endpoint-update-to-second-config#task#14 and sagemaker-train-host-and-invoke-xgboost-model#task#11).
