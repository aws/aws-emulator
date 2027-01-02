// SPDX-License-Identifier: CC0-1.0

//! The pricing TIER a waypoint-optimization query is charged in, reported in the
//! `PricingBucket` the model binds to the `x-amz-geo-pricing-bucket` response header
//! (`smithy_query(query="operation",operation="OptimizeWaypoints")`: `PricingBucket` ->
//! `String`, `@required`, `@httpHeader("x-amz-geo-pricing-bucket")`, "the pricing bucket for
//! which the query is charged at").
//!
//! The tier is a property of the QUERY, so it is read off the feature set the request asked
//! for: a request that asks this operation to SCHEDULE the journey — by constraining when
//! and how its stops are visited, or by planning around the driver's working time — is
//! charged in the service's premium tier, and a request that asks only for an ORDER over the
//! stops is charged in the tier this operation's plain queries cost. Nothing the answer
//! turned out to contain moves it.
//!
//! The table spans what that rule generalises over: which scheduling member carries the
//! feature (the visit constraints a waypoint declares, the same members on the destination's
//! own option block, and each member of the driver block), where it sits (a stop, the
//! destination, the journey), and — on the other side of the rule — the request shapes that
//! are NOT scheduling features (the stop count, the travel mode and its vehicle profile,
//! clustering, traffic usage and the departure time).

use serde_json::{json, Value};

use crate::routing::{post, routes_service, OPTIMIZE};

/// Three positions on this service's network, near enough one another to be routed.
const FROM: [f64; 2] = [-123.1, 49.28];
const VIA: [f64; 2] = [-123.11, 49.27];
const TO: [f64; 2] = [-123.12, 49.26];

/// A work-rest schedule every rule of `Driver.RestCycles` admits, so a row carrying it is
/// answered rather than refused (the rules themselves are `rest_cycle_rules`'s subject).
fn legal_rest_cycles() -> Value {
    json!({
        "LongCycle": { "RestDuration": 39_600, "WorkDuration": 36_000 },
        "ShortCycle": { "RestDuration": 900, "WorkDuration": 1_800 },
    })
}

/// A plain order over `stops`, to hang one feature at a time off.
fn order_over(stops: Value) -> Value {
    json!({ "Origin": FROM, "Destination": TO, "Waypoints": stops })
}

/// One row: the case, whether the request asks for a scheduling feature, and the request.
type Row = (&'static str, bool, Value);

fn rows() -> Vec<Row> {
    vec![
        // --- asks for an order only: this operation's own tier -------------------------
        ("an order between an origin and a destination", false, json!({ "Origin": FROM, "Destination": TO })),
        (
            "an order over unconstrained stops",
            false,
            order_over(json!([{ "Position": VIA }, { "Position": [-123.105, 49.275] }])),
        ),
        (
            "an order for a truck carrying a vehicle profile",
            // A vehicle profile is not a scheduling feature: recorded behavior charges a
            // truck route stating its travel-mode options in the route operation's own base
            // tier (asserted by `response_detail`), so stating one here asks for no
            // higher tier either.
            false,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "TravelMode": "Truck",
                "TravelModeOptions": { "Truck": { "GrossWeight": 7000, "Height": 400 } },
            }),
        ),
        (
            "an order over stops clustered by driving distance",
            false,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "Waypoints": [{ "Position": VIA }, { "Position": [-123.105, 49.275] }],
                "Clustering": {
                    "Algorithm": "DrivingDistance",
                    "DrivingDistanceOptions": { "DrivingDistance": 500 },
                },
            }),
        ),
        (
            "an order departing at a stated time, ignoring traffic",
            false,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "DepartureTime": "2024-03-04T08:00:00Z",
                "Traffic": { "Usage": "IgnoreTrafficData" },
                "OptimizeSequencingFor": "ShortestRoute",
            }),
        ),
        // --- asks for a schedule: the premium tier -------------------------------------
        (
            "a stop that reserves service time",
            true,
            order_over(json!([{ "Position": VIA, "ServiceDuration": 300 }])),
        ),
        (
            "a stop with an appointment to keep",
            true,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "DepartureTime": "2024-03-04T08:00:00Z",
                "Waypoints": [{
                    "Position": VIA,
                    "AppointmentTime": "2024-03-04T09:00:00Z",
                    "ServiceDuration": 600,
                }],
            }),
        ),
        (
            "a stop to be reached on a given side of the street",
            true,
            order_over(json!([{ "Position": VIA, "SideOfStreet": { "Position": VIA } }])),
        ),
        (
            "a stop to be approached on a given heading",
            true,
            order_over(json!([{ "Position": VIA, "Heading": 90.0 }])),
        ),
        (
            "a stop ordered before another",
            true,
            order_over(json!([
                { "Position": VIA, "Before": [1] },
                { "Position": [-123.105, 49.275] },
            ])),
        ),
        (
            "a destination that reserves service time",
            true,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "Waypoints": [{ "Position": VIA }],
                "DestinationOptions": { "ServiceDuration": 900 },
            }),
        ),
        (
            "a destination to be approached on a given heading",
            true,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "Waypoints": [{ "Position": VIA }],
                "DestinationOptions": { "Heading": 180.0 },
            }),
        ),
        (
            "a driver working to a work-rest schedule",
            true,
            json!({ "Origin": FROM, "Destination": TO, "Driver": { "RestCycles": legal_rest_cycles() } }),
        ),
        (
            "a driver whose time at a stop counts as rest",
            true,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "Waypoints": [{ "Position": VIA }],
                "Driver": { "TreatServiceTimeAs": "Rest" },
            }),
        ),
        (
            "a driver working to a schedule over constrained stops",
            true,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "Waypoints": [{ "Position": VIA, "ServiceDuration": 300 }],
                "Driver": {
                    "RestCycles": legal_rest_cycles(),
                    "TreatServiceTimeAs": "Work",
                },
            }),
        ),
    ]
}

