Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 57c07ba73bd5c8c6a2ddc0c348511bfde84e27af

# datazone: SubscribedAssetListing.forms diverges on CreateSubscriptionRequest and is absent on AcceptSubscriptionRequest

> _Note: this issue was identified against the code base at commit `57c07ba73bd5c8c6a2ddc0c348511bfde84e27af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriptionRequest

## Description
The subscription-request surface does not project the published listing's form output into SubscribedListing.item.assetListing.forms. Two distinct causes, both in the same projection.

Cause 1 of 2: CreateSubscriptionRequest returns the wrong forms payload.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone) models CreateSubscriptionRequest output with SubscribedListing.item as the SubscribedListingItem union, whose assetListing member is SubscribedAssetListing; SubscribedAssetListing.forms targets Forms (a plain string) and is documented as "The forms attached to the published asset for which the subscription grant is created." The model does not state WHICH forms appear, so for that part: recorded behavior only. The recording shows forms as a JSON object string whose top-level keys are the form names carried by the PUBLISHED LISTING revision of the asset - in the recorded runs the service-generated amazon.datazone basic form keyed by its form name, carrying the asset's name (the sibling ListSubscriptions step in the same fixture records exactly that string shape). Status is 201 in both AWS and the emulator; the divergence is purely the body value.
  Emulator: returns the asset's own custom form payload instead - the forms string it emits is the formsInput the asset was created with (an object keyed by the caller's custom form name and its attribute values), not the published listing's form output. Replay reports $.subscribedListings[0].item.assetListing.forms: value_mismatch (expected the recorded listing-form shape, got the custom asset-form object the asset was created with).
  Why: a client that reads the subscription request to learn what was published parses forms expecting the listing's form output keyed by the published form names. It gets a differently keyed object, so form lookups by name miss, and any consumer that round-trips forms back into a listing or grant writes back content the listing never published. It also leaks the producer's raw asset-form input into the consumer-facing subscription view.
  Fix: the CreateSubscriptionRequest handler's response projection for SubscribedListing/SubscribedAssetListing - it must read forms from the listing revision being subscribed to rather than copying the asset's stored formsInput.
  Hypothesis: the projection resolves the asset record and echoes its stored forms field, skipping the listing's published form output entirely.
  Traces: datazone-approved-subscription-cancel#task#11 (representative); also datazone-subscription-approved-then-revoked#task#10.

Cause 2 of 2: AcceptSubscriptionRequest omits forms altogether.
  AWS: same modeled shape - AcceptSubscriptionRequest output carries subscribedListings[].item.assetListing, and SubscribedAssetListing.forms is populated with the published listing's forms string (recorded behavior: the field is present and non-null in the recording for this step). Status 200.
  Emulator: answers 200 but the member is absent from the serialized assetListing - replay reports $.subscribedListings[0].item.assetListing.forms: missing (expected a forms string, got None).
  Why: a client that accepts a subscription request and then reads the returned listing to render or validate the granted asset's metadata sees no forms at all, so it cannot distinguish "the listing publishes no forms" from "the field was dropped", and any code that dereferences forms on the accept response fails where it succeeds against AWS.
  Fix: the AcceptSubscriptionRequest handler's response projection / serializer for SubscribedAssetListing - it must emit the same forms member the create path emits (once Cause 1 makes that value the listing's form output).
  Traces: datazone-subscription-approved-then-revoked#task#14.

Neither cause is covered by an existing open issue. The adjacent open datazone issue "20261209T121748Z-datazone-approved-subscriptions-never-appear-in-listsubscriptions-and.md" owns the ListSubscriptions visibility gap and the DeleteProject subscription guard, not the forms projection on the create/accept responses; the other owned datazone clusters in this replay concern domains, projects, asset types and asset filters.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (score 58.6%, 79 divergence clusters, 77 of them already owned/stubbed).

Cause 1 - CreateSubscriptionRequest, expected 201, actual 201:
  $.subscribedListings[0].item.assetListing.forms: value_mismatch
    expected: the recorded listing-forms string (shape asserted, value not pinned) - a JSON object keyed by the published listing's form names, e.g. the service-generated basic form keyed by its form name with the asset's name as its only attribute
    actual:   '{"Feed":{"region_code":"emea","refresh":"hourly"}}' - the caller's custom asset-form input echoed back
  Cluster members: datazone-approved-subscription-cancel#task#11, datazone-subscription-approved-then-revoked#task#10.
  Corroborating recording in the same fixture (owned separately): the ListSubscriptions step records forms as '{"DZ_Internal_Basic_Form":{"name":"<asset name>"}}', i.e. keyed by the published form name with the asset name as its value - the name and value there are per-run values from the request, the top-level form-name keying is the requirement.

Cause 2 - AcceptSubscriptionRequest, expected 200, actual 200:
  $.subscribedListings[0].item.assetListing.forms: missing (expected a forms string, got None)
  Cluster member: datazone-subscription-approved-then-revoked#task#14.

No status, error code or error message diverges for either cause; both are body-content defects in the SubscribedAssetListing projection. Smithy cited: SubscribedAssetListing.forms -> Forms (string); SubscribedListingItem is a union with assetListing -> SubscribedAssetListing; SubscribedListing.item is required.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-approved-subscription-cancel, step task#11 (CreateSubscriptionRequest). The fixture creates a domain, a producer and a consumer project, a custom asset type, an asset carrying a custom form, publishes a listing, then requests a subscription. Compare $.subscribedListings[0].item.assetListing.forms in the 201 body against the recording: the emulator returns the asset's custom form input instead of the published listing's form output. Same at datazone-subscription-approved-then-revoked#task#10.
4. Cause 2: fixture datazone-subscription-approved-then-revoked, step task#14 (AcceptSubscriptionRequest). Approve the pending subscription request and read the 200 body: $.subscribedListings[0].item.assetListing has no forms member at all, where the recording has one.
