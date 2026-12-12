Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-greatest-without-arguments-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-greatest-without-arguments-rejected|run#13|AssertionError|assert message == _expected_text(message), f"greatest() refusal text was {message!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 8dfb5e7f54a1f5651900f186a0154384b031db30

# logs StartQuery: the MalformedQueryException for a CWLI function called with too few arguments carries a generic "Query cannot be compiled" reason instead of AWS's "Too Few Arguments (<span>)" (1 cause)

> _Note: this issue was identified against the code base at commit `8dfb5e7f54a1f5651900f186a0154384b031db30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
One net-new root cause, grounded in the single failing check the suite report lists under `### logs` that it marks neither 'ALREADY FILED' nor 'OWNED by' any open issue.

Cause 1 of 1: StartQuery now correctly refuses a CWLI query whose function call has too few arguments — the error code (MalformedQueryException) and the status (400) are right — but the refusal's Message carries the emulator's own generic reason text, so the diagnosis of WHICH rule was broken and WHERE in the query it occurred is lost.
Failing check ids for this cause: logs.insights-greatest-without-arguments-rejected.

AWS: Smithy (logs) StartQuery declares MalformedQueryException (errorKind client, httpError 400) alongside InvalidParameterException, LimitExceededException, ResourceNotFoundException and ServiceUnavailableException; queryString is @required with @length 0..10000. The CWLI function arity rules (greatest(...) takes one or more arguments) are documented at https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-operations-functions.html. Recorded behavior for the message: AWS refuses the submission with HTTP 400, Error Code MalformedQueryException, and Message
  `Too Few Arguments (<span>) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request-id>; Proxy: null)`
The fixed text is the reason phrase `Too Few Arguments ` and the trailing SDK suffix ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: ; Proxy: null)`. The variable parts are the `<span>` — the `[start,end]` character offsets of the offending function call inside the query text the service compiles (which embeds the log group name, so the numbers depend on the request, not on any one run) — and the per-call `<request-id>`. The refused query must also register no query on the group (DescribeQueries stays empty).

Emulator: the call is refused with the right code and status but the Message is
  `Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request-id>; Proxy: null)`
— the AWS SDK suffix is reproduced, but the reason phrase is a single generic 'Query cannot be compiled' with no rule name and no offending span, for every malformed query alike.

Why: a client relying on AWS's behavior reads the Message to tell the user what is wrong with the query. Query-builder UIs and editors highlight the offending token from the reported span; CI and SDK error handling that branch on, log, or assert on the documented reason phrase ('Too Few Arguments', and the sibling phrases for other arity and sequencing violations) see one indistinguishable string, so every arity, range and command-ordering violation looks identical and a typo cannot be located. Related OPEN issue, named for context: 20261127T155721Z-logs-startquery-performs-no-query-validation-27-malformed.md lists this check id in its Issue-Trace-Ids, but its replay key is the earlier assertion that StartQuery accepted the malformed query outright; validation now refuses, so what remains is this message-text divergence and that issue does not cover it.

Fix: the logs StartQuery handler's query validation / MalformedQueryException construction — the validator must carry the specific rule violation and the character span of the offending construct through into the error Message, instead of collapsing every compile failure onto one generic reason string.

Traces: logs.insights-greatest-without-arguments-rejected (assert message == _expected_text(message) on the refusal text for `fields greatest() as top`).

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 1284/1457 passed (88.1%), 139 mismatched, 34 errored, 0 skipped, bootstrap_signal false.

Failing check, verbatim from the report:
[mismatch] logs.insights-greatest-without-arguments-rejected
Error: File "check_logs_insights_greatest_without_arguments_rejected.py", line 119, in run
    assert message == _expected_text(message), f"greatest() refusal text was {message!r}"
AssertionError: greatest() refusal text was 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: 585a5f59-173e-480e-9783-1fa74c170d2d; Proxy: null)'

Request: logs:StartQuery with logGroupName=<the check's group>, startTime/endTime a ~11 minute window, queryString='fields greatest() as top'.

Expected (AWS): HTTP 400, Error Code 'MalformedQueryException', Error Message 'Too Few Arguments (<span>) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request-id>; Proxy: null)', and no queryId; DescribeQueries on the group then returns an empty queries list.

Actual (emulator): HTTP 400 and Error Code 'MalformedQueryException' — both correct — with Error Message 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request-id>; Proxy: null)'. The reason phrase 'Too Few Arguments' and the offending-call span are absent.

Message anatomy: fixed text = 'Too Few Arguments ' and ' (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: ; Proxy: null)'. Values from the request = the '[start,end]' span of the offending greatest() call in the compiled query text (the check pins '[86,109]' for its exact query and group-name length; the numbers themselves are derived from the request, not a literal requirement). Per-run value, not a requirement = the Request ID (585a5f59-173e-480e-9783-1fa74c170d2d in this run), which the check itself reads back out of the message rather than pinning.

Smithy consulted (logs): StartQuery input {queryLanguage, logGroupName (@length 1..512, pattern ^[\.\-_/#A-Za-z0-9]+$), logGroupNames, logGroupIdentifiers, startTime (@required, min 0), endTime (@required, min 0), queryString (@required, @length 0..10000), limit (1..100000)}; output {queryId (@length 1..256)}; errors InvalidParameterException, LimitExceededException, MalformedQueryException, ResourceNotFoundException (all client, httpError 400) and ServiceUnavailableException (server, 500).

## Steps to Reproduce
1. logs:CreateLogGroup, CreateLogStream, and PutLogEvents one JSON event (e.g. {"lbl": "<label>", "x": 4, "y": 9, "z": 2}).
2. Call logs:StartQuery on that group with queryString='fields greatest() as top' and a time window covering the event.
   -> AWS: HTTP 400 MalformedQueryException with Message 'Too Few Arguments (<span>) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)'.
   -> Emulator: HTTP 400 MalformedQueryException with Message 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)'.
3. Compare the reason phrase ahead of the ' (Service: AWSLogs; ...' suffix: it must name the violated rule ('Too Few Arguments') and the character span of the offending function call, not a single generic 'Query cannot be compiled'.
4. logs:DescribeQueries on the group — it must return an empty queries list, since the refused query is never registered.
5. Control: StartQuery with 'filter lbl = "<label>" | fields greatest(x) as single, greatest(x, y, z) as top' must succeed and GetQueryResults must return one row with single=4 and top=9.
6. Re-replay logs.insights-greatest-without-arguments-rejected to confirm the fix.
