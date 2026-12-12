Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-update-worker-schedule-started-worker
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-update-worker-schedule-started-worker deadline-update-worker-start-stop-host-properties deadline-worker-batch-get-job-entity deadline-session-action-assigned-and-reported
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetWorker|2xx->2xx|$.status
Issue-Key: deadline|UpdateWorker|2xx->2xx|$
Issue-Key: deadline|UpdateWorkerSchedule|4xx->4xx|$.context.validStatuses
Issue-Key: deadline|BatchGetJobEntity|4xx->4xx|$.context.validStatuses
Issue-Key: deadline|GetSessionAction|4xx->4xx|$.message
Issue-Key: deadline|GetSessionAction|4xx->4xx|$.resourceType
Issue-Key: deadline|GetJob|2xx->2xx|$.startedAt
Issue-Related: 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md
Issue-Related: 20261209T202154Z-deadline-update-operations-never-persist-new-values-or.md
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline worker and session lifecycle statuses and conflict context diverge

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorker

## Description
Six failing clusters on the worker/session scheduling path. All six must be closed.

Cause 1 of 6: a worker that has started and has no assignment is reported STARTED instead of IDLE.
AWS: WorkerStatus (modeled enum) distinguishes the status a client SETS through UpdateWorker from the status the scheduler reports. Once a worker has been brought up with UpdateWorker status=STARTED and the scheduler has nothing to hand it, GetWorker reports status 'IDLE' - STARTED is the transition, IDLE the settled state of a running worker with no session.
Emulator: GetWorker keeps reporting 'STARTED'.
Why: fleet dashboards and autoscaling logic count IDLE workers to decide whether to scale or to assign work; a worker stuck in STARTED is never counted as available, and a client waiting for IDLE before assigning never proceeds.
Fix: the worker status reconciliation in the deadline worker state - settle a STARTED worker with no assigned session to IDLE - and GetWorker's status projection.
Traces: deadline-update-worker-schedule-started-worker#task#9.

Cause 2 of 6: UpdateWorker returns a log configuration where AWS returns an empty body.
AWS: Smithy UpdateWorker output models log (LogConfiguration) and hostConfiguration, both optional. Recorded behavior: for an UpdateWorker that only changes the worker's own properties, AWS answers HTTP 200 with an EMPTY JSON body ({}) - it returns a log configuration only when the update is the one that establishes the worker's session logging.
Emulator: answers 200 with {'log': {'logDriver': 'awslogs', 'options': {'logGroupName': ..., 'logStreamName': ...}, 'parameters': {}}} on every UpdateWorker.
Why: a worker agent that treats the presence of `log` in an UpdateWorker reply as 'the service has given me a log destination for this update' re-points its logging on every heartbeat.
Fix: UpdateWorker's output assembly - emit log only for the update that actually carries one.
Traces: deadline-update-worker-schedule-started-worker#task#11 (also deadline-update-worker-start-stop-host-properties#task#12 and deadline-worker-batch-get-job-entity#task#16).

Cause 3 of 6: UpdateWorkerSchedule's ConflictException omits context.validStatuses.
AWS: Smithy com.amazonaws.deadline#ConflictException (httpError 409) declares message, reason, resourceId, resourceType (all required) and context (ExceptionContext, a string map) - documented as "Information about the resources in use when the exception was thrown." When UpdateWorkerSchedule is refused because the worker is not in a status that can take a schedule, AWS puts the acceptable statuses in context under the key `validStatuses`, so the client learns which WorkerStatus values would have been accepted: the STARTED/STOPPING/NOT_COMPATIBLE/RUNNING/IDLE set.
Emulator: answers 409 but with no context member at all.
Why: the client is told the call conflicts but not what state would permit it, so it cannot decide whether to retry, restart the worker, or give up - the recovery hint AWS ships is simply missing.
Fix: the ConflictException construction on the worker-status guard in the UpdateWorkerSchedule handler - populate context.validStatuses from the set of statuses the guard accepts.
Traces: deadline-update-worker-schedule-started-worker#task#12.

Cause 4 of 6: BatchGetJobEntity's ConflictException omits the same context.validStatuses.
AWS: as cause 3 - the worker-status guard shared by the worker-facing operations attaches validStatuses to the 409's context.
Emulator: context absent.
Why: as cause 3, on the operation a worker agent uses to fetch job entities.
Fix: the same shared worker-status conflict construction, reached from BatchGetJobEntity.
Traces: deadline-worker-batch-get-job-entity#task#11.

