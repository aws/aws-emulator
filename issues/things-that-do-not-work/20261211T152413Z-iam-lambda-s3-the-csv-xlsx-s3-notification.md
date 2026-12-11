Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: b80f306c9cc98891b5199aaceb2c1745be279c4b

# iam__lambda__s3: the CSV→xlsx S3-notification pipeline reaches no verdict — the armed ObjectCreated notification never yields a converted .xlsx object, so the e2e lifecycle check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `b80f306c9cc98891b5199aaceb2c1745be279c4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
Cause 1 of 1: the end-to-end estate "IAM role + Lambda converter + S3 bucket notification" never produces its observable effect, so the lifecycle check makes no progress and is killed by the harness. Failing check: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

AWS: recorded behavior only for the pipeline contract (the Smithy models for s3 PutBucketNotificationConfiguration and lambda Invoke describe only the call shapes, not the delivery). On AWS, after PutBucketNotificationConfiguration arms an s3:ObjectCreated:* configuration naming a Lambda function (with a lambda:InvokeFunction permission whose Principal is s3.amazonaws.com), every subsequent PutObject under the configured prefix/suffix filter asynchronously invokes the function with an S3 event record, and nothing further is called by the client; a key that the prefix/suffix filter rejects produces no invocation. The check's converter writes one object per admitted CSV at <OutputPrefix><stem>.xlsx with Content-Type application/vnd.openxmlformats-officedocument.spreadsheetml.sheet, so the verdict is read entirely from S3. The S3 User Guide puts no hard bound on arming latency ("usually takes about five minutes"), which is why the check re-uploads a new probe key every round instead of waiting on one — events that fire before the configuration arms are dropped and never redelivered.

Emulator: the check reaches no assertion: the replay detail is exactly `Error: Check timed out after 60.0s`, with no AWS error code and no non-2xx response from any call. The only unbounded-progress step in the flow is the propagation probe loop, which re-uploads a fresh key under the watched prefix each round and lists the output prefix for the derived .xlsx object. Hypothesis (not stated by the model or the recording): the armed notification never invokes the function, so no converted object ever appears and the probe loop spins until the harness kills the check; a stalled stack deploy or a notification configuration that is accepted but never armed would present identically.

Why: a client that builds the canonical event-driven S3→Lambda pipeline gets a bucket whose notification configuration reads back as configured and a function that is never run. Every downstream artefact — the converted object, its Content-Type, the negative case where a filter-rejected key yields nothing — is unobservable, and a client polling for the derived object waits indefinitely with no error to act on.

Fix: the S3 notification dispatch path — the PutBucketNotificationConfiguration handler's arming of an s3:ObjectCreated:* LambdaFunctionConfiguration and the PutObject-side event emission that invokes the named function (including the lambda:InvokeFunction permission check for the s3.amazonaws.com principal). Open issue 20261103T093042Z-cloudformation-iam-lambda-s3-a-corrected-bucket-lambda.md reports the neighbouring symptom for a CloudFormation-corrected notification and does not carry this check's replay key; 20261111T103332Z-cloudformation-iam-lambda-s3-the-permission-boundary-leg.md is a different leg of the same fixture family.

Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

## Evidence
Expected (AWS): after the estate is deployed (bucket + converter function + role) and PutBucketNotificationConfiguration arms s3:ObjectCreated:* for the raw/ prefix with the .csv suffix, a PutObject of raw/<name>.csv causes the function to run with no further client call, and a subsequent ListObjectsV2 under the stack's output prefix shows <prefix><name>.xlsx whose Content-Type is application/vnd.openxmlformats-officedocument.spreadsheetml.sheet and whose cells hold the source CSV rows; a key the filter rejects (wrong prefix or uppercase suffix) yields no object.

Actual (emulator): no verdict is produced at all. The replay detail is exactly `Error: Check timed out after 60.0s`; no ClientError was raised and no assertion fired, so the derived .xlsx object never appeared for any probe key within the harness budget — i.e. the armed notification produced no invocation (or the deploy never settled), and the check exhausted its wall clock waiting for the pipeline's only observable output.

## Steps to Reproduce
1. Create an S3 bucket and an IAM role trusting lambda.amazonaws.com with read/write on that bucket.
2. CreateFunction for a converter handler that, for each s3:ObjectCreated record under raw/ ending in .csv, GetObject's the CSV and PutObject's <OutputPrefix><stem>.xlsx with Content-Type application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.
3. AddPermission (lambda) for Principal s3.amazonaws.com on that function, then PutBucketNotificationConfiguration with a LambdaFunctionConfiguration for s3:ObjectCreated:* filtered to prefix raw/ and suffix .csv.
4. PutObject raw/<probe>.csv, then poll ListObjectsV2 under the output prefix for <OutputPrefix><probe>.xlsx — observe that it never appears.
5. Replay the behavioral check iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle to reproduce the 60 s timeout.
