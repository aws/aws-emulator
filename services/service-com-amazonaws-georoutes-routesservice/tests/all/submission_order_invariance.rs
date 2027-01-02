// SPDX-License-Identifier: CC0-1.0

//! The sequence `OptimizeWaypoints` answers is a fact of the JOURNEY, never of the list the
//! request submitted it in.
//!
//! The operation "calculates the optimal order to travel between a set of waypoints to
//! minimize either the travel time or the distance travelled during the journey", so the
//! answer is determined by where the stops ARE and what the request asks to minimise. Two
//! requests that submit the same stops in a different order describe the same journey, so
//! they must be answered with the same visiting sequence — and `Connections`, the chain of
//! consecutive pairs of that sequence, with the same chain.
//!
//! That is not implied by cost alone. A journey can have SEVERAL orders that cost the same,
//! and a search that only ever replaces an order with a CHEAPER one answers with whichever
//! of them it reached first; if it reaches the stops in the order the request listed them,
//! the list decides the answer and submitting the same stops the other way round turns the
//! tour round. Such a journey is exactly where a sequencer can look like it is solving the
//! problem while it is echoing the request, so the rows below carry journeys of both kinds:
//! ones whose cheapest order is the only cheapest one, and ones with more than one.
//!
//! The rows span what the rule generalises over: how many stops there are, whether the
//! journey is pinned at a destination, which objective it is costed for, which travel mode
//! it is costed for, where on the globe it runs, whether its cheapest order is unique, and
//! whether two of its stops sit in one place under different dwell times — stops that only
//! what they state about the clock tells apart.

use serde_json::{json, Value};

use crate::routing::{matrix_costs, post, routes_service, OPTIMIZE};

/// One journey to sequence, and the list order the table states it in.
struct Journey {
    case: &'static str,
    origin: [f64; 2],
    waypoints: &'static [(&'static str, [f64; 2])],
    /// The `ServiceDuration` each waypoint states, by its place in the list above — empty
    /// for a journey whose stops state none. A dwell time is a fact of the stop, so it
    /// travels with the stop when the request lists it elsewhere.
    service_duration_s: &'static [i64],
    destination: Option<[f64; 2]>,
    /// `FastestRoute` or `ShortestRoute`, the two values
    /// `WaypointOptimizationSequencingObjective` declares
    /// (`WAYPOINT_OPTIMIZATION_SEQUENCING_OBJECTIVE_VALUES` in
    /// `src/ops/types/shared_types.rs`).
    objective: &'static str,
    travel_mode: &'static str,
}

/// The journeys the rule is checked over.
///
/// The first three are laid out so that more than one order of their stops costs the
/// cheapest — two of them symmetrically about their origin, the third by putting two stops
/// in one place — and the other two have a single cheapest order. The test below asserts
/// the table carries both kinds rather than taking this comment's word for it.
const JOURNEYS: &[Journey] = &[
    Journey {
        case: "two stops the same distance either side of the origin",
        origin: [-122.34000, 47.60000],
        waypoints: &[
            ("north", [-122.34000, 47.61000]),
            ("south", [-122.34000, 47.59000]),
        ],
        service_duration_s: &[],
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "two stops either side of the origin, pinned at a destination beyond both",
        origin: [2.30000, 48.86000],
        waypoints: &[("west", [2.28000, 48.86000]), ("east", [2.32000, 48.86000])],
        service_duration_s: &[],
        destination: Some([2.30000, 48.88000]),
        objective: "ShortestRoute",
        travel_mode: "Truck",
    },
    Journey {
        case: "two stops at one place, one dwelling longer than the other",
        origin: [-104.99000, 39.74000],
        waypoints: &[
            ("delivery", [-104.98000, 39.75000]),
            ("collection", [-104.98000, 39.75000]),
        ],
        service_duration_s: &[300, 900],
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "three stops further and further out, submitted nearest first",
        origin: [139.69170, 35.68950],
        waypoints: &[
            ("first", [139.69570, 35.69150]),
            ("second", [139.70170, 35.69550]),
            ("third", [139.71170, 35.70150]),
        ],
        service_duration_s: &[],
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "three stops scattered in the southern hemisphere, on foot",
        origin: [151.20930, -33.86880],
        waypoints: &[
            ("quay", [151.21080, -33.86150]),
            ("park", [151.21470, -33.87210]),
            ("town-hall", [151.20680, -33.87320]),
        ],
        service_duration_s: &[],
        destination: None,
        objective: "ShortestRoute",
        travel_mode: "Pedestrian",
    },
];

