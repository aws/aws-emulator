// SPDX-License-Identifier: CC0-1.0

//! What the seeded place catalog ANSWERS a query with: the granularity a
//! structured geocode resolves at, and the street address a position resolves to.
//!
//! Three rules, each driven over a TABLE that spans the class rather than one
//! recorded request:
//!
//! 1. A `QueryComponents` member names an address LEVEL, so a structured query
//!    resolves at the finest level the place data HOLDS for the levels it named: a
//!    component the data carries only at a coarser level — a house number on a
//!    street the data holds no numbered address on — narrows the match to that
//!    coarser place instead of voiding it, and `MatchScores`/`ParsedQuery` report
//!    the components that resolved and no others. A component the record holds
//!    under ANOTHER name still rules the record out.
//! 2. "Reverse geocode converts geographic coordinates into a human-readable
//!    address or place": a coordinate has ONE street address — the nearest
//!    numbered address at it — and the other places at that point (the crossings
//!    bounding its block, the areas containing it) answer beside it.
//! 3. A place with real area carries the place data's own bounding box: the
//!    `MapView` an area reports encloses its `Position`, is not the viewport a
//!    point feature is framed with, and is the same box in every operation that
//!    reports the record.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{distance, items, position, text, Emulator};
use crate::result_item_composition::address;

const GEOCODE: &str = "/v2/geocode";
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";
const PLACE: &str = "/v2/place";

/// `PlaceType` values this suite names, from the model's `PlaceType` enum
/// (`smithy_query(query="shape",shape="PlaceType")`).
const STREET: &str = "Street";
const POINT_ADDRESS: &str = "PointAddress";
const INTERSECTION: &str = "Intersection";
const LOCALITY: &str = "Locality";
const SUB_REGION: &str = "SubRegion";
const REGION: &str = "Region";

/// One structured query, and the place the catalog resolves it to.
struct ComponentQuery {
    case: &'static str,
    /// The `QueryComponents` the request sends.
    components: Value,
    /// `(PlaceType, Title)` of the leading result, or `None` where the query
    /// resolves to nothing.
    expected: Option<(&'static str, &'static str)>,
    /// The `ParsedQuery.Address` keys the answer must carry — the components that
    /// RESOLVED — in no particular order.
    parsed: &'static [&'static str],
}

