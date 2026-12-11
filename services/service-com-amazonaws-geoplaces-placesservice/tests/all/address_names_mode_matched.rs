// SPDX-License-Identifier: CC0-1.0

//! `AddressNamesMode: Matched` — "address names in the response are based on the
//! input query rather than official names" (`GeocodeRequest$AddressNamesMode`).
//!
//! So a Geocode result names each address component the REQUEST named with the
//! caller's own word for it — the span of `QueryText` recognized as that component,
//! or the `QueryComponents` member's own text, which is the same per-component text
//! `ParsedQuery` reports — and leaves every component the request did not name
//! under the name the catalog holds, there being no word of the caller's to report
//! in its place. The assembled `Address.Label` is "the correctly formatted address",
//! so no naming rewrites it.
//!
//! Each test is a TABLE whose rows differ along what the rule generalises over: the
//! component named, the form the request named it in (free-form text, a structured
//! `QueryComponents` member, both), how the caller's spelling differs from the
//! official name (letter case, an abbreviation spelled out, a code instead of a
//! name, another language's name), the granularity of the place and the country of
//! the address.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::places_catalog::{assert_member_refusal, items, text, Emulator, Place};

/// The Geocode endpoint (`@http POST /v2/geocode`).
const GEOCODE: &str = "/v2/geocode";

/// The `AddressNamesMode` value that asks for the names the request itself used,
/// as the model's `GeocodeAddressNamesMode` enum spells it.
const MATCHED: &str = "Matched";

/// Every address component a geocode query is parsed into, with the `Address`
/// member path reporting that component's NAME.
///
/// SOURCE: the `GeocodeParsedQueryAddressComponents` members
/// (`smithy_query(query="shape",shape="GeocodeParsedQueryAddressComponents")`),
/// each paired with the member of `Address` that names the same component
/// (`Address$Country$Name`, `Address$Region$Name`, `Address$SubRegion$Name`,
/// `Address$Locality`, `Address$District`, `Address$PostalCode`, `Address$Street`,
/// `Address$AddressNumber`).
const COMPONENT_MEMBERS: [(&str, &str); 8] = [
    ("Country", "Country.Name"),
    ("Region", "Region.Name"),
    ("SubRegion", "SubRegion.Name"),
    ("Locality", "Locality"),
    ("District", "District"),
    ("PostalCode", "PostalCode"),
    ("Street", "Street"),
    ("AddressNumber", "AddressNumber"),
];

/// `Address.StreetComponents` is "components of the street", parsed out of the
/// street name the result reports, so it follows the street the naming chose.
const STREET_COMPONENTS: &str = "StreetComponents";

/// The catalog record a row names, by the place's own name and its `PlaceType`
/// (the catalog holds some names at more than one level).
fn seeded(emulator: &Emulator, (name, place_type): (&str, &str)) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("case fixture: the catalog seeds {name:?} as a {place_type}"))
}

/// The item a response carries for one place handle.
fn item_of(case: &str, body: &Value, place_id: &str) -> Value {
    items(body)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place_id)
        .unwrap_or_else(|| {
            panic!("case {case}: this request must answer with the place the row names")
        })
}

/// One item's `Address`.
fn address_of(item: &Value) -> Value {
    item.get("Address").cloned().unwrap_or(Value::Null)
}

/// One item with its `Address` removed: everything the naming may not touch.
fn without_address(item: &Value) -> Value {
    let mut rest = item.clone();
    if let Some(members) = rest.as_object_mut() {
        members.remove("Address");
    }
    rest
}

/// A string member of an `Address` at a dotted path ("Locality",
/// "SubRegion.Name"), or the empty string where the address carries none.
fn member(address: &Value, path: &str) -> String {
    let mut value = address.clone();
    for step in path.split('.') {
        value = value.get(step).cloned().unwrap_or(Value::Null);
    }
    value.as_str().unwrap_or_default().to_string()
}

