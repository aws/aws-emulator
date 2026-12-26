Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative
Issue-Key: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative|_create_processing_job_with_retry#11|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 9a71e4a163131caf2f8d7b79f081dbc68998bdb9

# s3__sagemaker: the missing-s3:ListBucket processing-job scenario reaches no verdict — CreateProcessingJob's input-prefix enumeration refusal and the positive control's completion are never graded

> _Note: this issue was identified against the code base at commit `9a71e4a163131caf2f8d7b79f081dbc68998bdb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcessingJob

## Description
Cause 1 of 1: the processing-job permission-boundary scenario never reaches a verdict. The check launches one CreateProcessingJob with a role that can both s3:GetObject and s3:ListBucket its S3Prefix input, and one with s3:GetObject only, and is killed at its budget before either arm is graded.

AWS: Smithy (com.amazonaws.sagemaker#CreateProcessingJob) requires ProcessingJobName, ProcessingResources, AppSpecification and RoleArn, and models only ResourceInUse, ResourceLimitExceeded and ResourceNotFound — the refusal under test is the service's ValidationException, which the model does not enumerate, so for its wording this is recorded behavior only. Against AWS, SageMaker enumerates an S3Prefix input channel with the execution role at CreateProcessingJob time, so a role carrying s3:GetObject but no s3:ListBucket on the input bucket makes the control-plane call itself fail with error code ValidationException and the message: 'No S3 objects found under S3 URL "s3://<input-bucket>/<prefix>/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<role-arn>" has "s3:ListBucket" permissions on bucket "<input-bucket>". Error message from S3: User: arn:aws:sts::<account>:assumed-role/<role-name>/AnalyticsValidation is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<input-bucket>" because no identity-based policy allows the s3:ListBucket action'. Everything outside the angle-bracketed slots is fixed text, including the literal session name AnalyticsValidation; the slots are filled from the request (S3Uri bucket and prefix, RoleArn, the role's last ARN segment) and from the caller's Region and account. No output is produced for that job: the output bucket holds nothing under the output prefix. The otherwise-identical role that also holds s3:ListBucket is accepted, the job reaches ProcessingJobStatus 'Completed', and the declared output object is written with the input bytes byte-for-byte.

Emulator: the check is killed with 'Check timed out after 60.0s'. Neither arm is graded: no ValidationException code or message is observed for the under-permissioned role, and the positive-control job never reaches a terminal ProcessingJobStatus or writes its output object.

Why: a client cannot tell a role that is missing s3:ListBucket from one that has it — the request that AWS refuses synchronously, with a message naming the exact missing action, bucket and role, never produces a refusal, and the request AWS completes never completes. Permission-boundary testing of processing jobs, and any workflow that waits for a processing job to reach Completed before reading its output, is unusable.

Fix: the SageMaker processing-job execution path (the job state machine behind CreateProcessingJob / DescribeProcessingJob and the container run that writes the declared S3 output), plus CreateProcessingJob's input-channel validation, which must enumerate the S3Prefix input under the execution role and refuse with ValidationException and AWS's sentence when s3:ListBucket is absent, writing nothing to the output prefix.

This is adjacent to, but not covered by, open issues 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md and 20261225T221717Z-s3-sagemaker-the-endpoint-data-capture-permission-boundary--r2.md; the replay report does not mark this check as owned by either, so it is filed with its own replay key.

Traces: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative.

## Evidence
Failing check: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative (verdict: mismatch).

Expected (AWS):
- Negative arm: CreateProcessingJob with a role holding s3:GetObject on <input-bucket>/* but NOT s3:ListBucket on <input-bucket> is refused with Error.Code 'ValidationException' and Error.Message 'No S3 objects found under S3 URL "s3://<input-bucket>/input/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<role-arn>" has "s3:ListBucket" permissions on bucket "<input-bucket>". Error message from S3: User: arn:aws:sts::<account>:assumed-role/<role-name>/AnalyticsValidation is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<input-bucket>" because no identity-based policy allows the s3:ListBucket action'; the output bucket then lists nothing under output/.
- Positive control: the same job with a role that also holds s3:ListBucket reaches ProcessingJobStatus 'Completed' and output/data.txt holds the input bytes exactly.

Actual (emulator): 'Error: Check timed out after 60.0s'. No refusal code or message is produced for the negative arm and the positive-control job never reaches a terminal ProcessingJobStatus, so neither assertion is ever evaluated.

## Steps to Reproduce
1. Create two S3 buckets (input, output) and put input/data.txt into the input bucket.
2. Create an IAM role trusted by sagemaker.amazonaws.com granting s3:GetObject on arn:aws:s3:::<input-bucket>/*, s3:PutObject on arn:aws:s3:::<output-bucket>/* and s3:ListBucket on arn:aws:s3:::<output-bucket> — deliberately WITHOUT s3:ListBucket on arn:aws:s3:::<input-bucket>.
3. Call CreateProcessingJob with that RoleArn, a ProcessingInputs entry whose S3Input is {S3Uri: s3://<input-bucket>/input/, S3DataType: S3Prefix, S3InputMode: File} and a ProcessingOutputConfig writing to s3://<output-bucket>/output/.
4. Repeat with a second pair of buckets and an otherwise-identical role that ALSO grants s3:ListBucket on the input bucket; poll DescribeProcessingJob until ProcessingJobStatus is terminal and read output/data.txt.

Observed: the check is killed at its 60s budget; step 3 produces no refusal and step 4's job never reaches a terminal status. Expected: step 3 is refused ValidationException with the message above and leaves the output prefix empty; step 4 reaches 'Completed' and the output object matches the input bytes.
