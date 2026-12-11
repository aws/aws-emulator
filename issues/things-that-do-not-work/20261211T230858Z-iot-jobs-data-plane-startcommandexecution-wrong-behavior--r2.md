Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 84099832167e2282393166f2350ccbff6ff50848

# StartCommandExecution materialises the clock's TIMED_OUT transitions but is the one handler that never settles what they owe

_Filed: 2026-12-11T23:08:58Z_
_Operation: StartCommandExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `84099832167e2282393166f2350ccbff6ff50848`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler of this crate materialises the `TIMED_OUT` transition the clock has already made due on the target thing's executions, and `crate::state::settle_due_timeouts` is the crate's single place where the job rollout each of those moves owes (the job's `jobExecutionsRetryConfig`/`abortConfig`, plus the `notify-next` announcement for a requeued device) is discharged. Four of the five handlers call it — `DescribeJobExecution`, `GetPendingJobExecutions`, `StartNextPendingJobExecution` and `UpdateJobExecution`.

`StartCommandExecution` does not. It nevertheless performs the same materialisation: its admission check `state.try_admit_command_execution(&thing_name, now)` calls `JobExecutionStore::time_out_due_executions(thing_name, now)` as its first statement, and that rewrites every due execution of the thing to `TIMED_OUT`, setting `rollout_settlement_due = true` on each execution that belongs to a JOB (a command execution owes no settlement, but the thing's job executions do). Because the handler then never reaches `settle_due_timeouts`, the note it created is left undischarged: at the instant the start is answered, a job whose retry criteria cover `TIMED_OUT` has handed the device no further attempt, an abort criterion that the timeout satisfies has cancelled neither the job nor the sibling executions queued on other devices, and no `notify-next` is published for the work the retry owes — while the very same handler does announce the command execution it enqueued. The settlement is only picked up later, by whichever other data-plane call happens to pass through `settle_due_timeouts` next, so the outcome of a timed-out execution depends on which operation a client calls afterwards.

This is not the already-open UpdateJobExecution issue (20261208T025511Z), which named the four handlers that call `state.time_out_due_executions(...)` directly; those four now call `settle_due_timeouts`. The remaining gap is this fifth handler, which materialises the transitions indirectly through `try_admit_command_execution` and was never wired up.

## Evidence

The rule, stated in this crate's own state module — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/state.rs:374-377: "([`service_common::iot_job_rollout::settle_due_timeouts`]). Every handler of this plane / materialises those transitions, and each of them holds only the execution store, so the / settlement is made HERE: before the handler takes that store, in the documented lock / order (the jobs store first), and with nothing of this service's own held."

The four handlers that obey it — describe_job_execution.rs:224, get_pending_job_executions.rs:181, start_next_pending_job_execution.rs:232 and update_job_execution.rs:577 each read `crate::state::settle_due_timeouts(&*self.engine, now);`. A grep of the crate for `settle_due_timeouts` matches those four files and `src/state.rs` only — start_command_execution.rs carries no call.

The handler that materialises without settling — src/ops/start_command_execution.rs:594-599: "// whose own `executionTimeoutSeconds` the clock has already made `TIMED_OUT` / // — have released their slot, which is why the count is taken through the / // store (it materialises those timers first) and not from a counter. / if let Err(limit) = state.try_admit_command_execution(&thing_name, now) {".

What that call writes — services/common/src/iot_job_executions.rs:1448-1453: "pub fn try_admit_command_execution( &mut self, thing_name: &str, now: i64, ) -> Result<(), String> { self.time_out_due_executions(thing_name, now);" and services/common/src/iot_job_executions.rs:857-869: "pub fn time_out_if_due(&mut self, now: i64) -> bool { match self.timeout_deadline() { Some(deadline) if deadline <= now => { self.status = STATUS_TIMED_OUT.to_string(); ... if self.is_command_execution() { self.command_status_reason = Some(...) } else { self.rollout_settlement_due = true; }".

Why the note must be discharged by the caller — services/common/src/iot_job_rollout.rs:476-480: "so each move NOTES the settlement it / owes on the record it moved ... and this is where the note is / discharged: the notes are TAKEN, so one timed-out execution settles the rollout exactly / once however many callers pass through here."

Test coverage: tests/all/timed_out_execution_settles_the_rollout.rs:138-151 pins the rule for four operations only — "Which operation of this plane the row calls after the deadline has passed. Every one of / them materialises the `TIMED_OUT` transition the clock made due, so every one of them / settles what that transition owes. ... enum Called { Update, Pending, Describe, StartNext }". `StartCommandExecution` is absent from that enum, so this path is unpinned.

## Steps to Reproduce

1. Seed a job targeting thing `laser-1` with `jobExecutionsRetryConfig={"criteriaList":[{"failureType":"TIMED_OUT","numberOfRetries":1}]}` (and, for the second half, an `abortConfig` criterion naming TIMED_OUT), so the thing holds one QUEUED execution.
2. PUT /things/laser-1/jobs/$next with `{"stepTimeoutInMinutes": 1}` so the execution goes IN_PROGRESS with a step deadline, then drive that deadline into the past (as tests/all/timed_out_execution_settles_the_rollout.rs does with `record.step_timeout_expires_at = Some(PASSED_DEADLINE)`).
3. Call POST /command-executions for the same thing with a valid `targetArn`/`commandArn` — the only data-plane call made after the deadline passed.
4. Inspect the store: the job execution is now TIMED_OUT (the admission check materialised it), but the thing holds no second attempt, the job is not cancelled by its abort criterion, and the only `notify-next` publication is the one for the command execution this start enqueued.
5. Now call GET /things/laser-1/jobs: the retry attempt appears QUEUED at that point, proving the settlement the start owed was merely deferred to whatever call came next (and would never happen if no other data-plane call follows).
