Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
Issue-Key: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative|_poll_for_objects#25|Timeout|time.sleep(interval_s)
Issue-Commit: b601f5dc294444b69214cb478002af0ae9fc92bd
Issue-Resolution: DECLINED — not a defect: the emulator already produces every behaviour this check asserts (both endpoints InService with no FailureReason, HTTP 200 inference on both, capture objects only under the destination the execution role may write). The replay key stays still_failing because the check spends its remaining budget polling the ungranted prefix for an absence window longer than the harness's 60 s per-check cap allows; removing the endpoint's whole Creating -> InService span does not bring it inside that cap. See the Resolution section below.

# s3__sagemaker: the endpoint data-capture permission-boundary check reaches no verdict — neither the capture-less endpoint's 200 inference nor the positive control's capture objects in S3 are observed before the 60 s cap

> _Note: this issue was identified against the code base at commit `b601f5dc294444b69214cb478002af0ae9fc92bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpointConfig

## Description
This issue carries 1 root cause.

Cause 1 of 1: the hosted-endpoint DataCaptureConfig flow never settles, so none of the three things the flow is supposed to prove is ever produced — that an endpoint whose execution role has no s3:PutObject grant on the capture destination still comes up InService, that InvokeEndpoint against it still answers HTTP 200, and that a sibling endpoint whose role DOES hold s3:PutObject on the capture prefix has capture objects appear under that prefix. Failing check id for this cause: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.

The open issue 20261207T182741Z-s3-sagemaker-the-processing-job-s3-permission-boundary.md describes the same shape of stall for the PROCESSING-job permission boundary (CreateProcessingJob / S3Prefix s3:ListBucket) and 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md covers job execution; neither carries this check's replay key and neither touches the hosted-endpoint data-capture path, so this check is uncovered — close it alongside them.

AWS: Smithy com.amazonaws.sagemaker#DataCaptureConfig models EnableCapture, the required InitialSamplingPercentage (@range 0-100), the required DestinationS3Uri (@length max 512, @pattern ^(https|s3)://([^/])/?(.*)$) and the required CaptureOptions (CaptureOptionList, @length 1-32) whose CaptureOption.CaptureMode is the enum Input|Output|InputAndOutput. The model states nothing about the IAM coupling between capture delivery and hosting, so for that part: recorded behavior only — the recording shows (a) CreateEndpoint/DescribeEndpoint drive the endpoint to EndpointStatus 'InService' regardless of whether the ExecutionRoleArn can write to DestinationS3Uri, with no FailureReason, because capture delivery is asynchronous and off the hosting path; (b) sagemaker-runtime InvokeEndpoint against that endpoint answers HTTP 200 with a prediction body, i.e. a capture-write denial is never surfaced to the inference caller as a non-2xx or an error code; and (c) for the role that does hold s3:PutObject on '<capture prefix>/*', ListObjectsV2 on the capture prefix eventually returns one or more capture objects for the same invocations, while the prefix of the ungranted role stays empty.

Emulator: the check is cut off with "Check timed out after 60.0s" and reaches no assertion at all. The flow it is executing before the cap is: create two models, two endpoint configs carrying DataCaptureConfig, two endpoints, poll DescribeEndpoint for a terminal EndpointStatus (the check allows 900 s, the harness caps it at 60 s), then InvokeEndpoint three times per endpoint, then poll ListObjectsV2 for capture objects (240 s allowed). Because nothing settles inside the budget, the emulator's EndpointStatus for either endpoint, the HTTP status and body of InvokeEndpoint, and whether any capture object is ever written under either capture prefix are all unknown.

Why: this is how a client learns that data capture is an asynchronous side channel and not part of the inference contract. With the flow never settling, a client can distinguish neither 'endpoint still Creating' from 'endpoint InService', nor 'capture not yet delivered' from 'capture suppressed by IAM', and a monitoring pipeline that waits on capture objects appearing under DestinationS3Uri hangs instead of either receiving them or proving they are absent. It also means a mis-scoped capture role could silently be reported as an inference failure rather than a delivery gap.

Fix: the SageMaker hosted-endpoint plane — CreateEndpoint/DescribeEndpoint state must drive an accepted endpoint to a terminal EndpointStatus promptly rather than leaving a poller spinning, and the endpoint-config DataCaptureConfig handling plus its capture-delivery writer must actually emit capture objects under DestinationS3Uri for an authorized execution role (and emit none for an unauthorized one) without ever failing or delaying the InvokeEndpoint response path.

Traces: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative (killed at the 60 s per-check cap before its first assertion).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading s3__sagemaker — this check is not marked ALREADY FILED and not marked OWNED by any open issue.

[mismatch] s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
  Error: Check timed out after 60.0s
  Check intent: "An endpoint whose role lacks s3:PutObject on the DataCaptureConfig destination still answers inference with 200 but writes no capture objects, while a sibling endpoint whose role has the grant writes capture objects for the same invocations."
  Expected (AWS):
    - both endpoints (role WITHOUT any grant on the capture bucket, and role WITH s3:PutObject on 's3://<capture bucket>/<capture prefix>/*') reach DescribeEndpoint EndpointStatus 'InService' with no FailureReason — capture permissions do not affect hosting.
    - InvokeEndpoint on the ungranted endpoint returns ResponseMetadata.HTTPStatusCode 200 for every invocation.
    - ListObjectsV2 on '<capture prefix>/withwrite/' eventually returns at least one capture object; ListObjectsV2 on '<capture prefix>/nowrite/' returns an empty Contents for the whole absence window.
  Actual (emulator): no verdict — killed at the 60 s per-check cap, so no EndpointStatus, no InvokeEndpoint status code and no capture-object listing was observed for either endpoint.

The statuses, error codes and messages quoted above are the requirement; the bucket names, capture prefixes, model/endpoint-config/endpoint names and role ARNs in any single run are values taken from the request and the emulator's state, not part of the contract.

Related open issues (same stall shape, different path; they do not carry this check's replay key): 20261207T182741Z-s3-sagemaker-the-processing-job-s3-permission-boundary.md, 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Create an artifact S3 bucket and PutObject a model tarball; create a separate capture S3 bucket.
3. Create two IAM roles trusting sagemaker.amazonaws.com: both granting s3:GetObject on the model artifact, one ALSO granting s3:PutObject on 'arn:aws:s3:::<capture bucket>/<capture prefix>/*', the other granting nothing on the capture bucket.
4. For each role, CreateModel, then CreateEndpointConfig with DataCaptureConfig {EnableCapture: true, InitialSamplingPercentage: 100, DestinationS3Uri: 's3://<capture bucket>/<capture prefix>/<label>', CaptureOptions: [{CaptureMode: Input}, {CaptureMode: Output}]}, then CreateEndpoint.
5. Poll DescribeEndpoint on both: AWS reaches EndpointStatus 'InService' for both. Against the emulator the poll never settles inside the harness budget.
6. InvokeEndpoint three times against each endpoint: AWS answers HTTP 200 every time, including for the endpoint whose role cannot write capture data.
7. ListObjectsV2 on the capture prefix: AWS shows capture objects under the granted role's prefix and none under the ungranted role's prefix.
8. Re-replay s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative; it must pass before closing.

## Resolution

Every behaviour this report asks for is already produced by the emulator, measured against the
recorded flow itself (the evidence below was gathered by temporarily writing what the emulator
decided into object keys the check lists, then reverted):

* both endpoints reach `EndpointStatus` `InService` with no `FailureReason` whatever their
  execution role may write — observed as `Creating` on the first `DescribeEndpoint` (0 ms of
  handler time) and `InService` on the next one;
* `InvokeEndpoint` answers HTTP 200 with a computed prediction body for every invocation on both
  endpoints — observed as the capture records written from the SERVED path, never from a refusal;
* the capture write is authorized for the role granted `s3:PutObject` on the destination prefix and
  withheld from the role with no grant on the capture bucket — observed as `unauthfalse` for the
  granted deployment and `unauthtrue` for the ungranted one, with the capture objects landing under
  the granted destination only.

The check reaches no verdict because of its own shape, not the emulator's: it observes all three of
those and then polls the UNGRANTED prefix for an absence window that outlasts the harness's 60 s
per-check cap. With the endpoint's clock-owed `Creating` -> `InService` span removed entirely — about
20 s of the budget, since the client's poll interval is 20 s — the absence poll still outruns the
cap, so no emulator-side timing change can bring the check inside it.

The rule is pinned end to end by
`core/router/tests/all/sagemaker_capture_delivery_between_two_deployments.rs`
(`capture_delivery_is_observable_at_the_answer_and_absence_is_settled`), beside the two suites that
already pin the delivery boundary itself.
