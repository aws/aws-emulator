Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected logs.filter-log-events-third-regex-in-one-pattern-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected|run#17|AssertionError|assert got == ("InvalidParameterException",
Issue-Key: logs.filter-log-events-third-regex-in-one-pattern-rejected|run#22|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: e46b4ef30872c36275463e228bee3965f9ec6535

# logs: FilterLogEvents' more-than-two-regular-expressions refusal carries the wrong InvalidParameterException message

> _Note: this issue was identified against the code base at commit `e46b4ef30872c36275463e228bee3965f9ec6535`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
FilterLogEvents

## Description
Cause 1 of 1: FilterLogEvents correctly refuses a filterPattern holding a third `%regex%` term, but the InvalidParameterException message is the emulator's own sentence instead of AWS's. Failing checks: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected, logs.filter-log-events-third-regex-in-one-pattern-rejected.

AWS: a single CloudWatch Logs filter pattern may contain at most 2 regular expression (`%...%`) terms (FilterAndPatternSyntax, https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/FilterAndPatternSyntax.html). A pattern with a third is refused with InvalidParameterException — Smithy: FilterLogEvents errors include InvalidParameterException, errorKind client, httpError 400. The message is fixed text with no variable parts: "Your input has exceeded the maximum of 2 regular expressions per filter pattern." (recorded behavior; the model carries the code and status but not the wording). The refusal applies to both pattern dialects: the space-delimited form `[id, verb = %^PU%, path = %ta$%, status = %^3%]` and the JSON form `{ $.zone = %^west-[0-9]$% && $.tier = %^go% && $.role = %ed% }`. A pattern at the ceiling (two regex terms, optionally plus literal terms) is accepted and must keep selecting normally after the refusal.

Emulator: the HTTP status (400) and the error code (InvalidParameterException) are right, and the ceiling itself is enforced for both dialects, but the message served is "a single filter pattern can contain at most 2 regular expression patterns" — different wording, different sentence shape, no trailing period, and it does not use AWS's "Your input has exceeded the maximum of N ..." phrasing.

Why: the error message is part of the contract. A client that surfaces or matches the refusal text — a log-search UI that renders the service sentence, a test that asserts on it, a runbook or a retry/branch rule keyed on "exceeded the maximum of 2 regular expressions" — sees a string AWS never emits, so the guidance that tells an operator exactly which limit was hit is lost and any message-keyed logic silently stops matching.

Fix: the logs FilterLogEvents filter-pattern validation, where the per-pattern regular-expression ceiling is enforced and the InvalidParameterException is constructed — emit AWS's fixed sentence for this error class.

Traces: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected, logs.filter-log-events-third-regex-in-one-pattern-rejected.

## Evidence
Expected (AWS): ('InvalidParameterException', 'Your input has exceeded the maximum of 2 regular expressions per filter pattern.') with HTTP 400.
Actual (emulator): ('InvalidParameterException', 'a single filter pattern can contain at most 2 regular expression patterns').

From the replay:
  logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected
    AssertionError: a third regular expression should be refused; got ('InvalidParameterException', 'a single filter pattern can contain at most 2 regular expression patterns')
    filterPattern: [id, verb = %^PU%, path = %ta$%, status = %^3%]
  logs.filter-log-events-third-regex-in-one-pattern-rejected
    AssertionError: '{ $.zone = %^west-[0-9]$% && $.tier = %^go% && $.role = %ed% }' was answered ('InvalidParameterException', 'a single filter pattern can contain at most 2 regular expression patterns')

Message anatomy: AWS's sentence is entirely fixed text for this error class — the only value in it is the limit 2, which is the service's documented per-pattern ceiling, not a value from the request. The emulator's sentence diverges in full.

## Steps to Reproduce
1. logs.create_log_group(logGroupName=G); logs.create_log_stream(logGroupName=G, logStreamName=S)
2. logs.put_log_events(...) with any events (e.g. `row4 PUT /delta 301`, or the JSON record {"zone":"west-7","tier":"gold","role":"edge"}).
3. Confirm a two-regex pattern is accepted: filter_log_events(logGroupName=G, filterPattern='[id, verb = %^PU%, path = %ta$%, status]') -> selects the matching row.
4. Call filter_log_events(logGroupName=G, filterPattern='[id, verb = %^PU%, path = %ta$%, status = %^3%]') — three regex terms.
5. Observe the ClientError: code InvalidParameterException (correct) with Message 'a single filter pattern can contain at most 2 regular expression patterns'; AWS answers 'Your input has exceeded the maximum of 2 regular expressions per filter pattern.'
6. Repeat with the JSON dialect: filterPattern='{ $.zone = %^west-[0-9]$% && $.tier = %^go% && $.role = %ed% }' — same wrong message.
