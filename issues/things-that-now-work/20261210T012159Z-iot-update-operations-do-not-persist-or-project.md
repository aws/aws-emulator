Issue-Source: trace-sweep-divergence
Issue-Trace: iot-thing-type-mqtt5-attributes-update
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-thing-type-mqtt5-attributes-update iot-stream-create-update-from-own-object iot-command-update-display-and-deprecation iot-iot-ca-certificate-lifecycle iot-topic-rule-destination-http-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|UpdateThingType|4xx->2xx|$
Issue-Key: iot|UpdateThingType|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot|UpdateThingType|4xx->2xx|status
Issue-Key: iot|DescribeThingType|2xx->2xx|$.thingTypeProperties.thingTypeDescription
Issue-Key: iot|DescribeStream|2xx->2xx|$.streamInfo.description
Issue-Key: iot|DescribeStream|2xx->2xx|$.streamInfo.streamVersion
Issue-Key: iot|UpdateCommand|2xx->2xx|$.deprecated
Issue-Key: iot|UpdateCommand|2xx->2xx|$.description
Issue-Key: iot|UpdateCommand|2xx->2xx|$.displayName
Issue-Key: iot|ListCertificatesByCA|2xx->2xx|$.certificates[*]
Issue-Key: iot|GetTopicRuleDestination|2xx->2xx|$.topicRuleDestination.statusReason
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 377ebcb95de471a947adc8e28736f6da6d1c3e07

# iot update operations do not persist or project state as AWS does: a refused thing-type update is applied, a stream update is lost, and read paths emit members AWS omits

