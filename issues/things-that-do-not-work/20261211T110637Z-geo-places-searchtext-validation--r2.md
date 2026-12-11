Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: c932ac7790a9cd1eea3062cc177a9e9656309d63

# SearchText refuses MaxResults beside a QueryId on a ground the crate's own QueryId encoder contradicts

_Filed: 2026-12-11T11:06:37Z_
_Operation: SearchText | Class: validation_

> _Note: this issue was identified against the code base at commit `c932ac7790a9cd1eea3062cc177a9e9656309d63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

SearchText lists `MaxResults` among the members a request may not set beside a `QueryId` and answers such a request with HTTP 400 `ValidationException`. The stated justification is that the id already carries the page size. The crate's own `QueryId` encoder states the opposite and is built that way: `QueryContext` — the whole of what an id retains — deliberately omits page size, so nothing about `MaxResults` travels inside an id.

The consequence is that a caller following up a Suggest `QueryId` through SearchText can never choose a page size at all: every value in the modelled `range 1..100` is refused with 400, and the handler then silently serves the page at `DEFAULT_MAX_RESULTS` (20) because `input.max_results` is necessarily `None` on that path and the retained context has no page size to supply. The page size is therefore neither taken from the request nor recovered from the id — it is unreachable, while the refusal tells the caller it is redundant.

The model marks exclusivity explicitly where it exists — on `QueryId` (`QueryText` vs `QueryId`) and on `BiasPosition` (the area group) — and `SearchTextRequest$MaxResults` carries no such note, so a request that sets `QueryId` and a `MaxResults` inside its declared range is a request the model admits and this handler rejects.

The same `QUERY_ID_CONFLICTS` list also makes SearchText refuse a `QueryId` request that sets exactly one area member, which is the shape `SearchTextRequest$BiasPosition` says every request must have — the same pattern, and the reason the `MaxResults` entry should be re-examined rather than read as a design the model supports.

## Evidence

The refusal and its stated ground, `services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:175-188`:

    /// So the members that would say again WHAT to search for (`QueryText`, the
    /// exclusivity the model states outright), HOW MANY matches to answer with
    /// (`MaxResults`) or WHERE to search (the area group, whose three members are
    /// alternative ways to say the same thing) may not accompany an id: the query
    /// the id names already carries each of them.
    const QUERY_ID_CONFLICTS: [&str; 5] = [
        "QueryText",
        "MaxResults",
        "BiasPosition",
        "Filter.BoundingBox",
        "Filter.Circle",
    ];

enforced at `src/ops/search_text.rs:324-339` (`input.max_results.is_some()` is one of the flags, and any hit returns `Err(...ValidationException(query_id_exception(first, rest, ...)))`).

The other side, in THIS crate, `services/service-com-amazonaws-geoplaces-placesservice/src/state/query_id.rs:82-86`:

    /// Every member of that request which decides WHICH places the query admits
    /// (`Filter.IncludeCountries` and the search area the request named), whose
    /// attribution they are reported under (`PoliticalView`) and which language their
    /// text is rendered in (`Language`) is retained; the members that shape only the
    /// response the MINTING call returned (its page size, the extra features it asked
    /// for) belong to that call, not to the query.

and `QueryContext` itself (`src/state/query_id.rs:88-102`) carries exactly `include_countries`, `bias_position`, `bounding_box`, `circle`, `political_view`, `language` — no page size. So "the query the id names already carries each of them" is false for `MaxResults` by the crate's own encoder.

The silent fallback, `src/ops/search_text.rs:497-500`:

    let page_size = input
        .max_results
        .unwrap_or(crate::state::DEFAULT_MAX_RESULTS)
        .clamp(1, crate::state::MAX_RESULTS_CEILING) as usize;

with `DEFAULT_MAX_RESULTS: i32 = 20` (`src/state.rs:324`).

The model declares exclusivity only where it means it. `smithy_query(query="doc",shape="SearchTextRequest",member="MaxResults")`:

    "An optional limit for the number of results returned in a single call. Default value: 20"

— no note, unlike `SearchTextRequest$QueryId` ("Exactly one of the following fields must be set: QueryText or QueryId.") and `SearchTextRequest$BiasPosition` ("Exactly one of the following fields must be set: BiasPosition, Filter.BoundingBox, or Filter.Circle.").

That last sentence is also what the area-group half of `QUERY_ID_CONFLICTS` inverts: `src/ops/search_text.rs:372-396` skips the rule for a `QueryId` request (accepting one that sets none of the three) while `QUERY_ID_CONFLICTS` refuses one that sets exactly one of them.

Test coverage that pins today's behaviour: `tests/all/search_text_query_id_conflicting_members.rs:186-241` (`a_member_beside_a_query_id_is_held_to_its_own_bounds_first`) asserts `MaxResults: 1` and `MaxResults: 100` beside an id are refused with `"Only one of the following fields may be set: 'QueryId', 'MaxResults'."`, and `tests/all/search_text_resumed_query.rs:9-15` states the reading ("SearchText requires exactly one of them of a request that says it") that the unconditional Smithy sentence does not carry.

## Steps to Reproduce

1. POST /v2/suggest with {"QueryText": "coffee shop"} and take the `QueryId` off a `ResultItems` entry whose `SuggestResultItemType` is `Query`.
2. POST /v2/search-text with {"QueryId": "<that id>", "MaxResults": 5} — a value inside the modelled `range 1..100` on a member whose model documentation declares no exclusivity. Observed: HTTP 400 ValidationException, FieldList entry `MaxResults` = "Only one of the following fields may be set: 'QueryId', 'MaxResults'."
3. POST /v2/search-text with {"QueryId": "<that id>"} alone — answered, with the page sized at the handler's `DEFAULT_MAX_RESULTS` of 20 (src/ops/search_text.rs:497-500), since `QueryContext` retained no page size.
4. Confirm the id carries no page size: `decode_query_id(<that id>)` yields a `SuggestedQuery` whose `context` is a `QueryContext` with no page-size field at all (src/state/query_id.rs:88-102). There is therefore no page size for step 2's refusal to be redundant with, and no way for any request to choose one for a resumed query.
