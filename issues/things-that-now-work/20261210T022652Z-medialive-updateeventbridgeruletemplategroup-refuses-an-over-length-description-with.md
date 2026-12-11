Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medialive.update-rule-template-group-description-over-1024-chars-rejected
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive.update-rule-template-group-description-over-1024-chars-rejected|run#22|AssertionError|assert got == expected, f"a 1025-character description gave {got[0]!r}: {got[1][-120:]!r}"
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# medialive UpdateEventBridgeRuleTemplateGroup refuses an over-length Description with BadRequestException and an emulator-worded message instead of AWS's ValidationException

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventBridgeRuleTemplateGroup

## Description
One cause.

Cause 1 of 1: a `Description` longer than the modeled maximum is refused with the wrong error code and an emulator-authored message. Failing check: medialive.update-rule-template-group-description-over-1024-chars-rejected.

AWS: Smithy (services/service-com-amazonaws-medialive-medialive/smithy-model/com-amazonaws-medialive-medialive.json) models UpdateEventBridgeRuleTemplateGroupRequest$Description -> __stringMin0Max1024 (jsonName "description"), i.e. @length min 0 max 1024, on PATCH /prod/eventbridge-rule-template-groups/{Identifier}. A value that violates that modeled member constraint is rejected by AWS's framework-level request validation, not by the operation's own business logic: the recorded behavior is HTTP 400 with error code `ValidationException` and the standard constraint-violation message

  1 validation error detected: Value '<the rejected value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024

Fixed text of that message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts taken from the request and the model: the rejected value (echoed verbatim between the single quotes), the member location `description` (the member's jsonName, not its Smithy member name), and the limit `1024` (the member's @length max). Note `ValidationException` is NOT one of the operation's modeled error shapes (BadRequestException/ConflictException/ForbiddenException/InternalServerErrorException/NotFoundException/TooManyRequestsException) — it is the protocol-level validation error AWS emits ahead of the handler, which is exactly why the emulator must not substitute a modeled business error for it.

Emulator: the replay shows the refusal arriving as error code `BadRequestException` with the message `description must be between 0 and 1024 characters long, but was 1025` — an emulator-authored sentence (the "must be between X and Y characters long, but was N" shape of the crate's shared bounded-length validation helper), naming the Smithy member in neither AWS's casing nor AWS's phrasing and reporting the observed length instead of echoing the rejected value. Everything else in the check passes: the at-limit 1024-character update is accepted and echoed, the stored description is unchanged by the refusal, and a later valid update succeeds — only the refusal's code and wording diverge.

Why: a client that keys on the refusal gets it wrong twice. Code-based handling (`except ClientError` branching on `Error.Code == "ValidationException"`, or botocore's modeled-shape dispatch) does not match `BadRequestException`, so generic input-validation retry/report paths fall through to an unexpected-error branch; and anything that parses AWS's "N validation error(s) detected: ... at '<member>' failed to satisfy constraint: ..." text to report which field and which limit was violated extracts nothing. Because `BadRequestException` is a modeled error of this operation, a client also cannot distinguish a malformed request from a business-rule refusal of a well-formed one.

Fix: the length validation for UpdateEventBridgeRuleTemplateGroup's Description (and the shared bounded-length helper it calls) must raise the protocol-level constraint-violation refusal — HTTP 400, error code `ValidationException`, message rendered with AWS's "1 validation error detected: Value '<value>' at '<jsonName>' failed to satisfy constraint: Member must have length less than or equal to <max>" template — rather than the operation's modeled BadRequestException with a locally worded sentence. The constraint itself (0..1024) is already correct; only the refusal's classification and serialization are wrong.

Traces: medialive.update-rule-template-group-description-over-1024-chars-rejected (behavioral suite, group workflow-monitor).

## Evidence
Check: medialive.update-rule-template-group-description-over-1024-chars-rejected [mismatch]

Assertion that failed (check line 78):
  assert got == expected, f"a 1025-character description gave {got[0]!r}: {got[1][-120:]!r}"
  AssertionError: a 1025-character description gave 'BadRequestException': 'description must be between 0 and 1024 characters long, but was 1025'

Expected (AWS, as the check encodes the recorded behavior):
  code    = "ValidationException"
  message = "1 validation error detected: Value '<too_long>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024"
  (<too_long> is the 1025-character value the request sent, echoed verbatim)

Actual (emulator):
  code    = "BadRequestException"
  message = "description must be between 0 and 1024 characters long, but was 1025"

Model backing the expectation (smithy_query, operation UpdateEventBridgeRuleTemplateGroup):
  input.Description -> target "__stringMin0Max1024", jsonName "description"
  http: PATCH /prod/eventbridge-rule-template-groups/{Identifier}, success 200
  modeled errors: BadRequestException(400), ConflictException(409), ForbiddenException(403),
                  InternalServerErrorException(500), NotFoundException(404), TooManyRequestsException(429)
  — ValidationException is absent from the modeled set, confirming it is the framework-level
    constraint refusal rather than a handler-raised business error.

Surrounding assertions that PASSED (so the divergence is isolated to the refusal):
  - a 1024-character Description is accepted and echoed, with Id/Name/Arn/Tags preserved
  - GetEventBridgeRuleTemplateGroup after the refused update still holds the 1024-character value
  - a subsequent valid update ("final description") is accepted

## Steps to Reproduce
1. Call medialive CreateEventBridgeRuleTemplateGroup with a unique Name, Description="first description" and Tags={"sim2real": "..."}; keep the returned Id.
2. Call UpdateEventBridgeRuleTemplateGroup(Identifier=<Id>, Description=<a 1024-character string>) — this succeeds and echoes the value (control).
3. Call UpdateEventBridgeRuleTemplateGroup(Identifier=<Id>, Description=<that 1024-character string + one more character>, i.e. 1025 characters).
4. Inspect the ClientError raised: read response["Error"]["Code"] and response["Error"]["Message"].
   Emulator answers Code="BadRequestException", Message="description must be between 0 and 1024 characters long, but was 1025".
   AWS answers Code="ValidationException", Message="1 validation error detected: Value '<the 1025-character value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024".
5. (Confirms the rest is fine) GetEventBridgeRuleTemplateGroup(Identifier=<Id>) still returns the 1024-character description, and a further update to "final description" succeeds.

Re-replay: medialive.update-rule-template-group-description-over-1024-chars-rejected
