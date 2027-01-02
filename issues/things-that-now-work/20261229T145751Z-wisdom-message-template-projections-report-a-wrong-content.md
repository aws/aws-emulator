Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-email-template-header-name-colon
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-email-template-header-name-colon qconnect-message-template-version-content-checksum-grammar qconnect-push-template-empty-image-icon-url qconnect-template-default-account-number-length qconnect-render-template-birth-date-length
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|CreateMessageTemplate|2xx->2xx|$.messageTemplate.messageTemplateContentSha256
Issue-Key: wisdom|GetMessageTemplate|2xx->2xx|$.messageTemplate.messageTemplateContentSha256
Issue-Key: wisdom|CreateMessageTemplate|2xx->2xx|$.messageTemplate.channel
Issue-Key: wisdom|GetMessageTemplate|2xx->2xx|$.messageTemplate.channel
Issue-Key: wisdom|CreateMessageTemplate|2xx->2xx|$.messageTemplate.attributeTypes[*]
Issue-Key: wisdom|GetMessageTemplate|2xx->2xx|$.messageTemplate.attributeTypes[*]
Issue-Key: wisdom|RenderMessageTemplate|2xx->2xx|$.attachments
Issue-Key: wisdom|RenderMessageTemplate|2xx->2xx|$.attributesNotInterpolated[*]
Issue-Key: wisdom|RenderMessageTemplate|2xx->2xx|$.content.email.body.plainText.content
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: c7199dba3dd286956ecb3abd1291ab4768acc911

# wisdom: message-template projections report a wrong content checksum, channel and attributeTypes

> _Note: this issue was identified against the code base at commit `c7199dba3dd286956ecb3abd1291ab4768acc911`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMessageTemplate

## Description
Seven causes in the message-template read/write projection: successful (HTTP 200) responses carry derived members whose values are computed by rules of the emulator's own design — the content checksum, the derived channel, the derived attributeTypes list — and RenderMessageTemplate's output omits a modeled member and fails to interpolate a supplied attribute. Status and error code match everywhere; the divergence is in the body of a success. Severity MEDIUM (no status class changes), but the values are deterministic functions of caller-supplied content, so they are reproducible requirements and not environmental noise.

