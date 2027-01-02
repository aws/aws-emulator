Issue-Source: trace-sweep-divergence
Issue-Trace: application-signals-list-services-request-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-signals-list-services-request-bounds
Issue-Shape-Id: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Key: application-signals|ListServices|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Trace-Services: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Commit: 0dc9d4c4d442a9cbe48acdc7abf6139bf2d18c9f

# application-signals ListServices start-after-end ValidationException uses the ListAuditFindings message template instead of AWS's fixed sentence

> _Note: this issue was identified against the code base at commit `0dc9d4c4d442a9cbe48acdc7abf6139bf2d18c9f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServices

## Description
Cause 1 of 1: ListServices rejects a time window whose StartTime is later than EndTime with the right HTTP status (400) and the right error shape (ValidationException), but words the message with the echoing "Invalid start time ... and end time ... provided" template that AWS uses for a DIFFERENT application-signals operation, instead of the fixed sentence AWS words for ListServices.

AWS: Smithy (services/service-com-amazonaws-applicationsignals-applicationsignals/smithy-model/com-amazonaws-applicationsignals-applicationsignals.json): ListServices GET /services; StartTime and EndTime are both @required Timestamp members bound as httpQuery; the only modeled client error for a malformed request is ValidationException (errorKind client, httpError 400), whose payload carries a `message` member (ValidationExceptionMessage). The model does not state the wording, so for the message this is recorded behavior only: the recorded AWS response is HTTP 400 with `$.message` = "Start time cannot be later than the end time". That message is ENTIRELY fixed text for this error class — it has no variable parts: no timestamps, member names, ids or limits from the request or from state are interpolated into it.

Emulator: answers HTTP 400 with the ValidationException shape (status and shape agree) but `$.message` = "Invalid start time <StartTime> and end time <EndTime> provided: start time must be before end time", echoing the request's own StartTime and EndTime rendered in Java `Date.toString`-style UTC form. That is the template AWS uses for application-signals ListAuditFindings (see open issue 20261230T064539Z-application-signals-listauditfindings-start-after-end-validationexception-returns, which reports the exact inverse: ListAuditFindings is answered with the fixed "Start time cannot be later than the end time" sentence where AWS echoes the window). Taken together the two findings show the emulator serving ONE shared start/end validation message for both operations, whichever one it picked, rather than per-operation wording; that open issue does not cover ListServices and names a different operation, fixture and step, so this divergence is filed separately.

Why: a client that asserts on, matches or surfaces the validation text for ListServices gets a message AWS never returns for that operation. SDK integration tests and user-facing diagnostics that pin the ListServices wording break, and anything that parses the message for echoed timestamps sees values on an operation where AWS supplies none — so a fix that merely swaps the one global sentence for the other just moves the defect between the two operations.

Fix: the ListServices handler's input validation for the StartTime/EndTime window in the application-signals service crate — the start/end ordering check must raise ValidationException with the message wording AWS uses for THIS operation rather than a single message shared with ListAuditFindings; the per-operation wording belongs with each operation's validation, not in one common helper.

Traces: application-signals-list-services-request-bounds#task#4 (expected 400 with $.message "Start time cannot be later than the end time", got 400 with the echoing "Invalid start time ... and end time ... provided: start time must be before end time" message).

## Evidence
Fixture application-signals-list-services-request-bounds, step task#4, operation ListServices, service application-signals.
Expected status 400, actual status 400 (status and error shape agree; only the message diverges).
Verdict: mismatch. Divergence key: service=application-signals|ListServices|status=400->400|keys=$.message
Detail: $.message: value_mismatch (expected 'Start time cannot be later than the end time', got 'Invalid start time Fri Jan 01 07:17:03 UTC 2027 and end time Fri Jan 01 05:17:03 UTC 2027 provided: start time must be before end time')
Message anatomy — AWS: the whole string "Start time cannot be later than the end time" is fixed text, with NO variable parts. Emulator: fixed text "Invalid start time ", " and end time ", " provided: start time must be before end time" with two variable parts taken from the request's StartTime and EndTime. The two dates in the detail above are that one run's request values filling the emulator's template and are not part of any requirement.
Model grounding: ListServices errors = [ThrottlingException 429, ValidationException 400]; ValidationException (httpError 400, errorKind client) carries member `message`; StartTime/EndTime are @required Timestamp httpQuery members.
Related open issue (does NOT cover this step): 20261230T064539Z-application-signals-listauditfindings-start-after-end-validationexception-returns (same shared message, opposite operation).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire fixture application-signals-list-services-request-bounds.
2. At step task#4, call ListServices with a window whose StartTime is later than EndTime (the fixture uses StartTime 2027-01-01T07:17:03Z, EndTime 2027-01-01T05:17:03Z).
3. Observe HTTP 400 ValidationException whose $.message is "Invalid start time <StartTime> and end time <EndTime> provided: start time must be before end time".
4. AWS instead answers HTTP 400 ValidationException with $.message exactly "Start time cannot be later than the end time", with no timestamps interpolated.
5. Re-replay application-signals-audit-findings#task#2 afterwards to confirm the ListServices fix did not simply swap the two operations' messages: ListAuditFindings must still echo its own window.
