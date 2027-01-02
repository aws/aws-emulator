Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Commit: 7e7da31a0ee218f13aecb4e4886048a1a065ebff

# The maxResults backstop's stated justification contradicts the token predicate 60 lines below it in the same handler

_Filed: 2026-12-28T09:40:41Z_
_Operation: ListRecommendedActions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7e7da31a0ee218f13aecb4e4886048a1a065ebff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`handle` carries two comments that contradict each other about what a page size of 0 would do, and each one is written as the justification for a guard the other makes unnecessary.

The `maxResults` backstop at src/ops/list_recommended_actions.rs:1083-1089 says the handler re-checks the modelled 1..1000 range "because a page size of 0 would otherwise report an empty page while still owing a `nextToken` — a listing that never terminates."

The token predicate at src/ops/list_recommended_actions.rs:1146-1149 says the opposite about exactly that case: "A token is owed only when this page made progress AND records remain, so no answer can ever hand back a token that would repeat the same page", and its condition is `end > start && end < matching.len()`.

Trace a page size of 0 through the code under the first comment: `start = resume_at.min(matching.len())`, `end = start.saturating_add(0).min(matching.len()) == start`, so `end > start` is `false` and `next_token` is `None`. The answer is an empty page with NO token — not "an empty page while still owing a `nextToken`", and not a listing that never terminates. The stated reason for the backstop is therefore false of the code it sits on.

The contradiction is circular in the other direction too: with the backstop in force, `page_size >= 1` always holds, so for any `start < matching.len()` we get `end >= start + 1`, i.e. `end > start` is implied by `end < matching.len()`. Each of the two guards is defended by a claim about the behaviour the other guard already rules out, so a maintainer who removes either one is told by the surviving comment that the removed one was load-bearing for a reason that is not true. Nothing in the crate reconciles the two: the handler module doc at :95-98 restates only the token half ("A token is emitted only while unreported records remain") and says nothing about a zero page size.

## Evidence

Claim 1 — the backstop's reason, services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:1083-1089:
```
        // `nextToken`. The model's `MaxResults` range (1..1000) is refused at the
        // constraint boundary before this handler runs; the same bound is enforced
        // here as a backstop, because a page size of 0 would otherwise report an
        // empty page while still owing a `nextToken` — a listing that never
        // terminates. The range check and the conversion share ONE refusal, so
        // neither can fall through to a silently unbounded page, and it is stated as
        // the same violation the boundary states.
```

Claim 2 — the code under the same function, which rules that very case out, same file :1143-1149:
```
        let start = resume_at.min(matching.len());
        let end = start.saturating_add(page_size).min(matching.len());
        let page = matching[start..end].to_vec();
        // A token is owed only when this page made progress AND records remain, so no
        // answer can ever hand back a token that would repeat the same page.
        let next_token = (end > start && end < matching.len())
            .then(|| mint_token(&token_key, &fingerprint, end));
```
With `page_size == 0`, `end == start`, so `end > start` is false and `next_token` is `None` — an empty page that owes no token, the exact opposite of what :1085-1087 asserts "would otherwise" happen.

And the handler's own module doc restates only the second half, same file :95-98:
```
//!   service puts in one response. A token is emitted only while unreported
//!   records remain, and a token that does not parse, or that was issued over a
//!   different filter, is refused with `ValidationException` rather than silently
//!   restarting the listing.
```

Test coverage of the two guards, which must stay unchanged: tests/all/constraint_refusal_wording.rs:228-263 (`a page size one below the published minimum`, `a negative page size`, `a page size one past the published maximum`, `a page size far past the published maximum`) pin the range refusal's wording and 400 status; tests/all/constraint_refusal_wording.rs:518-527 (`a page size at the published minimum` / `at the published maximum`) pin that a bound value is served; tests/all/list_recommended_actions.rs:512 `paging_reports_every_matching_record_exactly_once`, :1529 `a_token_resumes_whatever_page_size_the_next_call_asks_for` and :1694 `a_request_that_names_no_max_results_is_served_at_the_published_page_cap` pin that the listing terminates and that the last page owes no token.

## Steps to Reproduce

1. Open services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs and read the comment at lines 1083-1089: the handler's re-check of the modelled `MaxResults` range is justified by 'a page size of 0 would otherwise report an empty page while still owing a `nextToken` — a listing that never terminates'.
2. Read lines 1143-1149 of the same function: `end = start.saturating_add(page_size).min(matching.len())`, and `next_token` is minted only when `end > start && end < matching.len()`.
3. Substitute `page_size = 0`: `end == start`, so `end > start` is false and `next_token` is `None`. The answer is an empty page with no token — the listing terminates, contradicting the claim quoted in step 1.
4. Substitute the backstop instead: with 1 <= page_size <= 1000 guaranteed by lines 1090-1109, any `start < matching.len()` gives `end >= start + 1`, so `end > start` is implied by `end < matching.len()` and the first conjunct of the predicate at :1148 can never change the answer — each guard is justified by a claim the other guard already falsifies.
5. Read the handler module doc at lines 95-98, which restates only the token half of the rule and never mentions a zero page size, so nothing in the crate reconciles the two statements.
