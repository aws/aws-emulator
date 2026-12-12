Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# The "an Interval equal to the materialized filler states nothing" rule is written three times, although its own doc says every check reads it through one place

_Filed: 2026-12-08T23:15:17Z_
_Operation: CreateLifecyclePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate materialises `UNSET_RULE_INTERVAL` (`0`) onto a stored schedule's `CreateRule$Interval` and `RetainRule$Interval`, so `0` is a value this API's own responses carry rather than one a request asked for. The rule that follows — "an `Interval` equal to that filler states no interval" — is the single reading every check of a schedule's intervals has to share for the read-modify-write round trip to work, and `stated_create_interval`'s own doc says exactly that: "Every check that judges what a request asked for reads the interval through here."

Two other checks do NOT read it through there: they re-implement the same comparison against `UNSET_RULE_INTERVAL` with their own expression — `EitherOrRule::states_interval_form` (which decides the either/or form of the `RetainRule`, the `FastRestoreRule`, the `DeprecateRule` and the archive tier) and `stated_period` in the deprecation-magnitude module (which decides whether a `DeprecateRule`/`RetainRule` period was stated at all). Each of their doc comments acknowledges it is "the same reading", so the intent is one rule, and nothing enforces that the three copies agree: a change to what the service materialises (the constant, or a second member it is stamped onto) has to be mirrored in three expressions in two files, and a copy left behind would make one check treat the filler as a value the caller chose while the other two do not.

The fix is one helper over the value — e.g. `fn stated_interval(interval: Option<i32>) -> Option<i32>` beside `UNSET_RULE_INTERVAL` — called by `stated_create_interval`, by `states_interval_form` and by `stated_period`. `stated_create_interval` cannot be reused directly today only because it takes `&CreateRule` rather than the value, which is why the shared rule has to move one level down. No response changes and no existing test changes: every call site keeps the same verdict for the same input.

## Evidence

THE DOC THAT STATES THE SINGLE-SOURCE RULE — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2511-2524:
```
/// [`UNSET_RULE_INTERVAL`] is the value this service itself materializes for a
/// rule that stated no interval — a cron-driven creation rule
/// ([`materialized_policy_details`]) — and every read of such a policy reports
/// it, so it is a value this API's own responses carry rather than one a request
/// asked for. Every check that judges what a request asked for reads the
/// interval through here, so the configuration a read REPORTS is one the create
/// and the update accept back unchanged.
...
fn stated_create_interval(rule: &CreateRule) -> Option<i32> {
    rule.interval.filter(|value| *value != UNSET_RULE_INTERVAL)
}
```

COPY 2, which does not read it through there — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2941-2952:
```
    /// Whether the rule states the interval form at all.
    ///
    /// An interval of [`UNSET_RULE_INTERVAL`] is the value this service itself
    /// materializes for a rule that stated none, and every read of such a policy
    /// reports it, so it is not an interval the request asked for: a unit, or any
    /// other interval, is what states the form.
    fn states_interval_form(&self) -> bool {
        self.interval_unit.is_some()
            || self
                .interval
                .is_some_and(|value| value != UNSET_RULE_INTERVAL)
    }
```

COPY 3, in the other file, whose doc calls it "the same reading" — services/service-com-amazonaws-dlm-dlm-20180112/src/state/deprecate_magnitude.rs:196-206:
```
/// A rule states a period only by stating BOTH members, and
/// [`UNSET_RULE_INTERVAL`] is the interval this service itself materializes for a
/// rule that stated none ([`materialized_policy_details`]), so it is not a period
/// the request asked for — the same reading of the pair as the form rules'
/// ([`EitherOrRule::states_interval_form`]).
...
fn stated_period<'a>(interval: Option<i32>, unit: Option<&'a str>) -> Option<Period<'a>> {
    let interval = interval.filter(|value| *value != UNSET_RULE_INTERVAL)?;
```

THE ONE WRITE OF THE FILLER THE THREE COPIES ALL READ — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:741-744:
```
            create_rule.interval.get_or_insert(UNSET_RULE_INTERVAL);
        }
        if let Some(retain_rule) = schedule.retain_rule.as_mut() {
            retain_rule.interval.get_or_insert(UNSET_RULE_INTERVAL);
```

TEST COVERAGE that must stay unchanged — tests/all/materialized_create_interval_round_trip.rs:6-14 states the one rule the three copies implement ("the interval this service itself fills in for a creation rule that stated none is not a value the request asked for, so no check reads it as one ... it neither states the interval form of the either/or creation rule nor is judged against the supported interval set"); tests/all/schedule_rule_forms.rs exercises `states_interval_form` for every either/or rule; tests/all/deprecate_magnitude.rs exercises `stated_period` on both sides of the comparison; tests/all/interval_validation.rs covers `CreateRule$Interval`'s supported set through `stated_create_interval`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2511-2524 and note the stated invariant "Every check that judges what a request asked for reads the interval through here", with the comparison `rule.interval.filter(|value| *value != UNSET_RULE_INTERVAL)`
2. Read src/state.rs:2947-2952 and observe the same comparison re-written as `self.interval.is_some_and(|value| value != UNSET_RULE_INTERVAL)` instead of calling the function above
3. Read src/state/deprecate_magnitude.rs:203-206 and observe a third copy, `interval.filter(|value| *value != UNSET_RULE_INTERVAL)?`, whose own doc calls it "the same reading of the pair as the form rules'"
4. Grep the crate for the comparison: `grep -n "UNSET_RULE_INTERVAL" src/` returns the one write (state.rs:741, :744) and three independent readings (state.rs:2523, state.rs:2951, state/deprecate_magnitude.rs:204) — so changing what the service materialises requires editing three expressions in two files
5. Confirm the fix is response-preserving: fold the comparison into one `stated_interval(Option<i32>) -> Option<i32>` helper beside the constant and call it from all three sites; tests/all/materialized_create_interval_round_trip.rs, tests/all/schedule_rule_forms.rs, tests/all/deprecate_magnitude.rs and tests/all/interval_validation.rs must pass unchanged
