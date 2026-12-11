Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-automation-rules-v2-list-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-automation-rules-v2-list-refusals securityhub-listing-page-size-above-maximum securityhub-connector-v2-request-bounds securityhub-cspm-connector-request-bounds securityhub-free-trial-statuses-v2-caller-account
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.Code
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.Message
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.Type
Issue-Key: securityhub|ListConnectorsV2|4xx->4xx|$.Code
Issue-Key: securityhub|ListConnectorsV2|4xx->4xx|$.Message
Issue-Key: securityhub|ListConnectorsV2|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListConnectorsV2|4xx->4xx|$.Type
Issue-Key: securityhub|ListConnectors|4xx->4xx|$.Code
Issue-Key: securityhub|ListConnectors|4xx->4xx|$.Message
Issue-Key: securityhub|ListConnectors|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListConnectors|4xx->4xx|$.Type
Issue-Key: securityhub|ListFreeTrialStatusesV2|4xx->4xx|$.Code
Issue-Key: securityhub|ListFreeTrialStatusesV2|4xx->4xx|$.Message
Issue-Key: securityhub|ListFreeTrialStatusesV2|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListFreeTrialStatusesV2|4xx->4xx|$.Type
Issue-Commit: 10a0108f33a542c71a7b8058b06b381a8c3e956a

# securityhub ValidationException refusals omit the error body: Code, Type, Message and RequestId are absent