/// The member paths at which two addresses differ, nested members named by their
/// dotted path.
fn changed_members(left: &Value, right: &Value) -> Vec<String> {
    let keys: BTreeSet<String> = [left, right]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|members| members.keys().cloned())
        .collect();
    let mut changed = Vec::new();
    for key in keys {
        let (in_left, in_right) = (left.get(&key), right.get(&key));
        match (in_left, in_right) {
            (Some(nested_left @ Value::Object(_)), Some(nested_right @ Value::Object(_))) => {
                changed.extend(
                    changed_members(nested_left, nested_right)
                        .into_iter()
                        .map(|nested| format!("{key}.{nested}")),
                );
            }
            (in_left, in_right) if in_left != in_right => changed.push(key),
            _ => {}
        }
    }
    changed
}

/// The `ParsedQuery.Address` spans an item reports for one component, as the
/// caller sent them (`ParsedQueryComponent$Value`).
fn parsed_values(item: &Value, component: &str) -> Vec<String> {
    item.get("ParsedQuery")
        .and_then(|parsed| parsed.get("Address"))
        .and_then(|address| address.get(component))
        .and_then(Value::as_array)
        .map(|spans| spans.iter().map(|span| text(span, "Value")).collect())
        .unwrap_or_default()
}

/// One row of the matched-naming table: a request, the place whose item it reads,
/// and the address members the caller's own words must replace.
struct MatchedRow {
    case: &'static str,
    /// The place the row reads, by catalog name and `PlaceType`.
    place: (&'static str, &'static str),
    /// The request, beside `AddressNamesMode`.
    body: Value,
    /// `(Address member path, the name the request's own text gives it)`. Every
    /// other member of the address must be the one the default naming reports.
    renamed: Vec<(&'static str, &'static str)>,
}

