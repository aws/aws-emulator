Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 34369da14c9d3ac0946dd9e4a480f14dab19b608

# The handler doc states a decline records the step `canceled`; the state module and the pinned test say `failed`

_Filed: 2026-12-12T00:35:55Z_
_Operation: ApprovePlanExecutionStep | Class: maintainability_

> _Note: this issue was identified against the code base at commit `34369da14c9d3ac0946dd9e4a480f14dab19b608`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "which `StepStatus` a declined approval step records" is written twice in this crate, and the two copies contradict each other. `ApprovePlanExecutionStep`'s handler module doc says the declined step is `canceled`; `apply_approval` — the code the handler delegates to — marks it `STEP_FAILED`, and the state module's own doc spells out why `canceled` would be wrong (`canceled` means a step stopped from outside itself). The behaviour and the test are consistent with `failed`; only the handler doc is wrong, and it is the first thing a reader (or a later fixer) consults for this operation, so the drift can be "fixed" in the wrong direction and break the pinned test. Correcting the handler doc leaves every response and every existing test unchanged.

## Evidence

Handler doc — `src/ops/approve_plan_execution_step.rs:8`-`11`:
```
//! An `approve` releases the step — it reports `completed`, the execution moves to
//! `inProgress`, and the clock owes it the next step after
//! [`crate::state::EXECUTION_START_SPAN`] — while a `decline` stops the execution:
//! the step is `canceled`, the execution is `canceled` and the plan is released.
```
The state module the handler calls — `src/state.rs:1834`-`1837`:
```
    /// the plan is released. Declining stops the execution: the step reached a negative outcome OF ITS
    /// OWN, so it reports [`STEP_FAILED`] while the execution reports [`CANCELED`], and
    /// the plan is released. [`STEP_CANCELED`] stays what it says — a step stopped from
    /// outside itself rather than by an outcome of its own.
```
and the code under it — `src/state.rs:1889`: `let name = self.mark_step(key, index, STEP_FAILED, at, true);`

The test that pins the behaviour with its reason — `tests/all/execution_progression.rs:536`-`538` and `577`-`582`:
```
/// RULE 2: declining the step an execution is waiting on cancels the execution, FAILS
/// that step — its own negative outcome, which `canceled` does not say — leaves the steps
/// behind it unreached, and releases the plan.
...
    assert_eq!(
        after["stepStates"][0]["status"],
        json!("failed"),
        "case {case:?}: expected the declined step failed, got {}",
```

## Steps to Reproduce

1. Read `src/ops/approve_plan_execution_step.rs:8`-`11` — it states a decline records the step `canceled`.
2. Read `src/state.rs:1834`-`1837` and `src/state.rs:1889` — `apply_approval`, the only code the handler delegates to, records `STEP_FAILED` and the doc says `STEP_CANCELED` would be wrong.
3. Run the pinned test `declining_a_step_cancels_the_execution_and_releases_the_plan` (`tests/all/execution_progression.rs:539`) — it asserts `stepStates[0].status == "failed"`, so the handler doc is the copy that is wrong.
