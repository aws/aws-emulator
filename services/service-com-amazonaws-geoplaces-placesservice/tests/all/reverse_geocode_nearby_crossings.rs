// SPDX-License-Identifier: CC0-1.0

//! What a reverse geocode answers BESIDE the place a position resolves to: the
//! street crossings standing near that place, as results of their own.
//!
//! "ReverseGeocode converts geographic coordinates into a human-readable address
//! or place", and `ReverseGeocodeRequest$QueryPosition` is documented as the
//! position "for which you are querying nearby results for", whose results are
//! ranked so that "results closer to the position will be ranked higher then
//! results further away from the position". A place standing beside the queried
//! position is therefore a result too, at the metres between them — and the
//! crossings on a resolved place's own street (the ones a result reports as its
//! `Intersections`, "all Intersections that are near the provided address") are
//! places of type `Intersection` in their own right, which
//! `ReverseGeocodeFilter$IncludePlaceTypes` admits as a result type.
//!
//! The rules read here:
//!
//! 1. The crossings near the place a position resolves to come back as RESULT
//!    ITEMS — the same places the resolved result reports as its `Intersections`,
//!    each carrying a result's own members.
//! 2. `MaxResults` is "an optional limit for the number of results returned in a
//!    single call", the limit on the places the position is RESOLVED to: the
//!    crossings standing near them answer beside them, so the documented default
//!    of one does not drop them.
//! 3. `Filter.IncludePlaceTypes` decides WHICH types may be reported, and nothing
//!    about how many: a filter that admits `Intersection` reports the crossings,
//!    one that does not reports none of them.
//! 4. `QueryRadius` — "the maximum distance in meters from the QueryPosition from
//!    which a result will be returned" — bounds the distance a reported crossing
//!    stands at, by the `Distance` the result itself carries.
//!
//! Every test is a TABLE whose rows differ along what the rules generalise over:
//! the position queried (blocks in three cities the catalog holds crossings on, a
//! settlement centre it holds none around, and open water it holds no place data
//! for), the limit asked for, the place types admitted and the radius allowed.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::places_catalog::{distance, items, position, text, Emulator};

/// The path ReverseGeocode is bound to (`@http(POST /v2/reverse-geocode)`).
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";

/// `PlaceType` value for a street crossing (`com.amazonaws.geoplaces#PlaceType`).
const INTERSECTION: &str = "Intersection";

/// Every value `ReverseGeocodeFilterPlaceType` declares, which is the longest list
/// `ReverseGeocodeFilter$IncludePlaceTypes` takes (`@length 1..7`, `@uniqueItems`).
///
/// SOURCE: `com.amazonaws.geoplaces#ReverseGeocodeFilterPlaceType`
/// (`smithy_query(query="shape",shape="ReverseGeocodeFilterPlaceType")`).
const EVERY_PLACE_TYPE: [&str; 7] = [
    "Locality",
    "Intersection",
    "Street",
    "PointAddress",
    "InterpolatedAddress",
    "SecondaryAddress",
    "PointOfInterest",
];

/// `ReverseGeocodeAdditionalFeature$Intersections`: the feature that asks a result
/// to report the crossings near it as a member of its own.
const FEATURE_INTERSECTIONS: &str = "Intersections";

/// One queried position, and whether the catalog holds crossings on the street of
/// the place it resolves to.
struct PositionRow {
    case: &'static str,
    /// `QueryPosition`, `[longitude, latitude]`.
    query: [f64; 2],
    /// Does the catalog hold crossings near what this position resolves to?
    crossings: bool,
}

/// The rows: a point on the block of an address the catalog holds both bounding
/// crossings of, a point on an avenue with crossings at either end of it, a
/// landmark with a crossing beside it, a settlement centre with no street of its
/// own, and open water.
const POSITIONS: [PositionRow; 5] = [
    PositionRow {
        case: "denver-block",
        query: [-104.990_07, 39.739_24],
        crossings: true,
    },
    PositionRow {
        case: "washington-avenue",
        query: [-77.036_56, 38.897_957],
        crossings: true,
    },
    PositionRow {
        case: "seattle-landmark",
        query: [-122.349_358, 47.620_506],
        crossings: true,
    },
    PositionRow {
        case: "tacoma-centre",
        query: [-122.441_64, 47.255_17],
        crossings: false,
    },
    PositionRow {
        case: "south-pacific",
        query: [-140.0, -30.0],
        crossings: false,
    },
];

/// One reverse geocode: the `ResultItems` of `query`, with the members the row
/// asks for.
async fn reverse_geocode(
    emulator: &Emulator,
    case: &str,
    query: [f64; 2],
    max_results: Option<i64>,
    place_types: Option<&[&str]>,
    radius: Option<i64>,
) -> Vec<Value> {
    let mut request = json!({
        "QueryPosition": [query[0], query[1]],
        "AdditionalFeatures": [FEATURE_INTERSECTIONS],
    });
    if let Some(max_results) = max_results {
        request["MaxResults"] = json!(max_results);
    }
    if let Some(place_types) = place_types {
        request["Filter"] = json!({"IncludePlaceTypes": place_types});
    }
    if let Some(radius) = radius {
        request["QueryRadius"] = json!(radius);
    }
    items(&emulator.post_ok(case, REVERSE_GEOCODE, &request).await)
}

