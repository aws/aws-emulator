Issue-Source: trace-sweep-divergence
Issue-Trace: endusermessaging-notify-code-configuration-channels-and-tags
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endusermessaging-notify-code-configuration-channels-and-tags endusermessaging-notify-code-configuration-validation-and-idempotency endusermessaging-notify-code-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationArn
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationId
Issue-Finder-Service: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Trace-Services: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Commit: ed882ad7280d1612988047b88e0412523141020b

# endusermessaging CreateNotifyCodeConfiguration reports a minted identifier and ARN of the wrong shape

> _Note: this issue was identified against the code base at commit `ed882ad7280d1612988047b88e0412523141020b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotifyCodeConfiguration

## Description
The emulator answers CreateNotifyCodeConfiguration with HTTP 200 and a well-formed body, but the system-generated values it reports on the created resource - notifyCodeConfiguration.notifyCodeConfigurationId, and the notifyCodeConfiguration.notifyCodeConfigurationArn built from it - do not have the shape the recorded responses have. The corpus does not assert the literal text of either member (both are recorded as '<shaped-not-asserted>', because a generated id differs per run); it asserts their SHAPE, and the emulator's values fail that assertion on every CreateNotifyCodeConfiguration step in the corpus. This is ONE defect - how this service mints and renders the identifier of the notify-code-configuration resource - with 2 causes below, distinguished by which of the two members the replay flagged.

THIS ISSUE HAS 2 CAUSES. Both must be closed before submitting.

Cause 1 of 2: notifyCodeConfigurationId AND notifyCodeConfigurationArn both diverge in shape on create.
  AWS: recorded behavior only for the concrete id/ARN shape. Smithy (services/service-com-amazonaws-endusermessaging-endusermessaging/smithy-model): CreateNotifyCodeConfiguration POST /v1/notify-code-configurations -> 200, output member notifyCodeConfiguration (required, NotifyCodeConfiguration); NotifyCodeConfiguration.notifyCodeConfigurationId is required, targets NotifyCodeConfigurationId @length(1..64) @pattern ^[A-Za-z0-9_-]+$; NotifyCodeConfiguration.notifyCodeConfigurationArn is required, targets AmazonResourceName @length(20..256) @pattern ^arn:[A-Za-z0-9_:/-]+$. NotifyCodeConfigurationIdOrArn documents the id as opaque ('Treat identifiers as opaque values and don't assume a length or format'), so the model pins neither a width nor a character class - the required shape is the one the recording carries, and the recording is where the fixer must read it (re-replay the two fixtures named under Traces and compare the shape signature the comparator reports, rather than guessing a width).
  Emulator: on a fresh create it mints the id as the resource prefix 'ncc', a hyphen, and a 17-character body drawn from the lowercase hexadecimal digits only, and builds the ARN as arn:<partition>:end-user-messaging:<region>:<account>:notify-code-configuration/<that id>. Replay observed id 'ncc-8c76690f317001fdb' and ARN 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-8c76690f317001fdb'; both status codes are 200, so nothing but these two values diverges. The comparator rejected the shape of both members. (The literal digits, region and account in that example are per-run values, not requirements; the 'ncc-' + 17-lowercase-hex form and the ARN's resource layout are.)
  Why: a client stores the id and the ARN it gets back from a create and round-trips them into GetNotifyCodeConfiguration/UpdateNotifyCodeConfiguration/DeleteNotifyCodeConfiguration, into IAM resource policies and into its own recorded fixtures. A generated identifier whose width or character class differs from AWS's passes against the emulator and then fails against AWS wherever the value is validated, sized, or compared against a stored copy - and an ARN that embeds it is wrong in the same way, in a value that is often pattern-matched.
  Fix: the notify-code-configuration identifier minting in this service's state (the resource's mint function and the shared minted-id helper it calls, whose body width is currently inherited from the brand-profile identifier constant), and the ARN builder for this resource that embeds the minted id. Not the handler: the handler already reports the stored record faithfully through the single resource view.
  Traces: endusermessaging-notify-code-configuration-channels-and-tags#task#1 (representative), endusermessaging-notify-code-configuration-validation-and-idempotency#task#2.

Cause 2 of 2: notifyCodeConfigurationId diverges in shape on create in the lifecycle fixture, where the ARN assertion passes.
  AWS: recorded behavior only; same modeled members and constraints as Cause 1. Here only the bare identifier's shape is rejected, which localises the fault to the minted identifier itself rather than to the ARN layout around it.
  Emulator: id 'ncc-89ebbdcaefd7b335a' - again the prefix 'ncc', a hyphen and a 17-character lowercase-hex body - reported with status 200 where 200 was expected. The ARN on this step satisfied its assertion, so the divergence is carried entirely by the identifier.
  Why: the identifier reported by the create is the handle every later call in a client's flow uses; its shape being wrong is the part a client can observe and depend on even when the ARN happens to pass a coarser check.
  Fix: same component as Cause 1 - the minted identifier for this resource (prefix, body width and body character class). Closing Cause 1 by changing only the ARN builder would leave this cause open.
  Traces: endusermessaging-notify-code-configuration-lifecycle#task#1.

Neither open endusermessaging issue covers this: 20261117T042000Z-endusermessaging-createbrandprofile-attributescreated-undercounts-the-service-default-attribute.md and 20261207T225839Z-endusermessaging-default-brand-profile-attribute-template-omits-the.md are both about the brand-profile default attribute template, not about notify-code-configuration identifier minting.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 113 steps, 102 passed, 11 mismatched.

Cause 1 - divergence_key service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationArn,$.notifyCodeConfiguration.notifyCodeConfigurationId
  fixture endusermessaging-notify-code-configuration-channels-and-tags step task#1 (also endusermessaging-notify-code-configuration-validation-and-idempotency#task#2)
  expected status 200, actual status 200
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-8c76690f317001fdb')
  $.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-8c76690f317001fdb')

Cause 2 - divergence_key service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationId
  fixture endusermessaging-notify-code-configuration-lifecycle step task#1
  expected status 200, actual status 200
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-89ebbdcaefd7b335a')

Expected (AWS): the create reports an identifier of the shape the recording carries for a notify-code-configuration id, and an ARN of that service/resource embedding it; the recording asserts that shape and not the literal value, so any value of the right shape passes.
Actual (emulator): an identifier of the form 'ncc-' + 17 lowercase hexadecimal characters, and the ARN arn:aws:end-user-messaging:<region>:<account>:notify-code-configuration/<that id>, whose shape the recording rejects.

Source of the emulated values: services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs - MINTED_ID_DIGITS (b"0123456789abcdef", line ~89), MINTED_ID_BODY_LENGTH = BRAND_PROFILE_ID_BODY_LENGTH = 17 (lines ~80-96), minted_id() (line ~109), mint_notify_code_configuration_id() (line ~298), notify_code_configuration_arn() (line ~611), notify_code_configuration_view() (line ~783); handler services/service-com-amazonaws-endusermessaging-endusermessaging/src/ops/create_notify_code_configuration.rs lines 251-273.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture endusermessaging-notify-code-configuration-channels-and-tags, step task#1 - POST /v1/notify-code-configurations with a notifyCodeConfigurationName plus channel parameters and tags. The response is 200, and the shape assertions on $.notifyCodeConfiguration.notifyCodeConfigurationId and $.notifyCodeConfiguration.notifyCodeConfigurationArn both fail. The same divergence reproduces on endusermessaging-notify-code-configuration-validation-and-idempotency, step task#2.
4. Cause 2: replay fixture endusermessaging-notify-code-configuration-lifecycle, step task#1 - the first create of that fixture. The response is 200 and the shape assertion on $.notifyCodeConfiguration.notifyCodeConfigurationId fails (the ARN assertion passes on this step).
5. Compare the shape the fixtures assert for the identifier against the emulator's 'ncc-' + 17-lowercase-hex form; re-replay both fixtures after changing the minting so every CreateNotifyCodeConfiguration step passes.
