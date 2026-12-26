Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 9a71e4a163131caf2f8d7b79f081dbc68998bdb9

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `9a71e4a163131caf2f8d7b79f081dbc68998bdb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job submitted with arrayProperties.size=24 onto a Fargate compute environment/queue never reaches a terminal state, so the whole array-job scenario is killed at the check's budget before a single assertion about it can be made.

AWS: recorded behavior only — the Smithy model for SubmitJob carries no state machine, so the requirement is the behavior the recording shows. Against AWS, SubmitJob with arrayProperties={"size": 24} expands into 24 children; DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED == 24 and FAILED == 0 once they finish, ListJobs across every status enumerates exactly 24 children whose arrayProperties.index values are 0..23 with no gap and no duplicate, each child reports a distinct container.taskArn, container.exitCode == 0 and exactly one entry in attempts, and each child reports both startedAt and stoppedAt. Because 24 children at the definition's vCPU against the environment's maxvCpus caps concurrency, at least one child's startedAt is at or after the earliest child's stoppedAt — the queue drains in waves. The children's own S3 effects are then observable: exactly out/shard-0..out/shard-23 exist and nothing else under out/shard-, each holding the SHA-256 of in/shard-<i> plus an IDX=<i> line agreeing with the key it wrote, with at least two distinct container hostnames across the 24. A sibling job under the same jobRole (scoped to s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/*) must have its PUT to other/ refused with HTTP 403 and error code AccessDenied, leaving nothing under other/, while its in-scope PUT to out/probe-report succeeds.

Emulator: the check is killed with 'the check timed out: its process outlived its 60s budget and was killed' while still polling DescribeJobs for the parent array job to reach SUCCEEDED/FAILED or to report a non-zero statusSummary.FAILED. The parent never settles, so none of the above is ever observed: no statusSummary, no child enumeration, no per-child taskArn/exitCode/attempts, no startedAt/stoppedAt wave evidence, no out/shard-* objects, and no AccessDenied/403 observation from the probe job.

Why: a client that submits an array job and polls DescribeJobs — the normal fan-out pattern for Batch — waits forever. Nothing downstream of the job (the objects the children write, the jobRole scope the containers observe) can be built or tested against the emulator, and a concurrency cap expressed as maxvCpus is unobservable, so a client cannot distinguish a capped environment from an unbounded one.

Fix: the Batch job-dispatch/state machine behind SubmitJob and DescribeJobs — array-job child expansion, per-child ECS task placement under the compute environment's maxvCpus, and the transition of children and the parent to a terminal status (with per-child container.exitCode, attempts, startedAt and stoppedAt recorded).

This resembles, but is not covered by, several open issues describing the same scenario (for example 20261226T092008Z-batch-s3-a-24-wide-batch-array-job-d48e21.md and 20261226T085721Z-batch-s3-a-24-wide-batch-array-job-ac552d.md); the replay report does not mark this check as owned by any of them, so it is filed here with its own replay key.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (verdict: mismatch).

Expected (AWS): DescribeJobs on the array parent eventually reports status SUCCEEDED with arrayProperties.statusSummary == {"SUCCEEDED": 24, "FAILED": 0}; 24 children enumerate with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and one attempt each, and startedAt/stoppedAt on every child with at least one child starting at/after the first child stopped. Then out/shard-0..out/shard-23 exist (and nothing else under out/shard-), each carrying the SHA-256 of the matching in/shard-<i> and an 'IDX=<i> ... HOST=<host>' line, with >= 2 distinct hosts; and the probe job's report records DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok with nothing left under other/.

Actual (emulator): no terminal status is ever reached. The check's process is killed at its 60s budget — 'Error: the check timed out: its process outlived its 60s budget and was killed' — while polling for 'array job <id> terminal'. No statusSummary, no children, no S3 objects and no AccessDenied observation are produced.

## Steps to Reproduce
1. Create an S3 bucket and seed in/shard-0 .. in/shard-23 with distinct bytes.
2. Create a jobRole granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an execution role and a CloudWatch log group.
3. Create a Fargate compute environment with a maxvCpus that caps concurrency below 24 at the job definition's vCPU, and a job queue on it.
4. Register a job definition running a container program that hashes in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes out/shard-<index>.
5. Call SubmitJob with arrayProperties={"size": 24}; also submit a second job under the same jobRole that PUTs to other/ (expected refused) and to out/probe-report (expected accepted).
6. Poll DescribeJobs on the array parent for status in {SUCCEEDED, FAILED} or a non-zero arrayProperties.statusSummary.FAILED.

Observed: step 6 never terminates; the check is killed at its budget. Expected: the parent settles SUCCEEDED with statusSummary {"SUCCEEDED": 24, "FAILED": 0}, ListJobs enumerates 24 distinct children, and the S3 effects and the 403/AccessDenied refusal described above are observable.
