Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ivs.create-playback-restriction-policy-invalid-country-rejected ivs.delete-playback-restriction-policy-attached-conflict-rejected ivs.delete-playback-restriction-policy-attached-rejected
Issue-Shape-Id: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Key: ivs.create-playback-restriction-policy-invalid-country-rejected|_client_error#3|AssertionError|raise AssertionError(
Issue-Key: ivs.delete-playback-restriction-policy-attached-conflict-rejected|run#14|AssertionError|assert error["Message"] == (
Issue-Key: ivs.delete-playback-restriction-policy-attached-rejected|run#12|AssertionError|assert error["Message"] == (
Issue-Finder-Service: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Trace-Services: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Commit: c8fa041615226e714c9dbac79931987a6c1be829

# IVS playback-restriction-policy surface: 2 net-new causes — invalid ISO-3166 country codes are accepted, and the delete-while-attached ConflictException inserts a resource-kind phrase AWS does not send

> _Note: this issue was identified against the code base at commit `c8fa041615226e714c9dbac79931987a6c1be829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePlaybackRestrictionPolicy

## Description
Two net-new root causes in the IVS emulator (service token `ivs`, crate services/service-com-amazonaws-ivs-amazoninteractivevideoservice), both on the PlaybackRestrictionPolicy surface. They are bundled because they belong to one service; each is a separate operation and must be closed separately.

No open IVS issue covers either. 20261023T004057Z-ivs-7-behavioural-divergences-error-messages-dropped-on.md (which OWNS several of this run's other IVS failures) names empty Error.Message envelopes, InsertAdBreak, IAM denial, the recording-configuration S3 bucket, tagging ARN resolution and the RTMPS data plane — not these. 20261022T071923Z-ivs-createplaybackrestrictionpolicy-stub.md filed CreatePlaybackRestrictionPolicy as an unimplemented stub; the operation now answers 200 (so that issue's subject is implemented), and what is reported here is its MISSING INPUT VALIDATION, which that stub issue does not describe. The RTMPS/endpoint issues (20261126T045531Z, 20261128T133221Z, 20261214T183201Z) are unrelated.

=== Cause 1 of 2: CreatePlaybackRestrictionPolicy accepts an allowedCountries entry that is not an officially assigned ISO 3166-1 alpha-2 code ===
Failing check: ivs.create-playback-restriction-policy-invalid-country-rejected.
AWS: Smithy (com.amazonaws.ivs, restJson1) CreatePlaybackRestrictionPolicy — POST /CreatePlaybackRestrictionPolicy, input allowedCountries: PlaybackRestrictionPolicyAllowedCountryList whose member PlaybackRestrictionPolicyAllowedCountry is @length 2..2; modelled errors AccessDeniedException 403, PendingVerification 403, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400. PlaybackRestrictionPolicy$allowedCountries is documented as "A list of country codes that control geoblocking restriction. Allowed values are the officially assigned ISO 3166-1 alpha-2 codes" — so the value set, not just the length, is the rule. Recorded behavior: a two-letter code that ISO 3166-1 does not officially assign (the user-assigned code used by the check) is refused with HTTP 400, Code ValidationException, and nothing is created. The message follows this service's validation template: fixed text `Request member: allowed_countries failed to satisfy the constraints: invalid argument allowed country list member` — the whole sentence is fixed text for this error class (note that AWS names the member here in snake_case, `allowed_countries`, unlike the wire member path used by other IVS validation messages), and the only request-derived part is which call it answers.
Emulator: answers HTTP 200 and creates the policy, echoing the rejected code straight back — `{'playbackRestrictionPolicy': {'arn': 'arn:aws:ivs:<region>:<account>:playback-restriction-policy/<id>', 'allowedCountries': ['ZZ'], 'allowedOrigins': [], 'enableStrictOriginEnforcement': False, 'name': '<requested name>', 'tags': {}}}`. The policy then appears in ListPlaybackRestrictionPolicies under the rejected name. Only the member's 2-character length is enforced; the allowed-value set is never consulted.
Why: a client that mistypes or synthesises a country code gets a geoblocking policy that real AWS would have refused at create time. Against AWS the request fails fast and the form field can be corrected; against the emulator the policy is created and attached to channels, so the geoblocking rule the operator believes is in force is built on a code no viewer will ever present — and the client's ValidationException handling path for this input class is never exercised.
Fix: input validation in the CreatePlaybackRestrictionPolicy handler (and the same rule in UpdatePlaybackRestrictionPolicy, which takes the same member), checking each allowedCountries member against the officially assigned ISO 3166-1 alpha-2 set before any state is written, and refusing through the service's validation-message channel in `crate::state`.
Traces: ivs.create-playback-restriction-policy-invalid-country-rejected; services/service-com-amazonaws-ivs-amazoninteractivevideoservice/src/ops/create_playback_restriction_policy.rs (the admission path) and the shared validation rules in .../src/state.rs.

=== Cause 2 of 2: the DeletePlaybackRestrictionPolicy ConflictException message inserts the phrase "playback restriction policy " before the ARN ===
Failing checks: ivs.delete-playback-restriction-policy-attached-conflict-rejected, ivs.delete-playback-restriction-policy-attached-rejected.
AWS: Smithy DeletePlaybackRestrictionPolicy — POST /DeletePlaybackRestrictionPolicy, input arn: PlaybackRestrictionPolicyArn (required, @length 1..128, @pattern ^arn:aws:ivs:[a-z0-9-]+:[0-9]+:playback-restriction-policy/[a-zA-Z0-9-]+$), success @http code 204, modelled errors AccessDeniedException 403, ConflictException 409, PendingVerification 403, ResourceNotFoundException 404, ValidationException 400. Recorded behavior for the TEXT: deleting a policy while a channel still references it via playbackRestrictionPolicyArn is refused 409 ConflictException with the service's attachment sentence — fixed text `Unable to perform ivs:DeletePlaybackRestrictionPolicy while `, then the policy ARN taken from the request's `arn`, then fixed text ` is still attached to a channel`. The fixed parts (including the `ivs:<OperationName>` action token) are the requirement and the ARN is the only variable part; for THIS operation the sentence carries NO resource-kind phrase between `while ` and the ARN.
Emulator: status 409 and code ConflictException are correct, the policy does survive the rejected delete, and the surrounding not-found texts (`Resource: <arn> not found` on Get and Update after the policy is detached and deleted) all match — only the conflict sentence diverges: it reads `Unable to perform ivs:DeletePlaybackRestrictionPolicy while playback restriction policy <arn> is still attached to a channel`, i.e. the attachment template is emitted with a resource-kind prefix (`playback restriction policy `) that AWS's sentence for this operation does not contain. Note the resolved issue 20261029T220028Z-ivs-delete-while-referenced-conflictexception-uses-the-emulator.md established this template for DeleteRecordingConfiguration (no kind phrase) and DeleteAdConfiguration (kind phrase `ad configuration `); the per-operation parameterisation it introduced now supplies a kind phrase for DeletePlaybackRestrictionPolicy, where AWS supplies none. That resolved issue never named this operation, so this is a net-new cause, not a reopen — the call is refused exactly as AWS refuses it, only the prose differs.
Why: a client that surfaces or text-matches the IVS conflict message (the remediation is to clear playbackRestrictionPolicyArn with UpdateChannel or delete the channel, which is what the AWS sentence hints at) sees prose the service never emits, so message assertions, log triage and user-facing copy diverge from AWS.
Fix: the conflict-message rule for this operation — the per-operation resource-kind parameter used by the shared attachment-sentence builder in `crate::state` must be empty for DeletePlaybackRestrictionPolicy; call site is the policy-reference check in the DeletePlaybackRestrictionPolicy handler.
Traces: ivs.delete-playback-restriction-policy-attached-conflict-rejected, ivs.delete-playback-restriction-policy-attached-rejected; services/service-com-amazonaws-ivs-amazoninteractivevideoservice/src/ops/delete_playback_restriction_policy.rs (the reference check) and the attachment-sentence builder in .../src/state.rs.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): 74/85 passed (87.1%); ivs 71/79, 8 failed. 5 of those 8 ivs failures are OWNED by already-filed open issues (20261023T004057Z-…: ivs.create-channel-missing-permission-rejected, ivs.create-recording-configuration-custom-rendition-empty-list-rejected, ivs.rtmps-ingest-live-stream-lifecycle, ivs.rtmps-ingest-native-protocol-round-trip; 20261126T045531Z-…: ivs.native-rtmps-live-stream-lifecycle) and are excluded. The 3 remaining are the two causes above.

Cause 1 — CreatePlaybackRestrictionPolicy(name=<n>, allowedCountries=['ZZ'], allowedOrigins=[]):
  Expected: HTTP 400, Code 'ValidationException', Message 'Request member: allowed_countries failed to satisfy the constraints: invalid argument allowed country list member', and no policy created (the name absent from ListPlaybackRestrictionPolicies).
  Actual:   HTTP 200 with {'playbackRestrictionPolicy': {'arn': 'arn:aws:ivs:us-west-2:000000000000:playback-restriction-policy/0282513f8237', 'allowedCountries': ['ZZ'], 'allowedOrigins': [], 'enableStrictOriginEnforcement': False, 'name': 'sim2real-ivs-policy-bad-d1fd101598a0', 'tags': {}}}
  (ivs.create-playback-restriction-policy-invalid-country-rejected: "AssertionError: real AWS rejects allowedCountries=['ZZ'], but it SUCCEEDED and returned …"). The arn/name in the actual response are that run's generated values, not requirements. The check's positive control (the identical call with a real code 'US', which must create a policy that reads back allowedCountries=['US']) was never reached because the rejection assertion failed first.

Cause 2 — DeletePlaybackRestrictionPolicy on a policy a channel references:
  Expected: HTTP 409, Code 'ConflictException', Message 'Unable to perform ivs:DeletePlaybackRestrictionPolicy while <policy arn> is still attached to a channel' (fixed text around the request's arn, no resource-kind phrase).
  Actual:   HTTP 409, Code 'ConflictException', Message 'Unable to perform ivs:DeletePlaybackRestrictionPolicy while playback restriction policy arn:aws:ivs:us-west-2:000000000000:playback-restriction-policy/d2a243aa5af2 is still attached to a channel'
  (ivs.delete-playback-restriction-policy-attached-conflict-rejected: AssertionError: unexpected DeletePlaybackRestrictionPolicy conflict message)
  Actual, second check: 'Unable to perform ivs:DeletePlaybackRestrictionPolicy while playback restriction policy arn:aws:ivs:us-west-2:000000000000:playback-restriction-policy/045e433a1de0 is still attached to a channel'
  (ivs.delete-playback-restriction-policy-attached-rejected: same assertion). The ARNs are per-run ids; the divergence is the inserted phrase 'playback restriction policy ' between 'while ' and the ARN.
  Everything else in both checks passed up to that assertion: the unattached positive-control policy deletes cleanly and reads back ResourceNotFoundException with 'Resource: <arn> not found'.

## Steps to Reproduce
Boot the emulator from this checkout and point botocore at it with region us-west-2.

Cause 1:
1. ivs.create_playback_restriction_policy(name='<n>', allowedCountries=['ZZ'], allowedOrigins=[]) -> returns HTTP 200 with the policy instead of raising ValidationException.
2. ivs.list_playback_restriction_policies() -> the rejected name is present, proving state was written.
3. Control: the same call with allowedCountries=['US'] must succeed and read back allowedCountries=['US'] via get_playback_restriction_policy.

Cause 2:
1. p = ivs.create_playback_restriction_policy(name='<n>', allowedCountries=['US'], allowedOrigins=[])['playbackRestrictionPolicy'].
2. c = ivs.create_channel(name='<c>', playbackRestrictionPolicyArn=p['arn'])['channel'].
3. ivs.delete_playback_restriction_policy(arn=p['arn']) -> ClientError. Inspect response['Error']: Code 'ConflictException' (correct) but Message is 'Unable to perform ivs:DeletePlaybackRestrictionPolicy while playback restriction policy <p arn> is still attached to a channel' instead of 'Unable to perform ivs:DeletePlaybackRestrictionPolicy while <p arn> is still attached to a channel'.
4. (Controls, which already pass) get_playback_restriction_policy(arn=p['arn']) still returns it; delete_channel(arn=c['arn']) then the identical delete succeeds, and Get/Update on the dead ARN answer ResourceNotFoundException 'Resource: <p arn> not found'.
