Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-optimize-waypoints-basic-success
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-optimize-waypoints-basic-success geo-routes-optimize-waypoints-duplicate-ids-rejected
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Connections[*].From
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Connections[*].To
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 994cd7e2b6637fa8212fa5d8aa16475fd2d082da

# OptimizeWaypoints emits the waypoint visit sequence in the wrong order, so Connections chain the stops backwards

## Resolution (issue fixer)

Fixed: the visiting sequence is now a fact of the JOURNEY alone. `optimal_order` in
`services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs` walked the
stops in the order the request submitted them, and every comparison in the search replaces the
order it holds only with a strictly cheaper one, so a journey with more than one cheapest order
was answered with whichever the search reached first — the list decided the answer, and submitting
the same stops the other way round turned the tour round. The stops are now walked in the order
their own positions and stated times put them in, so the same stops submitted in any order get the
same sequence and the same `Connections` chain. Pinned by
`tests/all/submission_order_invariance.rs`.

Declined: the recorded PERMUTATION itself. It is not derivable from the requested objective, by the
recording's own numbers. Each recorded leg is a fixed detour over the straight line between its
endpoints — 1631 m over a great-circle 1410.4 m (x1.1564) and 3144 m over 2720.0 m (x1.1559), summing
to exactly the recorded total — so the leg the recording does NOT carry, the origin to the
first-listed stop, is 1316.6 m straight-line and 1522 m at that same factor. The recorded tour
therefore costs 1631 + 3144 = 4775 m against 1522 + 3144 = 4666 m for the order this emulator
answers with, 109 m more, and about 21 s more at the pace the recording's own short leg implies
(5.23 m/s): the recorded order minimises neither the distance travelled nor the travel time over
the geometry it was recorded on. By every symmetric measure of that geometry — straight line
(1316.6 m against 1410.4 m) and the rectilinear distance this service's network forces (1747 m
against 1955 m) — the stop the recording visits second is the NEARER one, so no rule over
`OptimizeSequencingFor` yields the recorded order (which is also exactly the reverse of the
submitted list, on both fixtures of the cluster); reproducing it would mean fitting this recording.
Replay therefore still reports `$.Connections[*].From` / `$.Connections[*].To` on
`geo-routes-optimize-waypoints-basic-success#task#1` and
`geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2`, with every metric, total and header
of those steps replaying clean. What the model does state is satisfied and tested:
`Connections[i].To == Connections[i+1].From`, the chain reproduces `OptimizedWaypoints`, the origin
is first and the destination last where one is given, and the order is cost-minimising over this
service's road network (`tests/all/waypoint_sequencing.rs` against every permutation,
`tests/all/heuristic_sequencing.rs` above the exact-search bound).

