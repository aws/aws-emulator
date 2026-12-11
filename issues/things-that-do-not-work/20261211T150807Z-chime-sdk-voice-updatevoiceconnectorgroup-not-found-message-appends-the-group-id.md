Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists|run#35|AssertionError|assert got == want, (
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: 27103ae501710a179c5532121b976cfda72c4beb

# UpdateVoiceConnectorGroup not-found message appends the group id bare instead of "for Id '<id>'"

> _Note: this issue was identified against the code base at commit `27103ae501710a179c5532121b976cfda72c4beb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateVoiceConnectorGroup

## Description
One root cause (Cause 1 of 1): UpdateVoiceConnectorGroup's NotFoundException carries the wrong fixed text, so a client that reads the refusal sentence of an update against a group that no longer exists sees a sentence AWS never emits.

AWS: Smithy: UpdateVoiceConnectorGroup (PUT /voice-connector-groups/{VoiceConnectorGroupId}, success code 202) models NotFoundException @httpError 404; VoiceConnectorGroupId is @required @httpLabel, target NonEmptyString with pattern \S. The model does not state message text, so the sentence is recorded behavior only: for a well-formed group id that names no stored Voice Connector group (including one a DeleteVoiceConnectorGroup has just removed) the recording answers error code NotFoundException with Message "Could not find VoiceConnectorGroup for Id '<VoiceConnectorGroupId>'" — the fixed text is "Could not find VoiceConnectorGroup for Id " followed by the id in SINGLE QUOTES, with the label "Id" and NO colon. The only variable part is the VoiceConnectorGroupId taken from the request's URI label; no recorded id value is itself a requirement.

Emulator: answers the same class (NotFoundException) but Message "Could not find VoiceConnectorGroup for <VoiceConnectorGroupId>" — the id appended BARE, with no "Id" label and no quotes. The wrong fixed text is written in services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs, update_voice_connector_group_not_found() (lines 279-286), whose format string is "Could not find VoiceConnectorGroup for {id}"; the sibling read helper get_voice_connector_group_not_found() (lines 273-277) and delete helper delete_voice_connector_group_not_found() (lines 291-295) word their own sentences separately, so only the update's constructor is at fault here.

Why: a client that branches on, logs or regexes the not-found wording to tell "this group id is unknown/was deleted" apart from this service's other per-operation 404 sentences cannot match it, and message-level assertions recorded against AWS fail even though the status and the error class/Code agree.

Fix: the format string of update_voice_connector_group_not_found() in this service's state module (the update's sentence only — the read's and the delete's wordings are separate and must stay as they are); keep status 404 and the NotFoundException class unchanged.

Related but not covering this check: the open issue 20261209T160008Z-chime-sdk-voice-not-found-refusals-word-the.md ("chime-sdk-voice not-found refusals word the wrong sentence for three operations") describes the same wording defect as its Cause 3 from the simparity-wire-aws-v1 corpus and carries only that fixture's replay key (chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#11); this issue is grounded in the behavioral check below, which the replay report did not list as owned by it. Also related but not covering: 20261209T003951Z-chime-sdk-voice-getvoiceconnectorgroup-notfoundexception-message-uses-wrong-id-phrase.md, which is the READ of a group.

Traces: behavioral check chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists.

## Evidence
Check chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists [mismatch]:

  AssertionError: updating the deleted group answered ('NotFoundException', 'Could not find VoiceConnectorGroup for <group-id>') (its id masked), expected ('NotFoundException', "Could not find VoiceConnectorGroup for Id '<group-id>'")

The check masks the minted group id as <group-id>, so the divergence is entirely in the FIXED text:
  expected fixed text: "Could not find VoiceConnectorGroup for Id " + the request's group id in single quotes
  emulator fixed text: "Could not find VoiceConnectorGroup for " + the request's group id, bare
Error code (NotFoundException) and HTTP status (404) agree. Earlier steps of the same check pass, including the READ of the deleted group, whose sentence ("Could not find VoiceConnectorGroup for Id: '<group-id>'") the emulator words correctly — confirming the defect is confined to the update path's message constructor.

Source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 279-286 (update_voice_connector_group_not_found).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 check chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists.
2. CreateVoiceConnector twice, then CreateVoiceConnectorGroup with one member; UpdateVoiceConnectorGroup to replace members/priorities and rename, then UpdateVoiceConnectorGroup with VoiceConnectorItems=[] to empty it.
3. DeleteVoiceConnectorGroup on that group id and wait until GetVoiceConnectorGroup answers NotFoundException.
4. Call UpdateVoiceConnectorGroup again with the deleted VoiceConnectorGroupId, the same Name and VoiceConnectorItems=[].
5. Observe the refusal: error code NotFoundException with Message "Could not find VoiceConnectorGroup for <id>"; AWS answers "Could not find VoiceConnectorGroup for Id '<id>'" (label "Id", id single-quoted).
