Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 98e781356a8433b19c8770bb8ebd0f5d08d4eef3

# The MatchOption comparison rule is written four times in this crate: once in the handler and three times, byte-identically, in the suites that pin it

_Filed: 2026-12-11T21:21:20Z_
_Operation: GetFreeTierUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `98e781356a8433b19c8770bb8ebd0f5d08d4eef3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetFreeTierUsage`'s evaluation of one `Dimensions` comparison — which match option compares how, and what "equal" means for the one dimension whose value is a magnitude — is stated in the handler by the pair `matches_dimension` / `matches_text` (`src/ops/get_free_tier_usage.rs:661-701`): `GREATER_THAN_OR_EQUAL` orders magnitudes (`number >= *wanted`), every other accepted option on the numeric dimension equates them with an ABSOLUTE tolerance (`(number - wanted).abs() < f64::EPSILON`), and the text options are `starts_with` / `ends_with` / `contains` / `==`.

The same rule is written out a second, third and fourth time in this crate's own suites, and those copies are what decide which records each suite requires the filter to select:

* `tests/all/free_tier.rs:1065-1092` (`expected_for_dimension`) restates BOTH halves — the four text options and the two numeric ones, including the `f64::EPSILON` tolerance;
* `tests/all/dimension_decode.rs:186-195` restates the numeric half inline;
* `tests/all/dimension_decode.rs:445-457` restates the numeric half inline a second time, in the same file, even though `expected_for_dimension` is `pub(crate)` and that file already imports five helpers from `crate::free_tier` (`dimension_decode.rs:35`).

So the production rule is asserted against reimplementations of itself: change the handler's comparison in `get_free_tier_usage.rs` only (a relative instead of an absolute tolerance for EQUALS, a different option mapping) and the three suite copies keep computing the old selection — the suites then either fail for a reason that is only the stale copy, or stay green while the two sides disagree about a record the change does not move. The copies have ALREADY drifted in one detail: the handler reads a magnitude as `wanted.trim().parse::<f64>()` (`get_free_tier_usage.rs:611-618`) while the suite copy parses without trimming (`free_tier.rs:1082`: `let wanted: f64 = wanted.parse().expect("a numeric probe value")`), so a padded numeric probe routed through `expected_for_dimension` would panic in the suite on a value the service accepts and compares.

This is the duplication shape this crate has already accepted as a defect twice and fixed by exposing the production helper and having the suites ask for it: `UsageRecord::usage_percentage` / `dimension_value` (fixed issue `20261207T155333Z-freetier-getfreetierusage-maintainability--r3`, after which `dimension_of` calls `reported_record(record).dimension_value(key)`) and `primary_subtag` (fixed issue `20261028T115023Z-freetier-getaccountactivity-maintainability`). That fix stopped at the VALUE a record takes on a dimension and left the COMPARISON rule duplicated. The deduplication is mechanical and response-neutral: state the comparison once as a `pub fn` beside `DimensionValue`/`dimension_value` in `src/state.rs` (where the crate already documents itself as holding "this crate's one statement of ... what a filter compares a record by"), have `matches_dimension`/`matches_text` call it, and have the three suite copies ask for it. No handler branch, no response byte and no assertion outcome changes, because all four copies compute the same thing today.

## Evidence

Copy 1 — the production rule, `services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs:661-701`:
```
fn matches_dimension(
    record: &crate::state::UsageRecord,
    comparison: &CheckedComparison<'_>,
) -> bool {
    match (record.dimension_value(comparison.key), &comparison.wanted) {
        ...
        ) => magnitudes.iter().any(|wanted| {
            if comparison.option == MATCH_GREATER_THAN_OR_EQUAL {
                number >= *wanted
            } else {
                (number - wanted).abs() < f64::EPSILON
            }
        }),
...
fn matches_text(value: &str, wanted: &str, option: &str) -> bool {
    match option {
        MATCH_STARTS_WITH => value.starts_with(wanted),
        MATCH_ENDS_WITH => value.ends_with(wanted),
        MATCH_CONTAINS => value.contains(wanted),
        // EQUALS is the remaining option; ...
        _ => value == wanted,
    }
}
```