> _Note: this issue was identified against the code base at commit `994cd7e2b6637fa8212fa5d8aa16475fd2d082da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OptimizeWaypoints

## Description
This issue carries ONE cause, in service geo-routes, reported by replay_wire_corpus against trace set simparity-wire-aws-v1 with stub_path "" and owned_by [] — replay names no owning issue on it.

It is NOT covered by the open issues: 20261229T143858Z-geo-routes-route-metrics-and-pricingbucket-are-not.md covers the OptimizeWaypoints hop COSTS (Connections[*].Distance/TravelDuration, the totals, TimeBreakdown) and the x-amz-geo-pricing-bucket header on chains whose ORDER already matches — it explicitly records that the visit order matches on its clusters — and it does not cover the ordering fault here, where no distance, duration or header diverges at all and only the From/To chaining does. The two CalculateIsolines issues (20261212T053159Z, 20270101T234356Z) are other operations. The resolved issues about waypoint sequencing (20261220T094047Z, 20261129T220209Z, 20261125T151644Z, …) sit in the resolved folder and a resolved issue never covers a live failure — replay still reports this cluster against the current checkout.

=== Cause 1 of 1: the optimized sequence visits the waypoints in a different order than AWS, so the Connections chain links the wrong pairs — fixture geo-routes-optimize-waypoints-basic-success, step task#1 ===
AWS: Smithy com.amazonaws.georoutes#OptimizeWaypoints (POST /v2/optimize-waypoints, 200 [defaulted], readonly; input Origin -> Position @required @length 2..2, Destination, Waypoints -> WaypointOptimizationWaypointList, OptimizeSequencingFor -> WaypointOptimizationSequencingObjective, TravelMode, Driver, Traffic, Avoid, Clustering, Exclude; output OptimizedWaypoints @required, Connections @required, Distance @required, Duration @required, TimeBreakdown @required, ImpedingWaypoints @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500). Smithy WaypointOptimizationConnection: From -> WaypointId @required @length 1..100 @pattern ^[^,;!]+$ "contains the ID of the starting waypoint in this connection", To -> WaypointId @required "Contains the ID of the ending waypoint in this connection", with Distance/TravelDuration/WaitDuration/RestDuration, the shape documented as "information such as distance and duration from one waypoint to the next waypoint in the sequence"; WaypointOptimizationOptimizedWaypoint carries the Id/Position/DepartureTime of each stop in sequence. The requirement is value-independent: Connections[i].To must equal Connections[i+1].From and the chain must walk the optimized sequence the solver chose for the requested OptimizeSequencingFor objective, starting at the origin and ending at the destination — i.e. the order must be the one that optimizes the stated objective over the road network, not the order the waypoints were submitted in nor any other permutation.
Emulator: for the same request the chain links a different permutation of the same stops, and does so consistently across both connections — "$.Connections[0].To: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].From: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].To: value_mismatch (expected 'space-needle', got 'pioneer-square')". The two stops are transposed: AWS visits the first-named stop then the second, the emulator visits them in the opposite order. Notably NOTHING else diverges in this cluster — no Connections[*].Distance or TravelDuration, no top-level Distance/Duration, no TimeBreakdown and not the pricing-bucket header — so the emulator is internally self-consistent and is simply solving for a different sequence. The identifiers quoted are the waypoint ids this recording submits; the requirement is the chaining, not those names. Hypothesis: the handler emits a sequence derived from the submitted waypoint list (or from straight-line order on the synthetic grid in services/service-com-amazonaws-georoutes-routesservice/src/state.rs) rather than solving the objective over the road network.
Why: the sequence IS the product of this operation — a caller asks it in what order to visit its stops. A dispatcher following the emulator's answer drives the tour in the reverse order of the one AWS prescribes, so every per-stop ETA and DepartureTime is attached to the wrong stop, arrival windows and appointment constraints are evaluated against the wrong leg, and a client that asserts Connections[i].To == Connections[i+1].From against the optimized waypoint list sees a chain that is self-consistent but describes a different tour. The divergence is deterministic: the handler reads no clock and no random source, so the same request always returns the same transposed sequence.
Fix: the sequencing solver in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs — the routine that chooses the visit order and then emits OptimizedWaypoints and the Connections chain — resolving hop costs from the road graph in services/service-com-amazonaws-georoutes-routesservice/src/state.rs so the order optimizes the requested OptimizeSequencingFor objective. The serializer needs no change: the chain it emits is well-formed, it is the order fed into it that is wrong.
Traces: geo-routes-optimize-waypoints-basic-success#task#1 (cluster representative) and geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2 (affected_count 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: emulator_up true, bootstrap_signal false, 35 fixtures replayed, 91 steps (69 passed, 22 mismatched, 0 errored, 0 blocked), score_pct 75.8, divergence_count 8. The cluster is service geo-routes, operation OptimizeWaypoints, verdict mismatch, expected_status 200 / actual_status 200, stub_path "", owned_by [].

CAUSE 1 — geo-routes-optimize-waypoints-basic-success#task#1, OptimizeWaypoints (POST /v2/optimize-waypoints)
  $.Connections[0].To:   value_mismatch (expected 'pioneer-square', got 'space-needle')
  $.Connections[1].From: value_mismatch (expected 'pioneer-square', got 'space-needle')
  $.Connections[1].To:   value_mismatch (expected 'space-needle', got 'pioneer-square')
  divergence_key: service=geo-routes|OptimizeWaypoints|status=200->200|keys=$.Connections[0].To,$.Connections[1].From,$.Connections[1].To
  affected (2): geo-routes-optimize-waypoints-basic-success#task#1, geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2
  Reading: the two intermediate stops are transposed. The chain remains internally consistent (Connections[0].To == Connections[1].From on both sides), and no Distance, TravelDuration, total, TimeBreakdown or x-amz-geo-pricing-bucket value diverges in this cluster — so this is purely the visit ORDER, distinct from the cost/bucket divergences owned by the open issue 20261229T143858Z-geo-routes-route-metrics-and-pricingbucket-are-not.md.

HTTP 200 -> 200: no status, error code or error message diverges, and every @required output member is present. The waypoint ids quoted are the ones this recording submits; nothing per-run (request id, timestamp, generated id) participates, so the cluster is deterministic.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus, no arguments). Confirm emulator_up true and bootstrap_signal false.
2. Replay geo-routes-optimize-waypoints-basic-success#task#1 — a POST /v2/optimize-waypoints request with an origin, a destination and two intermediate waypoints carrying explicit ids.
3. Compare the response's Connections chain (and the OptimizedWaypoints order it must agree with) against the recorded 200: the emulator returns Connections[0].To = 'space-needle' where AWS returns 'pioneer-square', and Connections[1] is transposed to match — the same stops visited in the opposite order.
4. Note that in this cluster no Connections[*].Distance/TravelDuration, no top-level Distance/Duration, no TimeBreakdown member and not the x-amz-geo-pricing-bucket header diverges, which separates this ordering fault from the cost/bucket fault tracked by the open issue 20261229T143858Z-geo-routes-route-metrics-and-pricingbucket-are-not.md.
5. Also replay geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2, the other member of this cluster, which shows the same transposition on the step that follows a rejected duplicate-id request.
6. The divergence is deterministic (no clock or random source participates); re-replay geo-routes-optimize-waypoints-basic-success#task#1 to confirm a fix.