/// The `PlaceId`s of the items of type `Intersection`, other than the leading
/// result itself.
fn reported_crossings(returned: &[Value]) -> BTreeSet<String> {
    returned
        .iter()
        .skip(1)
        .filter(|item| text(item, "PlaceType") == INTERSECTION)
        .map(|item| text(item, "PlaceId"))
        .collect()
}

/// The `PlaceId`s the leading result reports as the crossings NEAR it
/// (`ReverseGeocodeResultItem$Intersections`, asked for by the feature above).
fn crossings_of_the_leading_result(returned: &[Value]) -> BTreeSet<String> {
    returned
        .first()
        .and_then(|item| item.get("Intersections"))
        .and_then(Value::as_array)
        .map(|crossings| {
            crossings
                .iter()
                .map(|crossing| text(crossing, "PlaceId"))
                .collect()
        })
        .unwrap_or_default()
}

/// A crossing reported as a RESULT carries what every result carries: its own
/// handle, type, title, the two streets that cross at it, a position, a distance
/// and the box enclosing the run of street it bounds.
fn assert_crossing_is_a_whole_result(case: &str, item: &Value) {
    assert_eq!(
        text(item, "PlaceType"),
        INTERSECTION,
        "case {case}: expected a crossing to be reported at its own type, got {item:?}"
    );
    assert!(
        !text(item, "PlaceId").is_empty() && !text(item, "Title").is_empty(),
        "case {case}: a crossing result carries its own handle and title, got {item:?}"
    );
    assert_eq!(
        position(item).len(),
        2,
        "case {case}: a crossing result carries its own position, got {item:?}"
    );
    let map_view = item
        .get("MapView")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        map_view.len(),
        4,
        "case {case}: a crossing result carries the box it covers, got {item:?}"
    );
    let streets = item
        .get("Address")
        .and_then(|address| address.get("Intersection"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        streets.len(),
        2,
        "case {case}: a crossing names the two streets that cross at it, got {item:?}"
    );
}

/// The crossings near the place a position resolves to are reported as RESULTS of
/// their own: the same places the resolved result reports as its `Intersections`,
/// each a whole result, and the answer is ranked nearest first.
///
/// The rows are every position of the table crossed with the limits a caller can
/// ask for, so neither the crossings nor the ranking depend on one request's
/// shape.
#[tokio::test]
async fn the_crossings_near_a_resolved_place_answer_as_results_of_their_own() {
    let emulator = Emulator::new();
    for row in POSITIONS {
        for max_results in [None, Some(1), Some(3), Some(100)] {
            let case = format!("{}-max-results-{max_results:?}", row.case);
            let returned = reverse_geocode(
                &emulator,
                &case,
                row.query,
                max_results,
                Some(&EVERY_PLACE_TYPE),
                None,
            )
            .await;
            let near = crossings_of_the_leading_result(&returned);
            let reported = reported_crossings(&returned);
            assert_eq!(
                !near.is_empty(),
                row.crossings,
                "case {case}: expected the catalog to hold crossings near this \
                 position: {}; got {near:?}",
                row.crossings
            );
            assert_eq!(
                reported, near,
                "case {case}: the crossings near the resolved place are results of \
                 their own; expected {near:?}, got {reported:?}"
            );
            for item in returned
                .iter()
                .filter(|item| reported.contains(&text(item, "PlaceId")))
            {
                assert_crossing_is_a_whole_result(&case, item);
            }

            // "Results closer to the position will be ranked higher then results
            // further away from the position."
            let distances: Vec<i64> = returned.iter().map(distance).collect();
            assert!(
                distances.windows(2).all(|pair| pair[0] <= pair[1]),
                "case {case}: expected the results nearest first, got {distances:?}"
            );
        }
    }
}

/// The limit on the places a position is RESOLVED to does not drop the crossings
/// standing near them: the documented default of one result still answers with the
/// crossings beside the place it resolved, and they are the same crossings a
/// request at the modeled ceiling reports.
#[tokio::test]
async fn the_resolved_place_limit_does_not_drop_the_crossings_near_it() {
    let emulator = Emulator::new();
    for row in POSITIONS.iter().filter(|row| row.crossings) {
        let at_the_ceiling = reverse_geocode(
            &emulator,
            row.case,
            row.query,
            Some(100),
            Some(&EVERY_PLACE_TYPE),
            None,
        )
        .await;
        for max_results in [None, Some(1), Some(2)] {
            let case = format!("{}-max-results-{max_results:?}", row.case);
            let returned = reverse_geocode(
                &emulator,
                &case,
                row.query,
                max_results,
                Some(&EVERY_PLACE_TYPE),
                None,
            )
            .await;
            assert_eq!(
                reported_crossings(&returned),
                reported_crossings(&at_the_ceiling),
                "case {case}: the crossings near the resolved place answer whatever \
                 limit was asked for"
            );
            assert!(
                returned.len() > max_results.unwrap_or(1) as usize,
                "case {case}: the crossings answer BESIDE the places the position was \
                 resolved to, so the list is longer than that limit; got {} items",
                returned.len()
            );
        }
    }
}

