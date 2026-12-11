Issue-Source: trace-sweep-divergence
Issue-Trace: processing-job-script-output-and-delete
Issue-Step: teardown#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: processing-job-script-output-and-delete sagemaker-batch-transform-job-scores-csv-with-trained-model
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: logs|DescribeLogStreams|2xx->4xx|status
Issue-Related: 20261210T034307Z-logs-cloudwatch-logs-describelogstreams-refuses-the-sagemaker-processing-job.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7e67b7ac2fa5b6f453c5fb5adb482c63b01b4263

# CloudWatch Logs log groups for SageMaker jobs are never created, so DescribeLogStreams refuses

> _Note: this issue was identified against the code base at commit `7e67b7ac2fa5b6f453c5fb5adb482c63b01b4263`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLogStreams

## Description
2 net-new causes under the `logs` service heading, one root behavior: the log group a SageMaker job writes to is never created by the job execution path, so DescribeLogStreams answers a not-found refusal where AWS answers 200 with the job's streams.

Cause 1 of 2 — the processing-job log group does not exist (fixture processing-job-script-output-and-delete, step teardown#13).
AWS:      Smithy (CloudWatch Logs): DescribeLogStreams takes logGroupName (@length 1..512, @pattern ^[\.\-_/#A-Za-z0-9]+$) and models InvalidParameterException, ResourceNotFoundException (both 400) and ServiceUnavailableException (500); ResourceNotFoundException means the named group does not exist. SageMaker creates the processing-job log group on the caller's behalf when a job runs and writes one stream per container, so the recorded response is HTTP 200 with the job's logStreams (the fixture polls for that 200).
Emulator: HTTP 400 with {"__type": "ResourceNotFoundException", "message": "The specified log group does not exist."} on every polling attempt — the group is never created, so no job log is retrievable. The refusal's status, code and message are AWS's own for a genuinely absent group (that message is wholly fixed text, no variable part); the defect is that the group and its streams are never produced.
Why:      job logs are the only way a client diagnoses a processing job; a caller that tails or archives them gets a refusal indistinguishable from 'you named the wrong group', and any wait-for-streams step blocks for its whole budget.
Fix:      the SageMaker processing-job execution path must create the job's CloudWatch Logs group and a stream per container and emit container output into it, so the logs DescribeLogStreams handler resolves the group.
Traces:   processing-job-script-output-and-delete#teardown#13.

Cause 2 of 2 — the batch-transform-job log group does not exist either (fixture sagemaker-batch-transform-job-scores-csv-with-trained-model, step teardown#17).
AWS:      as Cause 1: SageMaker creates the transform job's log group and a stream per container while the job runs, so the recorded DescribeLogStreams response is HTTP 200 with that job's streams.
Emulator: HTTP 400 instead of 200 — the transform job's group is absent, so its streams are unreadable.
Why:      the same loss of observability for a completed batch transform job: a client cannot read the container output that explains a scoring run's result.
Fix:      same component as Cause 1, on the transform-job execution path: create the job's log group and per-container streams and write container output into them.
Traces:   sagemaker-batch-transform-job-scores-csv-with-trained-model#teardown#17.

Note: open issue 20261210T034307Z-logs-cloudwatch-logs-describelogstreams-refuses-the-sagemaker-processing-job.md describes the same symptom for the processing-job group, but the replay reports both clusters as neither already filed nor owned (its recorded replay key has drifted — the key is now service=logs|DescribeLogStreams|status=200->400|keys=$,status), so both bindings are re-filed here to keep them replayable; the transform-job group is net-new to that issue.

## Evidence
Cause 1 — processing-job-script-output-and-delete#teardown#13, DescribeLogStreams: status expected 200, got 400; poll: status 400, not the graded 200 after 24 attempts; body {'__type': 'ResourceNotFoundException', 'message': 'The specified log group does not exist.'} (expected: a 200 body with the job's logStreams).
Cause 2 — sagemaker-batch-transform-job-scores-csv-with-trained-model#teardown#17, DescribeLogStreams: status expected 200, got 400.

## Steps to Reproduce
Cause 1:
1. CreateProcessingJob with a container entrypoint that writes to stdout; wait for ProcessingJobStatus=Completed.
2. DescribeLogStreams(logGroupName='/aws/sagemaker/ProcessingJobs') — expect HTTP 200 with a stream for the job. Observed: HTTP 400 ResourceNotFoundException 'The specified log group does not exist.' on every attempt.

Cause 2:
1. CreateModel + CreateTransformJob that scores a CSV with the trained model; wait for TransformJobStatus=Completed.
2. DescribeLogStreams on the transform job's log group ('/aws/sagemaker/TransformJobs') — expect HTTP 200 with the job's streams. Observed: HTTP 400.
