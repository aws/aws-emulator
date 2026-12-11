Issue-Source: trace-sweep-divergence
Issue-Trace: pricing-plan-manager-free-subscription-token-replay-and-etag-rules
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pricing-plan-manager-free-subscription-token-replay-and-etag-rules
Issue-Shape-Id: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Key: pricing-plan-manager|CancelSubscription|4xx->4xx|$.message
Issue-Key: pricing-plan-manager|CancelSubscription|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: pricing-plan-manager|CancelSubscription|4xx->4xx|status
Issue-Commit: b1ad8c1cffc3a397fe27fd9b05635b47a54e0d93

# Stale If-Match on CancelSubscription returns ConflictException 409 instead of ValidationException 400

> _Note: this issue was identified against the code base at commit `b1ad8c1cffc3a397fe27fd9b05635b47a54e0d93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSubscription

## Description
Cause 1 of 1: the ETag precondition failure path of pricing-plan-manager CancelSubscription is mapped to the wrong error class, with the wrong HTTP status, the wrong x-amzn-errortype and the wrong message text.

AWS: Smithy (com.amazonaws.pricingplanmanager) models CancelSubscription with a required `ifMatch` member bound to the If-Match header (CancelSubscriptionInput.ifMatch, httpHeader If-Match, required) and binds BOTH ValidationException (httpError 400) and ConflictException (httpError 409) to the operation, so the model alone does not choose between them. The recorded response resolves it: an If-Match value that is not the subscription's current ETag is refused as ValidationException with HTTP status 400 and the message `Invalid or outdated ETag '<ifMatch>': retrieve current ETag and retry.` In that message the fixed text is "Invalid or outdated ETag '" and "': retrieve current ETag and retry."; the single variable part is the rejected If-Match value, taken verbatim from the request's If-Match header (the recording's `sim2real-stale-etag` is one request's value filling the template, not part of it). The error shape the wire carries in x-amzn-errortype is therefore ValidationException, and the subscription is left untouched (its state and ETag are unchanged, so a retry with the current ETag succeeds).

Emulator: the same step is answered with HTTP 409, x-amzn-errortype `ConflictException`, and the message "The ETag value 'sim2real-stale-etag' in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry." Replay reports `status: expected 400, got 409`, `$.message: value_mismatch`, and `$headers.x-amzn-errortype: shape_mismatch (got 'ConflictException')`. So all three of status, error code and message diverge; the emulator has classified a precondition/validation failure on a request header as a resource-state conflict.

Why: ValidationException and ConflictException are distinct modeled error shapes and every AWS SDK deserializes them into distinct exception types. A client that catches ValidationException to re-read the subscription and retry the cancel with a fresh ETag never enters that branch against the emulator and the call surfaces as an unhandled error; conversely retry/backoff middleware keyed on ConflictException (commonly treated as a transient state conflict worth retrying) will retry a request that can never succeed until the ETag is refreshed. Status-code based handling also diverges: 400 is a non-retryable client error, 409 is routinely retried. Clients that discriminate a stale-ETag refusal from a genuine state conflict by the documented message text break as well.

Fix: the If-Match/ETag precondition check in the CancelSubscription handler's validation in the pricing-plan-manager crate. The mismatched-ETag branch must raise ValidationException (400) with AWS's wording and interpolate the rejected If-Match value from the request; ConflictException must be reserved for an actual conflicting subscription state (e.g. a pending scheduled change). The sibling ifMatch-taking mutators (UpdateSubscription, CancelSubscriptionChange, ApprovePaidSubscription, the resource association/disassociation writers) should be audited for the same mis-mapping.

Related open issues, none of which covers this wire step: 20261208T123625Z-cloudfront-pricing-plan-manager-wafv2-cancelsubscription-with-a-stale-if-match-is-refused.md records the same root cause from the BEHAVIORAL corpus (Issue-Corpus: simparity-behavioral-aws-v1) and carries no wire replay key, so this wire divergence is not gated by it; 20261208T010120Z-pricing-plan-manager-cancelsubscriptionchange-wrong-behavior.md and 20261208T010120Z-pricing-plan-manager-approvepaidsubscription-validation.md concern clock-ordering and a missing pending-change refusal in other mutators, not this error-class mapping.

Traces: pricing-plan-manager-free-subscription-token-replay-and-etag-rules#task#12 (CancelSubscription replayed with an If-Match value that is not the subscription's current ETag).

## Evidence
Fixture pricing-plan-manager-free-subscription-token-replay-and-etag-rules, step task#12, operation CancelSubscription (service pricing-plan-manager), verdict mismatch.

Expected (recorded AWS response): HTTP 400; x-amzn-errortype naming the ValidationException shape; body message "Invalid or outdated ETag 'sim2real-stale-etag': retrieve current ETag and retry." — fixed text "Invalid or outdated ETag '" + <If-Match value from the request> + "': retrieve current ETag and retry."

Actual (emulator): HTTP 409; x-amzn-errortype: ConflictException; body message "The ETag value 'sim2real-stale-etag' in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."

Replay detail, verbatim:
  status: expected 400, got 409
  $.message: value_mismatch (expected "Invalid or outdated ETag 'sim2real-stale-etag': retrieve current ETag and retry.", got "The ETag value 'sim2real-stale-etag' in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry.")
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')

Model reference: CancelSubscription input ifMatch -> httpHeader If-Match, required; errors include ValidationException (httpError 400) and ConflictException (httpError 409).

## Steps to Reproduce
1. Replay fixture pricing-plan-manager-free-subscription-token-replay-and-etag-rules against the emulator (replay_wire_corpus); the divergence is step task#12.
2. Equivalently, by hand against pricing-plan-manager: CreateSubscription for a FREE plan family/tier and poll GetSubscription until it is ACTIVE; record the returned ETag E.
3. Call CancelSubscription(arn=<subscription arn>, If-Match=<any value that is not E>, clientToken=<fresh token>).
4. Observe the response status, the x-amzn-errortype header and the body message: AWS answers 400 with the ValidationException shape and "Invalid or outdated ETag '<the rejected If-Match value>': retrieve current ETag and retry."; the emulator answers 409 with x-amzn-errortype ConflictException and its own "...does not match the current version of the subscription..." message.
5. Confirm the refusal did not mutate state (GetSubscription still ACTIVE with eTag E) and that CancelSubscription with If-Match=E then succeeds.