/// `Filter.IncludePlaceTypes` decides which types may be reported and nothing
/// about how many: a filter that admits `Intersection` reports the crossings near
/// the resolved place, one that does not reports none of them, and a filter naming
/// `Intersection` alone reports the crossings and only them.
#[tokio::test]
async fn a_place_type_filter_decides_whether_a_crossing_answers() {
    // Every admitted type except the crossings, which is the same list minus one
    // entry — it is not a different request shape.
    let without_crossings: Vec<&str> = EVERY_PLACE_TYPE
        .iter()
        .copied()
        .filter(|place_type| *place_type != INTERSECTION)
        .collect();

    let emulator = Emulator::new();
    for row in POSITIONS.iter().filter(|row| row.crossings) {
        let admitted = reverse_geocode(
            &emulator,
            row.case,
            row.query,
            Some(1),
            Some(&EVERY_PLACE_TYPE),
            None,
        )
        .await;
        let crossings = reported_crossings(&admitted);
        assert!(
            !crossings.is_empty(),
            "case {}: a filter admitting every type reports the crossings near the \
             resolved place",
            row.case
        );

        let excluded = reverse_geocode(
            &emulator,
            row.case,
            row.query,
            Some(1),
            Some(&without_crossings),
            None,
        )
        .await;
        assert!(
            excluded
                .iter()
                .all(|item| text(item, "PlaceType") != INTERSECTION),
            "case {}: a filter that does not admit crossings reports none of them, \
             got {:?}",
            row.case,
            excluded
                .iter()
                .map(|item| text(item, "PlaceType"))
                .collect::<Vec<_>>()
        );
        assert!(
            !excluded.is_empty(),
            "case {}: the place the position resolves to is still reported",
            row.case
        );

        let only_crossings = reverse_geocode(
            &emulator,
            row.case,
            row.query,
            Some(1),
            Some(&[INTERSECTION]),
            None,
        )
        .await;
        assert!(
            only_crossings
                .iter()
                .all(|item| text(item, "PlaceType") == INTERSECTION),
            "case {}: a filter naming one type reports only that type, got {:?}",
            row.case,
            only_crossings
                .iter()
                .map(|item| text(item, "PlaceType"))
                .collect::<Vec<_>>()
        );
        let only_ids: BTreeSet<String> = only_crossings
            .iter()
            .map(|item| text(item, "PlaceId"))
            .collect();
        assert!(
            crossings.is_subset(&only_ids),
            "case {}: the crossings near the position answer a request that admits \
             crossings alone; expected {crossings:?} inside {only_ids:?}",
            row.case
        );
    }
}

/// A `QueryRadius` bounds how far a reported crossing may stand: it is a bound on
/// the `Distance` the result carries, so a radius at that distance keeps the
/// crossing and one metre short of it drops it.
///
/// The rows are every crossing the table's positions report at a distance of their
/// own, each asked at its own distance and one metre inside it.
#[tokio::test]
async fn a_query_radius_bounds_how_far_a_reported_crossing_stands() {
    let emulator = Emulator::new();
    // Crossings reached at a positive distance, so the table cannot pass by never
    // reaching the rule.
    let mut bounded = 0_usize;
    for row in POSITIONS.iter().filter(|row| row.crossings) {
        let unbounded = reverse_geocode(
            &emulator,
            row.case,
            row.query,
            Some(1),
            Some(&EVERY_PLACE_TYPE),
            None,
        )
        .await;
        let crossings = reported_crossings(&unbounded);
        for item in unbounded
            .iter()
            .filter(|item| crossings.contains(&text(item, "PlaceId")))
        {
            let place_id = text(item, "PlaceId");
            let stands_at = distance(item);
            // A crossing the queried position stands inside the extent of is nought
            // metres away, and the modeled radius range starts at one metre, so
            // there is no radius short of it to ask with.
            if stands_at == 0 {
                continue;
            }
            bounded += 1;
            for (radius, kept) in [(stands_at, true), (stands_at - 1, false)] {
                let case = format!("{}-{place_id}-radius-{radius}", row.case);
                let returned = reverse_geocode(
                    &emulator,
                    &case,
                    row.query,
                    Some(1),
                    Some(&EVERY_PLACE_TYPE),
                    Some(radius),
                )
                .await;
                let reported: BTreeSet<String> = returned
                    .iter()
                    .map(|item| text(item, "PlaceId"))
                    .collect();
                assert_eq!(
                    reported.contains(&place_id),
                    kept,
                    "case {case}: a crossing {stands_at} m away is reported under a \
                     radius of {radius}: {kept}; got {reported:?}"
                );
            }
        }
    }
    assert!(
        bounded > 0,
        "case table: the rows must reach a crossing standing at a distance of its \
         own, or the table never tests the rule"
    );
}
