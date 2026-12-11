Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 7b5be6294b5ed39e758e6338d06d58a8f28393dd

# The export's two status-move due instants are computed twice — inline in the StartDomainExport handler and again in the store's count_export_moves_from

_Filed: 2026-12-11T23:24:29Z_
_Operation: StartDomainExport | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7b5be6294b5ed39e758e6338d06d58a8f28393dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "an export's two status-move due instants are IN_PROGRESS_SPAN and SUCCEEDED_SPAN from a given instant, saturating at that instant when the sum is unrepresentable" is implemented twice inside this crate: once inline in the StartDomainExport handler, where the record is minted, and once in the store method `ComAmazonawsSimpledbv2Simpledbv2State::count_export_moves_from`, whose own documentation says it is where those moves are counted from. The two copies are the same four-line computation over the same two constants, so a change to the scheduling rule (another span, a different saturating fallback, a third status, counting from a different instant) applied in one place silently leaves the other behind: the handler's initial schedule and the re-schedule the start applies after its write would then disagree, and `StoredExport::settle` — the single consumer of both fields — would materialise moves on whichever of the two the record happened to be stamped by.

The defect is the duplication only. Both copies currently compute the same values, so the fix (minting the record through one scheduling helper that `count_export_moves_from` also calls — e.g. a `StoredExport` method taking the instant to count from) leaves every response and every existing test byte-for-byte unchanged.

## Evidence

Copy 1 — inline in the handler, services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:356-361:
```
                in_progress_due_at: now
                    .checked_add(crate::state::IN_PROGRESS_SPAN)
                    .unwrap_or(now),
                succeeded_due_at: now
                    .checked_add(crate::state::SUCCEEDED_SPAN)
                    .unwrap_or(now),
```
Copy 2 — the store method the same handler calls a few lines later (start_domain_export.rs:424: `store.count_export_moves_from(&export_arn, ::std::time::SystemTime::now());`), services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:643-651:
```
    pub fn count_export_moves_from(&mut self, export_arn: &str, from: SystemTime) {
        let Some(export) = self.exports.get_mut(export_arn) else {
            return;
        };
        if export.export_status != STATUS_PENDING {
            return;
        }
        export.in_progress_due_at = from.checked_add(IN_PROGRESS_SPAN).unwrap_or(from);
        export.succeeded_due_at = from.checked_add(SUCCEEDED_SPAN).unwrap_or(from);
    }
```
That method's own doc (state.rs:629-642) states it owns the rule: "Count the status moves the export `export_arn` is owed from `from`, the instant its start FINISHED accepting it. … Only an export still in its first status is rescheduled". The spans' own doc likewise names the two fields as the single place the schedule lives — state.rs:89-98: "Nothing sleeps: the due instants are stored on the record ([`StoredExport::in_progress_due_at`] / [`StoredExport::succeeded_due_at`]) and materialised by [`StoredExport::settle`]."

Tests that cover both copies and must stay unchanged: tests/all/domain_export_lifecycle.rs:1048 `export_status_advances_on_the_clock` (asserts PENDING straight after the start, then IN_PROGRESS, then SUCCEEDED by polling) and tests/all/export_items_count.rs:174 `an_export_that_has_not_completed_answers_no_items_count` (asserts PENDING immediately after the start, then the completion the clock owes).

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs and read lines 356-361, where the minted `StoredExport` gets `in_progress_due_at` / `succeeded_due_at` computed inline from `now` with `checked_add(...).unwrap_or(now)`.
2. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs and read lines 650-651 inside `count_export_moves_from`, which computes the same two fields the same way from `from`.
3. Note that the handler calls that very method 60 lines later (start_domain_export.rs:424), so both copies run on every start — the inline one when the record is stored, the store one when the start's write has finished.
4. Change the scheduling rule in one place only (for example make the fallback something other than the base instant, or add a third span) and observe that the other copy keeps the old rule, with `StoredExport::settle` (state.rs:241-265) reading whichever fields were last stamped.