/// The rows.
///
/// SOURCE of the names: the seeded catalog in `crate::state` — the Seattle area
/// (`US`/`USA`/"United States", `WA`/"Washington", the county of King, the locality
/// "Seattle"), the Space Needle and 400 Broad Street inside it ("Broad St", 400,
/// 98109, the district "Lower Queen Anne"), Pike Place Market's district
/// "Downtown", and the Tour Eiffel in Paris, France, whose sub-region and locality
/// are both named "Paris".
fn rows() -> Vec<MatchedRow> {
    vec![
        MatchedRow {
            // The caller's letter case is the caller's word for the component.
            case: "locality-lower-cased",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({"QueryText": "space needle seattle", "MaxResults": 100}),
            renamed: vec![("Locality", "seattle")],
        },
        MatchedRow {
            case: "region-named-by-its-code",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({"QueryText": "Space Needle WA", "MaxResults": 100}),
            renamed: vec![("Region.Name", "WA")],
        },
        MatchedRow {
            case: "country-named-by-its-alpha-3-code",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({"QueryText": "Space Needle USA", "MaxResults": 100}),
            renamed: vec![("Country.Name", "USA")],
        },
        MatchedRow {
            case: "sub-region-lower-cased",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({"QueryText": "space needle king", "MaxResults": 100}),
            renamed: vec![("SubRegion.Name", "king")],
        },
        MatchedRow {
            case: "district-lower-cased",
            place: ("Pike Place Market", "PointOfInterest"),
            body: json!({"QueryText": "pike place market downtown", "MaxResults": 100}),
            renamed: vec![("District", "downtown")],
        },
        MatchedRow {
            // An abbreviation the caller spelled out: the street comes back as
            // typed, and its components are parsed out of that street.
            case: "street-type-spelled-out",
            place: ("400 Broad Street", "PointAddress"),
            body: json!({"QueryText": "400 Broad Street 98109", "MaxResults": 100}),
            renamed: vec![("Street", "Broad Street")],
        },
        MatchedRow {
            // A component the caller spelled exactly as the catalog holds it is
            // reported the same either way.
            case: "component-spelled-as-the-catalog-holds-it",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({"QueryText": "Space Needle Seattle", "MaxResults": 100}),
            renamed: vec![],
        },
        MatchedRow {
            // A query that names the place and no component of its address: there
            // is no caller's word for any component, so every name stays official.
            case: "no-address-component-named",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({"QueryText": "Space Needle", "MaxResults": 100}),
            renamed: vec![],
        },
        MatchedRow {
            // One word of the query names two components of the address.
            case: "non-us-address-one-word-two-components",
            place: ("Tour Eiffel", "PointOfInterest"),
            body: json!({"QueryText": "tour eiffel paris", "MaxResults": 100}),
            renamed: vec![("SubRegion.Name", "paris"), ("Locality", "paris")],
        },
        MatchedRow {
            // A structured query: the member's own text is the caller's word.
            case: "structured-query-components",
            place: ("Seattle", "Locality"),
            body: json!({"QueryComponents": {"Country": "usa", "Locality": "seattle"}}),
            renamed: vec![("Country.Name", "usa"), ("Locality", "seattle")],
        },
        MatchedRow {
            // Free-form text that names the place, and a structured member that
            // names one component of its address.
            case: "free-text-and-structured-component",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({
                "QueryText": "Space Needle",
                "QueryComponents": {"Locality": "SEATTLE"},
                "MaxResults": 100,
            }),
            renamed: vec![("Locality", "SEATTLE")],
        },
        MatchedRow {
            // One component named TWICE, by a partially typed word of the free-form
            // text and in full by a structured member: the word that answered it
            // best is the caller's word for it.
            case: "one-component-named-twice",
            place: ("Space Needle", "PointOfInterest"),
            body: json!({
                "QueryText": "space needle seat",
                "QueryComponents": {"Locality": "SEATTLE"},
                "MaxResults": 100,
            }),
            renamed: vec![("Locality", "SEATTLE")],
        },
        MatchedRow {
            // The naming sits on top of the language rendering: the result is
            // rendered in the requested language, and the components the query
            // named come back in the caller's own words whatever language those
            // are written in.
            case: "another-language-than-the-rendering",
            place: ("Сімферополь", "Locality"),
            body: json!({"QueryText": "Сімферополь", "Language": "en", "MaxResults": 100}),
            renamed: vec![("Locality", "Сімферополь")],
        },
    ]
}

/// Under `AddressNamesMode: Matched` a Geocode result names each address component
/// the request named with the caller's own word for it, keeps every other component
/// under the name the catalog holds, and changes nothing else about the item.
#[tokio::test]
async fn geocode_names_the_components_the_request_named_as_the_request_spelled_them() {
    let emulator = Emulator::new();
    let mut renamed_components = 0_usize;
    for row in rows() {
        let place = seeded(&emulator, row.place);
        let mut matched_body = row.body.clone();
        matched_body["AddressNamesMode"] = json!(MATCHED);

        let defaulted = emulator.post_ok(row.case, GEOCODE, &row.body).await;
        let matched = emulator.post_ok(row.case, GEOCODE, &matched_body).await;
        let defaulted = item_of(row.case, &defaulted, &place.place_id);
        let matched = item_of(row.case, &matched, &place.place_id);
        let (defaulted_address, matched_address) = (address_of(&defaulted), address_of(&matched));

        for (path, expected) in &row.renamed {
            assert_eq!(
                member(&matched_address, path),
                *expected,
                "case {}: expected {path} named {expected:?} under {MATCHED}, got {:?}",
                row.case,
                member(&matched_address, path)
            );
            if member(&defaulted_address, path) != *expected {
                renamed_components += 1;
            }
        }

        // Nothing outside the address — the handle, the title, the position, the
        // scores, the parsed query — follows the naming.
        assert_eq!(
            without_address(&matched),
            without_address(&defaulted),
            "case {}: the naming changes the address and nothing else, got {matched:?} \
             against {defaulted:?}",
            row.case
        );
        // And inside the address, only the components the row names, plus the
        // street components parsed out of a street the naming renamed.
        let mut expected_changes: BTreeSet<String> = row
            .renamed
            .iter()
            .map(|(path, _)| (*path).to_string())
            .filter(|path| member(&defaulted_address, path) != member(&matched_address, path))
            .collect();
        if expected_changes.contains("Street") {
            expected_changes.insert(STREET_COMPONENTS.to_string());
        }
        assert_eq!(
            changed_members(&defaulted_address, &matched_address)
                .into_iter()
                .collect::<BTreeSet<String>>(),
            expected_changes,
            "case {}: expected only {expected_changes:?} to follow the naming, got \
             {matched_address:?} against {defaulted_address:?}",
            row.case
        );
    }
    assert!(
        renamed_components > 0,
        "case fixture: no component came back under the caller's own word, so the table never \
         reached the matched naming"
    );
}

