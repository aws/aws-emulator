// SPDX-License-Identifier: CC0-1.0

//! A settlement the catalog covers is covered as a HIERARCHY, and every operation
//! answers at the level its query names.
//!
//! The catalog answers over AWS's own place data (`seed_catalog` in
//! `src/state/seed.rs`), and each operation projects from the records it holds:
//! Geocode "converts a textual address or place into geographic coordinates",
//! ReverseGeocode "converts geographic coordinates into a human-readable address or
//! place", Autocomplete "completes potential places and addresses as the user
//! types", SearchText searches place text and SearchNearby searches around a
//! position. So a city the data holds only as its own locality row answers a city
//! query and NOTHING else: the street query, the reverse geocode of a block in it
//! and the chain search around it each need the record of the street, of the
//! address, of the crossing and of the business. This suite pins that rule over the
//! settlements the catalog covers — the table is the settlements, crossed with the
//! operation each level answers — rather than over one request.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{distance, items, position, text, Emulator};
use crate::result_item_composition::address;

const GEOCODE: &str = "/v2/geocode";
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";
const SEARCH_TEXT: &str = "/v2/search-text";
const SEARCH_NEARBY: &str = "/v2/search-nearby";
const AUTOCOMPLETE: &str = "/v2/autocomplete";

/// `PlaceType` values, from the model's enum of the same name
/// (`smithy_query(query="shape",shape="PlaceType")`).
const LOCALITY: &str = "Locality";
/// See [`LOCALITY`].
const STREET: &str = "Street";
/// See [`LOCALITY`].
const POINT_ADDRESS: &str = "PointAddress";
/// See [`LOCALITY`].
const INTERSECTION: &str = "Intersection";
/// See [`LOCALITY`].
const POINT_OF_INTEREST: &str = "PointOfInterest";
/// See [`LOCALITY`].
const SUB_REGION: &str = "SubRegion";

/// One settlement the catalog covers, as the records it holds for it: the levels a
/// query may name and the positions a reverse geocode may ask about.
struct Settlement {
    case: &'static str,
    /// The locality's own name, which a free-form query names it by.
    locality: &'static str,
    /// The county (`Address$SubRegion`) the locality sits in, which the catalog
    /// holds a record of its own for — named as a query names it, division word
    /// and all. `None` for a city that IS its own county-equivalent, which the
    /// data files under the city's own name rather than under a county of its own.
    county: Option<&'static str>,
    /// A prefix of the locality's name a type-ahead query completes from.
    typed: &'static str,
    /// `[longitude, latitude]` near the settlement's centre: the position a city
    /// query biases towards and a reverse geocode of the centre resolves at.
    centre: [f64; 2],
}

/// The settlements this suite reads, spanning several regions and both sides of the
/// continent, so no row's answer can come from one city's records.
const SETTLEMENTS: [Settlement; 6] = [
    Settlement {
        case: "olympia",
        locality: "Olympia",
        county: Some("Thurston County"),
        typed: "Olymp",
        centre: [-122.900_70, 47.037_90],
    },
    Settlement {
        case: "spokane",
        locality: "Spokane",
        county: Some("Spokane County"),
        typed: "Spok",
        centre: [-117.426_00, 47.658_80],
    },
    Settlement {
        case: "tacoma",
        locality: "Tacoma",
        county: Some("Pierce County"),
        typed: "Tacom",
        centre: [-122.444_30, 47.252_90],
    },
    Settlement {
        case: "denver",
        locality: "Denver",
        // A consolidated city and county: the data files it under the city's own
        // name, so no county record stands above it.
        county: None,
        typed: "Denv",
        centre: [-104.990_25, 39.739_24],
    },
    Settlement {
        case: "portland",
        locality: "Portland",
        county: Some("Multnomah County"),
        typed: "Portl",
        centre: [-122.678_40, 45.515_20],
    },
    Settlement {
        case: "los-angeles",
        locality: "Los Angeles",
        county: Some("Los Angeles County"),
        typed: "Los Ange",
        centre: [-118.243_70, 34.052_20],
    },
];

/// The `PlaceType`s of a response's items, in order.
fn place_types(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| text(item, "PlaceType"))
        .collect()
}

/// The titles of a response's items, in order.
fn titles(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| text(item, "Title"))
        .collect()
}

