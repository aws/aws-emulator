Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected|run#4|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 3f43fae84de8c91f62b221b84b38db09948708a8

# bcm-dashboards ListDashboards: maxResults @range ValidationException message omits the rejected-value clause AWS emits

> _Note: this issue was identified against the code base at commit `3f43fae84de8c91f62b221b84b38db09948708a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
ONE cause.

=== Cause 1 of 1: the numeric @range refusal message for ListDashboards.maxResults drops the "Value '<rejected>' at" clause ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range {min 1, max 100} and @default 20; the operation models ValidationException (client, httpError 400). A maxResults above the modeled maximum is refused with HTTP 400, error code ValidationException, and the standard AWS constraint message for a numeric @range violation, which NAMES the rejected value: "1 validation error detected: Value '<rejected value>' at '<member path>' failed to satisfy constraint: Member must have value less than or equal to <max>". FIXED text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have value less than or equal to ". VARIABLE parts: the rejected value taken from the request (101 in the recorded check), the member path taken from the request (maxResults), and the bound taken from the shape's @range max (100). The positive control in the same check shows maxResults=100 — the modeled maximum — must still succeed and return a `dashboards` key.

Emulator: HTTP 400 and code ValidationException are CORRECT, but the message is rendered WITHOUT the value position: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". The quoted rejected value and the space before "at" are missing, so the message template itself diverges — every maxResults above 100 reproduces it, independent of which number is sent.

Why: a client (or an SDK/golden-output test, or a log parser) that matches or parses the documented constraint message cannot recover WHICH value was rejected, and literal comparisons against AWS's message fail even though the status and code are right. Callers that surface the service message verbatim to users show a message AWS never emits.

Note: the open wire issue "bcm-dashboards: range-constraint ValidationException message wrongly echoes the rejected value" (20261231T153724Z-bcm-dashboards-range-constraint-validationexception-message-wrongly-echoes.md) asserts the OPPOSITE requirement for this same template and does not carry this check's replay key. The two cannot both be satisfied; the behavioral check replayed here requires the value-bearing form, and whoever closes this must reconcile that issue rather than flip the template back and forth.

Fix: the constraint-violation message formatter in this service's request-validation layer (the @range/numeric template used by the ListDashboards handler's input validation) must render the rejected value position before the member path, while leaving status 400 and code ValidationException unchanged and leaving maxResults=100 accepted.

Traces: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check bcm-dashboards.list-dashboards-max-results-out-of-range-rejected (verdict: mismatch; 28/29 overall, bcm-dashboards 25/26).

Call: list_dashboards(maxResults=101).
Status 400 (match). Error code ValidationException (match).
Error.Message mismatch:
  Expected: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual:   "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"

Assertion from the check body:
  assert message == ("1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: "
                     "Member must have value less than or equal to 100")
AssertionError reported the emulator's message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".

Fixed vs variable: everything outside the value, the member path and the bound is fixed text; '101' is the request's maxResults, 'maxResults' is the member path from the request, and 100 is MaxResults' modeled @range max. The missing piece is the whole "Value '<rejected>' at" clause, not a per-run value.

Model evidence (smithy_query, query=operation, ListDashboards): input member maxResults -> MaxResults, type integer, default 20, range {min 1, max 100}; errors include ValidationException (client, httpError 400).

Positive control in the same check: list_dashboards(maxResults=100) succeeds and returns a 'dashboards' key — that half passes today and must keep passing.

## Steps to Reproduce
1. Boot the emulator and point a botocore bcm-dashboards client at it.
2. Call list_dashboards(maxResults=101) (any integer above the modeled @range max of 100).
3. Observe HTTP 400 with code ValidationException (correct) but message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
4. AWS answers the same status and code with "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the rejected value is present before the member path.
5. Also call list_dashboards(maxResults=100) and confirm it still succeeds with a 'dashboards' key.
6. Re-replay behavioral check bcm-dashboards.list-dashboards-max-results-out-of-range-rejected to confirm.