Cause 1 of 7: CreateMessageTemplate reports a wrong messageTemplateContentSha256 for an email template (fixture qconnect-email-template-header-name-colon, step task#4).
  AWS: Smithy model MessageTemplateData.messageTemplateContentSha256 is @required, targets MessageTemplateContentSha256 (@length 1..64, pattern ^[a-zA-Z0-9]+$), documented as "The checksum value of the message template content that is referenced by the $LATEST qualifier... It's calculated by content, language, defaultAttributes and Attachments of the message template." The model fixes neither the preimage nor the encoding, so the requirement is the recorded behavior: a 64-character lowercase hex digest over AWS's canonicalisation of exactly those four parts, identical for identical content.
  Emulator: HTTP 200 with a well-formed 64-hex digest that is a different value for the same template, because it digests a JSON preimage it assembles itself.
  Why: messageTemplateContentSha256 is the client's content fingerprint and the token CreateMessageTemplateVersion takes as a precondition; a client that computes or caches the digest, or compares it across environments, sees a permanent silent mismatch and concludes the content differs when it does not.
  Fix: the shared message-template content-checksum preimage builder in the state layer (every projection reads it), not the individual handlers.
  Traces: qconnect-email-template-header-name-colon#task#4 (representative), qconnect-message-template-version-content-checksum-grammar#task#2 (same cluster).

Cause 2 of 7: GetMessageTemplate reports the same wrong checksum on read-back (fixture qconnect-email-template-header-name-colon, step task#5).
  AWS: GetMessageTemplate -> ExtendedMessageTemplateData carries the same @required member under the same rule, and an unmodified template reads back the digest its create reported.
  Emulator: HTTP 200 with the same wrong digest as Cause 1 — self-consistent with its own create, so the fault is the shared rule and not a read/write disagreement.
  Why: a client re-reading a template to confirm a handed-out checksum gets a consistent but non-AWS value, so drift and optimistic-concurrency checks written against AWS never match.
  Fix: same component as Cause 1; nothing belongs in the GetMessageTemplate handler.
  Traces: qconnect-email-template-header-name-colon#task#5.

Cause 3 of 7: CreateMessageTemplate derives the wrong channel for a PUSH template (fixture qconnect-push-template-empty-image-icon-url, step task#3).
  AWS: Smithy model MessageTemplateData.channel targets Channel (@sensitive string) and is distinct from the @required channelSubtype (ChannelSubtype enum: EMAIL, SMS, WHATSAPP, PUSH); channel is service-derived, not caller-supplied. Recorded: for a template created with channelSubtype PUSH, AWS reports channel 'NOTIFICATION'. The checksum member diverges on the same response for the reason in Cause 1.
  Emulator: HTTP 200 with channel 'CHAT' — it reports the chat channel for every subtype instead of mapping PUSH to the notification channel.
  Why: clients route templates by channel (a notification template is not usable on a chat contact); a PUSH template labelled CHAT is mis-filed by any consumer that groups or filters on the member, and the mislabelling is invisible because the response is a 200.
  Fix: the message-template channel-derivation component — map channelSubtype to channel per subtype rather than defaulting to CHAT.
  Traces: qconnect-push-template-empty-image-icon-url#task#3.

Cause 4 of 7: GetMessageTemplate reads back the wrong channel for a PUSH template (fixture qconnect-push-template-empty-image-icon-url, step task#4).
  AWS: the read projection reports the same derived channel 'NOTIFICATION' for a PUSH template.
  Emulator: HTTP 200 with channel 'CHAT' (and the Cause 1 checksum), consistent with its own create.
  Why: as Cause 3, on the read path a client actually uses to enumerate templates.
  Fix: same derivation component as Cause 3.
  Traces: qconnect-push-template-empty-image-icon-url#task#4.

Cause 5 of 7: CreateMessageTemplate derives attributeTypes from defaultAttributes instead of from the content (fixture qconnect-template-default-account-number-length, step task#4).
  AWS: Smithy model MessageTemplateData.attributeTypes targets MessageTemplateAttributeTypeList (@uniqueItems; MessageTemplateAttributeType values SYSTEM, AGENT, CUSTOMER_PROFILE, CUSTOM, CASE), documented as "The types of attributes that the message template contains". Recorded: for a template whose body interpolates no attribute but whose defaultAttributes carries a customerProfileAttributes entry, AWS reports attributeTypes [] — the list reflects the attributes REFERENCED BY THE CONTENT, not the ones present in defaultAttributes.
  Emulator: HTTP 200 with attributeTypes ['CUSTOMER_PROFILE'] (plus the Cause 1 checksum divergence) — it derives the list from the defaultAttributes map.
  Why: attributeTypes tells a client which attribute sources it must supply at render time; an invented CUSTOMER_PROFILE entry makes a client fetch and pass a customer profile for a template that references none, and a client that validates its render inputs against the list refuses or over-supplies.
  Fix: the message-template attribute-type derivation in the state layer — scan the content's placeholders, not the defaultAttributes keys.
  Traces: qconnect-template-default-account-number-length#task#4.

Cause 6 of 7: GetMessageTemplate reads back the invented attributeTypes entry (fixture qconnect-template-default-account-number-length, step task#5).
  AWS: the read projection reports the same content-derived attributeTypes [] for that template.
  Emulator: HTTP 200 with ['CUSTOMER_PROFILE'] and the wrong checksum, consistent with its own create.
  Why: as Cause 5, on the read path.
  Fix: same derivation component as Cause 5.
  Traces: qconnect-template-default-account-number-length#task#5.

Cause 7 of 7: RenderMessageTemplate does not interpolate a supplied attribute and omits attachments (fixture qconnect-render-template-birth-date-length, step task#3).
  AWS: Smithy model RenderMessageTemplate output carries content (MessageTemplateContentProvider), attributesNotInterpolated (MessageTemplateAttributeKeyList, @uniqueItems, @sensitive) and attachments (MessageTemplateAttachmentList, @uniqueItems). Recorded: when the caller supplies the attribute the template references, AWS returns HTTP 200 with the rendered content (the attribute's value substituted into the body), attributesNotInterpolated EMPTY, and attachments present as an empty list for a template with no attachments.
  Emulator: HTTP 200 but (a) omits attachments entirely instead of serializing [], (b) lists the supplied attribute key in attributesNotInterpolated, and (c) leaves the body un-substituted at that placeholder — so a value the caller did pass is reported as not interpolated.
  Why: the client reads attributesNotInterpolated to decide whether the rendered message is complete; a supplied attribute reported there makes the client believe its own input was rejected, and the delivered body is missing the substituted text. The absent attachments member additionally forces a client to distinguish null from empty where AWS always sends a list.
  Fix: the RenderMessageTemplate rendering component — the attribute-resolution step that decides interpolated vs not-interpolated (it must honour large/boundary-length values), and its serializer, which must always emit attachments.
  Traces: qconnect-render-template-birth-date-length#task#3.

Related but NOT covering: the open issue 20261215T080442Z-qconnect-message-template-content-checksum-is-digested-over.md carries the same checksum root cause for the two steps of fixture qconnect-email-message-template-iso-timestamps, filed under service token 'qconnect'; the steps above are reported under service token 'wisdom' and are not in its replay key, so Causes 1-6 here are net-new. Fixing the shared preimage builder will close both.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200). Seven mismatch clusters, all service 'wisdom', every one expected_status 200 / actual_status 200:

Cause 1 — qconnect-email-template-header-name-colon#task#4, CreateMessageTemplate (affected_count 2; also qconnect-message-template-version-content-checksum-grammar#task#2):
  $.messageTemplate.messageTemplateContentSha256: value_mismatch — expected 'c6a7c7b5ec7288e000e9c329b1911750c7ac7b96dba3322947c2756a1b49aa02', got '7d85da2e800389c995cb3ed06a358319d1aea3f90de40e84be3aff5631e16b42'

Cause 2 — qconnect-email-template-header-name-colon#task#5, GetMessageTemplate:
  $.messageTemplate.messageTemplateContentSha256: value_mismatch — same expected/actual pair as Cause 1

Cause 3 — qconnect-push-template-empty-image-icon-url#task#3, CreateMessageTemplate:
  $.messageTemplate.channel: value_mismatch — expected 'NOTIFICATION', got 'CHAT'
  $.messageTemplate.messageTemplateContentSha256: value_mismatch — expected 'bc2ddfb934aa5dd4b189e1cfe476a4943a0a7824ea8c6f31b049792459be81fa', got '62382813dcb46ff7ca98547e3102a9612f552f275d2e43abd95df13f32655619'

Cause 4 — qconnect-push-template-empty-image-icon-url#task#4, GetMessageTemplate:
  $.messageTemplate.channel: value_mismatch — expected 'NOTIFICATION', got 'CHAT'
  $.messageTemplate.messageTemplateContentSha256: value_mismatch — same pair as Cause 3

Cause 5 — qconnect-template-default-account-number-length#task#4, CreateMessageTemplate:
  $.messageTemplate.attributeTypes[0]: extra — expected None, got 'CUSTOMER_PROFILE'
  $.messageTemplate.messageTemplateContentSha256: value_mismatch — expected '106df20a961ee52c62507baccab4048fad7bcf8e0b499c995d25a8f4c7037bc7', got 'db11b0928cc72974819debcea536298712cabb78df424df541af8d80b2429177'

Cause 6 — qconnect-template-default-account-number-length#task#5, GetMessageTemplate:
  $.messageTemplate.attributeTypes[0]: extra — got 'CUSTOMER_PROFILE'
  $.messageTemplate.messageTemplateContentSha256: value_mismatch — same pair as Cause 5

Cause 7 — qconnect-render-template-birth-date-length#task#3, RenderMessageTemplate:
  $.attachments: missing — expected [], got None
  $.attributesNotInterpolated[0]: extra — expected None, got 'Attributes.Customer.BirthDate'
  $.content.email.body.plainText.content: value_mismatch — expected the body with the supplied attribute substituted ('Born on <value>'), got the body without it

The hex digests above are this corpus's values and illustrate the defect; the requirement is the rule — a 64-char lowercase hex digest of AWS's canonicalisation of content, language, defaultAttributes and Attachments. Every other member of all seven responses matched.

Model evidence (smithy_query on services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json): MessageTemplateData.messageTemplateContentSha256 @required, @length 1..64, pattern ^[a-zA-Z0-9]+$, doc "calculated by content, language, defaultAttributes and Attachments"; MessageTemplateData.channel targets Channel (@sensitive) separately from @required channelSubtype (EMAIL|SMS|WHATSAPP|PUSH); MessageTemplateData.attributeTypes targets MessageTemplateAttributeTypeList (@uniqueItems) over SYSTEM|AGENT|CUSTOMER_PROFILE|CUSTOM|CASE; RenderMessageTemplate output = content + sourceConfigurationSummary + attributesNotInterpolated + attachments.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Causes 1-2: fixture qconnect-email-template-header-name-colon steps task#4 (CreateMessageTemplate, EMAIL template with valid headers) and task#5 (GetMessageTemplate for it) — compare $.messageTemplate.messageTemplateContentSha256 with the recording; the emulator returns a different 64-hex digest on both, consistently.
3. Causes 3-4: fixture qconnect-push-template-empty-image-icon-url steps task#3 and task#4 — create a channelSubtype PUSH template and read it back; compare $.messageTemplate.channel (recording 'NOTIFICATION', emulator 'CHAT') and the checksum.
4. Causes 5-6: fixture qconnect-template-default-account-number-length steps task#4 and task#5 — create a template whose content references no attribute but whose defaultAttributes carries customerProfileAttributes, then read it back; compare $.messageTemplate.attributeTypes (recording [], emulator ['CUSTOMER_PROFILE']) and the checksum.
5. Cause 7: fixture qconnect-render-template-birth-date-length step task#3 — POST .../messageTemplates/{messageTemplateId}/render supplying the attribute the template interpolates; compare $.attachments (recording [], emulator absent), $.attributesNotInterpolated (recording empty, emulator lists the supplied key) and $.content.email.body.plainText.content (recording substituted, emulator not).