/// The rows: one query per level the catalog holds a place at, each named by the
/// same administrative components, plus the degrading rows (a house number the
/// data holds no address for, a postal code it holds no postal-code record for, a
/// street the settlement does not hold) and the contradicting rows (a component
/// the record holds, naming another place).
fn component_queries() -> Vec<ComponentQuery> {
    vec![
        ComponentQuery {
            // The data holds this street with no numbered address on it, so the
            // number narrows the match to the street itself.
            case: "number-on-a-street-with-no-numbered-address",
            components: json!({
                "Country": "USA",
                "Region": "Washington",
                "Locality": "Olympia",
                "Street": "Capitol Way S",
                "AddressNumber": "1234567890",
            }),
            expected: Some((STREET, "Capitol Way S, Olympia, WA 98501, United States")),
            parsed: &["Country", "Region", "Locality", "Street"],
        },
        ComponentQuery {
            // The same query without the number resolves to the same street.
            case: "street-with-no-number",
            components: json!({
                "Country": "USA",
                "Region": "Washington",
                "Locality": "Olympia",
                "Street": "Capitol Way S",
            }),
            expected: Some((STREET, "Capitol Way S, Olympia, WA 98501, United States")),
            parsed: &["Country", "Region", "Locality", "Street"],
        },
        ComponentQuery {
            // A number the data DOES hold an address for resolves at address
            // level, so the degradation never coarsens a query the data answers.
            case: "number-the-data-holds",
            components: json!({
                "Country": "USA",
                "Region": "Colorado",
                "Locality": "Denver",
                "Street": "Bannock St",
                "AddressNumber": "1446",
            }),
            expected: Some((
                POINT_ADDRESS,
                "1446 Bannock St, Denver, CO 80202, United States",
            )),
            parsed: &[
                "Country",
                "Region",
                "Locality",
                "Street",
                "AddressNumber",
            ],
        },
        ComponentQuery {
            // A postal code the data holds no postal-code RECORD for narrows the
            // match to the settlement the code belongs to.
            case: "postal-code-with-no-postal-code-record",
            components: json!({
                "Country": "USA",
                "Region": "Washington",
                "Locality": "Tacoma",
                "PostalCode": "98402",
            }),
            expected: Some((LOCALITY, "Tacoma, WA, United States")),
            parsed: &["Country", "Region", "Locality", "PostalCode"],
        },
        ComponentQuery {
            case: "locality",
            components: json!({
                "Country": "USA",
                "Region": "Washington",
                "Locality": "Olympia",
            }),
            expected: Some((LOCALITY, "Olympia, WA, United States")),
            parsed: &["Country", "Region", "Locality"],
        },
        ComponentQuery {
            case: "sub-region",
            components: json!({"Country": "USA", "Region": "Washington", "SubRegion": "Pierce"}),
            expected: Some((SUB_REGION, "Pierce County, WA, United States")),
            parsed: &["Country", "Region", "SubRegion"],
        },
        ComponentQuery {
            // A street the settlement does not hold: the records at street level
            // name another street, so the query narrows to the settlement the
            // components it DID resolve name.
            case: "street-the-settlement-does-not-hold",
            components: json!({
                "Country": "USA",
                "Region": "Washington",
                "Locality": "Olympia",
                "Street": "Nonesuch Boulevard",
            }),
            expected: Some((LOCALITY, "Olympia, WA, United States")),
            parsed: &["Country", "Region", "Locality"],
        },
        ComponentQuery {
            // A locality that region does not hold: the levels that DID resolve
            // name the region, which is the finest place the data holds for this
            // query.
            case: "locality-in-another-region",
            components: json!({
                "Country": "USA",
                "Region": "Colorado",
                "Locality": "Olympia",
            }),
            expected: Some((REGION, "Colorado, United States")),
            parsed: &["Country", "Region"],
        },
        ComponentQuery {
            // A country the place data does not hold: every record names a country
            // and names another one, so nothing resolves at any level.
            case: "country-the-data-does-not-hold",
            components: json!({"Country": "Atlantis", "Locality": "Olympia"}),
            expected: None,
            parsed: &[],
        },
    ]
}

