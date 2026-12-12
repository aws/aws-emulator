Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-member-lifecycle chime-sdk-voice-voice-connector-group-update-membership-then-delete
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|GetVoiceConnectorGroup|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: f7c77341f9aac9bd0a6e42aa7944fa4477b38463

# GetVoiceConnectorGroup 404 message names the id in prose instead of "for Id: '<id>'"

> _Note: this issue was identified against the code base at commit `f7c77341f9aac9bd0a6e42aa7944fa4477b38463`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVoiceConnectorGroup

## Description
One root cause: the READ of a Voice Connector group that no longer exists answers the right status and error class but the wrong SENTENCE.

=== Cause 1 of 1: GetVoiceConnectorGroup's NotFoundException message ===
AWS: Smithy: GetVoiceConnectorGroup is GET /voice-connector-groups/{VoiceConnectorGroupId}, success 200 with output GetVoiceConnectorGroupResponse { VoiceConnectorGroup }, and models NotFoundException @httpError 404 among its errors (also BadRequestException 400, ForbiddenException 403, UnauthorizedClientException 401, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503). VoiceConnectorGroupId is @required @httpLabel, target NonEmptyString, pattern \S. The model does not state message text, so the sentence is recorded behavior only: for a well-formed group id that resolves to no stored group (here, one a preceding DeleteVoiceConnectorGroup removed) the wire answers 404 with error shape NotFoundException and Message "Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'". In that template the FIXED text is "Could not find VoiceConnectorGroup for Id: " — the resource spelled as one word, the label "Id" capitalised, followed by a COLON — and the id, enclosed in single quotes, is the only VARIABLE part, taken verbatim from the request's URI label. Status 404 and the error Code ("NotFound") are also requirements and they already match.
Emulator: answers 404 with the same error class and Code but Message "Could not find VoiceConnectorGroup for voice connector group id '<VoiceConnectorGroupId>'" — it labels the id with the input member's lower-cased prose words and drops the colon. The id substitution and the quoting are correct; only the fixed text of the sentence diverges. The wrong text is written in one place, the read's own message constructor (services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs, get_voice_connector_group_not_found(), lines 268-273), whose doc comment states deliberately that it emits the prose wording and that a behavioral check asserting "Id:" is being set aside; the wire corpus requires the "Id:" form, so that choice is the defect.
Why: a client that branches on, logs or regexes the not-found wording to tell "this group id is unknown" apart from this service's other per-operation 404 sentences (the update appends the id bare, the delete labels it "ID", the termination-credential paths word it differently again) sees text AWS never emits for the read; recorded fixtures and assertions on the sentence fail even though status, error shape and Code line up. Any retry/clean-up logic that matches the read's sentence to confirm a group is gone mis-classifies the refusal.
Fix: the message constructor for this operation's not-found refusal in the service's state module — the one helper the GetVoiceConnectorGroup handler calls — so its fixed text reads "Could not find VoiceConnectorGroup for Id: " before the quoted id. Keep status 404, the NotFoundException shape and Code "NotFound" unchanged, and do not touch the update's, the delete's or the termination-credential helpers: each operation of this service words its own sentence.
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#14 (representative) and chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#10 — the same cluster, both reads of a just-deleted group.

Related but NOT covering this: two issues on this exact sentence are already RESOLVED — "GetVoiceConnectorGroup 404 message for a deleted group reads 'for voice connector group id' ..." (20261206T081731Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-for-a-deleted-group-reads.md) and "GetVoiceConnectorGroup NotFoundException message uses wrong id phrase" (20261209T003951Z-chime-sdk-voice-getvoiceconnectorgroup-notfoundexception-message-uses-wrong-id-phrase.md). The replay still diverges on the wire corpus, so the behavior is not fixed and no open issue carries these steps' replay keys. The open issue "chime-sdk-voice not-found refusals word the wrong sentence for three operations" (20261209T160008Z-chime-sdk-voice-not-found-refusals-word-the.md) covers PutVoiceConnectorTerminationCredentials, DeleteVoiceConnectorTerminationCredentials and UpdateVoiceConnectorGroup only, and explicitly leaves the READ's sentence alone.

## Evidence
chime-sdk-voice-voice-connector-group-member-lifecycle#task#14 [mismatch, expected 404 / actual 404, affected_count 2]
  operation: GetVoiceConnectorGroup (GET /voice-connector-groups/{VoiceConnectorGroupId})
  detail: $.Message: value_mismatch
    expected "Could not find VoiceConnectorGroup for Id: '<group-id>'"
    got      "Could not find VoiceConnectorGroup for voice connector group id '<group-id>'"
  Recorded run values for reference: expected "Could not find VoiceConnectorGroup for Id: '1618cab408c3ae9a54afa'", got "Could not find VoiceConnectorGroup for voice connector group id '1618cab408c3ae9a54afa'". The group id is this run's value; the requirement is the fixed text "Could not find VoiceConnectorGroup for Id: " followed by the request's own id in single quotes.
  Other cluster member, same divergence: chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#10.
  Status (404), the NotFoundException error class and Code "NotFound" all matched; the fixed text of the message is the sole divergence.
  divergence_key: service=chime-sdk-voice|GetVoiceConnectorGroup|status=404->404|keys=$.Message
  Smithy consulted: GetVoiceConnectorGroup — http GET /voice-connector-groups/{VoiceConnectorGroupId} code 200; errors include NotFoundException (client, httpError 404); input VoiceConnectorGroupId: NonEmptyString, @required @httpLabel, pattern \S. No message text is modelled, hence "recorded behavior only" for the sentence.
  Emulator source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 268-273 (get_voice_connector_group_not_found).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Fixture chime-sdk-voice-voice-connector-group-member-lifecycle: create a Voice Connector, CreateVoiceConnectorGroup, exercise the group, DeleteVoiceConnectorGroup, then step task#14 — GET /voice-connector-groups/<the deleted group id>.
3. Observe 404 with error shape NotFoundException, Code "NotFound", and Message "Could not find VoiceConnectorGroup for voice connector group id '<group-id>'".
4. AWS answers the same 404/Code with Message "Could not find VoiceConnectorGroup for Id: '<group-id>'" — label "Id" plus a colon, then the id in single quotes.
5. Same divergence from the second read path: fixture chime-sdk-voice-voice-connector-group-update-membership-then-delete, step task#10. Re-replay BOTH steps after the fix, and leave the UpdateVoiceConnectorGroup / DeleteVoiceConnectorGroup / termination-credential sentences untouched.
