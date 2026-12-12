Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 1af426af7eb786d5fdca8c2e8559f9ac6d48c2dc

# A stale If-Match ETag is answered with ValidationException (400) instead of the modelled ConflictException (409)

_Filed: 2026-12-12T00:48:47Z_
_Operation: UpdateSubscription | Class: error-response_

> _Note: this issue was identified against the code base at commit `1af426af7eb786d5fdca8c2e8559f9ac6d48c2dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every mutating operation of this service takes a `@required` `ifMatch` header and resolves the record through the one shared helper `ComAmazonawsPricingplanmanagerAwspricingplanmanagerState::resolve_for_mutation`. When the caller's `If-Match` does not equal the record's current eTag the helper yields `PreconditionFailure::ETagMismatch`, and `PreconditionFailure::into_operation_error` maps that arm to the operation's `ValidationException` (HTTP 400) with the sentence "Invalid or outdated ETag '<tag>': retrieve current ETag and retry."

The model documents that exact failure mode as the ConflictException: `ConflictException`'s own doc sentence names a non-matching `If-Match` ETag as its trigger and states the remedy ("Retrieve the latest version and retry"). So for the one condition the model names as the conflict, the handlers answer a different modelled error and a different HTTP status. A client that implements optimistic concurrency by branching on 409 (re-read, re-send) never sees 409 for a lost version from this emulator; it sees 400, the class the same service uses for malformed/business-rule input, and the one class a caller is told to correct its input for.

This affects all six If-Match mutators — ApprovePaidSubscription, AssociateResourcesToSubscription, CancelSubscription, CancelSubscriptionChange, DisassociateResourcesFromSubscription, UpdateSubscription — because the mapping is made once in `crate::state`; they are one issue because they are one line of code.

Note the crate's own comment argues the opposite partition (409 is "reserved for a request that carries the record's current version and is refused by the record's own state"), but the model sentence states the trigger for ConflictException directly, and the remedy it prescribes — re-read and retry — is precisely what the comment claims a 409 may not be used for.

## Evidence

Smithy model, `ConflictException` (smithy_query query="shape", shape="ConflictException"):

  "doc": "<p>The request conflicts with the current state of the resource. This typically occurs when the <code>ETag</code> value in the <code>If-Match</code> header does not match the current version of the subscription. Retrieve the latest version and retry.</p>",  "httpError": 409

The same sentence is reproduced in every mutator's generated header, e.g. `src/ops/update_subscription.rs:78`:

    //! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the
    //!   resource. This typically occurs when the ETag value in the If-Match header does not
    //!   match the current version of the subscription. Retrieve the latest version and retry.

What the code does instead — `src/state.rs:545-548`:

        match self {
            Self::NotFound => not_found(subscription_not_found(arn)),
            Self::ETagMismatch => validation(stale_etag(if_match)),
        }

`src/state.rs:615-619`:

    pub fn stale_etag(if_match: &str) -> ValidationException {
        ValidationException {
            message: format!("Invalid or outdated ETag '{if_match}': retrieve current ETag and retry."),

and `src/state.rs:746-748` is the condition that reaches it:

        if record.etag() != if_match {
            return Err(PreconditionFailure::ETagMismatch);
        }

Called with the operation's own `ValidationException` constructor from each mutator, e.g. `src/ops/update_subscription.rs:211-220`:

        let record = store
            .resolve_for_mutation(&arn, &if_match)
            .map_err(|failure| {
                failure.into_operation_error(
                    &arn,
                    &if_match,
                    UpdateSubscriptionErrorModeled::ResourceNotFoundException,
                    UpdateSubscriptionErrorModeled::ValidationException,
                )
            })?;

Test coverage pinning the current (contradicting) behaviour, which would have to be updated: `tests/all/precondition_failure_is_one_mapping.rs:13-15` ("a tag that is not the record's current version is HTTP 400 `ValidationException`") and `tests/all/a_lost_version_is_the_validation_class.rs:118-124` (asserts `(400, Some("ValidationException"))` for a rejected tag). Their stated reason — "an `If-Match` value that is not the subscription's current entity tag is a value the caller must correct" (`tests/all/a_lost_version_is_the_validation_class.rs:7-9`) — is the proposition the quoted model sentence contradicts.

## Steps to Reproduce

1. POST /v1/CreateSubscription with {"planFamily":"CloudFront","planTier":"BUSINESS","resourceArns":[<one distribution>,<one web ACL>],"approvalMode":"IMMEDIATE"} and note the `ETag` response header.
2. POST /v1/UpdateSubscription with {"arn":"<arn>","planTier":"PREMIUM"} and header `If-Match: 0` (a tag the service issued for no current version of this record).
3. Observe HTTP 400 with `__type` ValidationException and message "Invalid or outdated ETag '0': retrieve current ETag and retry."
4. Expected per the model's ConflictException doc ("This typically occurs when the ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."): HTTP 409 ConflictException naming the subscription in its @required `resourceId`.
5. Repeat with ApprovePaidSubscription, CancelSubscription, CancelSubscriptionChange, AssociateResourcesToSubscription and DisassociateResourcesFromSubscription — all six answer 400 through the same `PreconditionFailure::ETagMismatch` arm.
