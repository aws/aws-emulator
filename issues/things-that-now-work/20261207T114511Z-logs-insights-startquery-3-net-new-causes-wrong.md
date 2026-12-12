Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-abs-wrong-arity-rejected logs.insights-earliest-without-field-rejected logs.insights-latest-without-argument-or-outside-stats-rejected logs.insights-sorts-first-malformed-use-rejected logs.insights-frommillis-wrong-arity-rejected logs.insights-isempty-argument-count-rejected logs.insights-strcontains-wrong-arity-rejected logs.insights-unmask-wrong-arity-rejected logs.insights-ispresent-partitions-events-by-field-existence
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-abs-wrong-arity-rejected|run#11|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-earliest-without-field-rejected|run#27|AssertionError|assert (code, message) == ("MalformedQueryException", _compile_failure(message)), (
Issue-Key: logs.insights-latest-without-argument-or-outside-stats-rejected|run#21|AssertionError|assert (code, msg) == ("MalformedQueryException", (
Issue-Key: logs.insights-sorts-first-malformed-use-rejected|run#14|AssertionError|assert (code, msg) == ("MalformedQueryException",
Issue-Key: logs.insights-frommillis-wrong-arity-rejected|_refused#14|AssertionError|raise AssertionError(f"StartQuery accepted a query it should refuse, answering {answer!r}")
Issue-Key: logs.insights-isempty-argument-count-rejected|_refused#22|AssertionError|raise AssertionError(f"StartQuery accepted {query!r} (queryId {started['queryId']!r}); it must be refused")
Issue-Key: logs.insights-strcontains-wrong-arity-rejected|_refused#14|AssertionError|raise AssertionError(f"StartQuery accepted a query it should refuse, answering {answer!r}")
Issue-Key: logs.insights-unmask-wrong-arity-rejected|_refused#27|AssertionError|raise AssertionError(f"StartQuery accepted a query AWS refuses, answering {answer!r}")
Issue-Key: logs.insights-ispresent-partitions-events-by-field-existence|run#34|AssertionError|assert triple == want, (
Issue-Commit: 2dbbb32f7193fef6329ce9dbe7a4059b417f212d

# logs Insights StartQuery: 3 net-new causes — wrong-arity refusals carry "Too Few Arguments" instead of "Query cannot be compiled", four more wrong-arity function calls are accepted with a queryId, and stats sum(ispresent(f)) evaluates to 0