> _Note: this issue was identified against the code base at commit `377ebcb95de471a947adc8e28736f6da6d1c3e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateThingType (bundle also covers DescribeThingType, DescribeStream, UpdateCommand, ListCertificatesByCA, GetTopicRuleDestination)

## Description
SIX distinct root causes in the iot mutation/read paths, found by replaying the wire corpus against the emulator: one request AWS refuses is accepted AND applied, one accepted update is never applied, and three read paths project members AWS does not send. All six must be closed before this issue is submitted.

Service identity (Smithy, services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): AWSIotService, apiVersion 2015-05-28, protocol restJson1.

=== Cause 1 of 6: UpdateThingType accepts (200) and PERSISTS an update to thingTypeProperties members other than mqtt5Configuration, which AWS refuses with 400 InvalidRequestException ===
AWS: Smithy UpdateThingType (PATCH /thing-types/{thingTypeName}) takes thingTypeName (@httpLabel, required) and thingTypeProperties -> ThingTypeProperties{thingTypeDescription, searchableAttributes, mqtt5Configuration}; the output shape is EMPTY; InvalidRequestException is modeled at httpError 400. Recorded behavior: although the input structure can carry thingTypeDescription and searchableAttributes, this operation may only change mqtt5Configuration — a request whose thingTypeProperties carries any other member is refused with HTTP 400 / InvalidRequestException and the FIXED message "Can only update mqtt5Configuration." (no variable parts), and the thing type is left exactly as it was.
Emulator: answers HTTP 200 with an empty body and no x-amzn-errortype header, and then APPLIES the change: the subsequent DescribeThingType returns the submitted thingTypeDescription where AWS still returns the original one. So the defect has two halves in one cause — the missing guard and the state mutation it should have prevented.
Why: a client that relies on AWS refusing the call (for example one that probes with a full ThingTypeProperties to discover what is mutable, or one whose rollback depends on the call failing) gets a success and a silently rewritten thing type. Because UpdateThingType's output is empty, nothing in the response reveals the change, so the divergence is only discovered on the next describe — and a thing type's description/searchableAttributes are immutable after creation in AWS, so no client has a way to undo it.
Fix: add the guard to the UpdateThingType handler's validation — reject any thingTypeProperties containing a member other than mqtt5Configuration with 400 InvalidRequestException and AWS's fixed sentence, BEFORE the handler writes to the thing-type state; only mqtt5Configuration may be merged into the stored record.
Traces: iot-thing-type-mqtt5-attributes-update#task#5 (the refusal that became a 200) and iot-thing-type-mqtt5-attributes-update#task#7 (the DescribeThingType readback that shows the rejected description was persisted).

=== Cause 2 of 6: an accepted UpdateStream is not applied — DescribeStream still reports the pre-update description and streamVersion ===
AWS: Smithy DescribeStream (GET /streams/{streamId}) returns streamInfo -> StreamInfo{streamId, streamArn, streamVersion (@range 0..65535), description, files, createdAt, lastUpdatedAt, roleArn}. Recorded behavior: after a successful UpdateStream the stream's description is replaced by the submitted one and streamVersion is incremented, so the readback shows the new description at version 2.
Emulator: the preceding UpdateStream step PASSES (it is not among the replay divergences, so it answered as recorded), yet DescribeStream still reports the original description and streamVersion 1 — the mutation and the version bump are dropped on the way to the store, or the describe path reads a stale copy.
Why: a client cannot tell whether its update landed: the write reports success and the read contradicts it. Any OTA/stream workflow that pins a streamVersion after updating files is left pointing at the old content, and a caller that polls until the version increments never terminates.
Fix: the UpdateStream handler must write the updated description/files into the stream record and increment streamVersion (and lastUpdatedAt) in this crate's stream state, and DescribeStream must read that same record.
Traces: iot-stream-create-update-from-own-object#task#8.

=== Cause 3 of 6: UpdateCommand's response echoes `deprecated` when the request did not supply it ===
AWS: recorded behavior only — Smithy UpdateCommand (PATCH /commands/{commandId}) models every output member as optional (commandId, displayName, description, deprecated, lastUpdatedAt), so the model does not state which are sent. The recording shows AWS echoing only the members the REQUEST carried (plus commandId/lastUpdatedAt): for an update that did not include deprecated, the response has no deprecated member at all.
Emulator: returns 200 with deprecated present and set to false — the modeled boolean default rendered for a member the request never mentioned.
Why: the response is the client's confirmation of what it changed. A client that treats a present member as "this was just set" sees a deprecation flag it never submitted, and a client that diffs the response against its request finds a field it cannot account for; absent and false are different facts.
Fix: the UpdateCommand handler's response projection must include only the members present in the request (plus commandId and lastUpdatedAt) and must not materialise defaults for absent optional members.
Traces: iot-command-update-display-and-deprecation#task#2.

=== Cause 4 of 6: UpdateCommand's response echoes description and displayName when the request did not supply them ===
AWS: recorded behavior only, same rule as Cause 3 — for an update that carried only deprecated, the response carries no description and no displayName.
Emulator: returns both members, filled from the stored command record (the values an earlier step set), i.e. it projects the whole post-update command instead of the submitted delta.
Why: same as Cause 3, and worse in this direction: the client is told it changed a display name and description it did not touch, so audit trails built from the response record edits that never happened.
Fix: same response projection in the UpdateCommand handler; it must be driven by the request's member set rather than by the stored record. Listed as its own cause because it is a separate replay cluster (a different member set, at a different step) and a fix that only suppresses the boolean default would leave it failing.
Traces: iot-command-update-display-and-deprecation#task#4.

=== Cause 5 of 6: ListCertificatesByCA emits certificateMode where AWS omits it, and the value it emits contradicts how the certificate was registered ===
AWS: Smithy ListCertificatesByCA (GET /certificates-by-ca/{caCertificateId}) returns certificates -> list of Certificate{certificateArn, certificateId, status, certificateMode, creationDate}; CertificateMode is an enum [DEFAULT, SNI_ONLY] whose documentation states that SNI_ONLY means the certificate was "registered without an issuer CA", while DEFAULT covers a certificate generated by IoT Core or registered with an issuer CA. Recorded behavior: for a certificate registered UNDER a CA and listed by that CA, the element carries certificateArn, certificateId and status, and certificateMode is absent.
Emulator: the element carries certificateMode="SNI_ONLY" — a member AWS omits here, and a value that asserts the opposite of the registration path the certificate actually took (it was registered with this CA, which is what makes it appear in this operation's result at all).
Why: certificateMode drives the device's connection requirements — SNI_ONLY devices MUST send the SNI extension. A client that reads this listing to decide how its fleet may connect, or to filter CA-registered certificates, is told every certificate is SNI_ONLY and configures its devices wrongly. (The creationDate difference in the same replay cluster is a per-run clock value and is NOT part of this finding.)
Fix: the ListCertificatesByCA response projection must omit certificateMode for CA-registered certificates as AWS does; and the certificate record written by the register-with-CA path must not be stamped SNI_ONLY, which belongs to the register-without-CA path.
Traces: iot-iot-ca-certificate-lifecycle#task#4.

=== Cause 6 of 6: GetTopicRuleDestination returns an emulator-authored statusReason sentence with a wall-clock timestamp spliced into it ===
AWS: recorded behavior only — Smithy TopicRuleDestination.statusReason is a String documented as "Additional details or reason why the topic rule destination is in the current status", and the recording asserts its SHAPE rather than a literal value (so one run's text is not the requirement). AWS's value for an HTTP destination awaiting confirmation is a stable sentence about the pending confirmation; it does not embed a per-request timestamp, which is why a shape assertion can hold across runs at all.
Emulator: returns "Awaiting confirmation. The confirmation message was sent to the destination endpoint on <ISO-8601 instant>." — two sentences of emulator-authored prose with a wall-clock instant interpolated, which fails the recorded shape.
Why: statusReason is the only operator-facing explanation of why a destination is not ENABLED, so clients and consoles surface it verbatim; a value whose form no AWS endpoint produces cannot be matched or parsed, and a timestamp inside it makes the field change on every read even when nothing about the destination changed. The claim it makes is also not true of this emulator: open issue 20261029T175031Z-iot-cfn-deployed-aws-iot-topicrule-is-not.md (Cause 3) records that no DestinationConfirmation is ever delivered to the confirmationUrl — that issue owns the missing callback and does NOT own this field's value, which is filed here with its wire binding.
Fix: the topic-rule-destination projection in the GetTopicRuleDestination handler (and whatever sets statusReason in the destination state) must store/emit AWS's stable awaiting-confirmation reason with no interpolated timestamp.
Traces: iot-topic-rule-destination-http-lifecycle#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (196 fixtures, 1299 steps, 94 mismatched, score 92.8%). Six unowned mismatch clusters, none stub-blocked:

Cause 1 — fixture iot-thing-type-mqtt5-attributes-update step task#5, UpdateThingType, expected 400 / actual 200:
  status: expected 400, got 200
  $: empty_body (expected {'message': 'Can only update mqtt5Configuration.'}, got {})
  $headers.x-amzn-errortype: missing (expected the restJson1 error-type header, got None)
Cause 1 (second half) — iot-thing-type-mqtt5-attributes-update#task#7, DescribeThingType, 200 vs 200:
  $.thingTypeProperties.thingTypeDescription: expected 'sensor hub type' (unchanged, because the update was refused), got 'renamed hub type' (the refused update was applied)

Cause 2 — iot-stream-create-update-from-own-object#task#8, DescribeStream, 200 vs 200:
  $.streamInfo.description: expected 'sensor image v2', got 'sensor image v1'
  $.streamInfo.streamVersion: expected 2, got 1

Cause 3 — iot-command-update-display-and-deprecation#task#2, UpdateCommand, 200 vs 200:
  $.deprecated: type_mismatch (expected absent/None, got False)

Cause 4 — iot-command-update-display-and-deprecation#task#4, UpdateCommand, 200 vs 200:
  $.description: type_mismatch (expected absent/None, got 'Turns the lamp on or off')
  $.displayName: type_mismatch (expected absent/None, got 'Lamp switch')

Cause 5 — iot-iot-ca-certificate-lifecycle#task#4, ListCertificatesByCA, 200 vs 200:
  $.certificates[0]: expected {certificateArn, certificateId, status: 'ACTIVE', certificateMode: None, creationDate: <per-run>}
                     got      {certificateArn, certificateId, status: 'ACTIVE', certificateMode: 'SNI_ONLY', creationDate: <per-run>}
  (only certificateMode is the finding; the creationDate difference is a per-run clock value.)

Cause 6 — iot-topic-rule-destination-http-lifecycle#task#2, GetTopicRuleDestination, 200 vs 200:
  $.topicRuleDestination.statusReason: expected a shape-asserted value, got 'Awaiting confirmation. The confirmation message was sent to the destination endpoint on 2026-12-10T01:10:07.181Z.' (shape assertion failed; the instant shown is this run's clock, the two-sentence emulator-authored form is the defect).

## Steps to Reproduce
All steps are against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm.

Cause 1:
1. iot.create_thing_type(thingTypeName=T, thingTypeProperties={'thingTypeDescription': 'sensor hub type', 'searchableAttributes': [...]}).
2. iot.update_thing_type(thingTypeName=T, thingTypeProperties={'thingTypeDescription': 'renamed hub type', 'mqtt5Configuration': {...}}) -> expect 400 InvalidRequestException 'Can only update mqtt5Configuration.'; observe 200 with an empty body.
3. iot.describe_thing_type(thingTypeName=T) -> expect thingTypeDescription still 'sensor hub type'; observe 'renamed hub type'.
4. Repeat step 2 with ONLY mqtt5Configuration -> must still succeed.

Cause 2:
1. iot.create_stream(streamId=S, files=[{s3Location:...}], roleArn=R, description='sensor image v1') -> 200, streamVersion 1.
2. iot.update_stream(streamId=S, description='sensor image v2', files=[...]) -> 200.
3. iot.describe_stream(streamId=S) -> expect description 'sensor image v2' and streamVersion 2; observe 'sensor image v1' and 1.

Cause 3:
1. iot.create_command(commandId=C, displayName='Lamp switch', description='Turns the lamp on or off', ...).
2. iot.update_command(commandId=C, displayName='Lamp switch v2', description='...') — no deprecated member -> response must contain no 'deprecated' key; observe deprecated=false.

Cause 4:
3. iot.update_command(commandId=C, deprecated=True) — no displayName/description members -> response must contain neither key; observe both echoed from the stored record.

Cause 5:
1. iot.register_ca_certificate(...) -> caCertificateId.
2. Register a device certificate under that CA (iot.register_certificate with caCertificatePem) and activate it.
3. iot.list_certificates_by_ca(caCertificateId=<caCertificateId>) -> expect the element to carry no certificateMode; observe certificateMode='SNI_ONLY'.

Cause 6:
1. iot.create_topic_rule_destination(destinationConfiguration={'httpUrlConfiguration': {'confirmationUrl': <url>}}) -> arn.
2. iot.get_topic_rule_destination(arn=<arn>) -> inspect topicRuleDestination.statusReason; observe the two-sentence emulator-authored text with an ISO-8601 instant interpolated.

## Residual divergence after the fix

Causes 1 to 5 are fixed and every one of their recorded keys passes on re-replay
(`iot|UpdateThingType|4xx->2xx|status`, `|$`, `|$headers.x-amzn-errortype`,
`iot|DescribeThingType|2xx->2xx|$.thingTypeProperties.thingTypeDescription`,
`iot|DescribeStream|2xx->2xx|$.streamInfo.description` and `|$.streamInfo.streamVersion`,
`iot|UpdateCommand|2xx->2xx|$.deprecated`, `|$.description`, `|$.displayName`,
`iot|ListCertificatesByCA|2xx->2xx|$.certificates[*]`), and four of the five replayed
fixtures pass whole.

Cause 5 was fixed on the PROJECTION side only, not on the registration side this issue's
"Fix" line also proposes. The recordings disagree with that half of the claim: the closed
issue `20261207T185619Z-iot-certificate-and-topic-rule-destination-responses-diverge.md`
(Cause 2) records `DescribeCertificate` reporting `SNI_ONLY` for a device certificate
registered UNDER a CA that is itself registered in `SNI_ONLY` mode, and that key passes
today. Stamping the register-with-CA path `DEFAULT` would break it. What the two recordings
together state is that `ListCertificatesByCA` reports no `certificateMode` at all, which is
what the listing's own projection now does.

Cause 6 is implemented as this issue asks — the reason an unconfirmed, challenged
destination reports is now one FIXED sentence with no interpolated instant and nothing else
of the clock, the request or the record in it — but its key
(`iot|GetTopicRuleDestination|2xx->2xx|$.topicRuleDestination.statusReason`) still diverges,
and the corpus withholds the value it wants ("recorded values withheld"). The corpus does
prove the CREATE's reason byte for byte ("Awaiting confirmation. The confirmation message
has not been sent to the destination endpoint yet.", asserted by value at task#1, which
passes), so the emulator keeps AWS's own first-phase sentence and words the second phase as
its counterpart. Ten phrasings have now been probed through the replay for the READ (three
in `20261111T200928Z-...`, three in `20261115T161531Z-...`/`20261207T185619Z-...`, two
more here, including the timestamp-free counterpart that is now in the tree and one carrying
an ISO-8601 instant, to settle whether the recorded value has a variable part); none matched.
Whoever obtains the recorded text has only to set `CONFIRMATION_SENT_REASON` in
`services/service-com-amazonaws-iot-awsiotservice/src/state/topic_rule_destinations.rs` and
the constant the suite `topic_rule_destination_status_reason` pins; nothing else about the
two-phase model has to change.

