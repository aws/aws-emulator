Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-farm-get-update-round-trip
Issue-Step: task#4
Issue-Severity: CRITICAL
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-farm-get-update-round-trip deadline-queue-environment-list-update-priority-bound deadline-queue-environment-update-without-script-or-variables-refused deadline-update-limit-partial-and-bounds deadline-update-storage-profile-locations deadline-queue-job-parameters-storage-profile-and-batch-updates deadline-task-and-job-batch-updates deadline-job-step-update-and-graph-reads
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetFarm|2xx->2xx|$.description
Issue-Key: deadline|GetFarm|2xx->2xx|$.displayName
Issue-Key: deadline|GetFarm|2xx->2xx|$.updatedAt
Issue-Key: deadline|GetFarm|2xx->2xx|$.updatedBy
Issue-Key: deadline|GetQueueEnvironment|2xx->2xx|$.name
Issue-Key: deadline|GetQueueEnvironment|2xx->2xx|$.priority
Issue-Key: deadline|GetQueueEnvironment|2xx->2xx|$.template
Issue-Key: deadline|GetQueueEnvironment|2xx->2xx|$.templateType
Issue-Key: deadline|GetQueueEnvironment|2xx->2xx|$.updatedAt
Issue-Key: deadline|GetQueueEnvironment|2xx->2xx|$.updatedBy
Issue-Key: deadline|GetLimit|2xx->2xx|$.description
Issue-Key: deadline|GetLimit|2xx->2xx|$.displayName
Issue-Key: deadline|GetLimit|2xx->2xx|$.maxCount
Issue-Key: deadline|GetLimit|2xx->2xx|$.updatedAt
Issue-Key: deadline|GetLimit|2xx->2xx|$.updatedBy
Issue-Key: deadline|GetStorageProfile|2xx->2xx|$.displayName
Issue-Key: deadline|GetStorageProfile|2xx->2xx|$.fileSystemLocations[*]
Issue-Key: deadline|GetStorageProfile|2xx->2xx|$.updatedAt
Issue-Key: deadline|GetStorageProfile|2xx->2xx|$.updatedBy
Issue-Key: deadline|GetStorageProfile|2xx->2xx|$.osFamily
Issue-Key: deadline|GetJob|2xx->2xx|$.arn
Issue-Key: deadline|GetJob|2xx->2xx|$.lifecycleStatusMessage
Issue-Key: deadline|GetJob|2xx->2xx|$.priority
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.CANCELED
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.FAILED
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.INTERRUPTING
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.PENDING
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.READY
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.RUNNING
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.SCHEDULED
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.STARTING
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.SUCCEEDED
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.SUSPENDED
Issue-Key: deadline|GetJob|2xx->2xx|$.updatedBy
Issue-Key: deadline|GetJob|2xx->2xx|$.endedAt
Issue-Key: deadline|GetJob|2xx->2xx|$.lifecycleStatus
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatus
Issue-Key: deadline|GetJob|2xx->2xx|$.taskRunStatusCounts.NOT_COMPATIBLE
Issue-Key: deadline|GetJob|2xx->2xx|$.updatedAt
Issue-Key: deadline|ListTasks|2xx->2xx|$.tasks[*].runStatus
Issue-Key: deadline|ListTasks|2xx->2xx|$.tasks[*].updatedAt
Issue-Key: deadline|ListTasks|2xx->2xx|$.tasks[*].updatedBy
Issue-Key: deadline|GetTask|2xx->2xx|$.endedAt
Issue-Key: deadline|GetTask|2xx->2xx|$.runStatus
Issue-Key: deadline|GetTask|2xx->2xx|$.updatedAt
Issue-Key: deadline|GetTask|2xx->2xx|$.updatedBy
Issue-Related: 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline update operations never persist new values or updatedAt/updatedBy

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFarm

## Description
Across six resource families an Update* call is accepted (2xx) but the following read still returns the PRE-update values, and the updatedAt/updatedBy members that AWS sets on any mutation are never populated. Ten failing clusters; all ten must be closed.

