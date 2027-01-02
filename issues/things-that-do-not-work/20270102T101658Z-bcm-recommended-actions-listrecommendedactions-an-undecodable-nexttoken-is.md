Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-recommended-actions.next-token-invalid-rejected
Issue-Shape-Id: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Key: bcm-recommended-actions.next-token-invalid-rejected|run#8|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Trace-Services: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Commit: 182adbe73ba6d61f810db99695046ff886104aff

# bcm-recommended-actions ListRecommendedActions: an undecodable nextToken is refused with an emulator-authored explanation instead of AWS's "invalid payload wrapping schema <n>"

> _Note: this issue was identified against the code base at commit `182adbe73ba6d61f810db99695046ff886104aff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommendedActions

## Description
Cause 1 of 1: the pagination-token refusal message for a nextToken whose payload cannot be decoded carries a fixed, emulator-authored explanation where AWS states the wrapping-schema identifier it read out of the supplied token. Failing check: bcm-recommended-actions.next-token-invalid-rejected.

AWS: ListRecommendedActions models nextToken (NextToken, @length 1..8192, @pattern ^[\S\s]*$) and ValidationException (HTTP 400, errorKind client) — Smithy: services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/smithy-model/com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions.json, operation ListRecommendedActions, input member nextToken, error ValidationException. The model says nothing about the wording of a pagination-token refusal, so for the message this is recorded behavior only: the recording shows HTTP 400 / ValidationException with Message

    Pagination token exception in operation 'ListRecommendedActions': invalid payload wrapping schema <schemaId>

Fixed text (a requirement): "Pagination token exception in operation '", "': invalid payload wrapping schema ". Variable parts, taken from the request: the operation the token was presented to (here ListRecommendedActions), and <schemaId>, a signed integer the service reads out of the decoded bytes of the supplied token — the check's own note records that "the trailing number is a function of the token bytes, so a fixed token yields a fixed message". The value -24949 in the recording is the schemaId for the particular token "not-a-real-continuation-token-0123456789"; it fills the template and is not part of it. Hypothesis: AWS unwraps the token envelope, reads a schema/version marker out of it, and reports that marker when it names no wrapping schema it knows.

Emulator: pagination_token_exception() in services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs builds a message whose tail is a constant, producing

    Pagination token exception in operation 'ListRecommendedActions': decoding error; possible tampering detected

for every undecodable token. The status (400), the error code (ValidationException) and the reason (cannotParse) match; only the explanatory clause diverges. Its own doc comment states the design intent explicitly — "NOTHING of the supplied token reaches the sentence ... the only variable part is the operation" — which is precisely the part AWS does not hold to: AWS's clause carries a value derived from the token.

Why: a client that matches or parses the refusal text — a paginator that distinguishes "this token's envelope is of a schema I did not mint" from other token failures, a log scraper keyed on the AWS sentence, or a test asserting the documented message — sees a sentence that never occurs against AWS, and loses the wrapping-schema identifier AWS reports, which is the only diagnostic the message carries about WHY the token did not decode.

Fix: the refusal wording in ListRecommendedActions' handler — pagination_token_exception() must derive the wrapping-schema identifier from the bytes of the supplied nextToken and render it in AWS's sentence, instead of emitting a constant tail; the token-decode path (parse_token()) must hand that identifier to the refusal rather than discarding everything the token carried.

Traces: bcm-recommended-actions.next-token-invalid-rejected (the positive control in the same check — an unpaginated ListRecommendedActions — passes, so the operation otherwise serves). Code citations: src/ops/list_recommended_actions.rs:1078-1089 (pagination_token_exception, the constant tail at :1081-1082 and the doc claim at :1074-1077), src/ops/list_recommended_actions.rs:1105-1153 (parse_token, the three sites that call malformed()).

## Evidence
Check bcm-recommended-actions.next-token-invalid-rejected, verdict mismatch.

Request: ListRecommendedActions with nextToken="not-a-real-continuation-token-0123456789" (syntactically valid per the modelled @length 1..8192 / @pattern ^[\S\s]*$, semantically not a token the service minted).

Expected (AWS, per the recorded response):
  HTTP 400, Error.Code = "ValidationException"
  Error.Message = "Pagination token exception in operation 'ListRecommendedActions': invalid payload wrapping schema -24949"
  (fixed text: "Pagination token exception in operation '<Operation>': invalid payload wrapping schema <schemaId>"; <Operation> from the request target, <schemaId> a function of the supplied token's bytes — -24949 is this token's value)

Actual (emulator):
  HTTP 400, Error.Code = "ValidationException"  (matches)
  Error.Message = "Pagination token exception in operation 'ListRecommendedActions': decoding error; possible tampering detected"

Assertion raised:
  AssertionError: expected message "Pagination token exception in operation 'ListRecommendedActions': invalid payload wrapping schema -24949", got "Pagination token exception in operation 'ListRecommendedActions': decoding error; possible tampering detected"

Source of the emulator's string, services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:1078-1089:
    fn pagination_token_exception(operation: &str) -> ListRecommendedActionsError {
        cannot_parse(
            format!(
                "Pagination token exception in operation '{operation}': decoding error; possible \
                 tampering detected"
            ),
            ...

The clause is a compile-time constant, so every undecodable token — whatever it carries — is refused with the same sentence, while AWS's sentence varies with the token.

## Steps to Reproduce
1. Boot the emulator and point a botocore client for bcm-recommended-actions at it.
2. Call ListRecommendedActions with a syntactically valid but semantically garbage nextToken, e.g. nextToken="not-a-real-continuation-token-0123456789".
3. Catch the ClientError and read response["Error"]["Message"].
   Observed: "Pagination token exception in operation 'ListRecommendedActions': decoding error; possible tampering detected".
   Expected: "Pagination token exception in operation 'ListRecommendedActions': invalid payload wrapping schema -24949" — the fixed text "Pagination token exception in operation '<Operation>': invalid payload wrapping schema <schemaId>" with <schemaId> derived from the token's bytes (this token yields -24949).
4. Confirm the control path still answers: call ListRecommendedActions with no nextToken and observe a 200 whose recommendedActions is a list.
5. Read services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:1078-1089 to see the constant tail, and :1105-1153 for the decode path that discards the token bytes before refusing.