/// The tier follows the features the request asked for, whatever else the request varies.
#[tokio::test]
async fn the_charged_tier_follows_the_scheduling_features_the_request_asks_for() {
    let router = routes_service();
    // The operation's own tier is read from the state struct rather than restated here, so
    // this test cannot assert a stale literal for it.
    let state =
        service_com_amazonaws_georoutes_routesservice::ComAmazonawsGeoroutesRoutesserviceState::default();
    let plain = state.pricing_bucket("OptimizeWaypoints");
    let premium = service_com_amazonaws_georoutes_routesservice::state::PRICING_BUCKET_PREMIUM;
    assert_ne!(
        plain.as_str(),
        premium,
        "the premium tier and this operation's plain tier must be different tiers, got {plain:?} for both"
    );

    for (case, schedules, body) in rows() {
        let (status, answer, bucket) = post(&router, OPTIMIZE, &body).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status} with {answer:?}");
        let expected = if schedules { premium } else { plain.as_str() };
        assert_eq!(
            bucket.as_deref(),
            Some(expected),
            "case {case:?}: expected the query to be charged in the {expected:?} tier, got {bucket:?}"
        );
        assert!(
            answer["PricingBucket"].is_null(),
            "case {case:?}: PricingBucket is header-bound, so the body must not repeat it, got {:?}",
            answer["PricingBucket"]
        );
    }
}

/// The tier is read off the REQUEST, so it does not depend on what the answer turned out to
/// contain: a schedule the journey never owes a rest under is charged the same as one it
/// does, and a stop whose own constraint the order could not keep does not make the query
/// cheaper.
#[tokio::test]
async fn the_charged_tier_does_not_depend_on_what_the_answer_contains() {
    let router = routes_service();
    let premium = service_com_amazonaws_georoutes_routesservice::state::PRICING_BUCKET_PREMIUM;

    // A schedule whose first work phase is far longer than this short journey, so the
    // answer owes no rest at all, and one the journey does owe rest under.
    let cases: [(&str, bool, Value); 3] = [
        (
            "a schedule the journey never rests under",
            false,
            json!({ "Origin": FROM, "Destination": TO, "Driver": { "RestCycles": legal_rest_cycles() } }),
        ),
        (
            // A short work phase every hop of this journey outlasts, so a rest falls due on
            // the way; `ShortCycle.WorkDuration` carries no floor of its own.
            "a schedule the journey rests under",
            true,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "Driver": {
                    "RestCycles": {
                        "LongCycle": { "RestDuration": 39_600, "WorkDuration": 36_000 },
                        "ShortCycle": { "RestDuration": 300, "WorkDuration": 60 },
                    }
                },
            }),
        ),
        (
            "an appointment the order cannot keep",
            false,
            json!({
                "Origin": FROM,
                "Destination": TO,
                "DepartureTime": "2024-03-04T08:00:00Z",
                "Waypoints": [{
                    "Position": VIA,
                    "AppointmentTime": "2024-03-04T07:00:00Z",
                    "ServiceDuration": 600,
                }],
            }),
        ),
    ];

    for (case, expect_rest, body) in cases {
        let (status, answer, bucket) = post(&router, OPTIMIZE, &body).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status} with {answer:?}");
        assert_eq!(
            bucket.as_deref(),
            Some(premium),
            "case {case:?}: expected the query to be charged in the {premium:?} tier, got {bucket:?}"
        );
        let rested = answer["TimeBreakdown"]["RestDuration"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected TimeBreakdown.RestDuration, got {answer:?}")
        });
        assert_eq!(
            rested > 0,
            expect_rest,
            "case {case:?}: expected a rest duration {} zero, got {rested}",
            if expect_rest { "above" } else { "of" }
        );
    }
}