Copy 2 — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs:1065-1092`:
```
pub(crate) fn expected_for_dimension(
    records: &[Value],
    key: &str,
    option: &str,
    values: &[&str],
) -> BTreeSet<String> {
    records
        .iter()
        .filter(|record| match dimension_of(record, key) {
            Ok(value) => values.iter().any(|wanted| match option {
                "EQUALS" => value == *wanted,
                "STARTS_WITH" => value.starts_with(wanted),
                "ENDS_WITH" => value.ends_with(wanted),
                "CONTAINS" => value.contains(wanted),
                other => panic!("{other} does not apply to a text dimension"),
            }),
            Err(number) => values.iter().any(|wanted| {
                let wanted: f64 = wanted.parse().expect("a numeric probe value");
                match option {
                    "EQUALS" => (number - wanted).abs() < f64::EPSILON,
                    "GREATER_THAN_OR_EQUAL" => number >= wanted,
                    other => panic!("{other} does not apply to a numeric dimension"),
                }
            }),
        })
```

Copy 3 — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/dimension_decode.rs:186-195`, which decides that suite's expectation:
```
            let expected: BTreeSet<String> = records
                .iter()
                .filter(|record| {
                    let value = percentage(record);
                    if option == GREATER_THAN_OR_EQUAL {
                        value >= magnitude
                    } else {
                        (value - magnitude).abs() < f64::EPSILON
                    }
                })
```

Copy 4 — the same file again, `tests/all/dimension_decode.rs:445-457`:
```
        for option in [EQUALS, GREATER_THAN_OR_EQUAL] {
            let expected: BTreeSet<String> = records
                .iter()
                .filter(|record| {
                    let value = percentage(record);
                    if option == GREATER_THAN_OR_EQUAL {
                        value >= magnitude
                    } else {
                        (value - magnitude).abs() < f64::EPSILON
                    }
                })
```

The drift that already exists between copy 1 and copy 2 — the handler trims, the suite does not — `src/ops/get_free_tier_usage.rs:611-618`:
```
                let Some(magnitude) = wanted
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|magnitude: &f64| magnitude.is_finite())
```
against `tests/all/free_tier.rs:1082`:
```
                let wanted: f64 = wanted.parse().expect("a numeric probe value");
```

The precedent this crate set for the same shape, `src/state.rs:344-350`:
```
    /// This crate's one statement of which member each `Dimension` reads, and
    /// so of what a filter compares a record by ([`crate::ops`]'s usage
    /// reporting evaluates every comparison through it); the suites that pin
    /// those comparisons call it here instead of restating the mapping.
```

A grep over the crate finds exactly these four statements of the comparison and no fifth:
```
src/ops/get_free_tier_usage.rs:677:                number >= *wanted
src/ops/get_free_tier_usage.rs:679:                (number - wanted).abs() < f64::EPSILON
tests/all/free_tier.rs:1084:                    "EQUALS" => (number - wanted).abs() < f64::EPSILON,
tests/all/dimension_decode.rs:193:                        (value - magnitude).abs() < f64::EPSILON
tests/all/dimension_decode.rs:453:                        (value - magnitude).abs() < f64::EPSILON
```

Test coverage of both sides, which must stay green with unchanged outcomes: `tests/all/dimension_decode.rs:161` `one_magnitude_selects_the_same_records_however_it_is_spelled` (copy 3), `tests/all/dimension_decode.rs:428` `a_finite_magnitude_is_still_read_however_extreme` (copy 4), `tests/all/free_tier.rs:1114` `a_dimensions_filter_selects_exactly_the_matching_records` (copy 2, 16 dimension/option rows) and `tests/all/shared_rules.rs:347` `every_dimension_filters_by_the_value_the_crate_states_for_it` (copy 2, every modelled `Dimension`).

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs:661-701 — `matches_dimension` and `matches_text`, the handler's single statement of which match option compares how (`>=` for GREATER_THAN_OR_EQUAL, absolute `f64::EPSILON` equality otherwise, and the four text options).
2. Read tests/all/free_tier.rs:1065-1092 — `expected_for_dimension` restates both halves of that rule, and is what produces the expectations asserted at free_tier.rs:1152 and shared_rules.rs:382.
3. Read tests/all/dimension_decode.rs:186-195 and tests/all/dimension_decode.rs:445-457 — the numeric half restated inline twice more, in a file that already imports `crate::free_tier` helpers (dimension_decode.rs:35) and so could have used the suite-side copy it duplicates.
4. Change the handler's comparison in get_free_tier_usage.rs only — e.g. make EQUALS use a relative tolerance instead of `f64::EPSILON` — and run `cargo test -p service-com-amazonaws-freetier-awsfreetierservice`: the three suite copies keep computing the old selection, so what the suites require of the filter no longer follows the rule the handler applies.
5. Observe the drift that already exists: get_free_tier_usage.rs:611-618 reads a magnitude with `wanted.trim().parse::<f64>()`, while free_tier.rs:1082 parses without trimming, so a padded numeric probe routed through `expected_for_dimension` panics in the suite on a value the service itself accepts.
6. Confirm the fix is response-neutral: state the comparison once as a `pub fn` in src/state.rs beside `DimensionValue`/`dimension_value` (which already documents itself as the crate's one statement of what a filter compares a record by, state.rs:344-350), call it from `matches_dimension`/`matches_text`, and have the three suite copies ask for it — every request, every response body and every assertion outcome in the four named tests stays identical.
