Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 1bf607a60875719bde73529a7d2642cc3b1c70dc

# The three status-gate predicates restate the gate rule a second time and have no caller

_Filed: 2026-12-25T18:42:24Z_
_Operation: UpdateBenefitApplication | Class: maintainability_

> _Note: this issue was identified against the code base at commit `1bf607a60875719bde73529a7d2642cc3b1c70dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states each write operation's status gate in ONE construction, `crate::state::status_change_refusal(application, <STATUSES>, <action>)`, which every status-gated handler reaches with its own status set: `update_benefit_application.rs:403` passes `UPDATABLE_STATUSES`, `submit_benefit_application.rs:195` passes `SUBMITTABLE_STATUSES`, `recall_benefit_application.rs:278` passes `RECALLABLE_STATUSES`.

Beside that single construction, `state.rs` still carries three predicates that pair the SAME status sets with the SAME membership test — `BenefitApplication::is_updatable`, `::is_submittable`, `::is_recallable` — and nothing in `src/` or `tests/` calls any of them (`grep` for `.is_updatable(` / `.is_submittable(` / `.is_recallable(` finds no call site; the sibling `is_terminal` IS live, through `terminal_change_refusal`). So the rule "an update is accepted exactly from `UPDATABLE_STATUSES`" is written twice: once where the handler reads it and once in a predicate no handler reads, and the two copies can drift — a later change to which set a gate passes at the call site leaves the predicate silently asserting the old rule.

The drift already has a reader: the doc on `UPDATABLE_STATUSES` sends anyone who wants the rule to the orphaned copy ("See [`BenefitApplication::is_updatable`]") rather than to the gate the handler actually applies.

Fix: delete the three uncalled predicates (and point the `UPDATABLE_STATUSES` doc at `status_change_refusal`, the construction the handlers reach), leaving `status_is_one_of` — the one membership test — and `is_terminal`, which has callers. No response and no existing test changes: the gates are exercised only through `status_change_refusal`.

## Evidence

The live rule — `src/ops/update_benefit_application.rs:403-407`:
```rust
        if let Some(refusal) = crate::state::status_change_refusal(
            application,
            crate::state::UPDATABLE_STATUSES,
            "updated",
        ) {
```
and the same construction in the two sibling gates, `src/ops/submit_benefit_application.rs:195-199` (`crate::state::SUBMITTABLE_STATUSES`, "submitted") and `src/ops/recall_benefit_application.rs:278-282` (`crate::state::RECALLABLE_STATUSES`, "recalled").

The second copy of the same rule — `src/state.rs:1321-1331`:
```rust
    /// Whether `UpdateBenefitApplication` may rewrite this application's members: true
    /// exactly for the statuses in [`UPDATABLE_STATUSES`].
    pub fn is_updatable(&self) -> bool {
        self.status_is_one_of(UPDATABLE_STATUSES)
    }

    /// Whether `SubmitBenefitApplication` may submit this application: true exactly for
    /// the statuses in [`SUBMITTABLE_STATUSES`].
    pub fn is_submittable(&self) -> bool {
        self.status_is_one_of(SUBMITTABLE_STATUSES)
    }
```
and `src/state.rs:1315-1319` for `is_recallable`.

No caller: `grep -n "\.is_updatable(|\.is_recallable(|\.is_submittable("` over the whole crate returns "No matches.", while the live `is_terminal` is reached at `src/state.rs:3552` (`.is_terminal()` inside `terminal_change_refusal`).

The doc that points readers at the orphaned copy — `src/state.rs:190-192`:
```
/// `ConflictException`. See [`BenefitApplication::is_updatable`].
pub const UPDATABLE_STATUSES: &[&str] = &[STATUS_PENDING_SUBMISSION];
```

Test coverage that pins the gates through the live construction only: `tests/all/application_refusal_one_construction/status_gate_one_construction.rs:28` imports `status_change_refusal, status_conflict_message, RECALLABLE_STATUSES, ...` and `:101` calls `status_change_refusal(application, gate.allowed, gate.action)`; the end-to-end gates are pinned by `tests/all/application_status_gates.rs` and `tests/all/write_gate_order.rs`. None of them names a predicate.

## Steps to Reproduce

1. Read `src/ops/update_benefit_application.rs:403-407`, `src/ops/submit_benefit_application.rs:195-199` and `src/ops/recall_benefit_application.rs:278-282`: every status gate is `crate::state::status_change_refusal(application, <STATUS SET>, <action>)`.
2. Read `src/state.rs:1315-1331`: `is_recallable`, `is_updatable` and `is_submittable` pair the same three status sets with the same membership test.
3. Run `grep -rn "\.is_updatable(\|\.is_recallable(\|\.is_submittable(" services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice`: no matches — neither handler nor test reads any of the three, so each is a second, unexercised statement of a gate rule.
4. Read `src/state.rs:190-192`: the `UPDATABLE_STATUSES` doc directs the reader to `BenefitApplication::is_updatable` for the refusal rule, i.e. to the copy no request path runs.
