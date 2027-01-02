Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: e29071ff6ee15d37b4c830aa2cd2af4e811a6483

# xray: GetServiceGraph never reports a node for a service whose segment PutTraceSegments just accepted

> _Note: this issue was identified against the code base at commit `e29071ff6ee15d37b4c830aa2cd2af4e811a6483`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
ONE net-new root cause in the X-Ray service (the failing check carries SERVICES = ['xray']). The xray service is bootstrapped and answering (204/205 xray checks pass in this run), so this is a fidelity defect, not a bootstrap gap. The failing check is reported by the suite as `Check timed out after 60.0s`: it polls GetServiceGraph with its own 900 s budget, so the condition the emulator never satisfied is what the poll was waiting for and the harness ceiling is merely where it was cut off. The check is not marked ALREADY FILED or OWNED in this replay report.

RELATED, NOT COVERING (named as required): 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md describes the same shape of defect as its Cause 1 and even lists this check id, but it was filed against a different corpus (Issue-Corpus: simparity-behavioral-ga-prod-v1) and the replay report does not mark this check as OWNED by it, so it is re-filed here against the current corpus rather than assumed covered. 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers the trace-segment-destination singleton (Status stuck PENDING); that is not the cause here, because the destination pin the check performs before its probe is the same helper used by xray checks that pass in this run, so the pin settled and the unmet poll condition is graph CONTENT. 20261229T140602Z-xray-gettracesummaries-does-not-page-by-time-window.md and 20261227T173253Z-xray-2-net-new-causes-getinsightsummaries-refuses-a.md name other operations entirely.

Cause 1 of 1: GetServiceGraph never derives a service-graph node for a service whose segment PutTraceSegments has just accepted, so the service map stays blind to ingested segments.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetServiceGraph as POST /ServiceGraph, success 200, required StartTime/EndTime, optional GroupName/GroupARN/NextToken, output {StartTime, EndTime, Services -> ServiceList of Service{Name, Names, Type, State, Edges, SummaryStatistics, ...}, ContainsOldGroupVersions, NextToken}, paginated by NextToken over Services; its only modeled errors are InvalidRequestException (400) and ThrottledException (429) — there is no 'empty graph' error, so absence is indistinguishable from 'no traffic'. PutTraceSegments is POST /TraceSegments returning UnprocessedTraceSegments (empty = every document accepted); PutTelemetryRecords is POST /TelemetryRecords returning an empty body with 200. Recorded behavior (the check states a real-AWS replay): a segment accepted by PutTraceSegments makes its `name` appear in GetServiceGraph for any window containing the segment — as a node's Name or as an entry of some node's Names alias list — while a host that only called PutTelemetryRecords (EC2InstanceId/Hostname/ResourceARN) never becomes a node, because the telemetry and trace pipelines are separate.
Emulator: PutTraceSegments accepted the segment (UnprocessedTraceSegments == [], asserted before the poll) and PutTelemetryRecords answered HTTP 200, but a fully paginated GetServiceGraph walk over [now-600 s, now+300 s] never contains the traced segment's `name`; the check is cut off inside that poll at the replay ceiling. The absence half of the contrast (the telemetry-only hostname must never become a node) is therefore never reachable at all.
Why: the service map is the primary aggregate read of X-Ray. A client that submits segments and then reads GetServiceGraph to discover topology, latency and fault statistics sees a graph that does not contain its own services, so console service maps, dependency discovery and every alarm or diagnosis built on the map are blind; and because no modeled error distinguishes the two, a client cannot tell 'no traffic in this window' from 'the graph is never derived'.
Fix: derive the service-graph projection from the stored segment documents — nodes keyed by segment `name` with Names/Type/State/Edges/SummaryStatistics, filtered by the requested time window and paginated by NextToken — in the GetServiceGraph handler and the segment/service index it reads, keeping the telemetry pipeline (PutTelemetryRecords) out of that projection so a telemetry-only host never becomes a node (services/service-com-amazonaws-xray-awsxray, the get_service_graph operation handler plus the trace/segment state).
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
Check xray.telemetry-only-host-absent-from-service-graph — suite verdict `mismatch`, Error: 'Check timed out after 60.0s'.
The check first asserts the positive half is real: put_trace_segments(TraceSegmentDocuments=[json.dumps({id: <16 hex>, name: 'sim2real-behav-xray-traced-<6 hex>', trace_id: '1-<8 hex>-<24 hex>', start_time: now-1.5, end_time: now, http: {request: {method: 'GET', url: 'https://example.invalid/traced'}, response: {status: 200}}})]) must return UnprocessedTraceSegments == [] (it did), and put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='sim2real-behav-xray-telonly-<6 hex>', ResourceARN='*', TelemetryRecords=[{Timestamp, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}]) must answer HTTPStatusCode 200 (it did).
It then enters _poll_until(lambda: _graph_names(xr, now-600, time.time()+300), lambda names: traced_name in names, timeout_s=900, interval_s=15, description='the traced service present in the service graph'), where _graph_names pages get_service_graph(StartTime, EndTime[, NextToken]) up to 30 pages and collects every Services[*].Name plus every entry of Services[*].Names.
Expected (real AWS): the traced node name present in that window; the telemetry-only hostname never present, including across a 240 s re-check grace.
Observed: the traced name never appears in any page, so the poll never satisfies and the check is cut off at the harness ceiling inside it. Both preconditions passed, so the failure is located at the graph projection, not at ingestion: the emulator accepted the segment and then served a graph that does not contain it. Note the per-run values above (hex ids, generated names, the instance id, timestamps) are template fill, not requirements — the requirement is that an accepted segment's `name` becomes a graph node and a telemetry-only host does not.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and the xray service answers (204/205 xray checks pass).
2. Call xray.get_trace_segment_destination() and, if needed, xray.update_trace_segment_destination(Destination='XRay'); wait until it reads Destination 'XRay' / Status 'ACTIVE'.
3. Call xray.put_trace_segments(TraceSegmentDocuments=[json of one segment {id: <16 hex>, name: 'svc-probe', trace_id: '1-<8 hex>-<24 hex>', start_time: now-1.5, end_time: now, http: {request: {method: 'GET', url: 'https://example.invalid/traced'}, response: {status: 200}}}]) and observe UnprocessedTraceSegments == [].
4. Call xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='telonly-probe', ResourceARN='*', TelemetryRecords=[{Timestamp: now, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}]) and observe HTTP 200.
5. Page xray.get_service_graph(StartTime=now-600s, EndTime=now+300s), following NextToken, and collect every Services[*].Name and Services[*].Names[*] — observe 'svc-probe' is never present (expected: a node for it within the window), so the follow-on requirement that 'telonly-probe' is absent cannot even be measured.
6. Re-replay the check id in trace_ids to confirm the fix.