> _Note: this issue was identified against the code base at commit `10a0108f33a542c71a7b8058b06b381a8c3e956a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomationRulesV2

## Description
This issue bundles 4 causes that share one root fault: the Security Hub v2 / connector list operations correctly reject an out-of-range MaxResults with HTTP 400 and the x-amzn-errortype header 'ValidationException', but the response BODY carries none of the members AWS serializes for that error. Every one of $.Code, $.Type, $.Message and $.RequestId is absent from the emulator's payload, so the refusal has a status and a header but no machine-readable code and no human-readable message.

Cause 1 of 4: ListAutomationRulesV2 with MaxResults=101.
AWS: Smithy (com-amazonaws-securityhub-securityhubapiservice) ListAutomationRulesV2, GET /automationrulesv2/list, input member MaxResults @httpQuery @range min 1 max 100; modeled error ValidationException (client, httpError 400) whose shape declares members Message and Code (both NonEmptyString). The recording shows the wire form of that error carries, in addition, Type and RequestId (recorded behavior only - the model declares only Message and Code). Status 400, error code ValidationException, Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100." Fixed text: "Invalid parameter '", "'. '", "' is greater than maximum value: ", "." Variable parts: the member name ('MaxResults') taken from the request, the rejected value ('101') taken from the request, and the limit (100) taken from the member's @range max. RequestId is a per-run value and is not asserted.
Emulator: status 400 and x-amzn-errortype: ValidationException are right, but the JSON body contains no Code, no Type, no Message and no RequestId - all four are reported missing by the replay.
Why: an SDK deserializes the modeled error from the body. With no Code/Type it cannot name the exception (several of this operation's modeled errors share status 400 - ValidationException and, for sibling ops, OrganizationNotFoundException), and with no Message the caller cannot tell the user which parameter was wrong or what the limit is. Retry/branch logic keyed on the error code sees an untyped 400.
Fix: the securityhub error serializer for the v2 surface - the component that renders a modeled client error into the HTTP response body. It must emit the error envelope (Code, Type, Message, and a RequestId) alongside the already-correct status and x-amzn-errortype header, not an empty/alien body. The MaxResults range check that produced the 400 is already in the right place.
Traces: fixture securityhub-automation-rules-v2-list-refusals, steps task#1 and task#2; also securityhub-listing-page-size-above-maximum step task#2.

Cause 2 of 4: ListConnectorsV2 with MaxResults below the minimum.
AWS: Smithy ListConnectorsV2, GET /connectorsv2, MaxResults @httpQuery @range min 1 max 100; modeled error ValidationException (400). Status 400, code ValidationException, Message "Invalid parameter 'MaxResults'. Value is less than minimum value: '1'." Fixed text: "Invalid parameter '", "'. Value is less than minimum value: '", "'." Variable: the member name from the request and the minimum ('1') from the member's @range min.
Emulator: same defect - 400 with the body's Code, Type, Message and RequestId all absent.
Why: as cause 1 - the refusal is untyped and unexplained to any SDK client.
Fix: same serializer component.
Traces: fixture securityhub-connector-v2-request-bounds, steps task#1 and task#2; also securityhub-listing-page-size-above-maximum step task#3.

Cause 3 of 4: ListConnectors (CSPM) with MaxResults below the minimum.
AWS: Smithy ListConnectors, GET /connectors, MaxResults @httpQuery @range min 1 max 100; modeled error ValidationException (400). Status 400, code ValidationException, Message "Invalid parameter 'MaxResults'. Value is less than minimum value: '1'." Same fixed/variable split as cause 2.
Emulator: 400 with Code, Type, Message and RequestId all absent from the body.
Why: as cause 1.
Fix: same serializer component.
Traces: fixture securityhub-cspm-connector-request-bounds, steps task#1, task#2 and task#3.

Cause 4 of 4: ListFreeTrialStatusesV2 with MaxResults=101.
AWS: Smithy ListFreeTrialStatusesV2, POST /freetrial/statusv2/list, MaxResults @range min 1 max 100; modeled error ValidationException (400). Status 400, code ValidationException, Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100." Same fixed/variable split as cause 1.
Emulator: 400 with Code, Type, Message and RequestId all absent from the body.
Why: as cause 1.
Fix: same serializer component.
Traces: fixture securityhub-free-trial-statuses-v2-caller-account, step task#2.

Not covered by an open issue: the open securityhub issues concern mutation read-back (20261029T180317Z-securityhub-mutations-are-not-reflected-by-later-reads.md) and the ListSecurityControlDefinitions catalog (20261119T005715Z-...-truncated-text-divergent-control.md); neither is about the error-response envelope.

## Evidence
Replay cluster service=securityhub|ListAutomationRulesV2|status=400->400|keys=$.Code,$.Message,$.RequestId,$.Type - fixture securityhub-automation-rules-v2-list-refusals, step task#1, verdict mismatch, expected_status 400, actual_status 400. Detail: "$.Code: missing (expected 'ValidationException', got None); $.Type: missing (expected 'ValidationException', got None); $.RequestId: missing (expected '<shaped-not-asserted>', got None); $.Message: missing (expected \"Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.\", got None)". Affected: securityhub-automation-rules-v2-list-refusals#task#1, #task#2, securityhub-listing-page-size-above-maximum#task#2.

Cluster service=securityhub|ListConnectorsV2|...keys=$.Code,$.Message,$.RequestId,$.Type - fixture securityhub-connector-v2-request-bounds#task#1: expected Code/Type 'ValidationException' and Message "Invalid parameter 'MaxResults'. Value is less than minimum value: '1'."; all four members got None. Affected: #task#1, #task#2, securityhub-listing-page-size-above-maximum#task#3.

Cluster service=securityhub|ListConnectors|...keys=$.Code,$.Message,$.RequestId,$.Type - fixture securityhub-cspm-connector-request-bounds#task#1: same expectation, all four members got None. Affected: #task#1, #task#2, #task#3.

Cluster service=securityhub|ListFreeTrialStatusesV2|...keys=$.Code,$.Message,$.RequestId,$.Type - fixture securityhub-free-trial-statuses-v2-caller-account#task#2: expected Code/Type 'ValidationException', Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."; all four got None.

In every cluster the status (400) and the x-amzn-errortype header (ValidationException) matched, so the divergence is confined to the serialized error body. RequestId is '<shaped-not-asserted>' in the recordings - only its presence is a requirement, not its value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture securityhub-automation-rules-v2-list-refusals.
2. At step task#1 the fixture issues GET /automationrulesv2/list?MaxResults=101 (ListAutomationRulesV2).
3. Observe HTTP 400 with x-amzn-errortype: ValidationException, then read the response body: it contains no Code, Type, Message or RequestId member.
4. Repeat with securityhub-connector-v2-request-bounds task#1 (GET /connectorsv2 with MaxResults below 1), securityhub-cspm-connector-request-bounds task#1 (GET /connectors with MaxResults below 1) and securityhub-free-trial-statuses-v2-caller-account task#2 (POST /freetrial/statusv2/list with MaxResults=101) - each returns the same bodyless 400.
5. Compare against the recordings, which carry Code='ValidationException', Type='ValidationException', a RequestId and the parameter-specific Message quoted above.