/// `ParsedQuery.Address` keys of one result item, sorted.
fn parsed_components(item: &Value) -> Vec<String> {
    let mut keys: Vec<String> = item
        .get("ParsedQuery")
        .and_then(|parsed| parsed.get("Address"))
        .and_then(Value::as_object)
        .map(|components| components.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// `MatchScores.Components.Address.<component>` of one result item, or 0 where
/// the member is absent (the modeled default: "no tokens were matched").
fn component_score(item: &Value, component: &str) -> f64 {
    item.get("MatchScores")
        .and_then(|scores| scores.get("Components"))
        .and_then(|components| components.get("Address"))
        .and_then(|address| address.get(component))
        .and_then(Value::as_f64)
        .unwrap_or_default()
}

/// A structured query resolves at the finest level the place data holds for the
/// components it named, reporting the components that resolved and no others.
#[tokio::test]
async fn a_structured_query_resolves_at_the_finest_level_the_data_holds() {
    let emulator = Emulator::new();
    for row in component_queries() {
        let body = emulator
            .post_ok(
                row.case,
                GEOCODE,
                &json!({"QueryComponents": row.components, "MaxResults": 10}),
            )
            .await;
        let found = items(&body);
        let Some((place_type, title)) = row.expected else {
            assert!(
                found.is_empty(),
                "case {}: a query naming a place the data does not hold resolves to nothing, \
                 got {:?}",
                row.case,
                found
                    .iter()
                    .map(|item| text(item, "Title"))
                    .collect::<Vec<_>>()
            );
            continue;
        };
        let leading = found.first().cloned().unwrap_or(Value::Null);
        assert_eq!(
            (text(&leading, "PlaceType"), text(&leading, "Title")),
            (place_type.to_string(), title.to_string()),
            "case {}: expected the query to resolve to the {place_type} {title:?}, got {:?}",
            row.case,
            found
                .iter()
                .map(|item| (text(item, "PlaceType"), text(item, "Title")))
                .collect::<Vec<_>>()
        );

        let mut expected_parsed: Vec<String> =
            row.parsed.iter().map(|key| (*key).to_string()).collect();
        expected_parsed.sort();
        assert_eq!(
            parsed_components(&leading),
            expected_parsed,
            "case {}: ParsedQuery names the components that resolved, got {:?}",
            row.case,
            leading.get("ParsedQuery")
        );
        // Every component that resolved and the model SCORES is matched in full,
        // and one that did not resolve keeps `MatchScore`'s modeled default of 0 —
        // so the overall score is 1, the whole of what this query could be
        // answered with. SOURCE of the scored components:
        // `com.amazonaws.geoplaces#AddressComponentMatchScores`, which declares a
        // score per address component and none for the street.
        for component in [
            "Country",
            "Region",
            "SubRegion",
            "Locality",
            "District",
            "PostalCode",
            "AddressNumber",
        ] {
            let expected = if row.parsed.contains(&component) { 1.0 } else { 0.0 };
            assert_eq!(
                component_score(&leading, component),
                expected,
                "case {}: expected the {component} score {expected}, got {:?}",
                row.case,
                leading.get("MatchScores")
            );
        }
        let overall = leading
            .get("MatchScores")
            .and_then(|scores| scores.get("Overall"))
            .and_then(Value::as_f64)
            .unwrap_or_default();
        assert_eq!(
            overall, 1.0,
            "case {}: every component the query resolved was matched in full, got {:?}",
            row.case,
            leading.get("MatchScores")
        );
    }
}

/// One position, and what the catalog resolves it to.
struct Resolution {
    case: &'static str,
    at: [f64; 2],
    /// The `Title` of the one numbered street address the position resolves to,
    /// or `None` where no numbered address is at it.
    address: Option<&'static str>,
    /// Whether the catalog holds crossings on that address's own street, which
    /// then answer beside it.
    crossings: bool,
}

/// The rows: a point ON a block the data holds several numbered addresses and two
/// crossings of, each of those addresses' own points, and a settlement centre the
/// data holds no numbered address at.
const RESOLUTIONS: [Resolution; 5] = [
    Resolution {
        case: "on-the-block",
        at: [-104.990_07, 39.739_24],
        address: Some("1446 Bannock St, Denver, CO 80202, United States"),
        crossings: true,
    },
    Resolution {
        case: "at-the-nearer-address",
        at: [-104.990_10, 39.739_30],
        address: Some("1446 Bannock St, Denver, CO 80202, United States"),
        crossings: true,
    },
    Resolution {
        // The neighbouring address of the same block, queried at its own point:
        // the nearest numbered address is that one and not the first of them.
        case: "at-the-neighbouring-address",
        at: [-104.990_10, 39.738_90],
        address: Some("1466 Bannock St, Denver, CO 80202, United States"),
        crossings: true,
    },
    Resolution {
        // The crossings the catalog holds on this avenue stand further from the
        // point than any place's extent reaches, so they are not AT it — but they
        // are ON the street the address is numbered along, so they answer beside
        // it, each at the metres between it and the queried position.
        case: "at-a-washington-address",
        at: [-77.036_56, 38.897_957],
        address: Some("1600 Pennsylvania Ave NW, Washington, DC 20500, United States"),
        crossings: true,
    },
    Resolution {
        // A city centre the catalog holds no numbered address at: the answer is
        // the places covering the point, and no address at all.
        case: "at-a-settlement-centre",
        at: [-122.441_64, 47.255_17],
        address: None,
        crossings: false,
    },
];

/// Every `(PlaceType, Title)` of one answer, in the order it was served.
fn served(body: &Value) -> Vec<(String, String)> {
    items(body)
        .iter()
        .map(|item| (text(item, "PlaceType"), text(item, "Title")))
        .collect()
}

/// A position resolves to ONE street address — the nearest numbered address at it
/// — with the other places at that point, the crossings of its own block among
/// them, beside it.
#[tokio::test]
async fn a_position_resolves_to_one_street_address_and_the_places_around_it() {
    let emulator = Emulator::new();
    for row in RESOLUTIONS {
        let body = emulator
            .post_ok(
                row.case,
                REVERSE_GEOCODE,
                &json!({"QueryPosition": [row.at[0], row.at[1]], "MaxResults": 100}),
            )
            .await;
        let answer = served(&body);
        let addresses: Vec<&(String, String)> = answer
            .iter()
            .filter(|(place_type, _)| place_type == POINT_ADDRESS)
            .collect();
        match row.address {
            Some(title) => assert_eq!(
                addresses
                    .iter()
                    .map(|(_, served)| served.as_str())
                    .collect::<Vec<_>>(),
                vec![title],
                "case {}: a coordinate has one street address, the nearest at it; got {answer:?}",
                row.case
            ),
            None => assert!(
                addresses.is_empty(),
                "case {}: the data holds no numbered address at this point, got {answer:?}",
                row.case
            ),
        }
        let crossings = answer
            .iter()
            .filter(|(place_type, _)| place_type == INTERSECTION)
            .count();
        assert_eq!(
            crossings > 0,
            row.crossings,
            "case {}: expected the crossings of the block to answer: {}; got {answer:?}",
            row.case,
            row.crossings
        );
        // A result is nought metres away when the position is inside the extent it
        // covers, and carries the metres between them when it stands beside the
        // position; the answer is ranked nearest first.
        let distances: Vec<i64> = items(&body).iter().map(distance).collect();
        assert_eq!(
            distances.first(),
            Some(&0),
            "case {}: the place at the queried position is nought metres from it, got \
             {distances:?}",
            row.case
        );
        assert!(
            distances.windows(2).all(|pair| pair[0] <= pair[1]),
            "case {}: expected the results nearest first, got {distances:?}",
            row.case
        );
    }
}

/// A position on a block, asked to resolve ONE place: the address at the point
/// leads, and the crossings that bound its block follow it — the crossings near a
/// resolved place are results of their own, beside the place they are near, and
/// the limit on the places the position is resolved to does not drop them.
#[tokio::test]
async fn a_block_position_answers_with_its_address_then_its_crossings() {
    let emulator = Emulator::new();
    // The place types a reverse geocode may ask for
    // (`ReverseGeocodeFilterPlaceType`: Locality, Intersection, Street,
    // PointAddress, InterpolatedAddress, SecondaryAddress, PointOfInterest).
    let body = emulator
        .post_ok(
            "block",
            REVERSE_GEOCODE,
            &json!({
                "QueryPosition": [-104.990_07, 39.739_24],
                "MaxResults": 1,
                "Filter": {"IncludePlaceTypes": [
                    "Locality", "Intersection", "Street", "PointAddress",
                    "InterpolatedAddress", "SecondaryAddress", "PointOfInterest",
                ]},
            }),
        )
        .await;
    let answer = served(&body);
    let kinds: Vec<&str> = answer
        .iter()
        .map(|(place_type, _)| place_type.as_str())
        .collect();
    assert_eq!(
        kinds,
        vec![POINT_ADDRESS, INTERSECTION, INTERSECTION],
        "case block: expected the address at the point and then the crossings of its block, \
         got {answer:?}"
    );
    // Each crossing names the street the address is numbered along, which is what
    // makes it a crossing OF this block.
    for item in items(&body)
        .iter()
        .filter(|item| text(item, "PlaceType") == INTERSECTION)
    {
        let streets: Vec<String> = address(item)
            .get("Intersection")
            .and_then(Value::as_array)
            .map(|names| names.iter().map(|name| name.to_string()).collect())
            .unwrap_or_default();
        assert!(
            streets.iter().any(|street| street.contains("Bannock St")),
            "case block: a crossing of this block names the address's own street, got \
             {streets:?}"
        );
    }
}

/// An area record of the catalog, by the name and `PlaceType` it is held under.
const AREAS: [(&str, &str); 6] = [
    ("Tacoma", LOCALITY),
    ("Olympia", LOCALITY),
    ("Spokane", LOCALITY),
    ("Pierce County", SUB_REGION),
    ("Thurston County", SUB_REGION),
    ("Capitol Way S", STREET),
];

/// `MapView`, as `[west, south, east, north]`.
fn map_view(item: &Value) -> Vec<f64> {
    item.get("MapView")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// A place with real extent reports the place data's OWN box: it encloses the
/// record's position, it is not a fixed delta around that position, and every
/// operation that reports the record reports the same six numbers.
#[tokio::test]
async fn an_area_reports_the_place_datas_own_coordinates() {
    let emulator = Emulator::new();
    for (name, place_type) in AREAS {
        let place = emulator
            .catalog()
            .into_iter()
            .find(|place| place.name == name && place.place_type == place_type)
            .unwrap_or_else(|| panic!("case fixture: the catalog seeds {name:?} as a {place_type}"));
        let read = emulator
            .get_ok(name, &format!("{PLACE}/{}", place.place_id))
            .await;
        let point = position(&read);
        let view = map_view(&read);
        assert_eq!(
            point,
            place.position.to_vec(),
            "case {name}: the reported position is the record's own, got {point:?}"
        );
        let [west, south, east, north] = view.as_slice() else {
            panic!("case {name}: expected a four-element MapView, got {view:?}");
        };
        assert!(
            west < &point[0] && &point[0] < east && south < &point[1] && &point[1] < north,
            "case {name}: the box encloses the record's position, got {view:?} around {point:?}"
        );
        // A box the place data holds is not symmetric about the position the way
        // the viewport of a POINT feature is: a real extent reaches further on one
        // side than on the other.
        let (west_span, east_span) = (point[0] - west, east - point[0]);
        let (south_span, north_span) = (point[1] - south, north - point[1]);
        assert!(
            (west_span - east_span).abs() > f64::EPSILON
                || (south_span - north_span).abs() > f64::EPSILON,
            "case {name}: an area carries the place data's own box, not a fixed delta around \
             its position, got {view:?} around {point:?}"
        );

        // The same six numbers wherever the record is reported.
        let geocoded = emulator
            .post_ok(name, GEOCODE, &json!({"QueryText": place.title, "MaxResults": 10}))
            .await;
        let reported = items(&geocoded)
            .into_iter()
            .find(|item| text(item, "PlaceId") == place.place_id)
            .unwrap_or_else(|| panic!("case {name}: expected the geocode to report the place"));
        assert_eq!(
            (position(&reported), map_view(&reported)),
            (point.clone(), view.clone()),
            "case {name}: every operation reports the record's own coordinates"
        );
        let resolved = emulator
            .post_ok(
                name,
                REVERSE_GEOCODE,
                &json!({"QueryPosition": [point[0], point[1]], "MaxResults": 100}),
            )
            .await;
        let at_the_point = items(&resolved)
            .into_iter()
            .find(|item| text(item, "PlaceId") == place.place_id)
            .unwrap_or_else(|| {
                panic!("case {name}: the record's own position resolves back to it")
            });
        assert_eq!(
            (position(&at_the_point), map_view(&at_the_point)),
            (point, view),
            "case {name}: every operation reports the record's own coordinates"
        );
    }
}