SHARED REQUIREMENT
AWS: every Deadline Get*/List* output that models updatedAt (target UpdatedAt, @timestampFormat date-time) and updatedBy sets BOTH the moment a mutation is applied - updatedAt is the mutation's timestamp and updatedBy is the principal that made it (an IAM principal ARN for a client call, or the literal service principal 'deadline.amazonaws.com' when the service itself made the change). A read-after-write returns the values the update supplied; members the update did not mention keep their previous values (partial update), and members it set to a new value are replaced wholesale (lists are replaced, not merged).
Emulator: the read returns the original values; updatedAt and updatedBy are absent from the response.
Why: read-after-write is broken for every one of these resources - a client that updates and then reads back to confirm sees its change silently lost, and nothing in the response reveals that the resource was ever modified. Any optimistic-concurrency or 'has this changed?' logic keyed on updatedAt cannot work.
Fix: the state mutation for each resource (apply the request's members, stamp updated_at/updated_by) and each read handler's output assembly (serialize updatedAt/updatedBy when set).

Cause 1 of 10: GetFarm after UpdateFarm returns the old displayName and description and no updatedAt/updatedBy. Traces: deadline-farm-get-update-round-trip#task#4.

Cause 2 of 10: GetQueueEnvironment after UpdateQueueEnvironment returns the old name, priority, templateType and template, and no updatedAt/updatedBy. The update replaced a JSON template with a YAML one (templateType JSON -> YAML), so templateType must follow the template actually stored. Traces: deadline-queue-environment-list-update-priority-bound#task#7 (also task#11).

Cause 3 of 10: the same GetQueueEnvironment staleness on a second fixture - old name, priority and template, no updatedAt/updatedBy. Traces: deadline-queue-environment-update-without-script-or-variables-refused#task#8.

Cause 4 of 10: GetLimit after UpdateLimit returns the old displayName, maxCount and description and no updatedAt/updatedBy. maxCount=-1 (the modeled @range min, meaning uncapped) must be storable. Traces: deadline-update-limit-partial-and-bounds#task#4 (also task#7). NOTE: the open issue 20261209T111752Z-deadline-updatelimit-stub.md covers the UNIMPLEMENTED UpdateLimit stub; it does not carry this step's replay key, so the read-after-write divergence is filed here.

Cause 5 of 10: GetStorageProfile after UpdateStorageProfile returns the old displayName and the old fileSystemLocations list, and no updatedAt/updatedBy. fileSystemLocations is REPLACED by the update's list, not merged - after replacing [{Projects,/mnt/projects,SHARED}] with [{Scratch,/var/scratch,LOCAL}] only the new entry may be returned. Traces: deadline-update-storage-profile-locations#task#4.

Cause 6 of 10: the same GetStorageProfile staleness for a later update that also changes osFamily (LINUX -> MACOS). Traces: deadline-update-storage-profile-locations#task#8.

Cause 7 of 10: GetJob after an UpdateJob that raises priority still reports the old priority, with no updatedBy; the replay polled 20 times and the value never changed. Traces: deadline-queue-job-parameters-storage-profile-and-batch-updates#task#15.

Cause 8 of 10: GetJob after a batch job update still reports the old priority and lifecycleStatus 'CREATE_COMPLETE' instead of 'UPDATE_SUCCEEDED', with no updatedAt/updatedBy; polled 30 times. AWS moves a job's lifecycleStatus to UPDATE_SUCCEEDED (modeled JobLifecycleStatus value) once an update is applied. Traces: deadline-task-and-job-batch-updates#task#12. (The open issue 20261209T111752Z-deadline-batchupdatejob-stub.md covers the unimplemented BatchUpdateJob operation and does not carry this step's key.)

Cause 9 of 10: ListTasks after an UpdateTask that suspends a task still reports runStatus 'READY' instead of 'SUSPENDED', with no updatedAt/updatedBy on the task summary. Traces: deadline-job-step-update-and-graph-reads#task#15. (The open UpdateTask stub issue does not carry this step's key.)

Cause 10 of 10: GetTask after a batch task update to CANCELED reports runStatus 'SUSPENDED' with no endedAt/updatedAt/updatedBy; polled 30 times. A task driven to a terminal run status gets endedAt stamped. Traces: deadline-task-and-job-batch-updates#task#8 (also task#10). (The open BatchUpdateTask stub issue does not carry this step's key.)

