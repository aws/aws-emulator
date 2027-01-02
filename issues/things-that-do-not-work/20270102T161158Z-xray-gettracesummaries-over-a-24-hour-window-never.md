Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.get-trace-summaries-over-a-24-hour-window-rejected
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.get-trace-summaries-over-a-24-hour-window-rejected|_poll#8|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 042aae23aae365fa6788287cb127baa4043c8749

# xray: GetTraceSummaries over a 24-hour window never serves a just-published trace on its first page — the first page is cut to the clock bucket EndTime falls in

> _Note: this issue was identified against the code base at commit `042aae23aae365fa6788287cb127baa4043c8749`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTraceSummaries

## Description
Cause 1 of 1: GetTraceSummaries answers a WIDE window (here exactly 24 h, the widest window the read serves) with a first page that does not contain a trace PutTraceSegments accepted seconds earlier, so a caller that asks "what does the last day hold" and reads the first page never sees the most recent traces. Failing check: xray.get-trace-summaries-over-a-24-hour-window-rejected.

AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetTraceSummaries with required StartTime/EndTime, optional FilterExpression/NextToken, paginated {inputToken: NextToken, outputToken: NextToken, items: TraceSummaries}, and documents GetTraceSummariesResult$NextToken/TraceSummaries as "the first page contains the most recent results, closest to the end of the time frame", with ApproximateTime "the start time of this page of results". AWS therefore serves the traces nearest EndTime on the FIRST page whatever the width of the requested window: a root segment whose start_time is ~26 s before the requested EndTime is returned by a GetTraceSummaries over a 24-hour range ending just after it, on the first page, with no NextToken walk, exactly as it is by a 15-minute range. The model states no page length and no clock-bucket grid. The operation's modeled errors are InvalidRequestException (400) and ThrottledException (429); a 24 h window is ACCEPTED (200) and only a longer one is refused with InvalidRequestException and the message "Time range cannot be longer than 24 hours" (fixed text naming the 24 h bound; no value from the request).

Emulator: the check publishes one closed root segment (PutTraceSegments returns UnprocessedTraceSegments == []) and then polls GetTraceSummaries with StartTime = EndTime - 24 h, EndTime = now + 1 min, FilterExpression service("<unique name>"), reading the first page. The published trace is never in that page: the check exhausts the harness budget and is reported as "Check timed out after 60.0s" — the poll loop (3 s interval) spun for the full run without the trace ever appearing. The same probe over a minutes-wide window in sibling xray checks does return the trace, so ingest and the service() filter work; only the wide-window answer omits it. Hypothesis (from services/service-com-amazonaws-xray-awsxray/src/state/trace_pages.rs:105 TRACE_PAGE_SECONDS = 3600, :239 page_start(), :284 window_page(), used by services/service-com-amazonaws-xray-awsxray/src/ops/get_trace_summaries.rs:406-418 and the page.start/page.end selection at :467): pages are cut as whole 3600-second buckets of the clock, so page 0 of a multi-bucket window is clipped to [bucket_start(EndTime), EndTime) — for a 24 h window ending at now+1 min that stretch is only the elapsed part of the CURRENT clock hour, and a trace recorded moments before EndTime but in the PREVIOUS clock hour (which is what happens as soon as an hour boundary falls between the segment's start_time and EndTime) is placed on page 1 and is unreachable on the first page for the rest of the query's life. The second half of the check — the 24 h + 1 min refusal — was never reached, so only the first-page coverage is shown diverging here; state/query_window.rs does carry the 24 h bound and its message.

Why: a client that writes a segment and then asks what the last day holds (a console "recent traces" view, a CI assertion, an incremental tailer that reads the newest page and stops) gets an answer that is 200 and silently empty of the newest traces, and must discover by accident that it has to walk up to 25 pages to reach a trace that is seconds old. Worse, whether the trace is present depends on where the request lands relative to a clock-hour boundary, so the same code path passes and fails for the same data.

Fix: the GetTraceSummaries handler's page selection — how window_page/page_start in the xray service crate's trace-page state cut the FIRST page of a window. The first page must reach back from EndTime far enough to carry the most recent results of the requested window (AWS's "closest to the end of the time frame") rather than being clipped to the clock bucket EndTime happens to fall in, while still emitting later pages newest-first and labelling each with ApproximateTime.

Traces: xray.get-trace-summaries-over-a-24-hour-window-rejected.

No open issue covers this: 20261229T140602Z-xray-gettracesummaries-does-not-page-by-time-window.md concerns the ORDERING/partitioning of later pages (older hours must not share a page with newer ones), and 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md concerns ResponseTimeRoot derivation and service-graph nodes; neither asks that the first page of a wide window contain the traces nearest EndTime. 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md concerns segments from a Fargate task never being indexed at all — here ingest succeeded and short-window reads see the trace.

## Evidence
Expected (AWS): PutTraceSegments accepts one closed root segment named <unique service>; GetTraceSummaries(StartTime = EndTime - 24h, EndTime = now + 1 min, FilterExpression = 'service("<unique service>")') returns HTTP 200 whose FIRST page TraceSummaries contains exactly that trace id (the check asserts found == [tid]); a window one minute longer (24 h + 1 min) is then refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message exactly "Time range cannot be longer than 24 hours" (entirely fixed text; the 24 is the service's published bound, nothing is interpolated from the request).

Actual (emulator): the first-page probe never returns the published trace. check_xray_get_trace_summaries_over_a_24_hour_window_rejected.py's _poll (3 s interval, 180 s own deadline) is still looping when the suite's budget expires: "[mismatch] xray.get-trace-summaries-over-a-24-hour-window-rejected — Error: Check timed out after 60.0s". No error response was produced (the call is 200, just short of the trace), and the rejection assertion after it was never evaluated. The identical service() filter over a minutes-wide window returns the trace in sibling xray checks that pass, so the divergence is specific to the first page of a wide window.

## Steps to Reproduce
1. Pick tid = "1-<hex epoch now>-<24 hex>" and a unique service name.
2. PutTraceSegments with one closed root segment document {name: <service>, id, trace_id: tid, start_time: now-26, end_time: now-5, subsegments: [...]}. Assert UnprocessedTraceSegments == [].
3. Call GetTraceSummaries with EndTime = now + 1 minute, StartTime = EndTime - 24 hours, FilterExpression = 'service("<service>")', no NextToken, and read only the first page.
4. AWS: TraceSummaries on that first page == [tid]. Emulator: tid is absent from the first page (repeat the call every 3 s — it stays absent, and stays absent permanently once a clock-hour boundary falls between the segment's start_time and the request's EndTime), so a poll for it never settles and the check times out.
5. For contrast, repeat step 3 with StartTime = now - 15 minutes: the emulator does return tid.
6. Then call GetTraceSummaries with StartTime = EndTime - (24 hours + 1 minute): expect HTTP 400 InvalidRequestException with message "Time range cannot be longer than 24 hours" (never reached in step 4's state).
