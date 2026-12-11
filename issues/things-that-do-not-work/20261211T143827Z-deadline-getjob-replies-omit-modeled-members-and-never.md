Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-job-create-get-and-batch-get
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-job-create-get-and-batch-get deadline-job-listing-parameters-and-template-copy deadline-job-step-listing deadline-job-step-read-after-no-fleet-settles deadline-job-step-update-and-graph-reads deadline-queue-job-parameters-storage-profile-and-batch-updates deadline-task-and-job-batch-updates deadline-session-action-assigned-and-reported
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetJob|2xx->2xx|$.arn
Issue-Key: deadline|GetJob|2xx->2xx|$.updatedAt
Issue-Key: deadline|GetJob|2xx->2xx|$.lifecycleStatusMessage
Issue-Key: deadline|GetJob|2xx->2xx|$.endedAt
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatus
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.SUCCEEDED
Issue-Related: 20261209T202154Z-deadline-job-and-step-reads-omit-taskrunstatuscounts-and.md
Issue-Related: 20261209T202154Z-deadline-worker-and-session-lifecycle-statuses-and-conflict.md
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: d8ceab51deca67d5b29dc722fb0a3d6267c7a8ef

# deadline GetJob replies omit modeled members and never settle job state

> _Note: this issue was identified against the code base at commit `d8ceab51deca67d5b29dc722fb0a3d6267c7a8ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJob

## Description
Five failing clusters, all on the deadline GetJob read path (HTTP GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}, modeled success 200). They share one root fault: the GetJob output assembly projects only part of the stored job record, and the job state machine behind it never reaches a terminal state, so the reply is both incomplete and stale. All five causes must be closed.

SHARED REQUIREMENT
AWS: Smithy com.amazonaws.deadline#GetJob output (GetJobResponse) models jobId/name/lifecycleStatus/lifecycleStatusMessage/priority/createdAt/createdBy as required, plus optional updatedAt, updatedBy, startedAt, endedAt, taskRunStatus (enum TaskRunStatus), targetTaskRunStatus, taskRunStatusCounts (map), parameters (JobParameters, @length 0..200, @sensitive), description (JobDescription, @length 1..2048, @sensitive), storageProfileId, maxFailedTasksCount, maxRetriesPerTask, maxWorkerCount, taskFailureRetryCount, sourceJobId, attachments. createdAt/updatedAt/startedAt/endedAt are timestamps with @timestampFormat date-time. For `arn`: recorded behavior only - the model does not declare it on GetJobResponse, but the recorded AWS reply carries it as arn:<partition>:deadline:<region>:<accountId>:farm/<farmId>/queue/<queueId>/job/<jobId> (fixed parts: the 'arn:<partition>:deadline:' prefix and the farm//queue//job/ segment names; partition, region, account id and the three ids come from the request and the emulator's state - the recordings' us-west-2/000000000000 and concrete ids are NOT requirements). AWS also echoes back whatever description and parameters CreateJob supplied, and advances the job: once a worker reports a session action as SUCCEEDED, the job's taskRunStatus becomes SUCCEEDED, taskRunStatusCounts moves the task out of ASSIGNED into SUCCEEDED, and startedAt/endedAt are set.
Emulator: GetJob omits arn on every read, drops description and parameters that CreateJob accepted, renders createdAt/updatedAt in a form that fails the recorded timestamp shape, substitutes its own prose for lifecycleStatusMessage, and leaves a worked job pinned at taskRunStatus RUNNING with the task still counted ASSIGNED and startedAt/endedAt absent.
Why: a client that reads a job it just created gets back a different job than it submitted - no ARN to tag/share/policy against, no description or parameters to render, timestamps it cannot parse with a fixed date-time format, a lifecycle message no AWS SDK or console ever produces - and, worst, a client that polls GetJob until taskRunStatus is terminal never terminates: the recorded poll gave up after 40 attempts.
Fix: the GetJob handler's output assembly and serializer in the deadline service crate (shared arn() construction, description/parameters projection, date-time rendering), plus the deadline job/task state transition that is supposed to settle a job when a reported session action completes.

Cause 1 of 5: GetJob omits both `description` (supplied on CreateJob) and `arn`. Traces: deadline-job-create-get-and-batch-get#task#5.
Cause 2 of 5: GetJob omits `parameters` (the JobParameters map supplied on CreateJob) and `arn`, and its `createdAt`/`updatedAt` fail the recorded date-time shape assertion. Hypothesis: the emulator renders RFC3339 with a variable-width fractional-second field (it emitted '...27.23177Z', five fractional digits) where AWS's date-time rendering is fixed-width; the recording asserts the shape only, so the concrete instant is not a requirement. Traces: deadline-job-listing-parameters-and-template-copy#task#5.
Cause 3 of 5: GetJob after a batch task cancel reports the wrong lifecycleStatusMessage - AWS's text for that transition is 'Tasks updated to <TARGET_STATUS>: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.' (fixed text 'Tasks updated to ', ': ', '. Tasks failed to update: ', '. Tasks skipped: ', '.'; the status name and the three counts come from the update and the job's own task tally) - and omits `arn`. Traces: deadline-job-step-listing#task#4.
Cause 4 of 5: GetJob on a settled job omits `arn` (status and every other asserted member matched). Traces: deadline-job-step-read-after-no-fleet-settles#task#4.
Cause 5 of 5: after a worker is assigned a session action and reports it complete, GetJob never settles the job: taskRunStatus stays RUNNING instead of SUCCEEDED, taskRunStatusCounts keeps the task under ASSIGNED (1) with SUCCEEDED 0 instead of ASSIGNED 0 / SUCCEEDED 1, startedAt and endedAt are absent, and `arn` is absent. Traces: deadline-session-action-assigned-and-reported#task#30.

Related open issues that do NOT cover these clusters (the replay reports them unowned, so they are filed here): '20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md' owns the arn omission for the farm/fleet/queue/worker/budget create-and-list families but carries no GetJob|$.arn replay key; '20261209T202154Z-deadline-job-and-step-reads-omit-taskrunstatuscounts-and.md' owns the taskRunStatusCounts/lifecycleStatusMessage faults for BatchGetJob/ListJobs/ListSteps; '20261209T111752Z-deadline-getsession-never-reports-workerlog-a-job-on.md' covers session reads. Fixing the shared ARN emission and the job settle path will also close occurrences inside those clusters, but each cause above must be re-replayed against the fixture/step named with it.

## Evidence
Cause 1 - deadline-job-create-get-and-batch-get#task#5 (GetJob, expected 200, got 200): $.description missing (expected the description CreateJob supplied, recording 'renders one frame', got None); $.arn missing (expected 'arn:<partition>:deadline:<region>:<account>:farm/<farmId>/queue/<queueId>/job/<jobId>', recording arn:aws:deadline:us-west-2:000000000000:farm/farm-fb4e398fa164092041865abc73a7a4bf/queue/queue-005566acc6b94ab5d1b649a4905c8ef3/job/job-0a0e77f1e3dd0c73f534ae120018656b, got None).
Cause 2 - deadline-job-listing-parameters-and-template-copy#task#5 (GetJob, 200 vs 200): $.parameters missing (expected the map supplied at CreateJob, recording {'Greeting': {'string': 'hello'}, 'FrameCount': {'int': '2'}}, got None); $.arn missing; $.createdAt shape assertion failed (expected a date-time of AWS's shape, got '2026-12-11T14:16:27.23177Z'); $.updatedAt shape assertion failed (got '2026-12-11T14:16:42.314896Z'). The sibling ListJobs read of the same job (task#6) shows the same two timestamp values failing.
Cause 3 - deadline-job-step-listing#task#4 (GetJob, 200 vs 200): $.lifecycleStatusMessage expected 'Tasks updated to CANCELED: 0. Tasks failed to update: 0. Tasks skipped: 2.', got "The job can't be scheduled because no fleet associated with its queue can run it."; $.arn missing.
Cause 4 - deadline-job-step-read-after-no-fleet-settles#task#4 (GetJob, 200 vs 200): $.arn missing. Same cluster also covers deadline-job-step-update-and-graph-reads#task#9, deadline-queue-job-parameters-storage-profile-and-batch-updates#task#15 and deadline-task-and-job-batch-updates#task#12.
Cause 5 - deadline-session-action-assigned-and-reported#task#30 (GetJob, 200 vs 200): $.taskRunStatus expected 'SUCCEEDED', got 'RUNNING' - and the recorded poll re-read it 40 times without it ever leaving RUNNING; $.taskRunStatusCounts.ASSIGNED expected 0, got 1; $.taskRunStatusCounts.SUCCEEDED expected 1, got 0; $.startedAt missing; $.endedAt missing; $.arn missing.
In every one of the five clusters the HTTP status matched (200); the divergence is entirely in the response body.

## Steps to Reproduce
Boot the emulator and replay the five fixtures named above against it.
Cause 1: CreateFarm -> CreateQueue -> CreateJob with a description and a one-step/one-task template -> GetJob: the reply has neither `description` nor `arn`.
Cause 2: CreateJob with a parameterised job template (a STRING and an INT parameter) -> GetJob: `parameters` and `arn` are absent and createdAt/updatedAt are rendered in a date-time form that fails the recorded shape.
Cause 3: CreateJob, then batch-update its tasks to CANCELED, then GetJob: lifecycleStatusMessage is the emulator's no-fleet prose instead of 'Tasks updated to CANCELED: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.'
Cause 4: CreateJob on a queue with no compatible fleet, let it settle, GetJob: `arn` absent.
Cause 5: CreateFleet + CreateWorker, UpdateWorkerSchedule to pick up the assigned session action, report it SUCCEEDED, then poll GetJob: taskRunStatus stays RUNNING forever, the task remains counted under ASSIGNED, and startedAt/endedAt are never set.
