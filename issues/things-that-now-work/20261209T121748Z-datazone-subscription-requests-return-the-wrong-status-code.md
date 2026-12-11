Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-accepted-subscription-request-listed-and-held
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-accepted-subscription-request-listed-and-held datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked datazone-subscription-grant-custom-target-lifecycle
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.glossaryTerms
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|status
Issue-Key: datazone|GetSubscriptionRequestDetails|2xx->2xx|$.creatorName
Issue-Key: datazone|GetSubscriptionRequestDetails|2xx->2xx|$.subscribedListings[*].item.assetListing.glossaryTerms
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.createdAt
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.createdBy
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.domainId
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.id
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.requestReason
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.status
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.subscribedListings
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.subscribedPrincipals
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.updatedAt
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|status
Issue-Key: datazone|GetSubscription|4xx->4xx|$.message
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone subscription requests return the wrong status code and an incomplete listing projection

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriptionRequest

## Description
Subscription-request creation answers with the wrong HTTP status and an under-populated subscribed-listing projection, acceptance is rejected outright, and the not-found text is wrong. 6 net-new causes are bundled here.

Cause 1 of 6 — CreateSubscriptionRequest returns 200 instead of 201 and omits subscribedListings[].item.assetListing.glossaryTerms.
AWS: Smithy CreateSubscriptionRequest -> POST /v2/domains/{domainIdentifier}/subscription-requests (the on-disk model declares code 200, but the recorded service answers 201 Created — recorded behavior wins for the wire status). The recorded body's subscribed listing item carries glossaryTerms as an empty list when the listed asset has no terms.
Emulator: 200 and no glossaryTerms key.
Why: a client that checks for 201 on create treats the request as a non-create response; iterating glossaryTerms yields null.
Fix: the CreateSubscriptionRequest handler's response status and its SubscribedListing/AssetListing serializer.
Traces: datazone-accepted-subscription-request-listed-and-held#task#10.

Cause 2 of 6 — GetSubscriptionRequestDetails omits creatorName and the listing's glossaryTerms.
AWS: the recorded GetSubscriptionRequestDetails 200 carries creatorName (the display name of the requester, derived from the creating user profile) and subscribedListings[].item.assetListing.glossaryTerms [].
Emulator: both keys absent.
Why: an approval UI showing who requested the subscription renders an empty requester.
Fix: the GetSubscriptionRequestDetails serializer (resolve the creator profile; project glossaryTerms).
Traces: datazone-accepted-subscription-request-listed-and-held#task#14.

Cause 3 of 6 — CreateSubscriptionRequest returns 200, the wrong assetListing.forms and no glossaryTerms.
AWS: the recorded 201 body's assetListing.forms is the published listing's form payload — the DZ_Internal_Basic_Form content of the listed asset (the recording shows the asset's name/description form), not the asset's custom form values; glossaryTerms is [].
Emulator: 200, forms carries the asset's custom form JSON (e.g. the request's own form content) and glossaryTerms is absent.
Why: a consumer reading the subscribed listing's forms sees a different document than AWS returns, so listing metadata rendered from it is wrong.
Fix: the subscription-request handler's listing snapshot (which form it copies into assetListing.forms) + serializer.
Traces: datazone-approved-subscription-cancel#task#11 (also datazone-subscription-approved-then-revoked#task#10).

Cause 4 of 6 — CreateSubscriptionRequest returns 200 instead of 201 on the grant-target fixture.
AWS: recorded status 201 Created.
Emulator: 200.
Why/Fix: as cause 1 (status only in this cluster).
Traces: datazone-subscription-grant-custom-target-lifecycle#setup#19.

Cause 5 of 6 — AcceptSubscriptionRequest returns 400 where AWS returns 200.
AWS: the recorded AcceptSubscriptionRequest answers 200 with the request's id, domainId, status ACCEPTED, requestReason, createdAt/createdBy/updatedAt and the subscribedListings / subscribedPrincipals snapshots.
Emulator: 400 with none of those members — the accept is refused for a request AWS accepts.
Why: the entire publish/subscribe approval flow is unusable; no subscription is ever granted.
Fix: the AcceptSubscriptionRequest handler's precondition checks (it rejects a PENDING request the recording accepts) and its output projection.
Traces: datazone-subscription-approved-then-revoked#task#14.

Cause 6 of 6 — GetSubscription's 404 message does not match AWS.
AWS: the recorded 404 body is {"message": "subscription entity not found"} — fixed text, no variable parts.
Emulator: "Subscription not found".
Why: clients matching AWS's wording do not recognise the error.
Fix: the ResourceNotFoundException message in the GetSubscription handler.
Traces: datazone-subscription-approved-then-revoked#task#19.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-accepted-subscription-request-listed-and-held#task#10 (CreateSubscriptionRequest): "status: expected 201, got 200"; "$.subscribedListings[0].item.assetListing.glossaryTerms: missing (expected [], got None)".
- #task#14 (GetSubscriptionRequestDetails): "$.creatorName: missing"; glossaryTerms missing.
- datazone-approved-subscription-cancel#task#11 (2 affected): status 201 vs 200; "$...assetListing.forms: value_mismatch (expected '<shaped-not-asserted>', got '{\"Feed\":{\"region_code\":\"emea\",\"refresh\":\"hourly\"}}')"; glossaryTerms missing.
- datazone-subscription-grant-custom-target-lifecycle#setup#19: "status: expected 201, got 200".
- datazone-subscription-approved-then-revoked#task#14 (AcceptSubscriptionRequest): "status: expected 200, got 400" with createdAt, createdBy, domainId, id, requestReason, status ACCEPTED, subscribedListings, subscribedPrincipals, updatedAt all missing.
- #task#19 (GetSubscription 404/404): expected 'subscription entity not found', got 'Subscription not found'.
Model: CreateSubscriptionRequest POST .../subscription-requests (model code 200; recorded wire status 201); output requires subscribedListings/subscribedPrincipals.

## Steps to Reproduce
1. POST .../subscription-requests for a published listing — the response is 200, not 201, and subscribedListings[0].item.assetListing has no glossaryTerms.
2. GET .../subscription-requests/{id} — creatorName absent.
3. Compare assetListing.forms with the published listing's basic form.
4. PUT .../subscription-requests/{id}/accept — 400 instead of 200 with status ACCEPTED.
5. GET .../subscriptions/{unknown} — message 'Subscription not found' instead of 'subscription entity not found'.
6. Replay datazone-accepted-subscription-request-listed-and-held step task#10 and the steps in trace_ids.