/// Every settlement the catalog covers answers a free-form query for its name with
/// the LOCALITY itself, leading the places that merely stand inside it, and the
/// county above it is in the same answer.
#[tokio::test]
async fn a_city_query_answers_with_the_city_and_the_county_above_it() {
    let emulator = Emulator::new();
    for settlement in SETTLEMENTS {
        // A search area is required of a SearchText request, and the city's own
        // centre is the one a client typing a city name near it would bias towards.
        let body = emulator
            .post_ok(
                settlement.case,
                SEARCH_TEXT,
                &json!({
                    "QueryText": settlement.locality,
                    "BiasPosition": [settlement.centre[0], settlement.centre[1]],
                    "MaxResults": 100,
                }),
            )
            .await;
        let found = items(&body);
        assert!(
            !found.is_empty(),
            "case {}: expected the catalog to answer {:?}, got no items",
            settlement.case,
            settlement.locality
        );
        let leading = found[0].clone();
        assert_eq!(
            text(&leading, "PlaceType"),
            LOCALITY,
            "case {}: expected the city itself to lead the answer for {:?}, got {:?}",
            settlement.case,
            settlement.locality,
            titles(&body)
        );
        let reported = address(&leading);
        assert_eq!(
            text(&reported, "Locality"),
            settlement.locality,
            "case {}: expected the leading result's Locality, got {reported:?}",
            settlement.case
        );
        assert!(
            !text(&reported, "Label").is_empty()
                && !text(&leading, "PlaceId").is_empty()
                && position(&leading).len() == 2
                && leading.get("MapView").is_some(),
            "case {}: expected the city result to carry a handle, a label, a position \
             and a map view, got {leading:?}",
            settlement.case
        );
        // The county the city sits in, where it has one of its own, is a record of
        // its own too, so a query naming the county is answered at the level ABOVE
        // the city.
        let Some(county) = settlement.county else {
            continue;
        };
        let above = emulator
            .post_ok(
                settlement.case,
                SEARCH_TEXT,
                &json!({
                    "QueryText": county,
                    "BiasPosition": [settlement.centre[0], settlement.centre[1]],
                    "MaxResults": 100,
                }),
            )
            .await;
        assert!(
            items(&above).iter().any(|item| {
                text(item, "PlaceType") == SUB_REGION
                    && address(item)
                        .get("SubRegion")
                        .map(|sub_region| text(sub_region, "Name"))
                        .unwrap_or_default()
                        == county.trim_end_matches(" County")
            }),
            "case {}: expected the county above {:?} to be a record of its own, got {:?}",
            settlement.case,
            settlement.locality,
            titles(&above)
        );
    }
}

/// A partially typed settlement name COMPLETES to that settlement: the type-ahead
/// answer leads with the locality the keystrokes name.
#[tokio::test]
async fn a_partially_typed_city_name_completes_to_the_city() {
    let emulator = Emulator::new();
    for settlement in SETTLEMENTS {
        let body = emulator
            .post_ok(
                settlement.case,
                AUTOCOMPLETE,
                &json!({
                    "QueryText": settlement.typed,
                    "BiasPosition": [settlement.centre[0], settlement.centre[1]],
                }),
            )
            .await;
        let found = items(&body);
        assert!(
            !found.is_empty(),
            "case {}: expected {:?} to complete to a place, got no items",
            settlement.case,
            settlement.typed
        );
        assert_eq!(
            (
                text(&found[0], "PlaceType"),
                text(&address(&found[0]), "Locality")
            ),
            (LOCALITY.to_string(), settlement.locality.to_string()),
            "case {}: expected {:?} to complete to the locality, got {:?}",
            settlement.case,
            settlement.typed,
            titles(&body)
        );
    }
}

/// A position at a settlement's centre resolves to a place that COVERS it, finest
/// first: the catalog holds the city's own extent, so the coarsest record covering
/// the point is never the answer.
#[tokio::test]
async fn a_city_centre_position_resolves_to_a_place_covering_it() {
    let emulator = Emulator::new();
    for settlement in SETTLEMENTS {
        let body = emulator
            .post_ok(
                settlement.case,
                REVERSE_GEOCODE,
                &json!({"QueryPosition": [settlement.centre[0], settlement.centre[1]]}),
            )
            .await;
        let found = items(&body);
        assert!(
            !found.is_empty(),
            "case {}: expected the centre of {:?} to resolve, got no items",
            settlement.case,
            settlement.locality
        );
        let leading = found[0].clone();
        assert_eq!(
            text(&address(&leading), "Locality"),
            settlement.locality,
            "case {}: expected the position to resolve inside {:?}, got {:?}",
            settlement.case,
            settlement.locality,
            titles(&body)
        );
        assert_eq!(
            distance(&leading),
            0,
            "case {}: a result covering the queried position is zero metres from it, \
             got {}",
            settlement.case,
            distance(&leading)
        );
        assert_ne!(
            text(&leading, "PlaceType"),
            "Country",
            "case {}: expected a place at the settlement's own granularity, got the \
             coarsest record covering the point ({:?})",
            settlement.case,
            titles(&body)
        );
    }
}