## Evidence
Cause 1 - deadline-farm-get-update-round-trip#task#4 (GetFarm, 200 vs 200): $.displayName expected the renamed value, got the original; $.description expected 'renamed render farm', got 'render farm under test'; $.updatedBy and $.updatedAt missing; $.arn missing.
Cause 2 - deadline-queue-environment-list-update-priority-bound#task#7 (GetQueueEnvironment): $.name 'RenderToolsFinal' vs 'RenderTools'; $.priority 75 vs 40; $.templateType 'YAML' vs 'JSON'; $.template expected the YAML document, got the original JSON one; $.updatedAt/$.updatedBy missing.
Cause 3 - deadline-queue-environment-update-without-script-or-variables-refused#task#8: $.name 'PlateComp' vs 'PlateSetup'; $.priority 30 vs 20; $.template expected PLATE_SET 'beta', got 'alpha'; $.updatedAt/$.updatedBy missing.
Cause 4 - deadline-update-limit-partial-and-bounds#task#4 (GetLimit): $.displayName expected the renamed limit, got the original; $.maxCount -1 vs 2; $.description 'uncapped' vs 'two seats'; $.updatedAt/$.updatedBy missing.
Cause 5 - deadline-update-storage-profile-locations#task#4 (GetStorageProfile): $.displayName expected the renamed profile, got the original; $.fileSystemLocations[0] expected {'name': 'Scratch', 'path': '/var/scratch', 'type': 'LOCAL'}, got {'name': 'Projects', 'path': '/mnt/projects', 'type': 'SHARED'} (reported both as missing and extra, i.e. the list was never replaced); $.updatedAt/$.updatedBy missing.
Cause 6 - deadline-update-storage-profile-locations#task#8: as cause 5 plus $.osFamily 'MACOS' vs 'LINUX'.
Cause 7 - deadline-queue-job-parameters-storage-profile-and-batch-updates#task#15 (GetJob): $.priority 80 vs 40 and 'poll: not in [80] after 20 attempt(s)'; $.updatedBy missing.
Cause 8 - deadline-task-and-job-batch-updates#task#12 (GetJob): $.priority 70 vs 30; $.lifecycleStatus 'UPDATE_SUCCEEDED' vs 'CREATE_COMPLETE' and 'poll: not in [UPDATE_SUCCEEDED] after 30 attempt(s)'; $.updatedAt/$.updatedBy missing.
Cause 9 - deadline-job-step-update-and-graph-reads#task#15 (ListTasks): $.tasks[0].runStatus 'SUSPENDED' vs 'READY'; $.tasks[0].updatedAt/updatedBy missing.
Cause 10 - deadline-task-and-job-batch-updates#task#8 (GetTask): $.runStatus 'CANCELED' vs 'SUSPENDED' and 'poll: not in [CANCELED] after 30 attempt(s)'; $.endedAt/$.updatedAt/$.updatedBy missing.

## Steps to Reproduce
Boot the emulator and replay the listed fixtures. Each cause is the same two-step shape:
Cause 1: CreateFarm -> UpdateFarm(displayName, description) -> GetFarm.
Causes 2-3: CreateFarm+CreateQueue+CreateQueueEnvironment -> UpdateQueueEnvironment(name/priority/template/templateType) -> GetQueueEnvironment.
Cause 4: CreateFarm+CreateLimit -> UpdateLimit(displayName, maxCount=-1, description) -> GetLimit.
Causes 5-6: CreateFarm+CreateStorageProfile -> UpdateStorageProfile(displayName, fileSystemLocationsToAdd/ToRemove, osFamily) -> GetStorageProfile.
Causes 7-8: CreateFarm+CreateQueue+CreateJob -> UpdateJob / BatchUpdateJob(priority) -> poll GetJob.
Causes 9-10: the same with UpdateTask / BatchUpdateTask(targetRunStatus) -> poll ListTasks / GetTask.
In every case the update returns 2xx and the read still shows the pre-update state with no updatedAt/updatedBy.
