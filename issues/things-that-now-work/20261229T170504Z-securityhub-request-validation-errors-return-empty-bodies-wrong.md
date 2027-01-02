Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-create-automation-rule-v2-request-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-create-automation-rule-v2-request-bounds securityhub-list-invitations-page-size-bounds securityhub-list-standards-control-associations-request-validation
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|CreateAutomationRuleV2|4xx->4xx|$.Code
Issue-Key: securityhub|CreateAutomationRuleV2|4xx->4xx|$.Message
Issue-Key: securityhub|CreateAutomationRuleV2|4xx->4xx|$.RequestId
Issue-Key: securityhub|CreateAutomationRuleV2|4xx->4xx|$.Type
Issue-Key: securityhub|CreateAutomationRuleV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|CreateAutomationRuleV2|4xx->4xx|status
Issue-Key: securityhub|ListInvitations|4xx->4xx|$.message
Issue-Key: securityhub|ListInvitations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|ListInvitations|4xx->4xx|$.__type
Issue-Key: securityhub|ListStandardsControlAssociations|4xx->4xx|$.Code
Issue-Key: securityhub|ListStandardsControlAssociations|4xx->4xx|$.Message
Issue-Key: securityhub|ListStandardsControlAssociations|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListStandardsControlAssociations|4xx->4xx|$.Type
Issue-Key: securityhub|ListStandardsControlAssociations|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Trace-Services: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# securityhub request-validation errors return empty bodies, wrong codes and wrong messages

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutomationRuleV2

## Description
Five distinct causes, all in the Security Hub request-validation path: constraint violations either come back with NO error body at all, with the wrong modeled error shape, or with a message that is not AWS's. All five MUST be closed before this issue is submitted.