> _Note: this issue was identified against the code base at commit `2dbbb32f7193fef6329ce9dbe7a4059b417f212d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Three net-new root causes in the CloudWatch Logs Insights front end (StartQuery query compilation) and its evaluator. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): StartQuery errors include MalformedQueryException (client, httpError 400); a refused StartQuery returns no queryId.

Cause 1 of 3: the refusal text for a function called with the wrong number of arguments is emulator-authored.
AWS: StartQuery refuses a query whose function/aggregate is invoked with the wrong argument count with MalformedQueryException, HTTP 400, and the message `Query cannot be compiled` followed by the service trailer `(Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. The fixed text is `Query cannot be compiled` plus the trailer's fixed words `Service: AWSLogs`, `Status Code: 400`, `Error Code: MalformedQueryException`, `Proxy: null`; the ONLY variable part is the request id, taken from the request. This same sentence is used for `fields abs()` and `fields abs(neg, pos)`, `stats earliest()`, `stats latest()` and `stats sortsFirst()`. (The sibling refusal for an aggregate used outside stats — `No aggregation function expression allowed: <squeezed command> ([<start>,<end>])` — is correct in the emulator; only the wrong-arity sentence diverges.)
Emulator: the code is right but the text is `Too Few Arguments ([<start>,<end>])` + the same trailer, e.g. `Too Few Arguments ([78,94])` for `fields abs() as v`, `Too Few Arguments ([83,122])` for `stats earliest()`, `Too Few Arguments ([78,109])` for `stats latest() as newest by kind`, `Too Few Arguments ([80,108])` for `stats sortsFirst() as first_v`.
Why: a client that matches on the compiler's sentence (or shows it to a user) sees a diagnostic AWS never emits, and the bracketed span is invented for a class of error AWS does not report positionally.
Fix: the Logs Insights query-compiler's arity check in the StartQuery handler's validation — emit the compile-failure sentence instead of its own arity wording.
Traces: logs.insights-abs-wrong-arity-rejected, logs.insights-earliest-without-field-rejected, logs.insights-latest-without-argument-or-outside-stats-rejected, logs.insights-sorts-first-malformed-use-rejected.

Cause 2 of 3: four more wrong-arity function calls are not refused at all.
AWS: StartQuery refuses each of these with MalformedQueryException / HTTP 400 and starts nothing, so DescribeQueries for the group does not list the query string: `fromMillis` with the wrong argument count, `fields isempty(note, n) as e`, `strcontains` with the wrong arity, and `unmask` with two arguments.
Emulator: StartQuery answers HTTP 200 with a queryId (e.g. `{'queryId': '00000000-0000-4000-8000-000000000001'}`) for every one of them; the query is started.
Why: a malformed query is silently accepted, so the caller polls GetQueryResults for a query AWS would never have started and gets results (or an empty set) where AWS gives it a 400 at submit time — the client cannot distinguish a typo from an empty window. Related open issue 20261127T155721Z-logs-startquery-performs-no-query-validation-27-malformed.md records 27 other malformed queries with the same shape; it does not carry these four replay keys, so they are listed here.
Fix: the StartQuery handler's query validation — the per-function arity table must cover fromMillis, isempty, strcontains and unmask.
Traces: logs.insights-frommillis-wrong-arity-rejected, logs.insights-isempty-argument-count-rejected, logs.insights-strcontains-wrong-arity-rejected, logs.insights-unmask-wrong-arity-rejected.

Cause 3 of 3: a boolean function nested inside an aggregate evaluates to 0.
AWS: `ispresent(<field>)` yields 1 for each event that has the field and 0 otherwise, so `stats sum(ispresent(<field>)) as present, count(<field>) as counted` returns present == counted == the number of events carrying that field. Recorded behavior: with 5 JSON events of which 3 carry `tier` and 2 carry `zone`, AWS returns present=3, counted=3, zones=2.
Emulator: the per-event projection, `filter ispresent(f)` and `stats count(*) by ispresent(f)` all now agree with AWS, but `sum(ispresent(f))` returns 0 — the emulator answered present=0, counted=3, zones=2. So the aggregate does not evaluate the nested boolean function expression (it contributes nothing to the sum).
Why: an aggregation over a boolean predicate — the documented way to count matching events in one row — silently returns zero, so a dashboard or alarm built on it reads "no events match" for data that does match. Open issue 20261127T155721Z-logs-insights-9-more-evaluation-divergences-lookup-and.md covered the earlier, now-corrected part of this check (boolean literals rendered true/false instead of 1/0); this assertion is a different, later step of the same check and is not carried by that issue's replay keys.
Fix: the Logs Insights evaluator's aggregate-argument evaluation (sum/avg/min/max over a function expression rather than a bare field).
Traces: logs.insights-ispresent-partitions-events-by-field-existence.

## Evidence
Cause 1: "query 'fields abs() as v': expected ('MalformedQueryException', 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)'), got ('MalformedQueryException', 'Too Few Arguments ([78,94]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)')"; "earliest() with no field answered 'MalformedQueryException' 'Too Few Arguments ([83,122]) ...'"; "'stats latest() as newest by kind': unexpected refusal 'Too Few Arguments ([78,109]) ...'"; "'stats sortsFirst() as first_v': got ('MalformedQueryException', 'Too Few Arguments ([80,108]) ...')".
Cause 2: "StartQuery accepted a query it should refuse, answering {'queryId': '00000000-0000-4000-8000-000000000001', 'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}" (fromMillis, strcontains, unmask); "StartQuery accepted 'fields isempty(note, n) as e' (queryId '00000000-0000-4000-8000-000000000002'); it must be refused".
Cause 3: "sum(ispresent(tier)), count(tier), count(zone): expected (3, 3, 2), got (0, 3, 2) from [{'present': '0', 'counted': '3', 'zones': '2'}]".

## Steps to Reproduce
1. logs:CreateLogGroup + CreateLogStream, then PutLogEvents with JSON bodies (for cause 3: five events of which three carry `tier` and two carry `zone`, plus one unstructured line).
2. Cause 1: call logs:StartQuery with `fields abs() as v`, `stats earliest() as e by k`, `stats latest() as newest by kind`, `stats sortsFirst() as first_v`. Each is refused with MalformedQueryException but the message reads `Too Few Arguments ([s,e]) ...` instead of `Query cannot be compiled ...`.
3. Cause 2: call logs:StartQuery with `fields isempty(note, n) as e`, a wrong-arity `fromMillis(...)`, a wrong-arity `strcontains(...)` and `unmask(a, b)`. Each returns HTTP 200 with a queryId instead of a 400 MalformedQueryException; DescribeQueries then lists the query AWS never started.
4. Cause 3: call logs:StartQuery with `stats sum(ispresent(tier)) as present, count(tier) as counted, count(zone) as zones` and poll GetQueryResults — the row reads present=0 where AWS returns present=3.