Cause 5 of 6: GetSessionAction's ResourceNotFoundException names the resource type 'session-action' instead of 'sessionaction'.
AWS: ResourceNotFoundException carries required resourceType and resourceId and message 'Resource of type <resourceType> with id <resourceId> does not exist.' For a session action the type token is 'sessionaction' - one word, matching the sessionaction- id prefix the model's SessionActionId pattern uses ('^sessionaction-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$') - not the hyphenated URI segment 'session-actions'. Fixed text: 'Resource of type ', ' with id ', ' does not exist.'; resourceType is the type token and resourceId the id from the request.
Emulator: returns resourceType 'session-action' and the correspondingly wrong message.
Why: resourceType is a machine-readable discriminator - a client switching on it to decide what was missing never matches 'sessionaction', and any message assertion fails.
Fix: the resource-type token used when GetSessionAction raises ResourceNotFoundException (it is being derived from the URI path segment rather than from the resource's own type name).
Traces: deadline-session-action-assigned-and-reported#task#27.

Cause 6 of 6: a job whose only task was reported SUCCEEDED by its worker never reaches SUCCEEDED.
AWS: when the worker reports its session action complete, the service rolls the result up: the task goes SUCCEEDED, the job's taskRunStatus becomes 'SUCCEEDED', taskRunStatusCounts shows SUCCEEDED 1 with every other status 0 (and nothing left in ASSIGNED), startedAt and endedAt are stamped, and lifecycleStatusMessage becomes the 'Tasks updated to READY: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.' form for the update that drove it.
Emulator: GetJob keeps answering taskRunStatus 'RUNNING' with ASSIGNED 1, no startedAt/endedAt, and lifecycleStatusMessage 'The job was updated.'; the replay polled 40 times and it never settled.
Why: the terminal state of a job is never observable, so any client that waits for a job to finish hangs, and the per-status counts contradict the reported status.
Fix: the session-action completion roll-up in the deadline scheduling state - apply the worker's reported result to the task, then to the step and the job, stamping startedAt/endedAt.
Traces: deadline-session-action-assigned-and-reported#task#30.

## Evidence
Cause 1 - deadline-update-worker-schedule-started-worker#task#9 (GetWorker, 200 vs 200): $.status expected 'IDLE', got 'STARTED'; $.arn missing.
Cause 2 - ...#task#11 (UpdateWorker, 200 vs 200): $ expected {}, got {'log': {'logDriver': 'awslogs', 'options': {'logGroupName': '/aws/deadline/<farmId>/<fleetId>', 'logStreamName': '<workerId>'}, 'parameters': {}}}.
Cause 3 - ...#task#12 (UpdateWorkerSchedule, 409 vs 409): $.context.validStatuses expected ['STARTED', 'STOPPING', 'NOT_COMPATIBLE', 'RUNNING', 'IDLE'], got None.
Cause 4 - deadline-worker-batch-get-job-entity#task#11 (BatchGetJobEntity, 409 vs 409): $.context.validStatuses expected ['STARTED', 'STOPPING', 'NOT_COMPATIBLE', 'RUNNING', 'IDLE'], got None.
Cause 5 - deadline-session-action-assigned-and-reported#task#27 (GetSessionAction, 404 vs 404): $.resourceType expected 'sessionaction', got 'session-action'; $.message expected 'Resource of type sessionaction with id <sessionActionId> does not exist.', got 'Resource of type session-action with id <sessionActionId> does not exist.'
Cause 6 - ...#task#30 (GetJob, 200 vs 200): $.taskRunStatus expected 'SUCCEEDED', got 'RUNNING' ('poll: not in [SUCCEEDED] after 40 attempt(s)'); $.taskRunStatusCounts.ASSIGNED expected 0, got 1; SUCCEEDED expected 1, missing; the other eleven status keys missing; $.startedAt and $.endedAt missing; $.lifecycleStatusMessage expected 'Tasks updated to READY: 1. Tasks failed to update: 0. Tasks skipped: 0.', got 'The job was updated.'; $.arn missing.

## Steps to Reproduce
Cause 1: CreateFarm+CreateFleet+CreateQueue+CreateQueueFleetAssociation; CreateWorker; UpdateWorker status=STARTED; GetWorker - status stays 'STARTED' instead of settling to 'IDLE'.
Cause 2: on that worker call UpdateWorker with hostProperties only - the 200 body carries a `log` block instead of being empty.
Cause 3: call UpdateWorkerSchedule on a worker whose status does not permit it - the 409 body has no context.validStatuses.
Cause 4: call BatchGetJobEntity in the same conflicting worker state - same missing context.
Cause 5: GetSessionAction with a well-formed but unknown sessionActionId - resourceType comes back 'session-action'.
Cause 6: CreateJob on the fleet-associated queue, drive UpdateWorkerSchedule until the worker is handed the session action, report it SUCCEEDED, then poll GetJob - taskRunStatus stays 'RUNNING' with ASSIGNED 1.
