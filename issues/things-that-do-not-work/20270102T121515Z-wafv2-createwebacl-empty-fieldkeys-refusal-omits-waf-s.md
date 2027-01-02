Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-web-acl-data-protection-field-keys-count
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-web-acl-data-protection-field-keys-count
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateWebACL|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 0213b00868dc736c034e208847849847760dde0f

# wafv2 CreateWebACL empty-FieldKeys refusal omits WAF's Error-reason message template

> _Note: this issue was identified against the code base at commit `0213b00868dc736c034e208847849847760dde0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
Cause 1 of 1: CreateWebACL rejects a DataProtectionConfig entry whose FieldToProtect has FieldType=SINGLE_HEADER and an empty FieldKeys list with the correct HTTP status and error class, but with the emulator's own prose instead of WAF's message template.

AWS: Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729 model) — FieldToProtect.FieldKeys (target FieldToProtectKeys, @length min 0 max 100) documents "Required for SINGLE_HEADER, SINGLE_COOKIE, and SINGLE_QUERY_ARGUMENT: provide a non-empty array naming the specific headers, cookies, or query arguments to protect." The refusal is modeled as WAFInvalidParameterException (errorKind client, httpError 400, members message/Field/Parameter/Reason). The recorded response is HTTP 400 with that error code and the message text `Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=<FieldType>, fieldKeys=[<keys>])`. In that template the fixed text is `Error reason: Your request in not valid., field: ` / `, parameter: FieldToProtect(fieldType=` / `, fieldKeys=` / `)`; the variable parts are the Field value (rendered `null` when WAF attributes the fault to no named settings group), the request's FieldType enum value, and the request's FieldKeys list rendered in brackets (empty here, hence `[]`). AWS's sentence is a generic parameter-echo, not a per-field-type explanation.

Emulator: returns HTTP 400 with the same error class but message `FieldKeys cannot be null or empty for SINGLE_HEADER type` — entirely different wording, with no `Error reason:` clause, no `field:` clause, and no `parameter: FieldToProtect(...)` echo of the rejected structure.

Why: clients and SDK-level test suites that match on WAF's refusal text, or that parse the `parameter: FieldToProtect(fieldType=..., fieldKeys=...)` echo to report which data-protection entry was bad, see a message they cannot recognize or parse. Console/CLI users relying on WAF's standard phrasing get a different diagnostic for the identical request, and anything asserting the documented wording fails against the emulator even though the status and error code are right.

Fix: the CreateWebACL input validation for DataProtectionConfig — where the empty-FieldKeys check for SINGLE_HEADER/SINGLE_COOKIE/SINGLE_QUERY_ARGUMENT is raised — must build WAFInvalidParameterException's message from WAF's template, echoing the offending FieldToProtect's FieldType and FieldKeys from the request rather than emitting hand-written prose, and populate the exception's Field/Parameter/Reason members consistently with it.

Traces: wafv2-web-acl-data-protection-field-keys-count#task#2 (expected $.message `Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])`, got `FieldKeys cannot be null or empty for SINGLE_HEADER type`).

Related but not covering this: open issue 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence.md covers the Challenge-immunity Reason and invalid version-key clauses, not the data-protection FieldKeys refusal; the replay reports this cluster as owned by no issue.

## Evidence
Replay step wafv2-web-acl-data-protection-field-keys-count#task#2, operation CreateWebACL.
Expected (recorded AWS): HTTP 400, WAFInvalidParameterException, $.message = "Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])".
Actual (emulator): HTTP 400, $.message = "FieldKeys cannot be null or empty for SINGLE_HEADER type".
Divergence key: service=wafv2|CreateWebACL|status=400->400|keys=$.message (verdict: mismatch).
Smithy: FieldToProtect.FieldKeys @length min 0 max 100, documented as required non-empty for SINGLE_HEADER/SINGLE_COOKIE/SINGLE_QUERY_ARGUMENT; WAFInvalidParameterException httpError 400 with message/Field/Parameter/Reason members.

## Steps to Reproduce
1. Replay fixture wafv2-web-acl-data-protection-field-keys-count against the emulator.
2. At step task#2, CreateWebACL is called with a DataProtectionConfig containing a DataProtection whose Field is FieldToProtect{FieldType: SINGLE_HEADER, FieldKeys: []}.
3. Observe the 400 response body: the error code matches but $.message is "FieldKeys cannot be null or empty for SINGLE_HEADER type" instead of WAF's "Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])".
4. Repeat with FieldType SINGLE_COOKIE or SINGLE_QUERY_ARGUMENT and an empty FieldKeys list to see the same templated message is expected with the request's own field type echoed.
