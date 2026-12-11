Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-runtime-personalized-ranking-validation-errors
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-runtime-personalized-ranking-validation-errors
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Key: personalize-runtime|GetPersonalizedRanking|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: a74906f4be9ba725fe41c10a9d792132b470dc39

# GetPersonalizedRanking inputList length refusal uses generic constraint wording instead of AWS's "Length of 'inputList' cannot be greater than 500"

> _Note: this issue was identified against the code base at commit `a74906f4be9ba725fe41c10a9d792132b470dc39`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPersonalizedRanking

## Description
Cause 1 of 1: GetPersonalizedRanking refuses an over-long `inputList` with the wrong error message text.

AWS: recorded behavior only — the Smithy model (services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime) declares `GetPersonalizedRanking.inputList` as required, target `InputList` (a list of `ItemID`, each @length max 256) and puts NO @length constraint on the list itself, so the 500-member cap is a server-side rule the model does not state. The recording shows AWS answering HTTP 400 with the modeled `InvalidInputException` (errorKind client, httpError 400; doc "Provide a valid value for the field or parameter.") and the message `Length of 'inputList' cannot be greater than 500`. In that message the fixed text is `Length of '` + <member name> + `' cannot be greater than ` + <limit>; the only variable parts are the offending input member name (`inputList`, taken from the request member that violated the rule) and the cap for that member (500). No request id, item id or per-run value appears in it.

Emulator: same HTTP status 400, but the body's `$.message` is the generic smithy-constraint sentence `Value at 'inputList' failed to satisfy constraint: Member must have length less than or equal to 500` — i.e. the emulator renders this refusal through a generic "Value at 'X' failed to satisfy constraint: ..." formatter rather than the per-field sentence Personalize Runtime words for a list-size violation.

Why: the message is part of the API contract for this error class. A client that matches on the refusal text (log assertions, user-facing surfacing of `InvalidInputException.message`, or test fixtures recorded against AWS) sees a sentence AWS never emits, and cannot tell from it which limit was exceeded in AWS's own vocabulary. The status (400) and error shape are right, so only the wording diverges — which makes the divergence silent to status-code-only handling and visible exactly where the message is consumed.

Fix: the input-validation / error-message layer for GetPersonalizedRanking in the personalize-runtime service crate — the list-size check must emit Personalize Runtime's own sentence (`Length of '<member>' cannot be greater than <limit>`) instead of delegating to the shared generic constraint-violation formatter. Note the open issue "Personalize error messages diverge from AWS wording on five refusals" (20261209T092121Z-personalize-error-messages-diverge-from-aws-wording-on.md) covers the `personalize` control-plane service, not personalize-runtime, and does not carry this replay key.

Traces: personalize-runtime-personalized-ranking-validation-errors#task#2 (expected 400 / `Length of 'inputList' cannot be greater than 500`, got 400 / `Value at 'inputList' failed to satisfy constraint: Member must have length less than or equal to 500`).

## Evidence
Replay cluster divergence_key=service=personalize-runtime|GetPersonalizedRanking|status=400->400|keys=$.message, verdict=mismatch.
Expected status 400, actual status 400.
detail: $.message: value_mismatch (expected "Length of 'inputList' cannot be greater than 500", got "Value at 'inputList' failed to satisfy constraint: Member must have length less than or equal to 500")
Smithy: GetPersonalizedRanking input member inputList -> InputList (list of ItemID, @length max 256 per member); NO @length on InputList; modeled errors InvalidInputException (400), ResourceNotFoundException (404); http POST /personalize-ranking.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture `personalize-runtime-personalized-ranking-validation-errors`, step `task#2`: POST /personalize-ranking with a valid campaignArn and userId and an `inputList` containing more than 500 item ids.
3. Observe HTTP 400 with body `{"message": "Value at 'inputList' failed to satisfy constraint: Member must have length less than or equal to 500"}`.
4. AWS answers HTTP 400 InvalidInputException with `{"message": "Length of 'inputList' cannot be greater than 500"}`.
