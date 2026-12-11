Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: d39ee54f9c34909db973ab54528c76bb6fc89837

# Re-check Filter.Circle.Radius in apply_search_area, as the circle's Center beside it already is

_Filed: 2026-12-11T18:51:43Z_
_Operation: Autocomplete | Class: validation_

> _Note: this issue was identified against the code base at commit `d39ee54f9c34909db973ab54528c76bb6fc89837`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler in this crate re-states the modeled input constraints itself ("Modeled input constraints, enforced here too so an in-process caller is held to the same contract as a client on the wire"), and the shared `apply_search_area` helper is the single place the area members are validated and applied. That helper validates a filter circle's `Center` through `check_position`, but silently trusts the `Radius` beside it, even though the model declares `FilterCircle$Radius` as `@required` with `@range(min: 1, max: 21000000)`.

Two other paths in this same crate do re-check exactly that rule: `check_query_radius` exists only to refuse a `QueryRadius` outside `1..21000000` (the same `DistanceMeters` range, called by the SearchNearby and ReverseGeocode handlers), and the `QueryId` decoder refuses a RETAINED circle whose radius is outside `CIRCLE_RADIUS_RANGE = 1..=21_000_000`, a constant whose own doc names `FilterCircle$Radius, range 1..21000000`. So a circle this service decodes out of an opaque id is held to the radius rule while a circle the request names is not.

Consequence: a caller reaching the handler with `Filter.Circle = { Center: <valid>, Radius: 0 }` (or a negative radius) gets a successful 200 with an empty `ResultItems` — the `metres <= circle.radius` test simply keeps nothing — instead of the `ValidationException` the same request earns when its *centre* is out of range. The gap is in the shared helper, so it is identical on the three operations that declare `Filter.Circle`: Autocomplete, Suggest and SearchText.

## Evidence

Smithy model (`smithy_query(query="shape",shape="FilterCircle")`): `"Radius": {"target": "DistanceMeters", "range": {"min": 1, "max": 21000000}, "required": true, ...}`.

The helper validates the centre and not the radius — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:3835-3843:
```
            let center = check_position(CIRCLE_CENTER_MEMBER, &circle.center)?;
            ...
            candidates.retain_mut(|candidate| {
                let metres = distance_metres(center, self.places[candidate.index].position);
                candidate.distance = metres;
                metres <= circle.radius
            });
```

The same crate DOES re-check that rule on a retained circle — services/service-com-amazonaws-geoplaces-placesservice/src/state/query_id.rs:67-69 and :216-220:
```
/// The metres a search circle's radius may name (`FilterCircle$Radius`,
/// `range 1..21000000`).
const CIRCLE_RADIUS_RANGE: std::ops::RangeInclusive<i64> = 1..=21_000_000;
```
```
                check_position(RETAINED_CIRCLE, &center).ok()?;
                let radius: i64 = radius.parse().ok()?;
                if !CIRCLE_RADIUS_RANGE.contains(&radius) {
                    return None;
                }
```

and on the sibling member carrying the same range — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:3070-3072:
```
/// Refuse a `QueryRadius` outside the modeled `DistanceMeters` range
/// (`range 1..21000000`).
pub fn check_query_radius(radius: Option<i64>) -> Result<(), ValidationException> {
```

The stated principle the circle radius escapes — services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:211-213:
```
        // Modeled input constraints, enforced here too so an in-process caller is
        // held to the same contract as a client on the wire. `MaxResults` is
        // checked against THIS operation's ceiling (`range 1..20`), ...
```

Test coverage: `tests/all/shared_search_area.rs` and `tests/all/catalog_coverage_and_position_resolution.rs` exercise the circle area and the area-group refusals; `tests/all/coordinate_member_range.rs` pins the WGS 84 refusal for `Filter.Circle.Center`; `tests/all/reverse_geocode_radius_bound.rs` pins the `QueryRadius` bound. No test covers a `Filter.Circle.Radius` outside `1..21000000`.

## Steps to Reproduce

1. Build an `AutocompleteInput` (or SuggestInput/SearchTextInput) in-process with `QueryText: "Seattle"` and `Filter.Circle = { Center: [-122.33, 47.61], Radius: 0 }` and run the handler.
2. Observe HTTP 200 with an empty `ResultItems`: `apply_search_area` keeps no candidate because `metres <= 0` fails, and nothing refuses the radius.
3. Repeat with `Filter.Circle = { Center: [999.0, 47.61], Radius: 5000 }` — the centre beside it IS refused with a `ValidationException` naming `Filter.Circle.Center`, showing the two members of one structure are held to different contracts.
4. Compare with `SearchNearby` sent `QueryRadius: 0`, which `crate::state::check_query_radius` refuses with a `ValidationException` for the identical `1..21000000` rule.