/// Every order the same stops can be submitted in is answered with the same visiting
/// sequence, and that sequence is a cheapest order of them.
#[tokio::test]
async fn the_same_stops_submitted_in_any_order_are_answered_with_one_sequence() {
    let router = routes_service();
    // The table must carry a journey with more than one cheapest order and one with a single
    // cheapest order, or the rule is only checked where cost alone already pins the answer.
    let (mut with_ties, mut without_ties) = (0, 0);

    for journey in JOURNEYS {
        let case = journey.case;
        let hops = hop_costs(&router, journey).await;
        let shortest = journey.objective == "ShortestRoute";
        let last = journey.waypoints.len() + 1;
        // What visiting the waypoints in `order` (indexes into the table's list) costs in the
        // currency the objective names: the hops from the origin through them and on to the
        // destination where the journey pins one.
        let cost_of = |order: &[usize]| -> i64 {
            let mut total = 0;
            let mut from = 0;
            for stop in order.iter().map(|waypoint| waypoint + 1) {
                let (distance, duration) = hops[from][stop];
                total += if shortest { distance } else { duration };
                from = stop;
            }
            if journey.destination.is_some() {
                let (distance, duration) = hops[from][last];
                total += if shortest { distance } else { duration };
            }
            total
        };

        let orders = permutations(journey.waypoints.len());
        let cheapest = orders
            .iter()
            .map(|order| cost_of(order))
            .min()
            .unwrap_or_default();
        let cheapest_count = orders
            .iter()
            .filter(|order| cost_of(order) == cheapest)
            .count();
        if cheapest_count > 1 {
            with_ties += 1;
        } else {
            without_ties += 1;
        }

        let mut answered: Option<(Vec<usize>, Vec<String>)> = None;
        for submitted in &orders {
            let answer = optimize(&router, journey, submitted).await;
            let sequence = visited(&answer, case);
            let emitted: Vec<String> = sequence
                .iter()
                .filter(|id| journey.waypoints.iter().any(|(stop, _)| stop == id))
                .cloned()
                .collect();
            let order = waypoint_order(journey, &emitted, case);

            assert_eq!(
                order.len(),
                journey.waypoints.len(),
                "case {case:?}: submitted as {:?}, the sequence visits every stop of the journey \
                 exactly once, got {emitted:?}",
                ids(journey, submitted)
            );
            assert_eq!(
                cost_of(&order),
                cheapest,
                "case {case:?}: submitted as {:?}, {cheapest} is what a cheapest order of these \
                 stops costs in {}, and the answer {emitted:?} costs {}",
                ids(journey, submitted),
                journey.objective,
                cost_of(&order)
            );
            // The chain the answer carries walks that same sequence, stop by stop.
            let connections = connections(&answer, case);
            assert_eq!(
                connections.len(),
                sequence.len() - 1,
                "case {case:?}: submitted as {:?}, a connection joins each stop of the sequence \
                 to the next, got {connections:?} for {sequence:?}",
                ids(journey, submitted)
            );
            for (index, connection) in connections.iter().enumerate() {
                assert_eq!(
                    (
                        connection["From"].as_str().unwrap_or_default(),
                        connection["To"].as_str().unwrap_or_default()
                    ),
                    (sequence[index].as_str(), sequence[index + 1].as_str()),
                    "case {case:?}: submitted as {:?}, connection {index} joins the stops the \
                     sequence visits at {index} and {}, got {connection:?}",
                    ids(journey, submitted),
                    index + 1
                );
            }

            match &answered {
                None => answered = Some((order, emitted)),
                Some((first_order, first)) => assert_eq!(
                    (&order, &emitted),
                    (first_order, first),
                    "case {case:?}: the same stops submitted as {:?} describe the same journey as \
                     submitted as {:?}, so the sequence answered must be the same one; this \
                     journey has {cheapest_count} order(s) costing the cheapest {cheapest}",
                    ids(journey, submitted),
                    ids(journey, &orders[0])
                ),
            }
        }
    }

    assert!(
        with_ties > 0 && without_ties > 0,
        "the table must carry a journey with more than one cheapest order and one with a single \
         cheapest order, got {with_ties} with ties and {without_ties} without"
    );
}