Cause 1 of 5 - CreateAutomationRuleV2 constraint violations answer 400 with an empty body (fixture securityhub-create-automation-rule-v2-request-bounds, step task#3; same cluster task#4, task#6).
AWS: Smithy: CreateAutomationRuleV2.Actions targets AutomationRulesActionListV2, is @required and carries @length min 1 max 1; the operation models ValidationException (errorKind client, httpError 400) with members Message and Code. The recorded response is HTTP 400 carrying a REST-JSON error body with Code="ValidationException", Type="ValidationException", a RequestId, and Message="Invalid parameter 'Actions'. Size '0' is less than minimum value: 1." The fixed text of that message class is "Invalid parameter '<Member>'. Size '<n>' is less than minimum value: <min>."; the variable parts are the offending member name taken from the request, the size actually supplied, and the modeled minimum. The RequestId is a per-run value and is not a requirement.
Emulator: the status is right (400) but the body is absent - the replay reports $.Code, $.Type, $.RequestId and $.Message all missing (None).
Why: an SDK recovers the error code and message from the body, so a client gets an unmodelled/opaque 400 instead of ValidationException; it cannot branch on the error type, cannot surface which member was wrong, and error-handling that matches on ValidationException silently falls through to a generic failure path.
Fix: the CreateAutomationRuleV2 handler's validation path and the securityhub error serializer - the modeled error must be serialized into the response body (Code/Type/Message/RequestId), not just reflected in the status line.
Traces: securityhub-create-automation-rule-v2-request-bounds#task#3, #task#4, #task#6.

Cause 2 of 5 - CreateAutomationRuleV2 checks the Security Hub V2 enablement precondition before it validates the request (fixture securityhub-create-automation-rule-v2-request-bounds, step task#5; same cluster task#7, task#8).
AWS: recorded behavior only for the ordering - the recording shows a malformed request answered with HTTP 400 and the modeled ValidationException (Smithy: CreateAutomationRuleV2 errors include ValidationException httpError 400 and ConflictException httpError 409), body Code="ValidationException", Type="ValidationException", Message="Missing required parameter: 'ClientToken'." The fixed text is "Missing required parameter: '<Member>'." with the member name taken from the request; i.e. AWS rejects the malformed request on its own terms rather than reporting a service-state conflict.
Emulator: answers HTTP 409 with Code="ConflictException", Type="ConflictException", x-amzn-errortype: ConflictException and Message="Security Hub V2 is not enabled for <account-id>" - an enablement precondition raised before any request validation runs (the account id is environment-specific and is not part of the requirement).
Why: the client is told its account configuration is wrong when in fact its request is malformed, and 409 vs 400 flips the error class: ConflictException reads as a retryable/state-dependent condition, so a client retries forever a request that can never succeed, and never learns which parameter it omitted.
Fix: ordering in the CreateAutomationRuleV2 handler - run input validation (required/length/pattern members) before the V2-enablement precondition, and emit ValidationException/400 for the validation failure.
Traces: securityhub-create-automation-rule-v2-request-bounds#task#5, #task#7, #task#8.

Cause 3 of 5 - ListInvitations out-of-range MaxResults reports the wrong message (fixture securityhub-list-invitations-page-size-bounds, step task#1; same cluster task#2).
AWS: Smithy: ListInvitations.MaxResults targets CrossAccountMaxResults with @range min 1 max 50, bound as httpQuery "MaxResults"; the operation models InvalidInputException (errorKind client, httpError 400, members Message and Code). The recorded response is HTTP 400 with $.message = "The request is rejected because the parameter maxResults is out-of-bounds." That whole sentence is fixed text apart from the parameter name, which is taken from the offending member of the request; it does not quote the supplied value or the bound.
Emulator: answers 400 with $.message = "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'." - a different message template that quotes the supplied value and the bound, and emits an x-amzn-errortype header whose form does not match the recorded one.
Why: operators and tests match on AWS's wording and on the parameter spelling AWS uses (lower-camel "maxResults" in the message text); a client that surfaces or asserts the service message sees text AWS never emits for an out-of-bounds page size.
Fix: ListInvitations' input validation / the message template it raises InvalidInputException with.
Traces: securityhub-list-invitations-page-size-bounds#task#1, #task#2.

Cause 4 of 5 - ListInvitations leaks an internal parse error for a non-numeric MaxResults, under the wrong error shape (fixture securityhub-list-invitations-page-size-bounds, step task#3).
AWS: Smithy: MaxResults is an integer bound to the query string, and ListInvitations models InvalidInputException (httpError 400) but NOT ValidationException. The recorded response is HTTP 400 with $.__type = "InvalidInputException" and $.message = "The request is rejected because the parameter maxResults has an invalid value." - entirely fixed text apart from the parameter name taken from the request.
Emulator: answers 400 with $.__type = "ValidationException", x-amzn-errortype: ValidationException, and $.message = "invalid i32 `fifty`: invalid digit found in string" - an internal deserializer diagnostic naming a Rust type, with the raw query value interpolated.
Why: the error code is one the operation does not model, so a client handling InvalidInputException does not catch it at all, and the message exposes emulator internals instead of telling the caller which parameter had an invalid value.
Fix: ListInvitations' query-parameter deserialization - a non-numeric MaxResults must be converted into the operation's modeled InvalidInputException with AWS's invalid-value message, not propagated as a raw integer-parse failure.
Traces: securityhub-list-invitations-page-size-bounds#task#3.

Cause 5 of 5 - ListStandardsControlAssociations answers a non-numeric MaxResults with 400 and an empty body (fixture securityhub-list-standards-control-associations-request-validation, step task#4).
AWS: Smithy: ListStandardsControlAssociations.MaxResults is an integer with @range min 1 max 100 bound as httpQuery "MaxResults", and the operation models InvalidInputException (errorKind client, httpError 400, members Message and Code). The recorded response is HTTP 400 carrying Code="InvalidInputException", Type="InvalidInputException", a RequestId, and Message="Invalid parameter 'MaxResults'. Expected a number, value was <supplied value>." - the fixed text is "Invalid parameter '<Member>'. Expected a number, value was <value>.", with the member name and the rejected value taken from the request.
Emulator: answers 400 with no body - $.Code, $.Type, $.RequestId and $.Message all missing - and an x-amzn-errortype header of ValidationException, an error this operation does not model.
Why: same as Cause 1 plus a wrong code: the client gets a bodyless 400 it cannot classify, and the only type hint it does get (ValidationException) is not one of the operation's modeled errors, so InvalidInputException handling never fires.
Fix: the ListStandardsControlAssociations handler's query-parameter validation and the securityhub error serializer - raise the modeled InvalidInputException and serialize its body.
Traces: securityhub-list-standards-control-associations-request-validation#task#4.

Not covered here and deliberately excluded: securityhub-list-standards-control-associations-request-validation#task#1 (operation stub, its own issue is filed), and the two clusters already owned by open issues 20261029T180317Z-securityhub-mutations-are-not-reflected-by-later-reads.md and 20261119T005715Z-securityhub-listsecuritycontroldefinitions-serves-a-truncated-text-divergent-control.md.

## Evidence
Cause 1 - securityhub-create-automation-rule-v2-request-bounds#task#3 (CreateAutomationRuleV2, Actions with 0 entries):
  expected 400 + body {Code: 'ValidationException', Type: 'ValidationException', RequestId: <shaped>, Message: "Invalid parameter 'Actions'. Size '0' is less than minimum value: 1."}
  actual   400 + $.Code missing, $.Type missing, $.RequestId missing, $.Message missing
  also affected: task#4, task#6

Cause 2 - securityhub-create-automation-rule-v2-request-bounds#task#5 (CreateAutomationRuleV2, missing ClientToken):
  expected status 400, $.Code 'ValidationException', $.Type 'ValidationException', $.Message "Missing required parameter: 'ClientToken'."
  actual   status 409, $.Code 'ConflictException', $.Type 'ConflictException', $.Message 'Security Hub V2 is not enabled for <account-id>', header x-amzn-errortype: ConflictException
  also affected: task#7, task#8

Cause 3 - securityhub-list-invitations-page-size-bounds#task#1 (ListInvitations, MaxResults=0; task#2 is the upper bound):
  expected $.message 'The request is rejected because the parameter maxResults is out-of-bounds.'
  actual   $.message "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.", header x-amzn-errortype: InvalidInputException (form differs from recorded)

Cause 4 - securityhub-list-invitations-page-size-bounds#task#3 (ListInvitations, MaxResults=non-numeric):
  expected $.__type 'InvalidInputException', $.message 'The request is rejected because the parameter maxResults has an invalid value.'
  actual   $.__type 'ValidationException', $.message 'invalid i32 `fifty`: invalid digit found in string', header x-amzn-errortype: ValidationException

Cause 5 - securityhub-list-standards-control-associations-request-validation#task#4 (ListStandardsControlAssociations, non-numeric MaxResults):
  expected 400 + {Code: 'InvalidInputException', Type: 'InvalidInputException', RequestId: <shaped>, Message: "Invalid parameter 'MaxResults'. Expected a number, value was <value>."}
  actual   400 + $.Code/$.Type/$.RequestId/$.Message all missing, header x-amzn-errortype: ValidationException

Model references: securityhub Smithy - CreateAutomationRuleV2 (Actions @required @length 1..1; errors ValidationException/400, ConflictException/409), ListInvitations (MaxResults @range 1..50; errors InvalidInputException/400), ListStandardsControlAssociations (MaxResults @range 1..100, SecurityControlId @required; errors InvalidInputException/400); ValidationException/InvalidInputException/ConflictException each carry members Message and Code.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: POST /automationrulesv2/create (CreateAutomationRuleV2) with Actions set to an empty list - fixture securityhub-create-automation-rule-v2-request-bounds step task#3 (also task#4, task#6). Observe HTTP 400 with an empty response body instead of a serialized ValidationException.
3. Cause 2: POST /automationrulesv2/create omitting ClientToken - same fixture step task#5 (also task#7, task#8). Observe HTTP 409 ConflictException 'Security Hub V2 is not enabled ...' instead of HTTP 400 ValidationException "Missing required parameter: 'ClientToken'.".
4. Cause 3: GET /invitations?MaxResults=0 (and the above-maximum value in task#2) - fixture securityhub-list-invitations-page-size-bounds steps task#1/task#2. Compare $.message against 'The request is rejected because the parameter maxResults is out-of-bounds.'.
5. Cause 4: GET /invitations?MaxResults=fifty - same fixture step task#3. Observe $.__type ValidationException and the Rust integer-parse diagnostic in $.message.
6. Cause 5: GET /associations?SecurityControlId=<id>&MaxResults=<non-numeric> - fixture securityhub-list-standards-control-associations-request-validation step task#4. Observe HTTP 400 with no body and x-amzn-errortype ValidationException instead of a serialized InvalidInputException.
7. Re-replay all five fixture steps listed in Issue-Trace/Issue-Step and trace_ids to confirm every cause is closed.
