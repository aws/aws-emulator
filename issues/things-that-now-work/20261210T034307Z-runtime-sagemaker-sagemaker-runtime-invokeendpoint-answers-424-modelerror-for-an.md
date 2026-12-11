Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-inference-component-create-invoke-delete
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-inference-component-create-invoke-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: runtime.sagemaker|InvokeEndpoint|2xx->4xx|$.count
Issue-Key: runtime.sagemaker|InvokeEndpoint|2xx->4xx|$.scaled
Issue-Key: runtime.sagemaker|InvokeEndpoint|2xx->4xx|$headers.content-type
Issue-Key: runtime.sagemaker|InvokeEndpoint|2xx->4xx|$headers.x-amzn-invoked-production-variant
Issue-Key: runtime.sagemaker|InvokeEndpoint|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker Runtime InvokeEndpoint answers 424 ModelError for an inference-component endpoint

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeEndpoint

## Description
One net-new root cause under the `runtime.sagemaker` service heading: invoking an InService endpoint through its inference component is refused with HTTP 424 instead of returning the model's response.

AWS:      Smithy (SageMaker Runtime): InvokeEndpoint takes EndpointName, Body, ContentType, Accept and InferenceComponentName, and models ModelError (HTTP 424) for a container that fails to process the request; a successful invocation answers HTTP 200 with the model's payload, the response Content-Type the container set, and the x-amzn-invoked-production-variant header naming the variant that served it. Recorded AWS answers 200 with the container's JSON-shaped result, Content-Type 'text/html; charset=utf-8' as the container set it, and x-amzn-invoked-production-variant = the variant name.
Emulator: HTTP 424 with Content-Type application/json and none of the response members — so the 424 ModelError path is taken for an endpoint whose component is reported InService.
Why:      inference through an inference component is the whole point of the resource: no client can get a prediction, and the 424 ModelError tells it the MODEL failed, so a caller retries or fails the request permanently instead of discovering that the hosting path is not wired up. The emulator also overrides the container's response Content-Type and drops the invoked-variant header that clients use to attribute traffic in a multi-variant endpoint.
Fix:      the InvokeEndpoint data path must route a request carrying InferenceComponentName to the component's deployed model, return the container's payload with the container's Content-Type, and set x-amzn-invoked-production-variant; it must raise ModelError only when the container itself fails.
Traces:   sagemaker-inference-component-create-invoke-delete#task#18 (cluster also covers task#19).

## Evidence
sagemaker-inference-component-create-invoke-delete#task#18 (and #task#19), InvokeEndpoint: status expected 200, got 424.
  $.count expected 3, got None; $.scaled expected [6, 15, 33], got None (the recorded payload the container computes from the request body);
  $headers.x-amzn-invoked-production-variant expected 'hosting', got None;
  $headers.content-type expected 'text/html; charset=utf-8', got 'application/json'.
The preceding DescribeInferenceComponent on the same fixture answered 200, so the component was reported as deployed when the invoke was refused.

## Steps to Reproduce
1. CreateModel + CreateEndpointConfig (inference-component enabled) + CreateEndpoint; wait InService.
2. CreateInferenceComponent with one copy; wait InService.
3. InvokeEndpoint(EndpointName=E, InferenceComponentName=IC, ContentType='application/json', Body=<request payload>).
4. Expected: HTTP 200 with the container's payload, the container's Content-Type, and x-amzn-invoked-production-variant naming the variant. Observed: HTTP 424 ModelError with an application/json body and no invoked-variant header.
