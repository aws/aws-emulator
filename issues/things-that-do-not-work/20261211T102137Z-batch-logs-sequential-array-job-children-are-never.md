Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_await_group_settled#6|Timeout|return view
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f0075947f923c7190acbc035bec27fdc79b38862

# batch__logs: SEQUENTIAL array-job children are never dispatched or executed, so the one-at-a-time ascending-index ordering face never reaches a verdict (1 cause)

> _Note: this issue was identified against the code base at commit `f0075947f923c7190acbc035bec27fdc79b38862`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the single failing behavioral check the suite lists under `### batch__logs` that it marks neither ALREADY FILED nor OWNED. The other three failures under that heading are OWNED by existing issues and are skipped.

Naming the open issues that look similar but were NOT reported as carrying this check's replay key in this replay (so this face is filed here rather than skipped): 20261207T221315Z-batch-logs-a-sequential-array-job-s-children--r2.md records the same check id but under replay key `...|_poll_until#6|Timeout|return last`, which did not match this run; 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md covers only the NEGATIVE face (a failing child's exit code and the blocking of its successors); 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md covers the capacity-cap face; 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md covers a placed non-array job ending FAILED.

=== Cause 1 of 1: an array job's children are never placed or run, so the array never settles and the SEQUENTIAL serialisation contract is unobservable ===

AWS: Smithy (com.amazonaws.batch): `SubmitJob.arrayProperties` is `ArrayProperties{size:Integer}` ("The size of the array job"); `SubmitJob.dependsOn` is a list of `JobDependency{jobId:String, type:ArrayJobDependency}` and `ArrayJobDependency` is the enum [N_TO_N, SEQUENTIAL]. `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job. This parameter is returned for array job children" and `ArrayPropertiesDetail.statusSummary` is "A summary of the number of array job children in each available job status... returned for parent array jobs", keyed by `JobStatus` = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. A `JobDependency` carrying `type=SEQUENTIAL` and NO `jobId` is the self-referential sequential-array form: the dependency holds between the children of that same submission. In AWS a size-N array job submitted with that dependency onto a managed Fargate compute environment whose maxVcpus could run every child at once (so capacity is demonstrably not what serialises them) expands into children `<arrayJobId>:0 .. :N-1`; each child is placed and runs its own container; ListJobs scoped to the array job enumerates exactly N children; DescribeJobs settles each child to `SUCCEEDED` with `container.exitCode` 0 and `arrayProperties.index == i`; the parent settles to `SUCCEEDED` with `arrayProperties.statusSummary.SUCCEEDED == N`; and because the dependency is SEQUENTIAL, child i's FIRST container output line is not earlier than child i-1's LAST line. Each child writes its container's stdout to its own awslogs stream in the configured log group (per-child stream naming: recorded behavior only), and the log group holds exactly those N streams. No HTTP status or error code is at issue — the recording succeeds throughout.

Emulator: the scenario never progresses. The replayed check is cut off by the runner cap with `Error: Check timed out after 60.0s`, having observed no array expansion, no child placement, no terminal state on the array parent, and no delivered log events. Consequently not one of the ordering, exit-code, `arrayProperties.index`, `statusSummary` or stream-set assertions is ever evaluated. The divergence is a never-settling job rather than a refusal: nothing is answered with a non-2xx and no error code or message is produced.

Why: a client that submits an array job and waits on it — DescribeJobs polling on the parent or on `<arrayJobId>:<i>`, or tailing the children's awslogs streams — waits forever. The parent never goes terminal, so any downstream stage gated on the array completing deadlocks; `container.exitCode` and `statusSummary` are never reported, so failure classification and progress reporting are impossible; and the SEQUENTIAL guarantee that at most one child runs at a time, in ascending index order, cannot be relied on at all, which is the whole reason a client chooses that dependency type for an ordered pipeline.

Fix: the Batch array-job placement and execution path behind SubmitJob — the expansion of `arrayProperties.size` into `<arrayJobId>:<i>` children, the self-referential SEQUENTIAL dependency scheduler that must release child i only once child i-1 is terminal, the job runtime that drives a child RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED and records `container.exitCode`, the awslogs delivery that writes each child's container output to its own stream in the configured log group, and the DescribeJobs/ListJobs state projection of `arrayProperties.index` and `arrayProperties.statusSummary`.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Suite: 1278/1457 passed (87.7%). Service `batch__logs` 6/10 (60%), 4 failed; three of those are marked OWNED by existing issues, the one below is marked neither ALREADY FILED nor OWNED.

[mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order

Expected (AWS), from the check body:
  - the array parent ends `SUCCEEDED` with `arrayProperties.statusSummary.SUCCEEDED` equal to the array size;
  - ListJobs enumerated across every JobStatus lists exactly the array's children, named `<arrayJobId>:<i>`;
  - DescribeJobs on each child returns `status == "SUCCEEDED"`, `container.exitCode == 0` and `arrayProperties.index == i`;
  - each child reports its OWN awslogs stream (the streams are pairwise distinct) and that stream holds exactly the two lines its container printed, `BEGIN=<i>` then `END=<i>` (so an emulator that echoed the command back, or that left `$AWS_BATCH_JOB_ARRAY_INDEX` unexpanded, must not pass);
  - the log group holds exactly those child streams and nothing else;
  - for every i>0, child i's `BEGIN=<i>` timestamp is not earlier than child i-1's `END=<i-1>` timestamp — the SEQUENTIAL ordering requirement.

Actual (emulator): `Error: Check timed out after 60.0s`. The array job never reaches a terminal JobStatus, no child is enumerated or described, and no BEGIN/END event is delivered to the log group, so none of the above is produced. No HTTP status, error code or error message is returned — the job simply never settles.

The 60 s figure is this run's harness budget, and the array size (3), the per-child dwell (15 s), the 0.25-vCPU child size and the maxVcpus=4 compute environment are the check's inputs; the requirement is that array children are expanded and dispatched at all, that each settles with its own exit code, index and stream, and that under a SEQUENTIAL dependency child i does not begin before child i-1 has ended.

## Steps to Reproduce
1. CreateLogGroup for an awslogs destination, and create an IAM Fargate task execution role permitting logs:CreateLogStream and logs:PutLogEvents on it.
2. CreateComputeEnvironment (MANAGED/FARGATE, computeResources.maxVcpus=4) and poll it to VALID; CreateJobQueue attached to it and poll to VALID/ENABLED. (4 vCPUs against three 0.25-vCPU children means capacity is never what serialises the children.)
3. RegisterJobDefinition (container, resourceRequirements VCPU 0.25 / MEMORY 512) with logConfiguration logDriver=awslogs pointed at that log group and command ["sh","-c","echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"].
4. SubmitJob to that queue with arrayProperties={"size":3} and dependsOn=[{"type":"SEQUENTIAL"}] — a dependency with a type and NO jobId, the self-referential sequential-array form.
5. Poll DescribeJobs on the returned array job id until terminal; then ListJobs scoped to that array job across every JobStatus, and DescribeJobs each `<arrayJobId>:0`, `:1`, `:2`.
6. FilterLogEvents the log group for each child's reported stream and compare the BEGIN=/END= timestamps across indexes.

Observed: the parent never goes terminal, ListJobs enumerates no children, and no BEGIN/END event is ever delivered; the run is cut off by the harness cap at 60 s. In AWS the parent settles SUCCEEDED with statusSummary.SUCCEEDED == 3, each child settles SUCCEEDED with exitCode 0 and index i in its own stream, and child i's BEGIN never predates child i-1's END.
