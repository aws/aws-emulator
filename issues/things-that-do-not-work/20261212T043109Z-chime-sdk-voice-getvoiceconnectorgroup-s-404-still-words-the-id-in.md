Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists chime-sdk-voice.voice-connector-group-with-members-delete-rejected
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists|run#30|AssertionError|assert gone == "Could not find VoiceConnectorGroup for Id: '<group-id>'", (
Issue-Key: chime-sdk-voice.voice-connector-group-with-members-delete-rejected|run#23|AssertionError|assert gone == f"Could not find VoiceConnectorGroup for Id: '{group_id}'", (
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: cfd4ca4e93bcec8f793a88c7c969a0a067f76042

# GetVoiceConnectorGroup's 404 still words the id in prose, so both group-lifecycle checks fail on the deleted-group read

> _Note: this issue was identified against the code base at commit `cfd4ca4e93bcec8f793a88c7c969a0a067f76042`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVoiceConnectorGroup

## Description
REOPENS 20261209T003951Z-chime-sdk-voice-getvoiceconnectorgroup-notfoundexception-message-uses-wrong-id-phrase.md: its fix left the call refused. The refusal is the right one in status and class (404 NotFoundException, Code "NotFound"), but its SENTENCE is still the pre-fix prose wording, so this is not a new defect: the same sentence was also claimed fixed by 20261206T081731Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-for-a-deleted-group-reads.md and 20261203T123048Z-chime-sdk-voice-voiceconnectorgroup-404-answers-one-generic-sentence-instead-of.md, and the open WIRE issue 20261212T024959Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-names-the-id-in-prose.md describes the identical divergence from the wire corpus. Neither carries the two behavioral check keys below, which the suite did NOT mark OWNED, so they are filed here.

One root cause only.

=== Cause 1 of 1: GetVoiceConnectorGroup's NotFoundException message labels the id with the input member's prose words instead of "Id:" ===
AWS: Smithy (com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService): GetVoiceConnectorGroup is GET /voice-connector-groups/{VoiceConnectorGroupId}, success code 200 with output GetVoiceConnectorGroupResponse { VoiceConnectorGroup }, and models NotFoundException with @httpError 404 among its errors (also BadRequestException 400, UnauthorizedClientException 401, ForbiddenException 403, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503). Input VoiceConnectorGroupId targets NonEmptyString, @required @httpLabel, pattern \S. The model states no message text, so the sentence is recorded behavior only: a well-formed group id that resolves to no stored group — including one a preceding DeleteVoiceConnectorGroup removed — is answered HTTP 404, error shape NotFoundException, Code "NotFound", Message "Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'". In that template the FIXED text is "Could not find VoiceConnectorGroup for Id: " — resource spelled as one word, the label "Id" capitalised, followed by a COLON and a space — and the only VARIABLE part is the group id taken verbatim from the request's URI label and wrapped in single quotes. The group id in any quoted example below is that run's minted value, never part of the requirement.
Emulator: answers the same 404 / NotFoundException / Code "NotFound", but Message "Could not find VoiceConnectorGroup for voice connector group id '<VoiceConnectorGroupId>'" — the label is the input member's documentation prose lower-cased and the colon is dropped. Substitution and quoting of the id are correct; only the fixed text diverges. The wrong text is written in exactly one place: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs, get_voice_connector_group_not_found() at lines 268-273, whose doc comment (lines 255-267) states deliberately that it emits the prose wording and that "a simparity-behavioral-aws-v1 check of the same operation asserts the id labelled Id: instead" is being set aside. Both corpora require the "Id: " form, so that choice is the defect.
Why: a client that branches on, logs or regexes the read's not-found sentence — to confirm a group it just deleted is really gone, or to tell this miss apart from the sibling sentences this service words per operation (the update appends the id bare, the delete labels it "ID '<id>'") — sees text AWS never emits. Delete/teardown loops and assertions that poll GetVoiceConnectorGroup until it reports the documented sentence mis-classify a correct refusal, even though status, error class and Code all line up.
Fix: the message constructor for this operation's not-found refusal in the service's state module — the single helper the GetVoiceConnectorGroup handler calls — so its fixed text reads "Could not find VoiceConnectorGroup for Id: " before the single-quoted id from the request's URI label. Keep status 404, the NotFoundException shape and Code "NotFound" as they are, and leave the update's and delete's own helpers untouched; each operation of this service words its own sentence.
Traces: chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists and chime-sdk-voice.voice-connector-group-with-members-delete-rejected — both reach the same read of a just-deleted group and fail on the same sentence.

