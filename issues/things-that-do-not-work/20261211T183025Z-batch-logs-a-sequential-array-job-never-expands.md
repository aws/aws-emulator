Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_paginate#6|Timeout|return out
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 1392313035be245954308121b2e489c5ad126aa1

# batch__logs: a SEQUENTIAL array job never expands or dispatches its children, so the array never settles and the one-at-a-time ascending-index ordering contract is unobservable (1 cause)

> _Note: this issue was identified against the code base at commit `1392313035be245954308121b2e489c5ad126aa1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the single failing behavioral check the suite lists under `### batch__logs` that this replay marked neither ALREADY FILED nor OWNED. The other three failures under that heading are OWNED by existing issues and were skipped.

Naming the open issues that look similar but were NOT reported as carrying this check's replay key in this replay (so this face is filed here rather than skipped): 20261211T102137Z-batch-logs-sequential-array-job-children-are-never.md and 20261207T221315Z-batch-logs-a-sequential-array-job-s-children--r2.md both record this same check id, but under replay keys (`...|_await_group_settled#6|Timeout|return view` and `...|_poll_until#6|Timeout|return last` respectively) that did not match this run's key; 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md covers only the NEGATIVE face (a failing child's exit code and the blocking of its successors); 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md covers the capacity-cap face; 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md covers a placed NON-array job ending FAILED; 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md describes array-job submission being unimplemented. None of those was reported as owning this check's key in this replay.

=== Cause 1 of 1: an array job's children are never expanded, placed or run, so the array never reaches a terminal JobStatus and the SEQUENTIAL serialisation contract cannot be observed ===

AWS: Smithy (com.amazonaws.batch): `SubmitJob.arrayProperties` is `ArrayProperties{size:Integer}` — "The size of the array job". `SubmitJob.dependsOn` is a list of `JobDependency{jobId:String, type:ArrayJobDependency}`, and `ArrayJobDependency` is the enum [N_TO_N, SEQUENTIAL]. `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job. This parameter is returned for array job children"; `ArrayPropertiesDetail.statusSummary` is "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs", keyed by `JobStatus` = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. `ContainerDetail.exitCode` is "The exit code returned upon completion" and `ContainerDetail.logStreamName` is "The name of the Amazon CloudWatch Logs log stream that's associated with the container ... Each container attempt receives a log stream name when they reach the RUNNING status". A `JobDependency` carrying `type=SEQUENTIAL` and NO `jobId` is the self-referential sequential-array form: the dependency holds between the children of that same submission. In AWS a size-N array job submitted with that dependency onto a managed Fargate compute environment whose maxVcpus could run every child simultaneously (so capacity is demonstrably not what serialises them) expands into children named `<arrayJobId>:0` .. `<arrayJobId>:N-1`; each child is placed and runs its own container; ListJobs scoped to the array job and enumerated across every JobStatus lists exactly those N children; DescribeJobs settles each child to `SUCCEEDED` with `container.exitCode` 0 and `arrayProperties.index == i`; the parent settles to `SUCCEEDED` with `arrayProperties.statusSummary.SUCCEEDED == N`; each child's container stdout is delivered to its OWN awslogs stream in the configured log group (per-child stream naming: recorded behavior only) and the log group holds exactly those N streams and nothing else; and because the dependency is SEQUENTIAL, for every i>0 child i's FIRST logged line is not earlier than child i-1's LAST logged line. No HTTP status or error code is at issue — in the recording every call succeeds and the jobs simply settle.

Emulator: the scenario never progresses. The replayed check is cut off by the runner cap with `Error: Check timed out after 60.0s`, having observed no array expansion, no child placement, no terminal JobStatus on the array parent or on any `<arrayJobId>:<i>`, and no delivered log events. Consequently not one of the ordering, `container.exitCode`, `arrayProperties.index`, `statusSummary` or per-child-stream assertions is ever evaluated. The divergence is a never-settling job, not a refusal: nothing is answered non-2xx, and no error code or error message is produced at all.

Why: a client that submits an array job and waits on it — DescribeJobs polling on the parent or on `<arrayJobId>:<i>`, or tailing the children's awslogs streams — waits forever, so any downstream stage gated on the array completing deadlocks. `container.exitCode` and `arrayProperties.statusSummary` are never reported, so failure classification and progress reporting are impossible. And the SEQUENTIAL guarantee — that at most one child runs at a time, in ascending index order — cannot be relied on at all, which is the entire reason a client chooses that dependency type for an ordered pipeline.

Fix: the Batch array-job placement and execution path behind SubmitJob — the expansion of `arrayProperties.size` into `<arrayJobId>:<i>` children, the self-referential SEQUENTIAL dependency scheduler that must release child i only once child i-1 is terminal, the job runtime that drives a child RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED and records `container.exitCode`, the awslogs delivery that writes each child's container output to its own stream in the configured log group, and the DescribeJobs/ListJobs state projection of `arrayProperties.index` and `arrayProperties.statusSummary`.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Suite: 1283/1457 passed (88.1%); mismatched 140, errored 34. Service `batch__logs` 6/10 (60%), 4 failed — three of those are marked OWNED by existing issues; the one below is marked neither ALREADY FILED nor OWNED.

[mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order

Expected (AWS), from the check body:
  - the array parent ends `status == "SUCCEEDED"` with `arrayProperties.statusSummary.SUCCEEDED` equal to the array size;
  - ListJobs enumerated across every JobStatus lists exactly the array's children, named `<arrayJobId>:<i>`;
  - DescribeJobs on each child returns `status == "SUCCEEDED"`, `container.exitCode == 0` and `arrayProperties.index == i`;
  - each child reports its OWN awslogs stream (the streams are pairwise distinct) and that stream holds exactly the two lines its container printed, `BEGIN=<i>` then `END=<i>` — so an emulator that echoed the command back, or that left `$AWS_BATCH_JOB_ARRAY_INDEX` unexpanded, must not pass;
  - the log group holds exactly those child streams and nothing else;
  - for every i>0, child i's `BEGIN=<i>` timestamp is not earlier than child i-1's `END=<i-1>` timestamp — the SEQUENTIAL ordering requirement.

Actual (emulator): `Error: Check timed out after 60.0s`. The array job never reaches a terminal JobStatus, no child is enumerated or described, and no BEGIN/END event is delivered to the log group, so none of the above is produced. No HTTP status, error code or error message is returned — the job simply never settles.

The 60 s figure is this run's harness budget, and the array size (3), the 15 s per-child dwell, the 0.25-vCPU child size and the maxVcpus=4 compute environment are the check's own inputs — none of them is part of the requirement. The requirement is that array children are expanded and dispatched at all, that each settles with its own exit code, index and log stream, and that under a SEQUENTIAL dependency child i does not begin before child i-1 has ended.

## Steps to Reproduce
1. CreateLogGroup for an awslogs destination, and create an IAM Fargate task execution role permitting logs:CreateLogStream and logs:PutLogEvents on it.
2. CreateComputeEnvironment (MANAGED/FARGATE, computeResources.maxVcpus=4) and poll it to VALID; CreateJobQueue attached to it and poll to VALID/ENABLED. (4 vCPUs against three 0.25-vCPU children means capacity is never what serialises the children.)
3. RegisterJobDefinition (container, resourceRequirements VCPU 0.25 / MEMORY 512) with logConfiguration logDriver=awslogs pointed at that log group and command ["sh","-c","echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"].
4. SubmitJob to that queue with arrayProperties={"size":3} and dependsOn=[{"type":"SEQUENTIAL"}] — a dependency with a type and NO jobId, the self-referential sequential-array form.
5. Poll DescribeJobs on the returned array job id until terminal; then ListJobs scoped to that array job across every JobStatus, and DescribeJobs each of `<arrayJobId>:0`, `:1`, `:2`.
6. FilterLogEvents the log group for each child's reported stream and compare the BEGIN=/END= timestamps across indexes.

Observed: the parent never goes terminal, ListJobs enumerates no children, and no BEGIN/END event is ever delivered; the run is cut off by the harness cap. In AWS the parent settles SUCCEEDED with statusSummary.SUCCEEDED == 3, each child settles SUCCEEDED with container.exitCode 0 and arrayProperties.index == i in its own distinct stream, and child i's BEGIN never predates child i-1's END.
