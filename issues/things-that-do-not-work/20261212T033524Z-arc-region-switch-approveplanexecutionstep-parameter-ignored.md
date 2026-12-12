Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: f35910693c968d25a9e991e54a0b578e13b9f019

# ApprovePlanExecutionStep never records its comment on the execution, unlike every sibling operation that takes one

_Filed: 2026-12-12T03:35:24Z_
_Operation: ApprovePlanExecutionStep | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `f35910693c968d25a9e991e54a0b578e13b9f019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Four operations of this service take an `ExecutionComment` about one plan execution: `CancelPlanExecution`, `UpdatePlanExecution`, `UpdatePlanExecutionStep` and `ApprovePlanExecutionStep`. Three of them write the supplied comment onto the stored execution record, so a later `GetPlanExecution`/`ListPlanExecutions` reports it as the execution's `comment`. `ComAmazonawsArcregionswitchArcregionswitchState::apply_approval` — the one place `ApprovePlanExecutionStep` writes through — never touches `execution.comment`: it passes the comment only into the event's `description`.

So an approval (or a decline) that carries an explanation leaves the execution still reporting whatever comment `StartPlanExecution` set (or none at all), while the same explanation supplied through `UpdatePlanExecutionStep` on the very same execution does become the execution's reported comment. The handler collects the field and hands it on, so this is a dropped write in the shared state function, not an unwritten feature.

## Evidence

The rule the crate states for an execution comment, src/state.rs:1921-1923 (doc of `apply_execution_update`): "/// An action that changes nothing appends no event: nothing happened to record. A /// `comment` the request carries is what the execution reports from then on either way, /// and is recorded on the event an action that DID change something appends."

The three siblings that do it:
- src/state.rs:2002-2004 (`apply_execution_update`): "if comment.is_some() { execution.comment = comment.clone(); }"
- src/state.rs:2076-2078 (`cancel_execution`): "if comment.is_some() { execution.comment = comment.clone(); }"
- src/state.rs:2146-2148 (`apply_step_update`, skip) and 2187-2189 (switchToUngraceful): "if comment.is_some() { execution.comment = comment.clone(); }"

The path that skips it, src/state.rs:1876-1897 (`apply_approval`): "if approved { let name = self.mark_step(key, index, STEP_COMPLETED, at, true); if let Some(execution) = self.executions.get_mut(key) { execution.execution_state = IN_PROGRESS.to_string(); execution.updated_at = at; } self.push_detailed_event(key, EVENT_STEP_SUCCEEDED, name, comment, None, at);" — `comment` reaches only `push_detailed_event`; the `get_mut` block writes `execution_state` and `updated_at` and nothing else. The decline branch (1889-1895) is the same.

The handler does supply it, src/ops/approve_plan_execution_step.rs:176: "match store.apply_approval(&key, &input.step_name, approved, input.comment, now) {".

Smithy, `ApprovePlanExecutionStepRequest$comment`: "A comment that you can enter about a plan execution." — the same wording class as `UpdatePlanExecutionRequest$comment` ("An optional comment about the plan execution."), which IS stored on the execution.

Test coverage: tests/all/approve_plan_execution_step.rs sends a comment only on the `UpdatePlanExecutionStep` call (line 334) and asserts nothing about an approval comment, so no test pins today's behaviour.

## Steps to Reproduce

1. CreatePlan with one `activate` workflow whose single step is an `ExecutionApproval` block, then StartPlanExecution (action=activate, targetRegion = the plan's second Region).
2. Wait for the clock so the execution reaches `pendingManualApproval` with the step `pendingApproval`.
3. Call ApprovePlanExecutionStep with approval="approve" and comment="approved by the on-call operator".
4. Call GetPlanExecution for that execution: `comment` is unchanged (absent, or still the StartPlanExecution comment) — the approval comment is nowhere on the execution.
5. For contrast, on a second execution paused on a failed step call UpdatePlanExecutionStep with comment="past the stuck gate" and read GetPlanExecution: `comment` now reports that text, proving the two paths disagree.