/// The queries the catalog-wide rule is asked over: every granularity and country
/// the seed holds, named in free-form text, in structured components and in both at
/// once, by letter case, by code, by abbreviation and in another language than the
/// result is rendered in.
fn queries() -> Vec<(&'static str, Value)> {
    vec![
        ("place-and-locality", json!({"QueryText": "space needle seattle"})),
        ("place-only", json!({"QueryText": "Space Needle"})),
        ("postal-locality-region-country", json!({"QueryText": "98109 seattle wa usa"})),
        ("address-line", json!({"QueryText": "400 Broad Street 98109"})),
        ("district", json!({"QueryText": "pike place market downtown"})),
        ("sub-region-and-region", json!({"QueryText": "king county wa"})),
        ("non-us-place-and-locality", json!({"QueryText": "tour eiffel paris"})),
        // A query matched on a category names nothing about any address.
        ("category-only", json!({"QueryText": "museum"})),
        (
            "structured-only",
            json!({"QueryComponents": {"Country": "usa", "Locality": "seattle"}}),
        ),
        ("structured-country", json!({"QueryComponents": {"Country": "FR"}})),
        (
            "free-text-and-structured",
            json!({"QueryText": "Space Needle", "QueryComponents": {"Locality": "SEATTLE"}}),
        ),
        (
            "one-component-named-twice",
            json!({"QueryText": "space needle seat", "QueryComponents": {"Locality": "SEATTLE"}}),
        ),
        (
            "rendered-in-another-language",
            json!({"QueryText": "Сімферополь", "Language": "en"}),
        ),
    ]
}

