Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Commit: 418aabba4572beaac065f9ad1fbdb145957b40d2

# Geocode silently answers AddressNamesMode=Matched with official names

_Filed: 2026-12-08T17:08:10Z_
_Operation: Geocode | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `418aabba4572beaac065f9ad1fbdb145957b40d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GeocodeRequest$AddressNamesMode` models two values, `Administrative` and `Matched`. The model documents `Matched` as returning address names derived from the caller's own query text instead of the official names. The handler converts the member through `crate::state::AddressNaming::from`, which recognises ONLY `Administrative`; every other value — including `Matched` — falls into the `_` arm and selects `AddressNaming::Normalized`, i.e. exactly the naming a request that sent NO `AddressNamesMode` gets. So a Geocode request asking for `Matched` is answered with the normalized (official) names, with no error and no indication the member was dropped: a caller cannot distinguish `AddressNamesMode: "Matched"` from omitting the member altogether.

The crate's own module doc admits the gap in so many words, and this is not a case of data the catalog lacks: the input needed is the query itself, and the handler ALREADY computes the per-component text of the caller's query one line later — `PlaceRecord::explain_match` produces a `ComponentMatch` per address component whose `value` is documented as "`ParsedQueryComponent$Value`: the text as the caller sent it" (state.rs:984-985), and Geocode reports those spans in `parsed_query`. The naming path ignores that same, already-computed, per-component query text.

## Evidence

Smithy (smithy_query query="doc" shape="GeocodeRequest" member="AddressNamesMode"):
  "Specifies how address names are returned. If not set, the service returns normalized (official) names by default. When set to `Matched`, address names in the response are based on the input query rather than official names. When set to `Administrative`, the service returns the official administrative names for address components."

Handler, services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:396:
  `let naming = crate::state::AddressNaming::from(input.address_names_mode.as_deref());`

The conversion that drops it, services/service-com-amazonaws-geoplaces-placesservice/src/state/naming.rs:55-62:
  `impl From<Option<&str>> for AddressNaming {`
  `    fn from(mode: Option<&str>) -> Self {`
  `        match mode {`
  `            Some(mode) if mode == ADDRESS_NAMES_MODE_ADMINISTRATIVE => Self::Administrative,`
  `            _ => Self::Normalized,`
  `        }`

The crate admitting the gap, services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:13-15:
  "The member's other value, `Matched`, asks for names \"based on the input query rather than official names\" — a projection of the query onto a result rather than a choice among the names a record holds — and is answered under the default naming."
and naming.rs:50-54: "So does one sending `Matched` … so this record-level naming does not make it."

The query text per address component is already computed, state.rs:984-985 (`ComponentMatch`):
  "/// `ParsedQueryComponent$Value`: the text as the caller sent it."
  "pub value: String,"
and is reported by geocode.rs:433 (`parsed_query: parsed_query(&explanation)`).

Test coverage: no test pins `Matched`. tests/all/address_names_mode.rs tables only `Administrative` vs. unset (const ADMINISTRATIVE, line 33; rows() lines 58-145). The single other mention, tests/all/address_translations.rs:655, sends `{"AddressNamesMode": "Matched"}` only to assert that `Translations` are unchanged by the rendering ("the rendering does not change the names the catalog holds", line 684) — it asserts nothing about `Address` component names, so implementing `Matched` leaves it passing.

## Steps to Reproduce

1. POST /v2/geocode with {"QueryText": "Space Needle", "AddressNamesMode": "Matched"} and record ResultItems[0].Address.
2. POST /v2/geocode with the same body minus AddressNamesMode and record ResultItems[0].Address.
3. Compare: the two Address objects are byte-identical, because AddressNaming::from mapped "Matched" onto the default Normalized naming — the member had no effect at all, though the model documents it as returning names "based on the input query rather than official names".
