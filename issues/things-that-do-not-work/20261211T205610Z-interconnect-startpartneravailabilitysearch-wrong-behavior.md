Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 8b1dc22a4a6f6017654708b135879a952716c82f

# Address standardisation can push canonicalAddress.country below the member's modelled minimum length, breaking the rule the canonicaliser's own doc states

_Filed: 2026-12-11T20:56:10Z_
_Operation: StartPartnerAvailabilitySearch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8b1dc22a4a6f6017654708b135879a952716c82f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartPartnerAvailabilitySearch` standardises the searched address once, through `crate::state::partner_availability::canonical_address`, and the result is what the response's `@required` `canonicalAddress` reports, what the record stores, and what `GetPartnerAvailabilitySearch` later reports as `metadata.address` and as each result's `canonicalAddress`.

The standardisation collapses whitespace in every member and its own documentation states the invariant it must keep: the canonical form must stay inside the bounds the member carries. The implementation only enforces that for a result that would be the EMPTY string (the `@length(min: 1)` members). `Address$country` is modelled `@length(min: 2, max: 3)`, so a three-character value such as `" u "` (space, `u`, space) is inside the member's own bound and reaches the handler, and the canonical form of it is `"U"` — ONE character, below the member's minimum.

Consequences, all from one call: the start answers 200 with `canonicalAddress.country` = `"U"`, a value the member it travels on cannot hold; the off-shape value is persisted in `StoredSearch.address` and re-reported by both reporting operations for the next 24 hours; and because `LastMilePartner::serves` matches the published two/three-letter territory codes against that collapsed value, every queried partner answers `NOT_AVAILABLE` with no bandwidths, no port types and no SLA for an address whose country the caller did spell.

The same collapse is harmless for `street`, `locality`, `region` and `postalCode`, whose modelled minimum is 1 — `country` is the only member whose floor is 2, and it is the one member the guard does not cover.

## Evidence

Model (smithy_query shape=Address): `"country": {"target": "String", "length": {"min": 2, "max": 3}, "required": true, "doc": "<p>The ISO 3166 two-letter or three-letter country code.</p>"}`; and `StartPartnerAvailabilitySearchResponse` has `"canonicalAddress": {"target": "Address", "required": true, ... "doc": "<p>The standardized form of the requested <a>Address</a> that the search uses.</p>"}`.

The rule the crate states for itself — services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:242-246:
```
/// A member whose text is nothing BUT whitespace keeps what it came with: `Address`
/// gives `street`, `locality`, `region` and `postalCode` a `@length(min: 1)`, so a
/// canonical form must not be the empty string — a standardisation that put a value
/// outside its own member's bounds would hand back an address the operations that take
/// one would refuse.
```
and partner_availability.rs:260-263: `/// A case folding that would change the value's LENGTH is not applied ... for the reason [canonical_text] keeps an all-whitespace value: the canonical address stays inside the bounds its own members carry.`

The code that breaks it — partner_availability.rs:247-253 (the only guard is against the empty string, i.e. a floor of 1):
```
fn canonical_text(value: &str) -> String {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        value.to_string()
    } else {
        collapsed
    }
}
```
and partner_availability.rs:264-272, where `canonical_code` (used for `country`) only folds case on top of that same collapse.

The handler that publishes and stores the result — services/service-com-amazonaws-interconnect-interconnect/src/ops/start_partner_availability_search.rs:177 `let searched = crate::state::partner_availability::canonical_address(&input.address);`, then line 263-269 `StoredSearch { address: searched.clone(), .. }` and line 277-280 `Ok(StartPartnerAvailabilitySearchOutput { id, canonical_address: searched })`.

Test coverage: the wire suite pins the padded row with a REASON the model contradicts — services/service-com-amazonaws-interconnect-interconnect/tests/all/partner_availability_search.rs:230-234:
```
// `country` is `@length(min: 2, max: 3)`, so a padded country code is
// refused at the request boundary before any handler runs: this row pads
// the members whose bounds a padded value stays inside.
"padded",
address("  2121 Cooperative Way ", " Ashburn ", " 20147 ", "us"),
```
A country of `" u "` is three characters, so it is NOT refused at the boundary — the stated reason holds only for a padded form longer than three characters. The unit test likewise checks `country` against a floor of one: partner_availability.rs:703-708 asserts `("country", canonical.country.as_str(), 3)` with `!value.is_empty() && value.chars().count() <= max` and the message `"expected {member} to stay inside its modelled length 1..{max}"`, so no existing test covers the modelled minimum of 2.

## Steps to Reproduce

1. Call StartPartnerAvailabilitySearch with `address = {"street": "2121 Cooperative Way", "locality": "Ashburn", "region": "VA", "postalCode": "20147", "country": " u "}` — `country` is three characters, inside `Address$country`'s `@length(min: 2, max: 3)`, so the request is well formed.
2. Observe the 200 response: `canonicalAddress.country` is `"U"`, one character, below the member's modelled minimum of 2 (expected: a canonical form inside the member's own bounds, as the canonicaliser's doc states).
3. Call GetPartnerAvailabilitySearch with the returned `id`: `metadata.address.country` is the same one-character value, and every result in `results` carries `canonicalAddress.country = "U"`.
4. Wait for the search to settle and read it again: every partner reports `status = "NOT_AVAILABLE"` with no `availableBandwidths`, `portTypes`, `sla` or `estimatedInstallationTime`, because `LastMilePartner::serves` (partner_availability.rs:148-150) compares the published `US`/`USA` territory codes against the collapsed `"U"`.