/// The rule over EVERY item each of those queries answers with: a component the
/// request named is reported as one of the spans `ParsedQuery` reports for it, a
/// component the request did not name keeps the name the catalog holds, a component
/// the address does not hold at all stays absent — the naming renames, it never
/// adds a component the place does not have — and the assembled `Label` never
/// follows the naming.
#[tokio::test]
async fn every_matched_component_is_reported_as_the_parsed_query_spans_it() {
    let emulator = Emulator::new();
    let allowed: BTreeSet<&str> = COMPONENT_MEMBERS
        .iter()
        .map(|(_, path)| *path)
        .chain([STREET_COMPONENTS])
        .collect();
    let mut renamed_components = 0_usize;
    for (case, query) in queries() {
        let mut body = query.clone();
        body["MaxResults"] = json!(100);
        let mut matched_body = body.clone();
        matched_body["AddressNamesMode"] = json!(MATCHED);

        let defaulted = items(&emulator.post_ok(case, GEOCODE, &body).await);
        let matched = items(&emulator.post_ok(case, GEOCODE, &matched_body).await);
        assert!(
            !defaulted.is_empty(),
            "case fixture {case}: this query must answer with at least one place, or the rule \
             is never reached"
        );
        assert_eq!(
            matched.len(),
            defaulted.len(),
            "case {case}: the naming does not change which places answer a query, got {} \
             against {}",
            matched.len(),
            defaulted.len()
        );

        for (defaulted, matched) in defaulted.iter().zip(matched.iter()) {
            let case = format!("{case}-{}", text(defaulted, "PlaceId"));
            assert_eq!(
                without_address(matched),
                without_address(defaulted),
                "case {case}: the naming changes the address and nothing else, got {matched:?} \
                 against {defaulted:?}"
            );
            let (defaulted_address, matched_address) =
                (address_of(defaulted), address_of(matched));
            assert_eq!(
                member(&matched_address, "Label"),
                member(&defaulted_address, "Label"),
                "case {case}: the assembled Label is the correctly formatted address under \
                 every naming, got {:?} against {:?}",
                member(&matched_address, "Label"),
                member(&defaulted_address, "Label")
            );
            for changed in changed_members(&defaulted_address, &matched_address) {
                assert!(
                    allowed.contains(changed.as_str()),
                    "case {case}: {changed} is not a name the matched naming chooses, got \
                     {matched_address:?} against {defaulted_address:?}"
                );
            }

            for (component, path) in COMPONENT_MEMBERS {
                let held = member(&defaulted_address, path);
                let reported = member(&matched_address, path);
                let spans = parsed_values(defaulted, component);
                if held.is_empty() {
                    assert!(
                        reported.is_empty(),
                        "case {case}: the address holds no {component}, so the naming reports \
                         none, got {reported:?}"
                    );
                } else if spans.is_empty() {
                    assert_eq!(
                        reported, held,
                        "case {case}: the request named no {component}, so it keeps the name \
                         the catalog holds ({held:?}), got {reported:?}"
                    );
                } else {
                    assert!(
                        spans.contains(&reported),
                        "case {case}: expected {component} named by one of the spans the \
                         request's own text gives it ({spans:?}), got {reported:?}"
                    );
                    if spans.len() == 1 {
                        assert_eq!(
                            reported, spans[0],
                            "case {case}: the request named {component} once, as {:?}, got \
                             {reported:?}",
                            spans[0]
                        );
                    }
                    if reported != held {
                        renamed_components += 1;
                    }
                }
            }
        }
    }
    assert!(
        renamed_components > 0,
        "case fixture: no component came back under the caller's own word, so the table never \
         reached the matched naming"
    );
}

/// `Matched` is a value of Geocode's naming enum alone: `GetPlaceAddressNamesMode`
/// and `ReverseGeocodeAddressNamesMode` declare `Administrative` and nothing else
/// (`smithy_query(query="shape",shape="GetPlaceAddressNamesMode")`), so those two
/// operations refuse the value rather than answer under a naming their model does
/// not offer.
#[tokio::test]
async fn only_geocodes_naming_enum_carries_the_matched_value() {
    let emulator = Emulator::new();
    let place = seeded(&emulator, ("Space Needle", "PointOfInterest"));

    // GetPlace takes the member in the query string (`@httpQuery`), ReverseGeocode
    // in the body.
    let get_place = emulator
        .get(&format!(
            "/v2/place/{}?address-names-mode={MATCHED}",
            place.place_id
        ))
        .await;
    assert_member_refusal(
        "GetPlace",
        &get_place,
        "AddressNamesMode",
        "'AddressNamesMode' must contain an enumerated value from GetPlaceAddressNamesMode",
    );

    let reverse_geocode = emulator
        .post(
            "/v2/reverse-geocode",
            &json!({
                "QueryPosition": [place.position[0], place.position[1]],
                "AddressNamesMode": MATCHED,
            }),
        )
        .await;
    assert_member_refusal(
        "ReverseGeocode",
        &reverse_geocode,
        "AddressNamesMode",
        "'AddressNamesMode' must contain an enumerated value from ReverseGeocodeAddressNamesMode",
    );
}
