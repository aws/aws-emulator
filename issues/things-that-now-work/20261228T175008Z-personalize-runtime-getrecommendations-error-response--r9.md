Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 0fdc0f5e1e5f9e894858a73298a583e7a9758228

# A promotion's own filterValues binding failure is reported against the request's top-level `filterValues`, not the promotion member the handler itself names by its own path

_Filed: 2026-12-28T17:50:08Z_
_Operation: GetRecommendations | Class: error-response_

> _Note: this issue was identified against the code base at commit `0fdc0f5e1e5f9e894858a73298a583e7a9758228`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetRecommendations` measures two requirements against the SAME promotion member set, and names them two different ways.

The handler owns a helper whose whole purpose is to name a member of the request's promotion by the path the boundary names it by (`promotion_member_path` -> `promotions.1.member.<name>`), and it uses that helper for the promotion's `filterArn` (`absent_promotion_member("filterArn")`). But the sibling requirement on the promotion's `filterValues` — "For filter expressions that use an INCLUDE element to include items, you must provide values for all parameters that are defined in the expression" — is reached by handing the PROMOTION's `filter_values` into the very same `bind_filter` the REQUEST's own `filterArn`/`filterValues` go through, and the refusal that comes back out names the bare member `filterValues`.

So for a request that carries a promotion whose filter needs a parameter the promotion did not bind, and that names no top-level `filterArn`/`filterValues` at all, the 400 reads `filterValues provides no value for the filter expression parameter $GENRE, which the INCLUDE expression requires` — blaming a member the caller never sent, while the member actually at fault (`promotions.1.member.filterValues`) is not named. The same applies to `unorderable_binding`, which reports a promotion's non-numeric bound value as `filterValues binds the filter expression parameter $X to a non-numeric value`.

This is the exact drift the handler's own helper documentation says cannot happen: the crate explicitly states that a requirement this handler measures a promotion member against "names it exactly as the boundary's clause about the same member does", and the boundary names a promotion member `promotions.1.member.<name>` (pinned in `tests/all/refusal_wording.rs`). One promotion, one error channel, two member spellings — and one of them names a different member of the request.

## Evidence

The rule and the helper that exists for it — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/ops/get_recommendations.rs:605-622`:
```
/// The path a clause about the member `member` of the request's promotion names: the list
/// member, the entry's position and the member inside it, spelled by the framework's own
/// path speller ([`::service_common::validation::element_member_path`]).
///
/// So a requirement THIS handler measures such a member against names it exactly as the
/// boundary's clause about the same member does — the boundary refuses a promotion whose
/// `name` is outside its modelled `@pattern` naming `promotions.1.member.name`, and a
/// clause about that same member from here reads the same path.
fn promotion_member_path(member: &str) -> String {
    ::service_common::validation::element_member_path(PROMOTIONS_PATH, PROMOTION_POSITION, member)
}

/// The refusal for a member of the request's promotion the request left out: the one
/// constraint clause this service states for a requirement a handler measured a request
/// member against ([`Denied::absent`]), naming that member by the path above.
fn absent_promotion_member(member: &str) -> GetRecommendationsError {
    deny(Denied::absent(&promotion_member_path(member)))
}
```

The promotion's `filterArn` DOES use it — `src/ops/get_recommendations.rs:644-646`:
```
    let Some(filter_arn) = registry::present(promotion.filter_arn.as_deref()) else {
        return Err(absent_promotion_member("filterArn"));
    };
```

The promotion's `filterValues` does NOT — `src/ops/get_recommendations.rs:669-680` hands the promotion's values into the same binder the request's own filter uses, and lifts its message verbatim:
```
    let Some(filter) = state
        .bind_filter(
            Some(requested.filter_arn),
            Entity::Items,
            requested.filter_values,
            INVALID_ARN_WORDING,
            now,
        )
        .map_err(deny)?
```
compare the REQUEST's own filter at `src/ops/get_recommendations.rs:345-353`:
```
        let request_filter = guard
            .bind_filter(
                registry::present(input.filter_arn.as_deref()),
                Entity::Items,
                input.filter_values.as_ref(),
```
Both reach `src/state.rs:780-783`:
```
        let stored = self.filter(arn, wording, now)?;
        filter::bind(&stored.parsed, entity, filter_values)
            .map(Some)
            .map_err(Denied::invalid)
```

and the sentence that message is, naming the bare top-level member — `src/state/filter.rs:1097-1105`:
```
fn unbound_parameter(kind: FilterKind, name: &str) -> Result<(), String> {
    if kind == FilterKind::Include {
        return Err(format!(
            "filterValues provides no value for the filter expression parameter \
             ${name}, which the INCLUDE expression requires"
        ));
    }
    Ok(())
}
```
and the same bare member in the non-numeric-binding refusal — `src/state/filter.rs:723-733`:
```
fn unorderable_binding(dataset: &str, column: &str, op: Comparison, parameter: &str) -> String {
    unorderable(
        dataset,
        column,
        op,
        &format!(
            "filterValues binds the filter expression parameter ${parameter} to a non-numeric \
             value"
        ),
    )
}
```

Test coverage: `tests/all/unbound_filter_values.rs:299-312` drives exactly this path (a promotion whose `filterValues` names no value, with NO top-level `filterArn`/`filterValues` on the request) and asserts only `refusal.message.contains("filterValues")` — `tests/all/unbound_filter_values.rs:344-347`:
```
        assert!(
            refusal.message.contains("filterValues"),
            "case {case}: the refusal must name the member it is built from, got {refusal:?}"
        );
```
The stated reason is "the refusal must name the member it is built from" — which for this row is the PROMOTION's `filterValues`; naming it `promotions.1.member.filterValues` still contains the substring, so the test pins no reason for the current spelling and would stay green. No comment, doc or test in the crate states why this one promotion member is named differently from the `filterArn` beside it.

## Steps to Reproduce

1. Read `src/ops/get_recommendations.rs:605-615`: a requirement this handler measures against a member of the request's promotion "names it exactly as the boundary's clause about the same member does" — `promotions.1.member.<name>`.
2. Register an ACTIVE campaign through `registry::register_campaign`, and an ACTIVE INCLUDE filter through `registry::register_filter` whose expression references a `$placeholder` (e.g. `INCLUDE ItemID WHERE Items.GENRE IN ($GENRE)`).
3. POST `/recommendations` with `{"campaignArn": "<campaign>", "userId": "user-1", "numResults": 5, "promotions": [{"name": "promo", "percentPromotedItems": 50, "filterArn": "<that filter>", "filterValues": {"GENRE": "   "}}]}` — note the request carries NO top-level `filterArn` and NO top-level `filterValues`.
4. Observe HTTP 400 `InvalidInputException` with `filterValues provides no value for the filter expression parameter $GENRE, which the INCLUDE expression requires` (`src/state/filter.rs:1099-1102`), naming a member the request never sent.
5. POST the same request with the promotion's `filterArn` omitted instead. Observe the refusal naming `promotions.1.member.filterArn` (`src/ops/get_recommendations.rs:644-646` via `promotion_member_path`).
6. Compare steps 4 and 5: two requirements the same handler measures against two members of the SAME promotion, one named by the promotion's own path and one named as the request's unrelated top-level member.
