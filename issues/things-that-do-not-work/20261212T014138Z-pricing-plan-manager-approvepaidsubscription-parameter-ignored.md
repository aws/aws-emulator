Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: e4b02ef85acf8f00ce0201f6e7fccceafc4fd404

# The @idempotencyToken clientToken is discarded by every If-Match mutator, so an identical retry is answered with a stale-ETag refusal instead of the original response

_Filed: 2026-12-12T01:41:38Z_
_Operation: ApprovePaidSubscription | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `e4b02ef85acf8f00ce0201f6e7fccceafc4fd404`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ApprovePaidSubscriptionInput$clientToken` is an `@idempotencyToken` member whose model doc states what it is for: "A unique, case-sensitive identifier that you provide to ensure the request is handled only once." The handler destructures it into `_` and never reads, stores or compares it, so the token has no effect on anything.

Because the token is dropped, a client retrying the SAME request after a lost response cannot be recognised as a retry: the first call bumped the record's revision, so the retry carrying the same `clientToken` and the same `If-Match` is answered 400 ValidationException `Invalid or outdated ETag '<tag>': …` (crate::state::stale_etag), and a retry that first re-reads the new ETag is answered 400 by the status gate (`Cannot approve subscription <arn>: the subscription is ACTIVE; …`). There is therefore no path on which the caller's retried request is "handled only once" in the sense the crate itself defines for this very sentence.

This crate already holds the machinery and already states the rule for the same sentence: `CreateSubscription` records the token in the store's `idempotency` map and answers a replay with the subscription the token minted. Five more mutators discard the member the same way as this one: `CancelSubscription` (cancel_subscription.rs:189), `UpdateSubscription` (update_subscription.rs:195), `AssociateResourcesToSubscription` (associate_resources_to_subscription.rs:195), `DisassociateResourcesFromSubscription` (disassociate_resources_from_subscription.rs:217) and `CancelSubscriptionChange` (cancel_subscription_change.rs:185) — the last one being the only handler that states a reason for it in a comment.

## Evidence

Model (smithy_query doc, ApprovePaidSubscriptionInput$clientToken): "<p>A unique, case-sensitive identifier that you provide to ensure the request is handled only once.</p>"; the member is modelled `clientToken` (string, len 1..64, @idempotencyToken) — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/OPERATIONS.md:28.

Handler discards it — src/ops/approve_paid_subscription.rs:179-183:
```
        let ApprovePaidSubscriptionInput {
            arn,
            if_match,
            client_token: _,
        } = input;
```

The crate's own reading of that same sentence — src/state/subscription_identity.rs:5-15: "`clientToken` is \"a unique, case-sensitive identifier that you provide to ensure that the request is handled only once. …\" … The promise is about the SAME request: a token is a safe-retry handle on one request, not a name for whatever the caller sends next. So a replay is answered with the subscription the token minted only when the request is the same one".

The machinery that already exists — src/state.rs:644-648: "`clientToken` -> what that token stands for … so an `@idempotencyToken` replay returns the original subscription instead of creating a second one", reached by src/ops/create_subscription.rs:299 `if let Some(answer) = replay_answer(&store, client_token.as_deref(), &requested)`.

What the retry gets instead — src/state.rs:615-619:
```
pub fn stale_etag(if_match: &str) -> ValidationException {
    ValidationException {
        message: format!("Invalid or outdated ETag '{if_match}': retrieve current ETag and retry."),
```

Test coverage: `tests/all/client_token_request_identity.rs` and `tests/all/subscription_refusal_surface.rs` rule 6 pin token behaviour for `CreateSubscription` only; `grep -n clientToken tests/` shows no suite exercises the member on any of the six If-Match mutators, so nothing pins the current drop.

## Steps to Reproduce

1. CreateSubscription with planFamily "CloudFront", planTier "PRO", a valid distribution + web ACL pair and approvalMode "MANUAL" — the record is stored PENDING_APPROVAL with ETag "1".
2. Call ApprovePaidSubscription with that arn, header If-Match: 1 and body clientToken "t-1" — 200, the subscription is ACTIVE and the response ETag is "2".
3. Replay the byte-identical request (same clientToken "t-1", same If-Match: 1), as a client retrying a lost response does.
4. Observe 400 ValidationException "Invalid or outdated ETag '1': retrieve current ETag and retry." rather than the original 200 answer; re-reading the ETag and retrying instead yields 400 "Cannot approve subscription <arn>: the subscription is ACTIVE; it can be approved only while it is PENDING_APPROVAL."
5. grep -n "client_token: _" src/ops/*.rs — six mutators discard the member; only src/ops/create_subscription.rs resolves it against state.idempotency.
