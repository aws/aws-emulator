Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-configuration-report-generator-read-back
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-configuration-report-generator-read-back
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicenseManagerReportGenerator|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a

# CreateLicenseManagerReportGenerator refuses an over-long ReportGeneratorName with the generic constraint sentence instead of License Manager's invalid-parameter wording

> _Note: this issue was identified against the code base at commit `e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicenseManagerReportGenerator

## Description
Single cause (Cause 1 of 1): CreateLicenseManagerReportGenerator answers the right status (400) and the right error shape (ValidationException) when ReportGeneratorName exceeds its modeled length, but words the refusal with the generic Smithy boundary-validator sentence instead of License Manager's own invalid-parameter-value sentence.

AWS: Smithy (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): CreateLicenseManagerReportGeneratorRequest.ReportGeneratorName targets com.amazonaws.licensemanager#ReportGeneratorName with @length min 1, max 100, and is @required; the operation models ValidationException (errorKind client, httpError 400 - "The provided input is not valid. Try your request again.") alongside InvalidParameterValueException (400). A request whose ReportGeneratorName is longer than 100 characters is therefore refused with HTTP 400 and error code ValidationException. Recorded behavior only for the wording: the refusal's Message is "Invalid parameter value <value> for <memberName>". Its FIXED text is the leading "Invalid parameter value " and the infix " for ". Its VARIABLE parts are (a) the rejected value, echoed verbatim from the request's ReportGeneratorName member, and (b) the member name, rendered by the service in lower-camel form - "reportGeneratorName", not the model's "ReportGeneratorName". The message names NO limit and does NOT enumerate a violation count.

Emulator: the same request is refused 400 with __type ValidationException (both correct), but Message is the framework boundary validator's generic template: "1 validation error detected: Value '<value>' at 'reportGeneratorName' failed to satisfy constraint: Member must have length less than or equal to 100". That is a different sentence shape entirely - it prefixes a violation count, quotes the value, uses "at '<member>'" rather than " for <member>", and appends the constraint clause with the numeric bound.

Why: a client that reads or asserts on the refusal text for this operation - golden-response comparisons, log scrapers, SDK-level error-message matching, and any user-facing surface that relays the service's sentence - sees a message AWS never produces for this error class. Because the status and error code are identical, nothing else distinguishes the two, so the wrong wording is the entire observable divergence and silently passes type-based handling while breaking text-based handling.

Fix: the boundary constraint-violation message rendering for this service's input validation. Modeled constraints are refused BEFORE the operation handler runs (see the scaffold note in services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/create_license_manager_report_generator.rs lines 178-181), so the operation body is not where this is wrong - the service's validation layer must render a length violation on a License Manager input member as "Invalid parameter value <value> for <memberName>" with the member name lower-camel-cased, rather than emitting the shared "N validation error(s) detected: ... failed to satisfy constraint: ..." template. The status (400) and the ValidationException code must stay as they are.

No open issue covers this: the existing license-manager issues cover tagging not-found wording (20261225T043106Z), Validity UTC re-rendering and license version history (20261229T223639Z), and ListLicenses filter-name refusal (20270102T044322Z); the input-bound-refusal issues 20261228T185110Z / 20261229T223517Z / 20261229T223324Z belong to the separate license-manager-linux-subscriptions and license-manager-user-subscriptions services and do not touch this operation or this service's validation wording.

Traces: license-manager-license-configuration-report-generator-read-back#task#2 (single-member cluster, divergence_key service=license-manager|CreateLicenseManagerReportGenerator|status=400->400|keys=$.Message).

## Evidence
Fixture license-manager-license-configuration-report-generator-read-back, step task#2, operation CreateLicenseManagerReportGenerator.
Expected status 400, actual status 400 (status matches). $.__type matches (ValidationException) - Message is the only diverging member.
  $.Message expected: 'Invalid parameter value <over-long ReportGeneratorName from the request> for reportGeneratorName'
  $.Message actual:   "1 validation error detected: Value '<over-long ReportGeneratorName from the request>' at 'reportGeneratorName' failed to satisfy constraint: Member must have length less than or equal to 100"
Fixed text of the AWS message: 'Invalid parameter value ' + ' for '.
Variable parts: the rejected value taken verbatim from the request's ReportGeneratorName member, and the member name rendered lower-camel as 'reportGeneratorName'.
The emulator's sentence is the shared boundary-validator template (violation count prefix, quoted value, "at '<member>'", trailing constraint clause naming the bound 100) - none of which appears in AWS's wording for this error class.
Smithy: CreateLicenseManagerReportGeneratorRequest.ReportGeneratorName -> ReportGeneratorName, @required, @length {min:1, max:100}; operation errors include ValidationException (client, httpError 400) and InvalidParameterValueException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture 'license-manager-license-configuration-report-generator-read-back'.
2. At step task#2 the fixture calls CreateLicenseManagerReportGenerator with a ReportGeneratorName longer than the modeled 100-character maximum.
3. Observe the 400 response body: __type is 'ValidationException' (correct) and Message is "1 validation error detected: Value '<value>' at 'reportGeneratorName' failed to satisfy constraint: Member must have length less than or equal to 100".
4. AWS answers 400 / ValidationException with Message 'Invalid parameter value <value> for reportGeneratorName', where <value> is the request's ReportGeneratorName and the member name is lower-camel-cased.