Not part of this cause, for a fixer's orientation: the first of those two checks goes on, after the read, to assert UpdateVoiceConnectorGroup's own deleted-group sentence ("Could not find VoiceConnectorGroup for Id '<id>'", no colon); it never ran because the read's assertion fired first, and the open issue 20261211T150807Z-chime-sdk-voice-updatevoiceconnectorgroup-not-found-message-appends-the-group-id.md already owns that wording. Do not fold it into this fix.

## Evidence
Cause 1 — chime-sdk-voice.voice-connector-group-with-members-delete-rejected [mismatch]
  Sequence: CreateVoiceConnector -> CreateVoiceConnectorGroup with that connector as a member -> DeleteVoiceConnectorGroup refused while non-empty -> emptying UpdateVoiceConnectorGroup -> DeleteVoiceConnectorGroup -> poll GetVoiceConnectorGroup until it answers NotFoundException.
  Expected (AWS): Code "NotFoundException" with Message "Could not find VoiceConnectorGroup for Id: '<group-id>'" (fixed text "Could not find VoiceConnectorGroup for Id: " + the request's own id in single quotes).
  Actual (emulator): 404 NotFoundException with Message "Could not find VoiceConnectorGroup for voice connector group id '<group-id>'".
  Harness: AssertionError: the deleted group answered NotFoundException with "Could not find VoiceConnectorGroup for voice connector group id '1618cab408c3ae9a54afa'" (that id is this run's minted value; the requirement is only the fixed text plus the request's id).

Cause 1 — chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists [mismatch]
  Same read, id masked by the check itself:
  Harness: AssertionError: reading the deleted group answered NotFoundException with "Could not find VoiceConnectorGroup for voice connector group id '<group-id>'" (its id masked), expected "Could not find VoiceConnectorGroup for Id: '<group-id>'".
  In both checks the HTTP status (404), the NotFoundException class and Code "NotFound" matched; the fixed text of the message is the sole divergence.

Smithy consulted: GetVoiceConnectorGroup — GET /voice-connector-groups/{VoiceConnectorGroupId}, success 200, errors include NotFoundException (client, @httpError 404); input VoiceConnectorGroupId: NonEmptyString, @required @httpLabel, pattern \S. No message text is modelled, hence "recorded behavior only" for the sentence.
Emulator source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 268-273 (get_voice_connector_group_not_found), documented at lines 255-267.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 checks chime-sdk-voice.voice-connector-group-with-members-delete-rejected and chime-sdk-voice.group-update-replaces-member-priorities-and-delete-unlists.
2. Manually: CreateVoiceConnector(Name=<n>, AwsRegion=<region>, RequireEncryption=true); wait until GetVoiceConnector answers.
3. CreateVoiceConnectorGroup(Name=<g>, VoiceConnectorItems=[{VoiceConnectorId:<id>, Priority:1}]) -> note VoiceConnectorGroupId; wait until GetVoiceConnectorGroup answers.
4. UpdateVoiceConnectorGroup(VoiceConnectorGroupId=<gid>, Name=<g>, VoiceConnectorItems=[]) to empty it, then DeleteVoiceConnectorGroup(VoiceConnectorGroupId=<gid>).
5. GetVoiceConnectorGroup(VoiceConnectorGroupId=<gid>).
   Emulator: 404 NotFoundException, Code "NotFound", Message "Could not find VoiceConnectorGroup for voice connector group id '<gid>'".
   AWS: the same 404 / class / Code with Message "Could not find VoiceConnectorGroup for Id: '<gid>'".
6. Re-replay BOTH check ids after the fix. Leave the UpdateVoiceConnectorGroup and DeleteVoiceConnectorGroup not-found sentences as they are.