/// Post `journey` to `OptimizeWaypoints` with its waypoints submitted in `submitted` order,
/// and return the parsed answer.
async fn optimize(
    router: &smithy_server_runtime::MultiServiceRouter,
    journey: &Journey,
    submitted: &[usize],
) -> Value {
    let mut body = json!({
        "Origin": journey.origin,
        "Waypoints": submitted
            .iter()
            .map(|index| {
                let (id, position) = journey.waypoints[*index];
                let mut waypoint = json!({ "Id": id, "Position": position });
                if let Some(seconds) = journey.service_duration_s.get(*index) {
                    waypoint["ServiceDuration"] = json!(seconds);
                }
                waypoint
            })
            .collect::<Vec<Value>>(),
        "OptimizeSequencingFor": journey.objective,
        "TravelMode": journey.travel_mode,
        "OriginOptions": { "Id": "Origin" },
    });
    if let Some(destination) = journey.destination {
        body["Destination"] = json!(destination);
        body["DestinationOptions"] = json!({ "Id": "Destination" });
    }
    let (status, answer, _) = post(router, OPTIMIZE, &body).await;
    assert_eq!(
        status, 200,
        "case {:?}: submitted as {:?}, expected 200, got {status} with {answer:?}",
        journey.case,
        ids(journey, submitted)
    );
    answer
}

/// What every hop of `journey` costs on the road network, from this service's own
/// `CalculateRouteMatrix` under the same travel mode and objective: `[from][to]` is the
/// distance in metres and the duration in seconds. Stop 0 is the origin, `1..` the
/// waypoints as the TABLE lists them and the last stop the destination where the journey
/// pins one.
async fn hop_costs(
    router: &smithy_server_runtime::MultiServiceRouter,
    journey: &Journey,
) -> Vec<Vec<(i64, i64)>> {
    let positions: Vec<[f64; 2]> = std::iter::once(journey.origin)
        .chain(journey.waypoints.iter().map(|(_, position)| *position))
        .chain(journey.destination)
        .collect();
    matrix_costs(
        router,
        &positions,
        journey.travel_mode,
        journey.objective,
        journey.case,
    )
    .await
}

/// The ids of the stops the answer says the journey visits, in visiting order.
fn visited(answer: &Value, case: &str) -> Vec<String> {
    answer["OptimizedWaypoints"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: OptimizedWaypoints is required, got {answer:?}"))
        .iter()
        .map(|waypoint| {
            waypoint["Id"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an optimized waypoint carries an Id, got {waypoint:?}")
                })
                .to_string()
        })
        .collect()
}

/// The answer's connections, in order.
fn connections(answer: &Value, case: &str) -> Vec<Value> {
    answer["Connections"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: Connections is required, got {answer:?}"))
        .clone()
}

/// The ids of `journey`'s waypoints, in the order `order` lists them.
fn ids(journey: &Journey, order: &[usize]) -> Vec<&'static str> {
    order
        .iter()
        .map(|index| journey.waypoints[*index].0)
        .collect()
}

/// `visited`, as indexes into the waypoints the TABLE lists — the one frame in which the
/// answers to differently submitted requests can be compared and costed.
fn waypoint_order(journey: &Journey, visited: &[String], case: &str) -> Vec<usize> {
    visited
        .iter()
        .map(|id| {
            journey
                .waypoints
                .iter()
                .position(|(stop, _)| stop == id)
                .unwrap_or_else(|| panic!("case {case:?}: {id:?} is not a stop of this journey"))
        })
        .collect()
}

/// Every order of `count` waypoints, as indexes into the list.
///
/// The table above carries at most three waypoints, so this enumerates at most six orders.
fn permutations(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![Vec::new()];
    }
    let mut orders = Vec::new();
    for first in 0..count {
        for rest in permutations(count - 1) {
            let mut order = vec![first];
            order.extend(
                rest.into_iter()
                    .map(|index| if index >= first { index + 1 } else { index }),
            );
            orders.push(order);
        }
    }
    orders
}
