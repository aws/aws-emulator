Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Commit: b3c64c05b2989d062b5866c9d0c6fa4079e80bbc

# The service's own condition-entry ceiling is never applied to a filter that breaks no modelled maximum, so a 650-entry filter is served

_Filed: 2026-12-31T18:47:08Z_
_Operation: ListRealtimeContactAnalysisSegments | Class: validation_

> _Note: this issue was identified against the code base at commit `b3c64c05b2989d062b5866c9d0c6fa4079e80bbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/unapplied_condition_list_cap.rs` relaxes the modelled `@length(max: 25)` on the filter's condition lists and states that the clamp MOVES to this service's own ceiling of 256 condition entries: "A request past it is refused rather than served" / "checked before such a request is served". But the ceiling predicate `within_the_evaluated_ceiling` is consulted in exactly ONE place — `src/service/invalid_request.rs:126` — and only as a conjunct of the decision to serve a request PAST the framework's constraint walk. When the framework's walk finds NO violation at all, `judged` never consults the ceiling: `applied.is_empty() && !violations.is_empty()` is false (the violation set is empty), so the PastTheWalk branch is skipped; `stated` becomes `stated_over_the_ceiling(&[])`, i.e. empty; `refusal_for` answers `None` for an empty violation set; and the match at :148-151 falls to `BodyStage::TheFrameworksWalk`, which serves the request.

That band is reachable by a request that satisfies every modelled constraint. `CategoriesAttributeFilter$OrConditions` is `@length(max: 25)` and each element's `CategoriesAttributeAndCondition$TagConditions` is `@length(max: 25)`, so a model-valid filter carries up to 25 + 25*25 = 650 condition entries — and `carried_conditions` counts exactly those (`conditions.len() + sum(tag_conditions)`), i.e. 650 > `MAX_EVALUATED_CONDITIONS` (256). Such a request is answered HTTP 200 with a served page and the whole 650-condition filter evaluated, instead of the `InvalidRequestException` the module and the suite's stated rule say a filter past the ceiling gets. The ceiling therefore only ever bites when the filter ALSO breaks the modelled maximum it was introduced to replace — which is the one case the model's own walk already covered.

## Evidence

The rule the crate states — `src/service/unapplied_condition_list_cap.rs:88-96`:

    /// How many condition entries one request's filter may carry into evaluation — this service's
    /// OWN resource ceiling, and not a requirement of the model.
    ///
    /// A request past it is refused rather than served, so relaxing the modelled maximum moves the
    /// clamp here instead of removing it. The figure is a CONSTANT of this service, ...
    const MAX_EVALUATED_CONDITIONS: usize = 256;

and `src/service/unapplied_condition_list_cap.rs:25-27`:

    //! What still bounds a filter: this service's OWN ceiling on how many condition entries one
    //! request may carry into evaluation ([`MAX_EVALUATED_CONDITIONS`]), checked before such a
    //! request is served.

The only consultation of that ceiling — `src/service/invalid_request.rs:116-129,139-151`:

    let violations = ::service_common::validation::refusing_violations::<O>(protocol, req);
    ...
    let applied = applied_requirements(&violations);
    ...
    let evaluated = super::unapplied_condition_list_cap::within_the_evaluated_ceiling(members);
    if applied.is_empty() && !violations.is_empty() && !at_the_collecting_bound && evaluated {
        return BodyStage::PastTheWalk;
    }
    let stated = if applied.is_empty() { ...stated_over_the_ceiling(&violations) } else { applied };
    match refusal_for(&stated, O::INPUT_SCHEMA, members).and_then(...) {
        Some(response) => BodyStage::Refused(Box::new(response)),
        None => BodyStage::TheFrameworksWalk,
    }

with `refusal_for` documented at `src/service/invalid_request.rs:154-155` as "`violations` as the modelled `InvalidRequestException`, or `None` when there is nothing to refuse (no violation at all)" — so an empty violation set yields `TheFrameworksWalk`, i.e. served.

That the band is reachable without any violation — the counting at `src/service/unapplied_condition_list_cap.rs:168-178`:

    let or_conditions = filter
        .get(OR_CONDITIONS_MEMBER)
        .and_then(Value::as_array)
        .map_or(0, |conditions| {
            conditions.len() + conditions.iter().map(tag_conditions).sum::<usize>()
        });

against the model (`smithy_query(query="shape",shape="CategoriesAttributeFilter,CategoriesAttributeAndCondition")`): `OrConditions` `"length": {"min": 0, "max": 25}` and `TagConditions` `"length": {"min": 0, "max": 25}` — so 25 or-conditions of 25 tag conditions each is model-valid and counts 25 + 625 = 650 entries, 2.5x the 256 ceiling.

Test coverage, and the hole in it: the wire rule is stated at `tests/all/refusal_stages.rs:1457-1465` — "RULE: relaxing the modelled condition-list maximum MOVES the clamp rather than removing it — a filter past this service's own ceiling on how many conditions one request carries into evaluation is refused, so the work a filter drives stays bounded." — but every row of `a_filter_past_the_services_own_ceiling_is_refused` uses `or_conditions(4096)` / `tag_conditions(4096)` (and the "within" row `or_conditions(26)`), all of which ALSO break the modelled 25-element maximum, so they take the `stated_over_the_ceiling` path. The unit rows at `src/service/unapplied_condition_list_cap.rs:364-387` (`carried(128, 1)`, `carried(129, 1)`, `carried(257, 0)`, `carried(1, 256)`) likewise all exceed 25 elements. No test exercises a filter within every modelled maximum but past the ceiling.

## Steps to Reproduce

1. Mount `EmulatedService` on a shared `InMemoryEngine` and seed an analysis session for (InstanceId `4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4`, ContactId `b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f`) through `state::put_session`.
2. POST /realtime-contact-analysis/analysis-segments with that pair and `ListFilter.CategoriesAttributeFilter.OrConditions` = 25 elements, each element carrying `TagConditions` of 25 well-formed tag conditions (`TagKey` 1..128 chars, `TagValue`, `ComparisonType` "EQUALS") — every modelled `@length(max: 25)` and every element constraint satisfied.
3. Note that `unapplied_condition_list_cap::carried_conditions` counts 25 + 25*25 = 650 entries, so `within_the_evaluated_ceiling` is false (650 > MAX_EVALUATED_CONDITIONS = 256).
4. Observe HTTP 200 with a served page and the 650-condition filter evaluated, instead of the `InvalidRequestException` (HTTP 400) stating the 256 ceiling that `unapplied_condition_list_cap.rs:88-96` and the suite's rule at `tests/all/refusal_stages.rs:1457-1459` say a filter past the ceiling is refused with: because the framework's walk found no violation, `judged` skips the ceiling branch at `invalid_request.rs:127` and returns `BodyStage::TheFrameworksWalk` at `:150`.
5. Contrast with the same request shaped as 26 or-conditions of 25 tag conditions each (650 entries, one element past the modelled maximum): that one IS refused with the clause restated over 256 — so the ceiling fires only when the modelled maximum is broken too.
