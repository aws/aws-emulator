Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 109ec254e62cc42a2c452ffa8ecbfb84d00e8fa9

# The handler's refusal doc places the page-size bound's sentence in crate::state, while crate::state itself says that sentence is worded by crate::service::validation

_Filed: 2026-12-30T23:56:39Z_
_Operation: ListAccountActivities | Class: error-response_

> _Note: this issue was identified against the code base at commit `109ec254e62cc42a2c452ffa8ecbfb84d00e8fa9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListAccountActivities::refusal` carries this crate's statement of where each of the operation's self-worded refusals gets its sentence from, and it draws a contrast its own code does not have: it attributes the input-BOUND sentences to `crate::state` and the enum sentence to `crate::service::validation`.

That is true for one of the two bounds it names and false for the other. The unissued-token sentence really does live in `crate::state` (`ACTIVITIES_INVALID_NEXT_TOKEN`). The page-size sentence does not: `crate::state::max_results_refusal` holds only the ceiling comparison and delegates the whole message to `crate::service::validation::above_ceiling` — which is exactly what state.rs says about itself ("worded by [`crate::service::validation`], the one place this service states a broken input bound") and what validation.rs's rule 7 says ("stated in the same envelope and the same requirement sentence, through the very clause writer the walk's own refusal goes through ... ([`above_ceiling`])").

So the contrast the handler doc draws — bound refusals worded in `crate::state`, enum refusals worded in `crate::service::validation` — misdescribes the crate: BOTH of this handler's modelled-bound and enum sentences are produced in `crate::service::validation`, through the same clause writer, and the only sentence `crate::state` holds for this operation is the token one. A reader following the doc looks for the ceiling's wording in state.rs and finds only the number and the predicate, and would reasonably conclude that a service-enforced bound is worded outside the clause writer that rule 7 requires it to go through.

This is distinct from the open census issue about `ACTIVITIES_MAX_RESULTS_CEILING`/`MAX_RESULTS_MEMBER` (which is about the ceiling being passed "by each listing" when only one listing passes it): this one is a different file and a different claim — where the bound's SENTENCE is worded. Nothing on the wire changes; the refusal messages and every existing assertion stay exactly as they are.

## Evidence

The claim, services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/list_account_activities.rs:261-276:
```
/// Refuse the request with this operation's own modelled `ValidationException`
/// (HTTP 400), stating `message` VERBATIM.
///
/// Every refusal this operation words itself carries its sentence alone, not
/// wrapped in the envelope `crate::state::stated_validation` states a condition
/// in: an input BOUND (a page size above the ceiling it serves, a `nextToken` it
/// never issued) is worded where the bound lives (`crate::state`), and a value
/// outside an enumerated type is worded by the module that words the boundary
/// walk's own refusal of it (`crate::service::validation`), which this service's
/// recordings show carrying no second envelope.
fn refusal(message: impl Into<String>) -> ListAccountActivitiesError {
```

What `crate::state` says about the same sentence, src/state.rs:786-794:
```
/// `None` means the page size is one the listing serves — the ceiling itself
/// included, because a ceiling is a value that is still served. `Some(message)`
/// is the refusal's message, worded by [`crate::service::validation`], the one
/// place this service states a broken input bound.
pub fn max_results_refusal(ceiling: i32, max_results: i32) -> Option<String> {
    (max_results > ceiling)
        .then(|| crate::service::validation::above_ceiling(MAX_RESULTS_MEMBER, ceiling))
}
```

And what the module that actually words it says, src/service/validation.rs:40-43 (rule 7):
```
//! 7. a bound the SERVICE enforces for itself — one the model does not declare, so the
//!    constraint walk never sees it — is stated in the same envelope and the same
//!    requirement sentence, through the very clause writer the walk's own refusal goes
//!    through, and quotes NO value ([`above_ceiling`]);
```
with the writer itself, src/service/validation.rs:512-528, building the clause and the envelope inside `crate::service::validation` (`Clause { path, requirement: framework_requirement(&kind)..., quoted: Quoted::Counted }` then `stated_sentence(..)`).

The only sentence `crate::state` does hold for this operation, src/state.rs:877:
```
pub const ACTIVITIES_INVALID_NEXT_TOKEN: &str = "Invalid nextToken";
```

Test coverage: the ceiling refusal is pinned in `tests/all/activity_plane_refusals.rs:107-161` (101, +2 and ×2 refused; the ceiling itself served) and the clause form in `tests/all/validation_message_rules.rs` (rule 7's envelope and value-less clause); the unissued-token sentence is pinned in `tests/all/unissued_page_token_offset.rs`. Correcting the sentence changes no response and no assertion.

## Steps to Reproduce

1. Read src/ops/list_account_activities.rs:264-270 — "an input BOUND (a page size above the ceiling it serves, a `nextToken` it never issued) is worded where the bound lives (`crate::state`), and a value outside an enumerated type is worded by ... (`crate::service::validation`)".
2. Read the page-size bound's own implementation, src/state.rs:791-793: `max_results_refusal` returns `crate::service::validation::above_ceiling(MAX_RESULTS_MEMBER, ceiling)` — the message is built in `crate::service::validation`, not in `crate::state`.
3. Read src/state.rs:788-791, which states the same fact: "`Some(message)` is the refusal's message, worded by [`crate::service::validation`], the one place this service states a broken input bound".
4. Read src/service/validation.rs:40-43 (rule 7) and :512-528: a service-enforced bound is deliberately stated "through the very clause writer the walk's own refusal goes through" — the same writer the handler doc contrasts it with.
5. Conclude the handler doc's bound/enum contrast is false for the page-size half: only `ACTIVITIES_INVALID_NEXT_TOKEN` (state.rs:877) is a sentence `crate::state` words.
