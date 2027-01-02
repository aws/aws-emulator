Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|ListDashboards|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 86197e00158ad69cca21bc166ef0daa1146f8009

# bcm-dashboards: range-constraint ValidationException message wrongly echoes the rejected value

> _Note: this issue was identified against the code base at commit `86197e00158ad69cca21bc166ef0daa1146f8009`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
SUPERSEDED — this report's reading of the sentence is the CONTRADICTED one, and the
reconciliation it and its counterpart both asked for was carried out under
20261231T231742Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-omits--r2.md:
the numeric `@range` clause carries the number the request submitted in the template's
leading slot ("Value '<n>' at '<member>' failed to satisfy constraint: Member must have
value {less,greater} than or equal to <bound>"), and a COLLECTION over its `@length` remains
the one class that states no value, having no scalar rendering to quote. The authoritative
reading is the served refusal of a page size over the ceiling, whose value position is
filled, corroborated by every other scalar class of this surface filling the same slot and by
the same class being recorded the same way for the sibling services whose page sizes carry
the same trait; a capture whose value position reads as empty is what a withheld value looks
like and is not evidence that the template has no such position. The two cannot both be
served, because the sentence is one string that either carries the number or does not. So the
valueless form this report asks for is NOT to be restored: the decision, and what would be
needed to revisit it (a capture of a served refusal that leaves the slot empty), is recorded
at the module head of
services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/service/validation.rs,
and pinned by `tests/all/range_refusal_wording.rs` and `tests/all/refused_value_echo.rs`.
Everything below is the report as filed.

ONE cause.

=== Cause 1 of 1: the @range validation message for ListDashboards.maxResults inserts the rejected value, which AWS omits for this constraint class ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range min 1 max 100 and @default 20; the operation models ValidationException (HTTP 400). A maxResults above the modeled maximum is refused with HTTP 400 and error code `ValidationException`. The recorded message for a numeric @range violation on this service is "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>". Its FIXED text is "1 validation error detected: Value at '" + "' failed to satisfy constraint: Member must have value less than or equal to "; its VARIABLE parts are only the member name taken from the request path (here `maxResults`) and the modeled maximum taken from the shape's @range (here 100). There is NO value position in this form — unlike the aggregate @length form used elsewhere in the same service, which does carry the rejected value.

Emulator: status 400 and code `ValidationException` are CORRECT, but the message is "1 validation error detected: Value '<the rejected number>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — i.e. the formatter splices a quoted value position (`Value '101' at`) into a message form that AWS renders without one. The divergence is in the message TEMPLATE, not in a per-run value: every maxResults above 100 reproduces it, with the request's own number in the extra slot.

Why: ValidationException messages are the service's documented, request-derived contract; clients, SDK test suites and golden-output comparisons that match the range-violation message literally (or parse it to report which member was rejected) see an unexpected quoted token and fail to match, even though the status and code are right. It also means the emulator applies one single message template to all constraint classes instead of the per-class templates AWS uses.

Fix: the constraint-violation message formatter in this service's request-validation layer — the @range (numeric) violation template must render WITHOUT a value position, keeping only the member name and the modeled bound, while the @length (aggregate) template keeps its value position. Note the already-open behavioral issue "bcm-dashboards: DashboardName pattern unenforced, constraint/not-found error messages diverge, and CreateScheduledReport clientToken has no single-win" (20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md) covers the opposite defect in the @length template on CreateDashboard.widgets (a placeholder where AWS puts the value); it does NOT cover this numeric @range template and does not carry this fixture's replay key, so this cause must be closed separately.

Traces: bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1

## Evidence
Corpus simparity-wire-aws-v1, fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1 (verdict: mismatch; divergence_key service=bcm-dashboards|ListDashboards|status=400->400|keys=$.message).

Expected status 400, actual status 400 (match). Error code ValidationException (match).

$.message value_mismatch:
  Expected: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual:   "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"

Fixed text vs variables: everything outside the member name and the bound is fixed; `maxResults` comes from the request path and `100` from MaxResults' @range max. The emulator's extra `'101'` is the request's maxResults spliced into a slot the AWS template for numeric @range does not have.

Model evidence (smithy_query, query=operation, ListDashboards): input member maxResults -> MaxResults, type integer, default 20, range {min 1, max 100}; errors include ValidationException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator and point a botocore bcm-dashboards client at it.
2. Call list_dashboards(maxResults=101) (any value above the modeled @range max of 100).
3. Observe HTTP 400 with code ValidationException (correct) but message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
4. AWS answers the same status and code with "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — no quoted value position.
5. Replay fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1, to confirm.
