Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 34369da14c9d3ac0946dd9e4a480f14dab19b608

# A resume after a CustomActionLambda step completed during the pause waits out the step's stale performance window

_Filed: 2026-12-12T00:35:55Z_
_Operation: UpdatePlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34369da14c9d3ac0946dd9e4a480f14dab19b608`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdatePlanExecution`'s `pause` records what the clock still owed the execution (`owed_on_resume`) and `resume` schedules the next transition at `now + owed_on_resume`. When the pause lands while a `CustomActionLambda` step is being performed, the owed remainder is the END OF THAT STEP'S PERFORMANCE WINDOW (`due + timeout`, up to the block's `timeoutMinutes`, default 60 minutes). If the invocation then returns successfully, `complete_lambda_step` records the step `completed` but leaves `resumes_to`/`owed_on_resume` untouched for a paused execution — so the following `resume` puts the execution back to `inProgress` and then owes its NEXT step only after the remainder of a window that belongs to a step which has already finished. The workflow stands still for up to the block timeout instead of the `EXECUTION_START_SPAN` the non-paused branch uses.

The crate already has the fix for exactly this situation one path over: `apply_step_update`'s `skip` detects `held_by_operator` and rewrites `resumes_to`/`owed_on_resume` because "The step the pause interrupted is gone, so the resume puts the execution between steps rather than back into a wait for it." `complete_lambda_step` reaches the same end state (the interrupted step is finished) and skips that refresh.

## Evidence

The doc the code sits under — `src/state.rs:1560`-`1565`:
```
    /// The outcome applies only while the step is still the one being performed: an
    /// execution a caller canceled, or one the step list of which has moved on, is not
    /// moved by what came back. A PAUSED execution keeps its pause — the invocation
    /// already ran, so the step is recorded as what it came to, and the resume is what
    /// drives the workflow on.
```
The code that does not refresh the owed remainder — `src/state.rs:1587`-`1598`:
```
            Ok(()) => {
                let name = self.mark_step(key, pending.index, STEP_COMPLETED, at, true);
                if !paused {
                    if let Some(execution) = self.executions.get_mut(key) {
                        execution.execution_state = IN_PROGRESS.to_string();
                        execution.updated_at = at;
                    }
                }
                self.push_detailed_event(key, EVENT_STEP_SUCCEEDED, name, None, None, at);
                if !paused {
                    self.schedule(key, Some(now + EXECUTION_START_SPAN));
                }
            }
```
What the pause captured — `src/state.rs:1946`-`1955` (`outcome_due_at` for a running lambda step is `due + timeout`, set at `src/state.rs:1721`: `self.schedule(key, Some(due + timeout));`):
```
            ExecutionUpdate::Pause if !execution.is_paused() => {
                // Read what the clock owed before the deadline is dropped, so the
                // remainder a resume serves is the one that was outstanding.
                let owed = execution
                    .outcome_due_at
                    .map(|due| due.duration_since(now).unwrap_or_default());
```
What the resume then serves — `src/state.rs:1968`-`1974`: `let owed = execution.owed_on_resume.unwrap_or(EXECUTION_START_SPAN); ... self.schedule(key, Some(now + owed));`

The sibling path that DOES refresh it — `src/state.rs:2149`-`2158`:
```
                    if held_by_operator {
                        // The step the pause interrupted is gone, so the resume puts the
                        // execution between steps rather than back into a wait for it.
                        execution.resumes_to = Some(IN_PROGRESS.to_string());
                        execution.owed_on_resume = Some(EXECUTION_START_SPAN);
```
Test coverage: `tests/all/plan_execution_update.rs:628`-`753` exercises pause/resume only around an APPROVAL window (`approval_step("Approve", 1)`); no test pauses an execution while a `CustomActionLambda` step is outstanding, so nothing pins the current behaviour.

## Steps to Reproduce

1. Create a plan whose `activate` workflow's first step carries a `customActionLambdaConfig` with `timeoutMinutes: 60` naming a Lambda function the embedded emulator serves, followed by a second step.
2. StartPlanExecution; while the first step's invocation is outstanding (the store lock is released during the in-process invoke, e.g. have the invoked function itself call back), call UpdatePlanExecution with `action: "pause"` — the execution records `pausedByOperator` with `owed_on_resume` ≈ 60 minutes.
3. Let the invocation return successfully: GetPlanExecution shows `stepStates[0].status == "completed"` and the execution still `pausedByOperator`.
4. Call UpdatePlanExecution with `action: "resume"` — the execution reports `inProgress`, but the second step is not reached until ~60 minutes of clock have passed, instead of `EXECUTION_START_SPAN` (500 ms) as every other post-step transition uses.
