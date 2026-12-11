Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 269a63f921c3aa566d033f11ebe74590b7dee419

# The "default then clamp to this operation's MaxResults ceiling" page-size rule is written out in all six handlers

_Filed: 2026-12-09T07:06:33Z_
_Operation: Autocomplete | Class: maintainability_

> _Note: this issue was identified against the code base at commit `269a63f921c3aa566d033f11ebe74590b7dee419`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every operation that takes `MaxResults` computes its effective page size with the same three-step rule — take the member, substitute this operation's documented default when absent, clamp into `1..=ceiling` — spelled out inline in each of the six handlers. The crate already centralises the twin of that rule for refusals (`crate::state::check_max_results_up_to(max_results, ceiling)`, which each handler calls a few lines earlier), so the default/ceiling pair for one operation now lives in two places: the validation call and the inline clamp. Six copies of one computation can drift (a handler that is given a new default or a new ceiling in one of the two places and not the other silently sizes a page differently from the bound it validates against), which is exactly what the shared `check_max_results_up_to` was introduced to avoid.

A single `crate::state` helper taking (`max_results`, default, ceiling) — or a per-operation pair of constants consumed by both the check and the sizing — removes the duplication. Every response byte and every existing test stays unchanged: the computed value is identical for every input, since the clamp is unreachable for any value that passed `check_max_results_up_to`.

## Evidence

The same computation, six times:

`src/ops/autocomplete.rs:307-311`
```rust
let limit = input
    .max_results
    .unwrap_or(crate::state::AUTOCOMPLETE_DEFAULT_MAX_RESULTS)
    .clamp(1, crate::state::AUTOCOMPLETE_MAX_RESULTS_CEILING) as usize;
```
`src/ops/geocode.rs:333-336`
```rust
let limit = input
    .max_results
    .unwrap_or(crate::state::DEFAULT_MAX_RESULTS)
    .clamp(1, crate::state::MAX_RESULTS_CEILING) as usize;
```
`src/ops/reverse_geocode.rs:250-253`
```rust
let limit = input
    .max_results
    .unwrap_or(crate::state::DEFAULT_REVERSE_MAX_RESULTS)
    .clamp(1, crate::state::MAX_RESULTS_CEILING) as usize;
```
`src/ops/search_nearby.rs:319-322` and `src/ops/search_text.rs:497-500`
```rust
let page_size = input
    .max_results
    .unwrap_or(crate::state::DEFAULT_MAX_RESULTS)
    .clamp(1, crate::state::MAX_RESULTS_CEILING) as usize;
```
`src/ops/suggest.rs:336-339`
```rust
let limit = input
    .max_results
    .unwrap_or(crate::state::DEFAULT_MAX_RESULTS)
    .clamp(1, crate::state::MAX_RESULTS_CEILING) as usize;
```

The already-shared half of the same rule, which each of those handlers calls first — `src/state.rs:3013-3020`:
```rust
/// Refuse a `MaxResults` outside `1..=ceiling`, the modeled `range` of the
/// operation being served: an operation's own ceiling is part of its contract
/// (Autocomplete's is 20 where its siblings' is 100), so each one is held to the
/// range its own model declares.
pub fn check_max_results_up_to(max_results: Option<i32>, ceiling: i32) -> Result<(), ValidationException> {
```

Tests that pin the behaviour the refactor must not change: `tests/all/autocomplete_completions.rs:626-736` (the page-size table and "Default value: 5"), `tests/all/places_catalog.rs:580-611` ("`MaxResults` caps a geocode page, at every value from the bottom of the modeled range … up past the number of matches"), `tests/all/suggest_suggestions.rs:479-525`, `tests/all/catalog_coverage_and_position_resolution.rs:687-735`, and `tests/all/address_names_mode.rs:374-381` (ReverseGeocode's "default-page-size" row).

## Steps to Reproduce

1. Open src/ops/autocomplete.rs:307, src/ops/geocode.rs:333, src/ops/reverse_geocode.rs:250, src/ops/search_nearby.rs:319, src/ops/search_text.rs:497 and src/ops/suggest.rs:336 side by side: the same unwrap_or(default).clamp(1, ceiling) as usize computation appears in each.
2. Note that each handler passes the same operation's ceiling to crate::state::check_max_results_up_to a few lines above (autocomplete.rs:216-219, geocode.rs:227, reverse_geocode.rs:213, search_nearby.rs:197, search_text.rs:276, suggest.rs:231), so the default/ceiling pair is stated twice per operation.
3. Confirm a single shared helper keeps every response identical: for any value that passes the check, the clamp is a no-op, and the only remaining input is the absent member, which the default covers.
