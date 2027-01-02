Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-hub-content-reference-errors
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-hub-content-reference-errors sagemaker-hub-content-reference-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateHubContentPresignedUrls|4xx->4xx|$.__type
Issue-Key: sagemaker|CreateHubContentPresignedUrls|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# SageMaker CreateHubContentPresignedUrls not-found refusal answers the wrong error type and omits the hub-content ARN

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHubContentPresignedUrls

## Description
ONE net-new cause on the sagemaker service; the cluster carried no stub_path and no owning open issue.

=== Cause 1 of 1: a CreateHubContentPresignedUrls request naming hub content that does not exist is refused with __type 'ResourceNotFound' and a message built from the bare content name, where AWS refuses with __type 'ValidationException' and names the content by its full hub-content ARN ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models CreateHubContentPresignedUrls with input HubName (HubNameOrArn, required, pattern allowing a bare name or a hub ARN), HubContentType (enum, required), HubContentName (required, @length 0..63), HubContentVersion, AccessConfig, MaxResults (@range 1..100), NextToken, and output AuthorizedUrlConfigs (required) + NextToken. The operation declares NO errors in the model, so the refusal is recorded behavior only. The recorded response is HTTP 400 with `__type` = `ValidationException` and `message` = the fixed sentence `Hub content with name <hub-content-arn> does not exist.` — fixed text `Hub content with name ` … ` does not exist.` wrapped around ONE variable: the fully-qualified hub-content ARN, composed from the request and the resolved hub as `arn:aws:sagemaker:<region>:<hub-owner-account-or-'aws'>:hub-content/<HubName>/<HubContentType>/<HubContentName>` (for a managed public hub the owner label is `aws`). The region, hub name, content type and content name are request/state values filling that template; the ARN FORM is the requirement.
Emulator: the same request is refused HTTP 400 (status matches) but with `__type` = `ResourceNotFound` and `message` = `Hub content with name <HubContentName> does not exist.` — the sentence's fixed text is right, but the variable is the bare content name instead of the hub-content ARN, so the message identifies neither the hub, the content type, nor the owning account.
Why: SDK clients dispatch on `__type`. Against AWS a caller catches `ValidationException` for this refusal; against the emulator the same call raises `ResourceNotFound`, so a `try/except ValidationException` (or a Rust/Java match on the modelled error variant) does not fire and the error escapes as an unmodelled/unknown error — retry and fallback logic keyed on the error type takes the wrong branch. The degraded message additionally breaks anything that parses the ARN out of the refusal to report which hub and content type were missed: two different content types with the same name under different hubs produce the identical sentence.
Fix: the CreateHubContentPresignedUrls handler's hub-content lookup — the not-found refusal must be classified as ValidationException (not the generic ResourceNotFound used elsewhere in the hub surface) and must render the resolved hub-content ARN, not the raw HubContentName, into the message template. Note that the same bare-name-instead-of-ARN defect may be shared by sibling hub-content operations that reuse the lookup; fix the shared lookup rather than the one call site.
Traces: sagemaker-hub-content-reference-errors#task#3 (representative) and sagemaker-hub-content-reference-lifecycle#task#5 — 2 steps in one cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true). Verbatim divergence record — divergence_key `service=sagemaker|CreateHubContentPresignedUrls|status=400->400|keys=$.__type,$.message`, fixture sagemaker-hub-content-reference-errors, step task#3, verdict mismatch, affected_count 2 (also sagemaker-hub-content-reference-lifecycle#task#5):

  $.__type: value_mismatch (expected 'ValidationException', got 'ResourceNotFound')
  $.message: value_mismatch (expected 'Hub content with name arn:aws:sagemaker:us-west-2:aws:hub-content/SageMakerPublicHub/Model/definitely-nonexistent-probe-model does not exist.', got 'Hub content with name definitely-nonexistent-probe-model does not exist.')

Expected status 400, actual status 400 — the status is correct; the error type and the message's variable part diverge.
Message anatomy: fixed text `Hub content with name ` + ` does not exist.`; variable = the hub-content ARN `arn:aws:sagemaker:<region>:<hub owner>:hub-content/<HubName>/<HubContentType>/<HubContentName>`. In this recording the region us-west-2, owner label `aws`, hub `SageMakerPublicHub`, type `Model` and name `definitely-nonexistent-probe-model` are this run's request/state values and are not themselves part of the requirement.
Smithy: CreateHubContentPresignedUrls declares no modelled errors (errors: []), input HubName/HubContentType/HubContentName required; hence the error classification and wording are taken from the recorded response.

## Steps to Reproduce
Against the booted emulator with an AWS SDK client pointed at it:
1. Call CreateHubContentPresignedUrls(HubName='SageMakerPublicHub', HubContentType='Model', HubContentName='definitely-nonexistent-probe-model') — i.e. name hub content that was never created.
   Expected: HTTP 400 with __type 'ValidationException' and message 'Hub content with name arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/definitely-nonexistent-probe-model does not exist.'
   Observed: HTTP 400 with __type 'ResourceNotFound' and message 'Hub content with name definitely-nonexistent-probe-model does not exist.' (bare content name, no ARN).
2. Equivalently, in a hub-content lifecycle flow, create and then delete a hub content reference and call CreateHubContentPresignedUrls for it (sagemaker-hub-content-reference-lifecycle#task#5) — the same refusal is produced.
3. In an SDK that models errors, catch ValidationException around the call: the exception does not match and surfaces as an unknown/other error instead.