/// One row of the street-level table: a street query the catalog answers, and the
/// `PlaceType`s the answer may lead with.
struct StreetQuery {
    case: &'static str,
    query: &'static str,
    /// The leading result's `Title`: a place's own name where it has one, and
    /// otherwise the label assembled from the record's components.
    title: &'static str,
    /// The leading result's `Address$Label`: "assembled address value built out of
    /// the address components, according to the regional postal rules".
    label: &'static str,
    place_type: &'static str,
}

/// A street query answers at STREET level and an address query at ADDRESS level,
/// each titled by the label assembled from the record's own components.
#[tokio::test]
async fn a_street_query_answers_at_the_level_the_catalog_holds() {
    let rows = [
        StreetQuery {
            case: "street-with-no-number",
            query: "Capitol Way S, Olympia, WA 98501",
            title: "Capitol Way S, Olympia, WA 98501, United States",
            label: "Capitol Way S, Olympia, WA 98501, United States",
            place_type: STREET,
        },
        StreetQuery {
            case: "numbered-address",
            query: "1446 Bannock St, Denver, CO 80202",
            title: "1446 Bannock St, Denver, CO 80202, United States",
            label: "1446 Bannock St, Denver, CO 80202, United States",
            place_type: POINT_ADDRESS,
        },
        StreetQuery {
            case: "another-numbered-address",
            query: "1466 Bannock St, Denver, CO 80202",
            title: "1466 Bannock St, Denver, CO 80202, United States",
            label: "1466 Bannock St, Denver, CO 80202, United States",
            place_type: POINT_ADDRESS,
        },
        StreetQuery {
            case: "business-address",
            query: "3699 Wilshire Blvd, Los Angeles, CA",
            // A business is named by its own name, and the label it assembles
            // leads with that name.
            title: "24 Hour Fitness",
            label: "24 Hour Fitness, 3699 Wilshire Blvd, Los Angeles, CA 90010-2704, \
                    United States",
            place_type: POINT_OF_INTEREST,
        },
    ];

    let emulator = Emulator::new();
    for row in rows {
        let body = emulator
            .post_ok(row.case, GEOCODE, &json!({"QueryText": row.query}))
            .await;
        let found = items(&body);
        assert!(
            !found.is_empty(),
            "case {}: expected {:?} to geocode, got no items",
            row.case,
            row.query
        );
        assert_eq!(
            (text(&found[0], "PlaceType"), text(&found[0], "Title")),
            (row.place_type.to_string(), row.title.to_string()),
            "case {}: expected {:?} to geocode to the {} record, got {:?}",
            row.case,
            row.query,
            row.place_type,
            titles(&body)
        );
        // The address the result reports is the record's own, component by
        // component, and the label is assembled from it.
        let reported = address(&found[0]);
        assert_eq!(
            text(&reported, "Label"),
            row.label,
            "case {}: expected the assembled label, got {reported:?}",
            row.case
        );
        assert!(
            reported.get("Country").is_some()
                && reported.get("Region").is_some()
                && reported.get("SubRegion").is_some(),
            "case {}: expected the full address components, got {reported:?}",
            row.case
        );
    }
}

