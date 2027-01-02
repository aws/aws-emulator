Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected geo-routes-optimize-waypoints-short-cycle-work-duration-bounds
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Arrival.Place.Position[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Departure.Place.OriginalPosition[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Departure.Place.Position[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Summary.Overview.BestCaseDuration
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Summary.Overview.Distance
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Summary.Overview.Duration
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Summary.TravelOnly.BestCaseDuration
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Summary.TravelOnly.Duration
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.TravelSteps[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.TravelSteps[*].Distance
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.TravelSteps[*].Duration
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.TravelSteps[*].GeometryOffset
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.TravelSteps[*].TurnStepDetails
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.TravelSteps[*].Type
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].MajorRoadLabels[*].RoadName.Language
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].MajorRoadLabels[*].RoadName.Value
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].MajorRoadLabels[*].RouteNumber
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Summary.Distance
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Summary.Duration
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Connections[*].Distance
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Connections[*].TravelDuration
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Distance
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Duration
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.TimeBreakdown.TravelDuration
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# geo-routes route metrics and PricingBucket are not derived from the road network

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CalculateRoutes

## Description
This issue carries THREE causes (Cause 1 of 3, Cause 2 of 3, Cause 3 of 3), all in service geo-routes, all reported by replay_wire_corpus against trace set simparity-wire-aws-v1 with stub_path "" and owned_by [] — replay lists no owning issue on any of them. The OPEN issue 20261227T120219Z-geo-routes-waypoint-sequencing-and-road-snap-matches.md owns the OptimizeWaypoints Connections ORDER clusters and the SnapToRoads match clusters (replay names it as owned_by on those), but it is not listed on these three and it does not cover them: Cause 2 and 3 are about the per-connection and total DISTANCE/DURATION values and the PricingBucket header on chains whose order already matches, and Cause 1 is CalculateRoutes, an operation that issue does not name. The other OPEN issue (20261212T053159Z, CalculateIsolines SnappedOrigin) is unrelated. All three are HTTP 200 -> 200, so no status, error code or error message participates in any cause.

=== Cause 1 of 3: CalculateRoutes returns leg distances, durations and travel steps that are not the recorded road-network route — fixture geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected, step task#1 ===
AWS: Smithy com.amazonaws.georoutes#CalculateRoutes (POST /v2/routes, 200 [defaulted], readonly; input Origin/Destination -> Position @required @length 2..2 @sensitive, Waypoints, TravelMode, TravelModeOptions, OptimizeRoutingFor, LegGeometryFormat, TravelStepType, SpanAdditionalFeatures; output Routes @required, Notices @required, LegGeometryFormat @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500). A Route's VehicleLegDetails carries Summary.Overview and Summary.TravelOnly (Distance/Duration/BestCaseDuration), an ordered TravelSteps list (each with Distance, Duration, GeometryOffset, Type and the per-type step details) and the Departure/Arrival Place positions, and Route.Summary aggregates the legs. The requirements are value-independent and structural-plus-metric: each leg's Summary must be the sum of the steps the service actually produced for that leg, each TravelStep must describe one manoeuvre of the chosen path (its Type being the manoeuvre the geometry performs at that offset, its GeometryOffset indexing the leg geometry), the step list must be the one that walks the road network from the snapped departure to the snapped arrival, and Route.Summary.Distance/Duration must aggregate the legs. The Place positions must be the network match of the requested Origin/Destination, with OriginalPosition echoing the request.
Emulator: for the same request the emulator returns a different route entirely — different leg total ("$.Routes[0].Legs[0].VehicleLegDetails.Summary.Overview.Distance: value_mismatch (expected 2739, got 2276)", "...Overview.Duration: expected 358, got 410", with TravelOnly.Duration and BestCaseDuration diverging identically), a different step decomposition ("TravelSteps[0].Distance: expected 482, got 1376", "TravelSteps[1].Type: expected 'Continue', got 'Turn'", "TravelSteps[1].GeometryOffset: expected 14, got 19", and TravelSteps[4]..[8] reported as extra/missing entries), different MajorRoadLabels (RouteNumber and RoadName.Value/Language), a different Route.Summary.Distance/Duration, and departure/arrival Place positions displaced in the 5th-7th decimal. Status 200, member presence and shape are all correct, so this is not a serialization fault: the path the handler computed is a different path. The step types and offsets moving together with the distances indicate the route was generated over the synthetic axis-aligned grid documented in services/service-com-amazonaws-georoutes-routesservice/src/state.rs rather than over the road network the recording was made against — the same root cause family the resolved and open road-network issues describe, here on CalculateRoutes.
Why: the leg summary and the travel steps ARE the product of this operation. A client that shows turn-by-turn directions renders manoeuvres (a Turn where AWS continues) that do not exist, ETAs are off by the whole duration difference, a client that pre-renders geometry indexes the wrong vertices via GeometryOffset, and anything billing or dispatching on Summary.Distance uses a distance for a different path. The divergence is systematic, not jitter: the handler reads no clock and no random source, so the same request always returns the same wrong route.
Fix: the CalculateRoutes path search and its leg/step accounting — the route construction and TravelSteps/Summary derivation in services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_routes.rs over the road graph in services/service-com-amazonaws-georoutes-routesservice/src/state.rs. The serializer needs no change; the correction belongs in the state/model layer so all of this service's operations answer from one consistent network.
Traces: geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#1 (the only member of this cluster; affected_count 1).

=== Cause 2 of 3: OptimizeWaypoints connection distances/durations and the total journey are not the network's, and PricingBucket is the wrong bucket — fixture geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected, step task#1 ===
AWS: Smithy OptimizeWaypoints (POST /v2/optimize-waypoints; output Connections @required, Distance -> DistanceMeters @required @range 0..4294967295, Duration -> DurationSeconds @required, TimeBreakdown @required, OptimizedWaypoints @required, ImpedingWaypoints @required, PricingBucket -> String @required bound to HTTP header x-amz-geo-pricing-bucket). WaypointOptimizationConnection carries the Distance and TravelDuration "from one waypoint to the next waypoint in the sequence". The requirements: each connection's Distance/TravelDuration must be the cost of that hop over the road network for the requested TravelMode, Distance/Duration must aggregate the chain (Duration also counting the service/rest time TimeBreakdown accounts for, whose TravelDuration must equal the summed travel), and PricingBucket must be the bucket AWS charges THIS request to — recorded behavior only for the bucket's derivation: the model documents only "The pricing bucket for which the query is charged at", and the recording shows requests carrying the advanced driver/vehicle option set being charged to the "Premium" bucket.
Emulator: for the same request every hop cost and every total differs, and the header names a different bucket — "$.Connections[0].Distance: value_mismatch (expected 2711, got 976)", "$.Connections[0].TravelDuration: expected 267, got 176", "$.Connections[1].Distance: expected 1122, got 1300", "$.Connections[1].TravelDuration: expected 105, got 234", "$.Distance: expected 3833, got 2276", "$.Duration: expected 672, got 710", "$.TimeBreakdown.TravelDuration: expected 372, got 410", "$headers.x-amz-geo-pricing-bucket: value_mismatch (expected 'Premium', got 'Advanced')". The chain's From/To order matches here (that fault is the other issue's), so what diverges is the cost model and the bucket classification. Hypothesis: the hop costs come from the synthetic grid in src/state.rs rather than the road network, and the pricing bucket is a fixed string rather than a function of the requested feature set.
Why: a dispatcher that plans against these numbers gets per-stop ETAs and a journey length for a tour over a different network, and TimeBreakdown no longer reconciles with the recorded travel time; a client or test asserting the charged bucket from the response header (the member's documented purpose) reads a cheaper bucket than AWS charges, so cost projections built on the emulator understate the real spend.
Fix: the OptimizeWaypoints hop-cost accounting and bucket selection in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs, reading hop costs from the road graph in services/service-com-amazonaws-georoutes-routesservice/src/state.rs, and deriving PricingBucket from the request's feature set instead of a constant.
Traces: geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#1 (cluster representative) and #task#3, geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected#task#1 and #task#3 (affected_count 4).

=== Cause 3 of 3: OptimizeWaypoints reports the wrong PricingBucket even where all computed values match — fixture geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected, step task#1 ===
AWS: same model citations as Cause 2 — OptimizeWaypointsResponse.PricingBucket -> String @required, bound with httpHeader x-amz-geo-pricing-bucket, "The pricing bucket for which the query is charged at". Recorded behavior only: for these requests AWS returns the bucket "Premium". This is a separate replay cluster whose ONLY divergence is the header, which is why it must be re-replayed on its own: the bucket is wrong even on requests whose body the emulator gets entirely right, proving the bucket is not a side-effect of the cost model but its own defect.
Emulator: "$headers.x-amz-geo-pricing-bucket: value_mismatch (expected 'Premium', got 'Advanced')" and nothing else; status 200 and every body member matches.
Why: as in Cause 2 — the header is how a caller attributes cost to a query, and a constant bucket misattributes every advanced-feature request. Because this cluster's body is otherwise clean, a fix to the cost model alone would leave it diverging.
Fix: the PricingBucket selection in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs (and the shared bucket helper in src/state.rs if the other operations share it): classify the request's feature set and emit the bucket AWS charges for it, rather than a fixed string.
Traces: geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#1 (cluster representative) and geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#5 (affected_count 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: emulator_up true, bootstrap_signal false, 35 fixtures replayed, 91 steps (29 passed, 62 mismatched, 0 errored, 0 blocked), score_pct 31.9, divergence_count 19. All three clusters are service geo-routes, verdict mismatch, expected 200 / actual 200, stub_path "", owned_by [].

CAUSE 1 — geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#1, CalculateRoutes.
  $.Routes[0].Legs[0].VehicleLegDetails.Summary.Overview.Distance: expected 2739, got 2276
  $.Routes[0].Legs[0].VehicleLegDetails.Summary.Overview.Duration: expected 358, got 410 (same on Overview.BestCaseDuration, TravelOnly.Duration, TravelOnly.BestCaseDuration)
  $.Routes[0].Legs[0].VehicleLegDetails.TravelSteps[0].Distance: expected 482, got 1376; [0].Duration: expected 53, got 248
  $.Routes[0].Legs[0].VehicleLegDetails.TravelSteps[1].Distance: expected 9, got 890; [1].Duration: expected 1, got 160; [1].GeometryOffset: expected 14, got 19; [1].Type: expected 'Continue', got 'Turn'
  $.Routes[0].Legs[0].VehicleLegDetails.TravelSteps[2].Distance: expected 661, got 10; [2].Duration: expected 60, got 2 (…steps [3]..[8] also diverge, including entries present on one side only)
  $.Routes[0].Legs[0].VehicleLegDetails.Departure.Place.Position / OriginalPosition and Arrival.Place.Position: displaced in the 5th-7th decimal
  $.Routes[0].MajorRoadLabels[0].RouteNumber, [1].RoadName.Value, [1].RoadName.Language, $.Routes[0].Summary.Distance, $.Routes[0].Summary.Duration: all value_mismatch
  divergence_key: service=geo-routes|CalculateRoutes|status=200->200|keys=$.Routes[0].Legs[0].VehicleLegDetails.* (Summary, TravelSteps[0..8], Departure/Arrival Place),$.Routes[0].MajorRoadLabels[*],$.Routes[0].Summary.*
  affected (1): geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#1
  Reading: a different step decomposition with different manoeuvre Types and GeometryOffsets, not a rounding or formatting difference — a different path.

CAUSE 2 — geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#1, OptimizeWaypoints.
  $.Connections[0].Distance: expected 2711, got 976;  $.Connections[0].TravelDuration: expected 267, got 176
  $.Connections[1].Distance: expected 1122, got 1300; $.Connections[1].TravelDuration: expected 105, got 234
  $.Distance: expected 3833, got 2276;  $.Duration: expected 672, got 710;  $.TimeBreakdown.TravelDuration: expected 372, got 410
  $headers.x-amz-geo-pricing-bucket: expected 'Premium', got 'Advanced'
  divergence_key: service=geo-routes|OptimizeWaypoints|status=200->200|keys=$.Connections[0].Distance,$.Connections[0].TravelDuration,$.Connections[1].Distance,$.Connections[1].TravelDuration,$.Distance,$.Duration,$.TimeBreakdown.TravelDuration,$headers.x-amz-geo-pricing-bucket
  affected (4): geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#1, #task#3, geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected#task#1, #task#3
  Reading: the visit order matches on these steps; only the hop costs, the totals and the charged bucket diverge.

CAUSE 3 — geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#1, OptimizeWaypoints.
  $headers.x-amz-geo-pricing-bucket: expected 'Premium', got 'Advanced'  (sole divergence; every body member matches)
  divergence_key: service=geo-routes|OptimizeWaypoints|status=200->200|keys=$headers.x-amz-geo-pricing-bucket
  affected (2): geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#1, geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#5
  Reading: the bucket is wrong independently of the cost model, so it is its own cause and needs its own re-replay.

Every distance, duration, offset, coordinate and road label quoted above is the recording's value illustrating the fault; the requirements are that the metrics be the costs of the path actually produced over the road network and that PricingBucket be the bucket the request is charged to.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus, no arguments). Confirm emulator_up true and bootstrap_signal false.
2. Cause 1: replay geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#1 — a POST /v2/routes request for a truck route. Compare Routes[0].Legs[0].VehicleLegDetails.Summary, .TravelSteps[*] (Distance, Duration, GeometryOffset, Type), .Departure/.Arrival Place positions, Routes[0].MajorRoadLabels and Routes[0].Summary against the recorded 200: the whole step decomposition and both summaries differ.
3. Cause 2: replay geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#1 (and #task#3, and the long-cycle-work-duration fixture's #task#1/#task#3) — POST /v2/optimize-waypoints with the driver long-cycle options. The Connections order matches but every Connections[*].Distance/TravelDuration, the top-level Distance/Duration, TimeBreakdown.TravelDuration and the x-amz-geo-pricing-bucket response header diverge.
4. Cause 3: replay geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#1 (and geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#5) — here the body matches entirely and only x-amz-geo-pricing-bucket diverges ('Advanced' instead of 'Premium'), isolating the bucket as its own defect.
5. All three are deterministic (no clock or random source participates). Re-replay ALL THREE representatives to confirm a fix; fixing the cost model alone leaves Cause 3 diverging, and fixing the bucket alone leaves Causes 1 and 2 diverging.

## Resolution: Cause 3 FIXED, Cause 2 part FIXED / part DECLINED, Cause 1 DECLINED

### Cause 3 — FIXED: the charged tier is read off the request's feature set

`PricingBucket` is "the pricing bucket for which the query is charged at", so the tier is a
property of the QUERY: a waypoint-optimization request that asks this operation to SCHEDULE the
journey — by constraining when and how its stops are visited, or by planning around the driver's
working time — is charged in the service's premium tier, and a request that asks only for an ORDER
over the stops is charged in the tier this operation's plain queries cost. The handler already
classified the first of those two scheduling feature sets (the per-stop and per-destination visit
constraints, from the earlier impeding-waypoints report) but not the second, so a request stating a
driver's work-rest schedule was charged as a plain ordering query.
`services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs` now reads
the `Driver` block as part of the same premium feature set, and the tier tokens and the fallback
stay where they were (`src/state.rs`, `pricing_bucket_of_features`). The rule is spanned over a
table in `tests/all/pricing_tier_features.rs`: every scheduling member on either side of the rule,
the request shapes that are not scheduling features (stop count, travel mode and vehicle profile,
clustering, traffic usage, departure time), and the independence of the tier from what the answer
turned out to contain. Both of this cause's units now replay clean, and the header no longer
diverges on Cause 2's units either.

### Causes 1 and 2 (metrics) — DECLINED: the residual values are AWS's road data, not a rule

Every rule these two causes state is implemented and spanned by a test; what is left diverging is
the road network itself, which is AWS's map data and not something this emulator can compute:

* each leg's `Summary` is the sum of the steps that leg produced, each step covers one run of road
  with an offset that indexes the leg geometry, and the steps tile the leg —
  `tests/all/travel_steps.rs` (`the_steps_of_a_leg_tile_it_for_every_shape_of_request`);
* `Route.Summary` aggregates the legs — `tests/all/data_plane.rs`
  (`a_waypoint_stop_is_part_of_the_route_duration`, leg overviews summing to the route duration);
* each connection's `Distance`/`TravelDuration` is the cost of that hop over the network for the
  requested mode, and `Distance`, `Duration` and `TimeBreakdown.TravelDuration` aggregate the chain
  — `tests/all/road_graph_metrics.rs` and `tests/all/routing.rs`;
* a leg `Place.Position` is the network match of the requested position and `OriginalPosition` is
  that position echoed verbatim — `tests/all/response_detail.rs`
  (`a_leg_place_echoes_the_request_and_terminates_the_leg_geometry`), the rule the earlier
  `OriginalPosition` report closed on.

The recording's numbers are the costs of AWS's own roads: the divergence is confined to the part of
each answer the network decides, and the parts the REQUEST decides agree exactly — on Cause 2's
representative the non-travel time of the journey (the rest the stated schedule owes) is identical
on both sides, and only the travel component differs, in step with the per-hop distances. Fitting
those distances would mean deriving AWS's road graph from one recording's totals, which is neither a
rule nor reproducible for any other request. Status, member presence, shape, ordering and every
request-derived value already agree; these keys stay value-only differences on a 200.
