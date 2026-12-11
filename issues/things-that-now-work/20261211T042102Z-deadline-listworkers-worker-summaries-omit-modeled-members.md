Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-customer-managed-worker-registration-lifecycle
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-customer-managed-worker-registration-lifecycle deadline-update-worker-start-stop-host-properties
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListWorkers|2xx->2xx|$.workers[*]
Issue-Key: deadline|ListWorkers|2xx->2xx|$.workers[*].log
Issue-Related: 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: e61b14d96e5a8fc2c59815252fb3f145a67a5c33

# deadline ListWorkers worker summaries omit modeled members

> _Note: this issue was identified against the code base at commit `e61b14d96e5a8fc2c59815252fb3f145a67a5c33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkers

## Description
deadline ListWorkers returns HTTP 200 with the right worker ids and status, but each WorkerSummary entry it serializes is incomplete: members that AWS emits on the summary are left out entirely, so a whole-element comparison of the `workers` list never matches the recorded response. Two distinct causes, both in the ListWorkers response projection/serializer.

Cause 1 of 2: ListWorkers summaries drop `updatedBy` (and `arn`) from every element.
AWS: Smithy: ListWorkers -> ListWorkersResponse.workers (required, list of WorkerSummary); WorkerSummary members farmId/fleetId/workerId/status/createdAt/createdBy (required) plus hostProperties, log, updatedAt, updatedBy (optional). For a worker that has never been updated AWS still serializes the summary's `updatedBy` key with a null value, and the recorded response additionally carries an `arn` member on each summary of the form arn:aws:deadline:<region>:<accountId>:farm/<farmId>/fleet/<fleetId>/worker/<workerId> (the `arn` member is not in the on-disk Smithy model: recorded behavior only). Status 200, no error.
Emulator: the summary objects contain farmId, fleetId, workerId, hostProperties, status, createdAt, createdBy and nothing else — no `updatedBy` key at all and no `arn`. Replay reports `$.workers[0]`/`$.workers[1]` as missing-and-extra because the elements compare unequal: expected element {... 'updatedBy': None, 'arn': 'arn:aws:deadline:...:worker/worker-<32 hex>'} vs the emulator's element with those two keys absent. (createdAt/createdBy are modeled required and are correctly present; they are not the defect.)
Why: a client that reads worker.updatedBy / worker.arn from a listing gets a missing-key error or a None where AWS gives an explicit null and a usable ARN, so it cannot tell "never updated" from "field not returned" and cannot build a worker ARN without re-deriving it from three ids. Code that tags, authorizes or cross-references workers by ARN straight out of ListWorkers breaks.
Fix: the ListWorkers handler's response projection / WorkerSummary serializer for the deadline service — it must populate `arn` from farm/fleet/worker ids and emit `updatedBy` (and `updatedAt`) as explicit nulls when the worker has not been updated. The general `arn` omission is also described by open issue 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md, which does not carry this step's replay key.
Traces: deadline-customer-managed-worker-registration-lifecycle#task#12.

Cause 2 of 2: ListWorkers summaries omit `log` for a started worker.
AWS: Smithy: WorkerSummary.log -> LogConfiguration { logDriver (required, @length 1..512), options (map), parameters (map), error }. Once a worker has been started (UpdateWorker/UpdateWorkerSchedule on a customer-managed fleet), the recorded listing carries log = { logDriver: "awslogs", options: { logGroupName: "/aws/deadline/<farmId>/<fleetId>", logStreamName: "<workerId>" }, parameters: {} } — fixed text is the driver name "awslogs", the option keys logGroupName/logStreamName and the "/aws/deadline/" prefix; the farm id, fleet id and worker id are values taken from the request and the emulator's own state (recorded behavior only for the exact option layout). Status 200, no error.
Emulator: `$.workers[0].log` is absent (got None), and `$.workers[0].arn` is absent as well.
Why: a client that follows a worker's logs from a listing has nothing to resolve — no log driver, no CloudWatch Logs group or stream name — so log-tailing and diagnostics built on ListWorkers silently find no destination.
Fix: the ListWorkers handler / worker state in the deadline service — the worker's log configuration must be recorded when the worker is started and projected onto every WorkerSummary, alongside the `arn` from Cause 1.
Traces: deadline-update-worker-start-stop-host-properties#task#14.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — fixture deadline-customer-managed-worker-registration-lifecycle, step task#12, ListWorkers, expected 200 / actual 200:
  $.workers[0]: missing (expected {'workerId': 'worker-<32hex>', 'farmId': 'farm-<32hex>', 'fleetId': 'fleet-<32hex>', 'status': 'CREATED', 'updatedBy': None, 'hostProperties': {...}, 'arn': 'arn:aws:deadline:us-west-2:<acct>:farm/<farmId>/fleet/<fleetId>/worker/<workerId>'}, got {'farmId': ..., 'fleetId': ..., 'workerId': ..., 'hostProperties': {...}, 'status': 'CREATED', 'createdAt': ..., 'createdBy': ...})
  $.workers[1]: same shape of difference; both elements also reported as 'extra' because the element-wise compare fails.
  Diverging members: `updatedBy` (expected explicit null, emulator omits the key) and `arn` (expected a worker ARN, emulator omits the key).

Cause 2 — fixture deadline-update-worker-start-stop-host-properties, step task#14, ListWorkers, expected 200 / actual 200:
  $.workers[0].log: missing (expected {'logDriver': 'awslogs', 'options': {'logGroupName': '/aws/deadline/<farmId>/<fleetId>', 'logStreamName': '<workerId>'}, 'parameters': {}}, got None)
  $.workers[0].arn: missing (expected 'arn:aws:deadline:us-west-2:<acct>:farm/<farmId>/fleet/<fleetId>/worker/<workerId>', got None)

Model evidence (services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json): WorkerSummary = {farmId*, fleetId*, workerId*, hostProperties, status*, log, createdAt*, createdBy*, updatedAt, updatedBy}; LogConfiguration = {logDriver*, options, parameters, error}. No `arn` member is modeled on WorkerSummary — its presence is recorded behavior only.

Neither cluster is marked stub_path or owned_by in the replay report, so neither replay key is carried by an existing open issue.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from it.
2. Replay fixture deadline-customer-managed-worker-registration-lifecycle and stop at step task#12 (ListWorkers after two CreateWorker calls on a customer-managed fleet). Compare each element of $.workers to the recording: the emulator's elements have no `updatedBy` key and no `arn` key.
3. Replay fixture deadline-update-worker-start-stop-host-properties and stop at step task#14 (ListWorkers after the worker has been started and host properties updated). Inspect $.workers[0]: `log` is absent (AWS returns logDriver "awslogs" with logGroupName "/aws/deadline/<farmId>/<fleetId>" and logStreamName "<workerId>") and `arn` is absent.
4. Both steps answer HTTP 200, so the divergence is purely in the serialized WorkerSummary members.