/// A position on a city block resolves to the BUILDING at it, with the street
/// crossings around it following: the catalog holds the single addresses and the
/// crossings as records of their own, so a dense block answers at its own
/// granularity rather than at the city's.
#[tokio::test]
async fn a_position_on_a_block_resolves_to_the_address_then_the_crossings() {
    let emulator = Emulator::new();
    // A coordinate on the block the catalog holds the addresses and crossings of.
    let on_the_block = [-104.990_07, 39.739_24];
    let body = emulator
        .post_ok(
            "block",
            REVERSE_GEOCODE,
            &json!({"QueryPosition": on_the_block, "MaxResults": 5}),
        )
        .await;
    let kinds = place_types(&body);
    assert_eq!(
        kinds.first().map(String::as_str),
        Some(POINT_ADDRESS),
        "case block: expected the address at the position to lead, got {:?}",
        titles(&body)
    );
    assert!(
        kinds.iter().any(|kind| kind == INTERSECTION),
        "case block: expected the crossings around the address in the answer, got {:?}",
        titles(&body)
    );
    // The address at the position is nought metres from it — the point is inside
    // the extent it covers — and the crossings standing a street away report the
    // metres between them, nearest first.
    let distances: Vec<i64> = items(&body).iter().map(distance).collect();
    assert_eq!(
        distances.first(),
        Some(&0),
        "case block: the address at the position is nought metres from it, got \
         {distances:?}"
    );
    assert!(
        distances.windows(2).all(|pair| pair[0] <= pair[1]),
        "case block: expected the results nearest first, got {distances:?}"
    );
}

/// One row of the chain table: a chain the catalog holds branches of, the identifier
/// it is reported under, and a position a branch stands near.
struct ChainQuery {
    case: &'static str,
    /// `BusinessChain$Name`, as the catalog holds it.
    name: &'static str,
    /// `BusinessChain$Id`: the name with the space between its words written as
    /// `_`, so a one-word chain's id is its name.
    id: &'static str,
    /// `[longitude, latitude]` a branch stands near.
    near: [f64; 2],
    radius: i64,
}

/// A chain-filtered search around a position answers with the chain's BRANCHES, and
/// each one reports the chain under both the name the catalog holds and the
/// identifier derived from it — which is also the identifier a filter may name.
///
/// The rows differ along how many words the chain's name has (so the derived id
/// differs from the name for some and not for others) and along which city the
/// branches stand in.
#[tokio::test]
async fn a_chain_filtered_search_answers_with_the_chains_branches() {
    let rows = [
        ChainQuery {
            case: "one-word-chain",
            name: "Chevron",
            id: "Chevron",
            near: [-122.674_87, 45.522_84],
            radius: 4_000,
        },
        ChainQuery {
            case: "three-word-chain",
            name: "24 Hour Fitness",
            id: "24_Hour_Fitness",
            near: [-118.302_70, 34.061_70],
            radius: 4_000,
        },
        ChainQuery {
            case: "three-word-chain-other-branch",
            name: "24 Hour Fitness",
            id: "24_Hour_Fitness",
            near: [-118.258_30, 34.049_60],
            radius: 4_000,
        },
        ChainQuery {
            case: "two-word-chain",
            name: "Compass Coffee",
            id: "Compass_Coffee",
            near: [-77.021_10, 38.902_50],
            radius: 4_000,
        },
        ChainQuery {
            case: "single-brand-chain",
            name: "Starbucks",
            id: "Starbucks",
            near: [-122.340_81, 47.608_85],
            radius: 4_000,
        },
    ];

    let emulator = Emulator::new();
    for row in rows {
        // Both spellings of the chain select it: the name the catalog holds and the
        // identifier a result hands out beside it.
        for (spelling, filter) in [("by-name", row.name), ("by-id", row.id)] {
            let case = format!("{}-{spelling}", row.case);
            let body = emulator
                .post_ok(
                    &case,
                    SEARCH_NEARBY,
                    &json!({
                        "QueryPosition": [row.near[0], row.near[1]],
                        "QueryRadius": row.radius,
                        "Filter": {"IncludeBusinessChains": [filter]},
                    }),
                )
                .await;
            let found = items(&body);
            assert!(
                !found.is_empty(),
                "case {case}: expected the branches of {:?} near {:?}, got no items",
                row.name,
                row.near
            );
            for item in &found {
                let chains = item
                    .get("BusinessChains")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                assert!(
                    chains
                        .iter()
                        .any(|chain| text(chain, "Name") == row.name
                            && text(chain, "Id") == row.id),
                    "case {case}: expected every branch to report {:?} as ({:?}, {:?}), \
                     got {chains:?}",
                    row.name,
                    row.name,
                    row.id
                );
                assert_eq!(
                    text(item, "PlaceType"),
                    POINT_OF_INTEREST,
                    "case {case}: a chain's branch is a point of interest, got {:?}",
                    text(item, "Title")
                );
                assert!(
                    item.get("Categories").is_some()
                        && !text(&address(item), "Label").is_empty(),
                    "case {case}: expected the branch's categories and address, \
                     got {item:?}"
                );
            }
        }
    }
}
