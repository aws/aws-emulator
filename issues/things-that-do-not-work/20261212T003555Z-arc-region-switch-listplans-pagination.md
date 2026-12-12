Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 34369da14c9d3ac0946dd9e4a480f14dab19b608

# ListPlans/ListPlansInRegion accept a nextToken the service never issued instead of refusing it

_Filed: 2026-12-12T00:35:55Z_
_Operation: ListPlans | Class: pagination_

> _Note: this issue was identified against the code base at commit `34369da14c9d3ac0946dd9e4a480f14dab19b608`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other paginated operation of this crate runs the request's `nextToken` through `crate::state::next_token_offset` + `next_token_resumes_inside` and refuses a value it could not have issued with `undecodable_next_token_message`. `ListPlans` and `ListPlansInRegion` do no token check at all: whatever string arrives is turned straight into a `Bound::Included(token)` start position for the plan map walk. Consequences a caller observes:

* A forged or foreign token (e.g. the decimal offset token `"1"` that `ListPlanExecutions` issues, or `"forged-page-token-never-issued"`) sorts before every plan ARN (`"arn:aws:..."`), so it is silently answered with the FIRST page and a 200 — the service claims to have resumed a walk it never issued a token for.
* A token that sorts after every stored ARN (e.g. `"zzz"`) is answered with an empty `plans` list and no `nextToken`, so a caller is told the account holds no plans while plans exist.

The crate's own test suite states this rule for EVERY paginated operation, and `ListPlans`/`ListPlansInRegion` are `@paginated` operations this emulator serves, yet they are the two rows missing from the table that asserts it — and they are the two handlers that would fail it. Both handlers share `page_of_plans`, so the gap is one rule left unapplied in two places.

## Evidence

Rule as the crate states it — `tests/all/pagination_token_refusal.rs:3`-`13`:
```
//! How every paginated operation of this service refuses a `nextToken` it did not issue.
//!
//! The rule under test, asserted over a SET of refused values and over EVERY operation
//! that pages rather than one recorded call: a pagination token of this service is an
//! opaque value the service itself serialises and protects, so a `nextToken` the service
//! cannot recover a page position from — a value of another form, or a position no page
//! of this list ever handed out — is refused as a client error ...
```
Its coverage table (`tests/all/pagination_token_refusal.rs:262`-`293`) lists only `ListPlanExecutions`, `ListPlanExecutionEvents`, `GetPlanExecution`, `GetPlanEvaluationStatus`, `ListRoute53HealthChecks`, `ListRoute53HealthChecksInRegion` — `ListPlans` and `ListPlansInRegion` are absent.

`ListPlans` IS paginated — `OPERATIONS.md:148`: "- **Traits:** @paginated(inputToken=nextToken, outputToken=nextToken, items=plans), @readonly".

The handler that skips the check — `src/ops/list_plans.rs:141`-`156`:
```
        // The token is the ARN the next page resumes from, so paging stays correct even
        // when a plan is created or deleted between pages.
        let from = match input.next_token {
            Some(token) => ::std::ops::Bound::Included(token),
            None => ::std::ops::Bound::Unbounded,
        };
        ...
        let (plans, next_token) = state.lock().page_of_plans(from, page_size, |_| true);
```
Identical path in `src/ops/list_plans_in_region.rs:170`-`184`.

The helper the siblings use and these two do not — `src/state.rs:566`-`574`: "An absent token starts at the first item. A present one is a position this service serialised, so a value that is not one is refused rather than silently read as the first page — a caller replaying a stale or forged token is told so instead of being handed results it did not ask for." and `src/state.rs:584`-`590`: "A position at or past the end is therefore no more one of its tokens than an undecodable one, and is refused rather than answered with an empty page."

Test coverage today: `tests/all/plan_lifecycle.rs:1339`-`1362` and `tests/all/list_plans_in_region.rs:60`-`92` walk these two listings with the tokens they DO issue; no test feeds either of them a token it did not issue.

## Steps to Reproduce

1. Create two plans so `ListPlans` has content (CreatePlan twice).
2. Call `ListPlans` with `{"nextToken": "1"}` (the token form `ListPlanExecutions` issues) — observe HTTP 200 with the full first page, where every sibling paginated operation answers 400 with `Failed to decrypt or deserialize the token: 1`.
3. Call `ListPlans` with `{"nextToken": "zzz"}` — observe HTTP 200 with an empty `plans` list and no `nextToken`, i.e. "no plans" for an account that holds two.
4. Repeat both against `ListPlansInRegion` from a Region the plans cover — same results.
