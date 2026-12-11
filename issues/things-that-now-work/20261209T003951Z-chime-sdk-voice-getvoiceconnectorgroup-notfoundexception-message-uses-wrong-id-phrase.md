Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-not-found-and-list
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-not-found-and-list chime-sdk-voice-voice-connector-group-validation-and-not-found
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|GetVoiceConnectorGroup|4xx->4xx|$.Message
Issue-Commit: 1d9ca4db560513fce13197f0fca92127619d19f0

# GetVoiceConnectorGroup NotFoundException message uses wrong id phrase

> _Note: this issue was identified against the code base at commit `1d9ca4db560513fce13197f0fca92127619d19f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVoiceConnectorGroup

## Description
Cause 1 of 1: GetVoiceConnectorGroup's 404 NotFoundException carries the wrong sentence in $.Message.

AWS: Smithy: GetVoiceConnectorGroup (GET /voice-connector-groups/{VoiceConnectorGroupId}) models NotFoundException at httpError 404 ("The requested resource couldn't be found"); input member GetVoiceConnectorGroupRequest$VoiceConnectorGroupId targets NonEmptyString, @required, @httpLabel, pattern \S. The model does not state the message text, so the message is recorded behavior only: for a well-formed group id that names no stored Voice Connector group, the wire answers HTTP 404 with error class/Code NotFoundException/"NotFound" and $.Message = `Could not find VoiceConnectorGroup for voice connector group id '<VoiceConnectorGroupId>'`. The fixed text of that template is "Could not find VoiceConnectorGroup for voice connector group id " plus the single-quoted id; the only variable part is the VoiceConnectorGroupId taken verbatim from the request's URI label (in the recordings, ed226d737bfc654a0a3476 — a per-run value that fills the template and is not part of it). Note the phrase mirrors the input member's prose words ("The Voice Connector group ID"), lower-cased, with no colon.

Emulator: replay returns the right status (404) and the right error class, but $.Message = `Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'` — the fixed half is "Could not find VoiceConnectorGroup for Id: " instead of "... for voice connector group id ". The id substitution itself is correct; only the fixed text diverges. Both affected steps diverge identically, so the sentence is wrong for every not-found read of a group id, not for one input.

Why: a client that branches on, logs, or asserts against the service's not-found wording for a Voice Connector group sees text AWS never emits. Consumers that regex the message to distinguish "group id unknown" from the sibling refusals this service words differently per operation (UpdateVoiceConnectorGroup appends the id bare; DeleteVoiceConnectorGroup labels it "ID" and quotes it; GetVoiceConnector says "Could not find VoiceConnector with Id '...'") mis-classify the failure, and message-level test fixtures recorded against AWS fail against the emulator even though status and code line up.

Fix: the not-found message helper this operation's handler uses — the per-operation sentence builder for the read of a group — i.e. the state module's message construction for GetVoiceConnectorGroup's NotFoundException, not the handler's lookup or the serializer, both of which are already correct. The helper's in-code comment asserts the wire names the id by the input member's prose words yet formats "for Id: '{id}'", so the fixed text is simply the wrong one of the two; change the format string and keep the Code ("NotFound") and status (404) as they are. The sibling helpers for the update and delete of a group are a separate wording each and must not be collapsed into this one.

No existing open issue covers this: list_existing_issues returned nothing for 'chime-sdk-voice' or 'VoiceConnector'.

Traces: chime-sdk-voice-voice-connector-group-not-found-and-list#task#2 (representative) and chime-sdk-voice-voice-connector-group-validation-and-not-found#task#4 — both GetVoiceConnectorGroup, both clustered under divergence key service=chime-sdk-voice|GetVoiceConnectorGroup|status=404->404|keys=$.Message. Code citations: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 273-277 (get_voice_connector_group_not_found) and src/ops/get_voice_connector_group.rs lines 167-172 (the call site).

## Evidence
Replay cluster (verdict=mismatch, expected_status=404, actual_status=404, affected_count=2):
  detail: $.Message: value_mismatch
    expected "Could not find VoiceConnectorGroup for voice connector group id 'ed226d737bfc654a0a3476'"
    got      "Could not find VoiceConnectorGroup for Id: 'ed226d737bfc654a0a3476'"

Expected (AWS, recorded):
  HTTP/1.1 404
  { "Code": "NotFound", "Message": "Could not find VoiceConnectorGroup for voice connector group id '<VoiceConnectorGroupId>'" }

Actual (emulator):
  HTTP/1.1 404
  { "Code": "NotFound", "Message": "Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'" }

Status and error class/Code agree; the fixed text of the message is the only divergence. Fixed text required: "Could not find VoiceConnectorGroup for voice connector group id " + "'" + id + "'". Variable part: VoiceConnectorGroupId from the request URI label.

Affected steps:
  chime-sdk-voice-voice-connector-group-not-found-and-list#task#2
  chime-sdk-voice-voice-connector-group-validation-and-not-found#task#4

Source of the wrong text: src/state.rs get_voice_connector_group_not_found() formats "Could not find VoiceConnectorGroup for Id: '{voice_connector_group_id}'".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Fixture chime-sdk-voice-voice-connector-group-not-found-and-list, step task#2: issue GET /voice-connector-groups/<id> (ChimeSDKVoice GetVoiceConnectorGroup) for a well-formed VoiceConnectorGroupId that no CreateVoiceConnectorGroup in the fixture minted.
3. Observe HTTP 404 with Code "NotFound" and Message "Could not find VoiceConnectorGroup for Id: '<id>'".
4. AWS answers the same 404/Code with Message "Could not find VoiceConnectorGroup for voice connector group id '<id>'"; the step fails on $.Message.
5. Same divergence via fixture chime-sdk-voice-voice-connector-group-validation-and-not-found, step task#4.
