Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-maintenance-window-one-time-automation-run
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-maintenance-window-one-time-automation-run
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*]
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].Status
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 49c5445068a7baa2cf0f7f15ca94978296aaff31

# ssm: a one-time maintenance window never produces a window execution, so DescribeMaintenanceWindowExecutions stays empty

> _Note: this issue was identified against the code base at commit `49c5445068a7baa2cf0f7f15ca94978296aaff31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
One net-new divergence in the SSM Maintenance Windows surface: a one-time maintenance window whose scheduled time has passed, and whose registered automation task should therefore have run, never produces a maintenance-window execution record, so DescribeMaintenanceWindowExecutions keeps answering an empty list for that window.

Cause 1 of 1: a one-time maintenance window's due time never materialises a MaintenanceWindowExecution (fixture ssm-maintenance-window-one-time-automation-run, step task#6).

  AWS: Smithy: DescribeMaintenanceWindowExecutions takes a required WindowId (MaintenanceWindowId, @length 20..20, @pattern ^mw-[0-9a-f]{17}$) and returns WindowExecutions: list<MaintenanceWindowExecution>; MaintenanceWindowExecution carries WindowId, WindowExecutionId (@length 36..36, UUID @pattern), Status (MaintenanceWindowExecutionStatus enum = PENDING | IN_PROGRESS | SUCCESS | FAILED | TIMED_OUT | CANCELLING | CANCELLED | SKIPPED_OVERLAPPING), StatusDetails, StartTime and EndTime; the operation is @paginated over WindowExecutions. Recorded behavior for the rest: once a one-time window's scheduled instant has passed and its registered task has been invoked, the window has exactly one execution, and DescribeMaintenanceWindowExecutions for that WindowId lists it with Status reaching the terminal value SUCCESS and both StartTime and EndTime populated. The recording asserts WindowExecutionId, StartTime and EndTime by shape only (<shaped-not-asserted>) and asserts WindowId by value, i.e. the one requirement on identity is that the listed execution belongs to the window that was queried; the generated mw- id itself is per-run and is not a requirement.

  Emulator: HTTP 200 with WindowExecutions: [] — an empty list — for the entire polling budget. The replay polled the operation 7 times and was capped at 60 s without the list ever becoming non-empty, so Status never reached SUCCESS (reported as "$.WindowExecutions[0].Status: poll: not in ['SUCCESS'] after 7 attempt(s) (expected 'SUCCESS', got None)"). The window itself was created and registered successfully — the earlier steps of the fixture pass — but no execution record is ever created for it, and therefore none is projected.

  Why: the window execution is the only handle a client has on a maintenance window actually having run. A caller that creates a one-time window, registers a task on it, waits for the scheduled instant and then calls DescribeMaintenanceWindowExecutions to confirm the run (the standard pattern, and the entry point to DescribeMaintenanceWindowExecutionTasks / DescribeMaintenanceWindowExecutionTaskInvocations) is told the window has never executed. Because the list is empty rather than PENDING or IN_PROGRESS, there is no state for the client to wait on: a waiter loops until its own timeout and any orchestration gated on the window having run can never proceed, while the emulator reports no error at all. Hypothesis: the window-scheduling component only makes recurring schedule forms (cron()/rate()) due and never fires a one-time at(<instant>) schedule — a sibling daily cron() window fixture (ssm-maintenance-window-daily-window-first-automation-execution, covered for other reasons by open issue 20261229T182053Z-ssm-automation-and-maintenance-window-control-plane-missing.md) does produce an automation execution attributable to its window, so the projection path exists and it is the one-time schedule form that never becomes due.

  Fix: the maintenance-window scheduling component and the maintenance-window execution state in the SSM crate — the part that evaluates a window's Schedule against the clock, and at the due time creates a MaintenanceWindowExecution (WindowExecutionId, StartTime, Status PENDING -> IN_PROGRESS -> a terminal status, EndTime) together with the task executions for the window's registered tasks. DescribeMaintenanceWindowExecutions' own handler only projects that state, so the empty list is a symptom, not the defect; the handler must list the record once the scheduler writes it.

  Traces: ssm-maintenance-window-one-time-automation-run#task#6.

Not covered by an existing issue: open issue 20261228T222509Z-ssm-4-causes-run-command-invocations-never-reach.md names DescribeMaintenanceWindowExecutions, but only for the wording of its two filter refusals (non-ISO ExecutedAfter value, unsupported filter key); it says nothing about executions failing to exist. Open issue 20261229T182053Z-ssm-automation-and-maintenance-window-control-plane-missing.md covers maintenance-window idempotency, stop propagation, refusal wording and the ExecutedBy of a daily window's automation. The replay reported this cluster with owned_by=[] and stub_path="".

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Summary: emulator_up=true, 499 fixtures replayed, 2880 steps passed, score 98.4%. This cluster came back verdict=mismatch, owned_by=[], stub_path="", affected_count=1.

ssm-maintenance-window-one-time-automation-run#task#6 — DescribeMaintenanceWindowExecutions, expected_status 200, actual_status 200:

  "$: poll capped at 60s (expected {'WindowExecutions': [{'EndTime': '<shaped-not-asserted>', 'StartTime': '<shaped-not-asserted>', 'Status': 'SUCCESS', 'WindowExecutionId': '<shaped-not-asserted>', 'WindowId': 'mw-9632c38e66450da47'}]}, got {'WindowExecutions': []})"
  "$.WindowExecutions[0]: missing (expected {'EndTime': '<shaped-not-asserted>', 'StartTime': '<shaped-not-asserted>', 'Status': 'SUCCESS', 'WindowExecutionId': '<shaped-not-asserted>', 'WindowId': 'mw-9632c38e66450da47'}, got None)"
  "$.WindowExecutions[0].Status: poll: not in ['SUCCESS'] after 7 attempt(s) (expected 'SUCCESS', got None)"

divergence_key: service=ssm|DescribeMaintenanceWindowExecutions|status=200->200|keys=$,$.WindowExecutions[0],$.WindowExecutions[0].Status

Expected: the queried window has exactly one execution, with Status reaching the terminal SUCCESS and StartTime/EndTime set (WindowExecutionId, StartTime and EndTime asserted by shape; WindowId asserted by value against the window under test — mw-9632c38e66450da47 is this run's generated id, not a requirement).
Actual: WindowExecutions is an empty list on every poll for 60 s; no execution record is ever created, so no Status is ever observable.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1; the divergence is reported at fixture ssm-maintenance-window-one-time-automation-run, step task#6.
2. Minimal reproduction: call CreateMaintenanceWindow with a one-time schedule — Schedule='at(<an instant one to two minutes in the future, ISO 8601>)', ScheduleTimezone='Etc/UTC', Duration=1, Cutoff=0, AllowUnassociatedTargets=true — and note the returned WindowId (mw-...).
3. Register a target with RegisterTargetWithMaintenanceWindow and an AUTOMATION task with RegisterTaskWithMaintenanceWindow against that WindowId.
4. Wait past the scheduled instant, then poll DescribeMaintenanceWindowExecutions(WindowId=<that mw- id>).
5. Observe: HTTP 200 with WindowExecutions: [] on every poll for the whole 60 s budget. Expected: one MaintenanceWindowExecution whose WindowId is the window queried, whose Status reaches SUCCESS, and whose StartTime and EndTime are populated — and, before that, a PENDING/IN_PROGRESS record a waiter can observe.
6. Contrast with a recurring window (Schedule='cron(...)'), whose scheduled automation does get recorded, to isolate the one-time at() schedule form.
