Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
Issue-Key: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative|_poll_for_objects#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: 97b096633b9e8a7c0d0d59370e995c71f6699a50

# s3__sagemaker: the endpoint data-capture permission-boundary check reaches no verdict — a DataCaptureConfig endpoint never becomes readable as InService and no capture objects are observable, so neither the blocked nor the granted capture leg is ever graded

> _Note: this issue was identified against the code base at commit `97b096633b9e8a7c0d0d59370e995c71f6699a50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
This issue carries 1 root cause.

Why this is not already covered: the replay marked this check neither ALREADY FILED nor OWNED by any open issue. Open issue 20261207T182741Z-s3-sagemaker-the-processing-job-s3-permission-boundary.md describes the same shape of failure for CreateProcessingJob and carries only that check's replay key; open 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md and 20261025T095709Z-s3-sagemaker-cross-service-s3-sagemaker-flows-blocked-an-accepted.md cover training/processing/pipeline job execution, not the hosted-endpoint data-capture plane. None of them carries this check's replay key, so each would close with this check unrun; close it together with them.

Cause 1 of 1: the hosted-endpoint data-capture flow never settles, so NEITHER the negative contract (an endpoint whose execution role lacks s3:PutObject on the DataCaptureConfig destination still serves inference 200 but writes NO capture object) NOR the positive control (an otherwise identical role that does grant s3:PutObject writes capture objects for the same invocations) is ever produced. Failing check id for this cause: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models CreateEndpoint(EndpointName, EndpointConfigName) -> EndpointArn, and DescribeEndpoint -> {EndpointStatus (required, enum EndpointStatus = OutOfService | Creating | Updating | SystemUpdating | RollingBack | InService | Deleting | Failed | UpdateRollbackFailed), FailureReason, DataCaptureConfig: DataCaptureConfigSummary, ProductionVariants, ...}; CreateEndpointConfig's DataCaptureConfig has required InitialSamplingPercentage (@range 0..100), DestinationS3Uri (@pattern ^(https|s3)://([^/])/?(.*)$) and CaptureOptions, documented as "Configuration to control how SageMaker AI captures inference data." Recorded behavior: an endpoint created from a config carrying DataCaptureConfig{EnableCapture: true, InitialSamplingPercentage: 100, CaptureOptions: [Input, Output]} reaches DescribeEndpoint EndpointStatus 'InService' regardless of whether its execution role can write the capture destination — capture permission is NOT a hosting precondition — and InvokeEndpoint answers HTTP 200 either way. Capture delivery itself is authorized against the execution role: with s3:PutObject on the destination prefix, objects appear under that prefix for the invocations; without any grant on the capture bucket, no object ever appears under that prefix while inference keeps answering 200. The recording states no error code for the blocked leg: the divergence is in the absence/presence of the capture objects and in the endpoint reaching a terminal, readable EndpointStatus.

Emulator: the check ends with "Check timed out after 60.0s" and NOT ONE assertion is evaluated — the endpoints' EndpointStatus, the InvokeEndpoint HTTP status, and whether capture objects appear under either prefix are all unknown. The budget is consumed in the check's own terminal-state waits: _wait_for_endpoints_terminal polls DescribeEndpoint for EndpointStatus in ('InService','Failed') with interval_s=20.0 (its own timeout_s=900), and _poll_for_objects then lists the capture prefix with interval_s=15.0 (its own timeout_s=240). Hypothesis: the two endpoints are not already in a terminal EndpointStatus on the first describe, so a single 20 s sleep per round is enough to exhaust the cap before any invocation is made.

Why: data capture is how a client proves its Model Monitor wiring is correct, and the permission boundary is what tells it the capture role is mis-scoped WITHOUT breaking serving. A client gets neither signal: it cannot tell "the endpoint is still Creating" from "the endpoint is InService and capture is blocked" from "capture is working", and nothing proves that a role without s3:PutObject leaves the capture prefix empty while inference still answers 200 — the exact distinction the operation exists to expose.

Fix: the SageMaker hosted-endpoint plane — the endpoint state machine behind CreateEndpoint/DescribeEndpoint, which must drive a created endpoint to a terminal EndpointStatus ('InService', or 'Failed' with a FailureReason) promptly instead of leaving it non-terminal, independently of the execution role's capture-destination grant; and the data-capture delivery path of that plane, which must evaluate the execution role against the DataCaptureConfig DestinationS3Uri and write capture objects only when the role grants s3:PutObject there, while InvokeEndpoint keeps answering 200 in both cases.

Traces: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative (killed at the 60 s per-check cap before its first assertion).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 3080/3434 checks passed (89.7%); 289 mismatched, 65 errored. Under service heading `s3__sagemaker` this check is the only failure the report marked neither ALREADY FILED nor OWNED by an open issue.

[mismatch] s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
  Error: Check timed out after 60.0s

Check intent (from the replayed check's own docstring): "An endpoint whose role lacks s3:PutObject on the DataCaptureConfig destination still answers inference with 200 but writes no capture objects, while a sibling endpoint whose role has the grant writes capture objects for the same invocations."

Setup and blocking waits read from the check source:
  two execution roles trusted by sagemaker.amazonaws.com, both granting s3:GetObject on the model artifact and the logs actions; only 'withwrite' also grants s3:PutObject on arn:aws:s3:::<capture bucket>/<capture prefix>/*
  two endpoint configs, each with DataCaptureConfig{EnableCapture: True, InitialSamplingPercentage: 100, DestinationS3Uri: "s3://<capture bucket>/<capture prefix>/<label>", CaptureOptions: [{CaptureMode: Input}, {CaptureMode: Output}]}
  _wait_for_endpoints_terminal(sm, [...], timeout_s=900, interval_s=20.0): loops on DescribeEndpoint(EndpointName=...)['EndpointStatus'] in ('InService','Failed')
  then 3x InvokeEndpoint per endpoint, then _poll_for_objects(s3, <capture bucket>, "<prefix>/withwrite/", timeout_s=240, interval_s=15.0) and the same for "<prefix>/nowrite/" with a window calibrated off the positive control's measured latency

Expected (AWS):
  - both endpoints: DescribeEndpoint EndpointStatus == 'InService' (capture permission must not affect hosting; a Failed endpoint would carry FailureReason)
  - InvokeEndpoint against the nowrite endpoint: HTTP 200 for every call
  - positive control: at least one object under "<prefix>/withwrite/" in the capture bucket
  - negative: NO object under "<prefix>/nowrite/" within the calibrated window
Actual (emulator): no verdict — killed at the 60 s per-check cap while polling DescribeEndpoint for a terminal EndpointStatus, so no EndpointStatus, no InvokeEndpoint HTTP status and no capture-object listing was observed for either endpoint. Bucket, prefix, role, model, endpoint-config and endpoint names are per-run values and are not part of the requirement.

Related open issues that do NOT carry this check's replay key: 20261207T182741Z-s3-sagemaker-the-processing-job-s3-permission-boundary.md, 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md, 20261025T095709Z-s3-sagemaker-cross-service-s3-sagemaker-flows-blocked-an-accepted.md.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, then replay simparity-behavioral-aws-v1 and re-run s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.
2. Create an artifact bucket and a capture bucket; PutObject the model tarball at 'model/xgboost-model.tar.gz'.
3. Create two execution roles trusted by sagemaker.amazonaws.com. Both grant s3:GetObject on the artifact object and the CloudWatch Logs actions; only the second also grants s3:PutObject on arn:aws:s3:::<capture bucket>/<capture prefix>/*.
4. For each role, CreateModel, then CreateEndpointConfig with DataCaptureConfig{EnableCapture: true, InitialSamplingPercentage: 100, DestinationS3Uri: "s3://<capture bucket>/<capture prefix>/<label>", CaptureOptions: [Input, Output]}, then CreateEndpoint.
5. Call DescribeEndpoint ONCE per endpoint and read EndpointStatus — AWS's recording has both endpoints reach 'InService' promptly, and the missing capture grant must NOT make hosting fail.
6. InvokeEndpoint three times against each endpoint: every call must answer HTTP 200, including on the endpoint whose role cannot write the capture destination.
7. ListObjectsV2 on the capture bucket: objects must appear under "<prefix>/withwrite/", and NO object may ever appear under "<prefix>/nowrite/".
8. Against the emulator the run is killed at the 60 s per-check cap in step 5, so none of steps 5-7 is observable. The check must pass before this issue is closed.
