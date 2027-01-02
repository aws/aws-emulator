Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Shape-Id: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Key: kinesis-video-signaling|GetIceServerConfig|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-signaling|SendAlexaOfferToMaster|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Trace-Services: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Commit: 950c744759884d531fedc428da4d427cc07697e8

# Both signaling routes still diverge on the x-amzn-errortype header of 400 body refusals

> _Note: this issue was identified against the code base at commit `950c744759884d531fedc428da4d427cc07697e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIceServerConfig

## Description
Both routes of this signaling endpoint refuse a body whose member breaks a modelled @length bound or falls outside an enumerated type's value set with the right HTTP status (400) and the right body member and sentence, but the x-amzn-errortype header they announce that refusal under still does not match the shape the recorded AWS refusal carries: the replay reports verdict shape_mismatch on $headers.x-amzn-errortype for the 400 steps of BOTH routes, with the emulator serving the bare token 'InvalidArgumentException'. There are 2 causes in this bundle - the same shared announcement component observed on each of the service's two routes - and BOTH must be closed before this issue is submitted.

IMPORTANT, read before changing anything: this replay key has a history, and the previous resolution (20261223T042400Z-kinesis-video-signaling-input-validation-errors-return-unmodeled-badrequestexception-error-type.md, now RESOLVED and therefore covering nothing - the replay reports owned_by empty for both clusters, so they are net-new) records that FIVE distinct spellings of an exception-name token have now been served on this key and every one was reported shape_mismatch: 'BadRequestException', 'BadRequestException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/', 'InvalidArgumentException' with that same locator, the bare 'InvalidArgumentException' (served again now), and the Smithy shape-id form 'com.amazonaws.kinesisvideosignaling#InvalidArgumentException'. A sixth spelling of an exception name is therefore NOT the fix, and re-picking among the model's shapes will not close this. The evidence now says the divergence is not WHICH error the header names but WHAT KIND OF VALUE sits there (or whether it sits there at all) in the recording, which is the hypothesis space left: the recorded refusal may carry no x-amzn-errortype at all for a door-level body refusal, or carry a value that is not an exception-name token. That is the thing to establish before serving yet another name.

Cause 1 of 2: GetIceServerConfig's 400 refusal of a length/enum body announces an x-amzn-errortype whose shape does not match the recorded refusal's (fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#5; the same cluster also covers step task#6).
  AWS: Smithy (services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json; smithy_query query="digest" and query="operation" operation="GetIceServerConfig"): sdkId "Kinesis Video Signaling", protocol restJson1, POST /v1/get-ice-server-config success 200; input GetIceServerConfigRequest ChannelARN (@required, @length 1..1024, @pattern ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$), ClientId and Username (@length 1..256, @pattern ^[a-zA-Z0-9_.-]+$), Service (enum, value set {TURN}); errors ClientLimitExceededException 400, InvalidArgumentException 400, InvalidClientException 400, NotAuthorizedException 401, ResourceNotFoundException 404, SessionExpiredException 400. InvalidArgumentException is the only shape the model declares for an invalid input VALUE ("The value for this input parameter is invalid."), so the error IDENTITY the emulator now names is the model-grounded one and the status 400 is the modelled httpError. The header's recorded VALUE, however, is recorded behavior only and the corpus MASKS it (expected '<shaped-not-asserted>'), so nothing in the model fixes it; what the recording does disclose, and what this emulator already matches, is the status 400 and the body - a single lowercase `message` member carrying the fixed sentence "Invalid request body", with no `__type` beside it (the corpus reported $.message: value_mismatch when this emulator served AWS's "<n> validation error(s) detected: ..." template instead - report 20261127T095945Z - and reports $.message as matching now). Message rule for this class: the fixed text is the whole message, "Invalid request body"; it has no variable parts, names neither the member nor the limit nor the submitted value, and must not be re-templated.
  Emulator: HTTP 400 - status agrees with the recording - body and sentence agree, but $headers.x-amzn-errortype is reported shape_mismatch, with the served value 'InvalidArgumentException'. Nothing else in the step diverges: the cluster's divergence_key is service=kinesis-video-signaling|GetIceServerConfig|status=400->400|keys=$headers.x-amzn-errortype and that header is its ONLY key, which isolates the defect to the announcement of the error type and to nothing else in the response.
  Why: a client that classifies this refusal from the wire rather than from a typed catch block - a non-SDK HTTP client, a proxy, a log-based alarm, SDK code comparing the header against an expected code - reads a header whose value differs in kind from the one AWS's recorded refusal puts there, so a refusal that is precisely classifiable against AWS is classified differently here, and a caller that distinguishes a door-level body refusal from a service-level invalid-argument refusal on the same 400 cannot make that distinction against this emulator.
  Fix: the component that owns WHICH identity each layer announces and the component that owns the header's FORM, for the shared-validator (door) refusal path specifically: services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/service/body_rejection.rs (applied_body_wording, which stamps the announced code onto the shared door's refusal), src/service/error_type_locator.rs (which layer names which shape) and src/service/error_type_header.rs (the bare-name form), plus the shared rewriter those delegate to, service_common::error_type_locator, through src/service/rest_json_error_body.rs's ServedErrorBodyDefinition - the layer every framework-rendered response of this endpoint passes through, and therefore the layer where the header could be omitted or carried differently for this class. Establish from the recording what KIND of value the header carries for a door-level body refusal before changing the value again; do not re-pick another modelled shape name.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#5 (cluster also covers #task#6).

Cause 2 of 2: SendAlexaOfferToMaster's 400 refusal of a length/enum body announces the same non-matching x-amzn-errortype (fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#8).
  AWS: Smithy (same model file; smithy_query query="operation" operation="SendAlexaOfferToMaster"): POST /v1/send-alexa-offer-to-master success 200; input ChannelARN (@required, @length 1..1024, same ARN @pattern), SenderClientId (@required, @length 1..256, @pattern ^[a-zA-Z0-9_.-]+$), MessagePayload (@required, @length 1..10000, @pattern ^[a-zA-Z0-9+/=]+$); errors ClientLimitExceededException 400, InvalidArgumentException 400, NotAuthorizedException 401, ResourceNotFoundException 404. Same as Cause 1: InvalidArgumentException is the only modelled shape for an invalid input value, the modelled httpError for it is 400, and the header's recorded value is recorded behavior only and masked by the corpus; the recorded body for this class is again the single lowercase `message` member with the fixed sentence "Invalid request body" (no variable parts), which this emulator matches.
  Emulator: HTTP 400 with the matching body, and $headers.x-amzn-errortype reported shape_mismatch with the served value 'InvalidArgumentException'; divergence_key service=kinesis-video-signaling|SendAlexaOfferToMaster|status=400->400|keys=$headers.x-amzn-errortype, that header again the only diverging key. This is the SAME shared door and the SAME announcement component as Cause 1 observed on the second route, which is why it is bundled here and why one change must close both.
  Why: identical client impact on the Alexa offer path - a caller cannot classify a malformed MessagePayload/SenderClientId refusal the way the recorded AWS refusal is classified, and any wire-level dispatch (proxy, alarm, header comparison) branches differently against this emulator than against AWS.
  Fix: the same single component as Cause 1 - src/service/body_rejection.rs + src/service/error_type_locator.rs + src/service/error_type_header.rs over service_common::error_type_locator via src/service/rest_json_error_body.rs - verified on BOTH routes, since both are served behind the one shared body validator (super::EmulatedService::new). Do not fix one route's announcement in a way that does not move the other's.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#8.

Not covered by anything already open: the one open issue on this service, 20261227T001655Z-kinesis-video-signaling-geticeserverconfig-announces-relay-uris-on-an-authority-this.md, owns the two 200-status IceServerList clusters of this corpus (the replay reports both as owned_by it) and carries no replay key for these 400-status error-type steps. Every earlier issue on this header is RESOLVED and therefore covers nothing; the replay reports owned_by empty and stub_path empty for both clusters filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, emulator_detail "/__admin/health answered 200 and the :37591 data listener accepts"; 3 fixtures replayed, steps_total 21, steps_passed 16, steps_mismatched 5, steps_errored 0, steps_blocked 0, score_pct 76.2, 4 divergence clusters - 2 owned by the open IceServerList issue, these 2 net-new (owned_by [], stub_path "").

Cause 1 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#5, operation GetIceServerConfig, verdict mismatch, affected_count 2 (affected: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#5, kinesis-video-signaling-signaling-member-length-and-enum-limits#task#6):
  expected_status 400, actual_status 400 (status agrees)
  detail: "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidArgumentException')"
  divergence_key: service=kinesis-video-signaling|GetIceServerConfig|status=400->400|keys=$headers.x-amzn-errortype
  The header is the cluster's ONLY diverging key: the 400 status, the body's single lowercase `message` member and its fixed sentence "Invalid request body" are all reported as matching.

Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#8, operation SendAlexaOfferToMaster, verdict mismatch, affected_count 1:
  expected_status 400, actual_status 400 (status agrees)
  detail: "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidArgumentException')"
  divergence_key: service=kinesis-video-signaling|SendAlexaOfferToMaster|status=400->400|keys=$headers.x-amzn-errortype

Values already served on this key and already reported shape_mismatch (from the resolution note of 20261223T042400Z, so they are not re-tried): BadRequestException; BadRequestException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/; InvalidArgumentException with that same locator suffix; the bare InvalidArgumentException (what is served now, measured again here); com.amazonaws.kinesisvideosignaling#InvalidArgumentException. The verdict does not disclose the recorded value, so the open question is the KIND of value the recording carries on this header for a door-level body refusal (including whether it carries one at all), not which of the model's shapes to name.

Model evidence (smithy_query on services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json):
  service AWSAcuitySignalingService, sdk_id "Kinesis Video Signaling", protocols [restJson1], authSchemes [sigv4], 2 operations.
  GetIceServerConfig: POST /v1/get-ice-server-config code 200; errors ClientLimitExceededException 400, InvalidArgumentException 400, InvalidClientException 400, NotAuthorizedException 401, ResourceNotFoundException 404, SessionExpiredException 400; input ChannelARN @required @length 1..1024 @pattern ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$, ClientId/Username @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$, Service enum.
  SendAlexaOfferToMaster: POST /v1/send-alexa-offer-to-master code 200; errors ClientLimitExceededException 400, InvalidArgumentException 400, NotAuthorizedException 401, ResourceNotFoundException 404; input ChannelARN @required @length 1..1024 @pattern (as above), SenderClientId @required @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$, MessagePayload @required @length 1..10000 @pattern ^[a-zA-Z0-9+/=]+$.
  The model states nothing about the serialized FORM or the presence of x-amzn-errortype, so that part of the response is recorded behavior only.

Source evidence (same checkout): services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/service/body_rejection.rs:49-59 (applied_body_wording stamps channel_refusal::INVALID_ARGUMENT onto the shared door's length_or_enum_body refusal and keeps the door's sentence); src/service/error_type_header.rs:1-38 (the bare shape name is the form written at every layer and this crate appends nothing - note lines 23-29 already record that the corpus reports the recorded header only as a SHAPE and never as a value); src/service/error_type_locator.rs:20-38 (the door-refused class is mapped to that same InvalidArgumentException); src/service/rest_json_error_body.rs:36-62 (ServedErrorBodyDefinition is the layer every framework-rendered response passes through, where `__type` is stripped and where the header's handling for this class would be changed). body_rejection.rs's own tests (lines 74-101) assert only that the announced code is one of the model's six shapes, which is why they stay green while the replay keeps reporting shape_mismatch on both routes.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Call replay_wire_corpus for trace set simparity-wire-aws-v1 and read the two clusters whose divergence keys name $headers.x-amzn-errortype.
3. Cause 1 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#5 (cluster also covers task#6). By hand: POST /v1/get-ice-server-config with a GetIceServerConfigRequest whose body breaks a modelled length bound or an enumerated value set that this endpoint applies - e.g. ClientId or Username empty or longer than 256 characters, or Service set to a value other than TURN. The response is HTTP 400 with body {"message":"Invalid request body"} and header x-amzn-errortype: InvalidArgumentException; the replay reports that header as shape_mismatch against the recorded refusal.
4. Cause 2 - step task#8. POST /v1/send-alexa-offer-to-master with a SendAlexaOfferToMasterRequest breaking an applied length bound (SenderClientId empty or past 256, MessagePayload empty). Same 400, same body, same header, same shape_mismatch.
5. Before changing the served value, determine from the recording what KIND of value the header carries for this door-level refusal class (present vs absent, exception-name token vs something else). The five name spellings listed in Evidence have each already been served and each reported shape_mismatch, so a sixth name is not a test of anything.
6. After fixing, re-replay BOTH bindings - kinesis-video-signaling-signaling-member-length-and-enum-limits#task#5 (Issue-Trace/Issue-Step, which also covers task#6) and kinesis-video-signaling-signaling-member-length-and-enum-limits#task#8 (Issue-Trace-Ids) - and confirm that $headers.x-amzn-errortype no longer diverges on EITHER route, with the 400 status and the "Invalid request body" message member still matching, before submitting.

## Resolution

The KIND of value this report asked to establish has been established, and it is a name after
all - but one with a prefix no spelling of the MODEL's shapes produces. The behavioral corpus
disclosed the value this wire corpus masks: a door-level body refusal of this endpoint is
announced under the modelled shape for an invalid input value QUALIFIED with the Kinesis Video
API namespace and its API version - `com.amazon.kinesis.video.v20170930.InvalidArgumentException`
- which is neither this model's Smithy namespace nor a shape id, and is why every namespace
taken from the model (and every locator-suffixed form) was reported `shape_mismatch`. That
announcement landed with the resolution of
20261230T120622Z-kinesis-video-signaling-3-net-new-causes-the.md (its Cause 1, which cites this
report and says closing it should close this one), in `src/service/error_type_header.rs`
(`API_NAMESPACE`/`qualified`) stamped onto the shared door's refusal by
`src/service/body_rejection.rs`, with the status, the lowercase `message` member, the fixed
sentence `Invalid request body` and the absent `__type` all unchanged, and with an operation's
OWN modelled errors still announced by the bare name the framework's renderers write.

Replayed against this checkout, both of this report's causes are closed: step task#8
(SendAlexaOfferToMaster) reports the key `kinesis-video-signaling|SendAlexaOfferToMaster|4xx->4xx|$headers.x-amzn-errortype`
as fixed, and step task#5 (GetIceServerConfig, Issue-Step) is no longer among the divergences at
all. What that fixture still diverges on is step task#4, the 200-status relay URIs of
`$.IceServerList[*]` - the separate open report
20261228T213335Z-kinesis-video-signaling-geticeserverconfig-relay-uris-still-report-host-not-own.md,
whose two keys this report does not carry.

What this change adds is the proof that the established value cannot silently regress to a sixth
spelling: the unit suites of the two components that own it pinned their expectations by calling
`error_type_header::qualified` rather than by stating the recorded token, so a change to the
namespace kept them green; they now state the recorded token (and the namespace) literally. The
wire-form suite gains the client-visible half this report's "Why" names: on BOTH routes the two
refusals answered with HTTP 400 - the door's refusal of a body and an operation's own refusal of
a `ChannelARN` it cannot parse - announce DIFFERENT values that resolve to the one modelled
shape, so a caller reading the whole value tells them apart.
