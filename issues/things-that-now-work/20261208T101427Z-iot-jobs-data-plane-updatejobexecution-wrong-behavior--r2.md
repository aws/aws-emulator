Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 40bf95a7494e8d894368227169daf8ccae836f8a

# Settle the job rollout for the TIMED_OUT transition UpdateJobExecution itself materialises

_Filed: 2026-12-08T10:14:27Z_
_Operation: UpdateJobExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `40bf95a7494e8d894368227169daf8ccae836f8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateJobExecution` moves executions to `TIMED_OUT` itself — line 314 materialises every deadline the clock has already passed for the thing — and `TIMED_OUT` is one of the three statuses the shared rollout module classifies as a terminal FAILURE. But the handler settles the job's retry/abort criteria only for the status the DEVICE reported in this call (`reached_failure` is read off `record.status` after the update, lines 471-472), so an execution the handler itself just moved to `TIMED_OUT` settles nothing.

The consequence is that the whole timeout branch of a job's rollout configuration is unreachable in practice: a job created with `jobExecutionsRetryConfig {failureType: TIMED_OUT}` never hands the device a further attempt, and an `abortConfig` criterion naming `TIMED_OUT` never fires — unless a device happens to self-report `TIMED_OUT` through this same operation, which the handler does settle. The two causes of the same terminal failure, inside one handler, are treated differently.

## Evidence

The handler moves executions to the failure status — `services/.../src/ops/update_job_execution.rs:314`:
```
        state.time_out_due_executions(&input.thing_name, now);
```
and settles only the device-reported status — same file, 471-472 and 494-501:
```
        let reached_failure =
            ::service_common::iot_job_rollout::is_failure_status(&record.status);
...
        if reached_failure {
            let settled = ::service_common::iot_job_rollout::settle_failed_execution_of(
                &*self.engine,
                &job_id,
                &thing_name,
                Some(execution_number),
                now,
            );
```
`TIMED_OUT` is a failure the criteria are evaluated on — `services/common/src/iot_job_rollout.rs:79`:
```
pub const FAILURE_STATUSES: [&str; 3] = [STATUS_FAILED, STATUS_REJECTED, STATUS_TIMED_OUT];
```
and it is a RETRYABLE one — same file, 64-65: "/// `failureType` for an execution whose own timer reached it — a value of both enums." (i.e. of `JobExecutionFailureType` and `RetryableFailureType`).

The rule the called module states — `services/common/src/iot_job_rollout.rs:29-32`: "[`settle_failed_execution`] is the ONE place both rules live, so every caller that moves an execution to a terminal failure settles the rollout the same way." The clock move at line 314 is such a move and settles nothing (no caller of `time_out_due_executions` anywhere settles: grep shows the four handlers of this crate plus the control plane's readers, none followed by `settle_failed_execution*`).

The write itself is real: `JobExecutionRecord::time_out_if_due` (`services/common/src/iot_job_executions.rs:779-790`) sets `self.status = STATUS_TIMED_OUT.to_string();`. No test of this crate covers the rollout settlement at all (grep for `settle`/`rollout` in `tests/` returns only unrelated `retry` wording), so nothing pins the current behaviour.

## Steps to Reproduce

1. Through the IoT control plane, create a job targeting thing `laser-1` with jobExecutionsRetryConfig = [{failureType: "TIMED_OUT", numberOfRetries: 1}].
2. PUT /things/laser-1/jobs/$next with {"stepTimeoutInMinutes":1} -> the execution is IN_PROGRESS with a step deadline one minute out.
3. Let the deadline pass (or set the stored record's step_timeout_expires_at into the past).
4. POST /things/laser-1/jobs/<jobId> with {"status":"SUCCEEDED"} -> the handler materialises TIMED_OUT at update_job_execution.rs:314 and refuses 409 InvalidStateTransitionException.
5. GET /things/laser-1/jobs -> both lists are empty: no further attempt was queued, although the job's retry criterion names TIMED_OUT.
6. Contrast: repeat with a device-reported failure (POST ... {"status":"FAILED"}) and the same job configured for FAILED -> a further attempt IS queued, because that path reaches settle_failed_execution_of.
