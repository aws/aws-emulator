Issue-Source: trace-sweep-divergence
Issue-Trace: pinpoint-sms-voice-v2-pool-keyword-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pinpoint-sms-voice-v2-pool-keyword-lifecycle
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2|PutKeyword|4xx->2xx|$.Message
Issue-Key: pinpoint-sms-voice-v2|PutKeyword|4xx->2xx|$.Reason
Issue-Key: pinpoint-sms-voice-v2|PutKeyword|4xx->2xx|$.ResourceId
Issue-Key: pinpoint-sms-voice-v2|PutKeyword|4xx->2xx|$.ResourceType
Issue-Key: pinpoint-sms-voice-v2|PutKeyword|4xx->2xx|$.__type
Issue-Key: pinpoint-sms-voice-v2|PutKeyword|4xx->2xx|status
Issue-Key: pinpoint-sms-voice-v2|DescribeKeywords|4xx->2xx|$.Message
Issue-Key: pinpoint-sms-voice-v2|DescribeKeywords|4xx->2xx|$.ResourceId
Issue-Key: pinpoint-sms-voice-v2|DescribeKeywords|4xx->2xx|$.ResourceType
Issue-Key: pinpoint-sms-voice-v2|DescribeKeywords|4xx->2xx|$.__type
Issue-Key: pinpoint-sms-voice-v2|DescribeKeywords|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: e2a65363002db739d9c0a1dc77ebddb8e6fa241d

# pinpoint-sms-voice-v2: keyword operations never refuse on a pool-associated origination identity or an absent keyword

> _Note: this issue was identified against the code base at commit `e2a65363002db739d9c0a1dc77ebddb8e6fa241d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutKeyword

## Description
The emulator's keyword resource for pinpoint-sms-voice-v2 (End User Messaging SMS) has no refusal logic: every keyword call on a phone-number origination identity answers HTTP 200 regardless of whether that number is still an origination identity of a pool, and a read of a keyword that was never created is answered as a success instead of a not-found. Two causes, both on the keyword resource of this one service. PutKeyword is no longer a scaffold stub (the stub issue 20261209T085527Z-pinpoint-sms-voice-v2-putkeyword-stub.md is resolved), so these are fidelity defects in the implemented handlers, and the replay report marks neither cluster as stubbed or owned.

Cause 1 of 2: PutKeyword on a phone number that is associated to a pool succeeds instead of raising ConflictException/PHONE_NUMBER_ASSOCIATED_TO_POOL.
AWS: Smithy PutKeyword models ConflictException (errorKind client, httpError 400) among its errors, and ConflictExceptionReason includes PHONE_NUMBER_ASSOCIATED_TO_POOL; ConflictException carries Message, Reason (ConflictExceptionReason), ResourceType (ResourceType enum, which includes "phone-number" and "keyword") and ResourceId. Once a phone number has been made an origination identity of a pool, keyword configuration is owned by the pool, so PutKeyword addressed at the phone number itself is refused. The recorded response is HTTP 400 with $.__type "com.amazonaws.smsvoice.exceptions#ConflictException", $.Reason "PHONE_NUMBER_ASSOCIATED_TO_POOL", $.ResourceType "phone-number", $.ResourceId the phone-number id resolved from the request's OriginationIdentity, and $.Message of the fixed form 'Conflict Occurred - Reason="<reason>" ResourceType="<resourceType>" ResourceId="<resourceId>"'. In that message the literal text 'Conflict Occurred - Reason=', ' ResourceType=', ' ResourceId=' and the double quoting are fixed; the reason enum value, the resource-type token and the resource id are values taken from the request and the emulator's state (the recording's own id value is one run's number, not part of the template).
Emulator: returns HTTP 200 with a PutKeywordResult body — none of $.__type, $.Message, $.Reason, $.ResourceType, $.ResourceId is present — and records the keyword against the pool-associated number.
Why: a client relying on the conflict to discover that keyword handling has moved to the pool gets a false success: the keyword it believes it installed is attached to an identity the service would not accept it on, two-way/keyword routing silently does not take effect, and the PHONE_NUMBER_ASSOCIATED_TO_POOL error path is never exercised.
Fix: the PutKeyword handler's validation in the pinpoint-sms-voice-v2 crate — reject the call while the resolved origination identity has an owning pool, serializing ConflictException with Reason/ResourceType/ResourceId and the fully qualified __type.
Traces: pinpoint-sms-voice-v2-pool-keyword-lifecycle#task#5.

Cause 2 of 2: DescribeKeywords for a keyword that does not exist on the origination identity answers 200 instead of ResourceNotFoundException.
AWS: Smithy DescribeKeywords models ResourceNotFoundException (errorKind client, httpError 400); the exception carries Message, ResourceType (ResourceType enum, which includes "keyword") and ResourceId. When the request names explicit Keywords (input member Keywords, a KeywordList of at most 5) and one of them is not configured on the origination identity, the call fails rather than returning a short/empty Keywords list. The recorded response is HTTP 400 with $.__type "com.amazonaws.smsvoice.exceptions#ResourceNotFoundException", $.ResourceType "keyword", $.ResourceId the requested keyword string, and $.Message of the fixed form 'Resource Not Found - ResourceType="<resourceType>" ResourceId="<resourceId>"' — the literal text 'Resource Not Found - ResourceType=' and ' ResourceId=' plus the quoting are fixed, while the resource-type token and the resource id come from the request (in this recording the requested keyword value).
Emulator: returns HTTP 200 with a DescribeKeywordsResult body and none of $.__type, $.Message, $.ResourceType, $.ResourceId. Note also that where this emulator does emit this error class elsewhere it uses the bare __type "ResourceNotFoundException"; the required value is the fully qualified "com.amazonaws.smsvoice.exceptions#ResourceNotFoundException".
Why: a client cannot distinguish "this keyword is not configured" from "this keyword exists" — an explicit keyword lookup reads as a successful probe, so provisioning logic that creates a keyword only when the describe 404s never creates it, and SDK error handling for ResourceNotFoundException is unreachable.
Fix: the DescribeKeywords handler's validation/lookup path in the pinpoint-sms-voice-v2 crate — when an explicitly requested keyword is absent from the origination identity's keyword set, raise ResourceNotFoundException with ResourceType "keyword" and the requested keyword as ResourceId.
Traces: pinpoint-sms-voice-v2-pool-keyword-lifecycle#task#6.

No open issue covers either cause: 20261210T172413Z-pinpoint-sms-voice-v2-phone-number-lifecycle-is.md owns the phone-number lifecycle clusters (status, lease price, messaging limits, pool linkage, the ReleasePhoneNumber conflict guard) and carries no keyword replay key; the remaining open pinpoint-sms-voice-v2 issues are unimplemented-scaffold stubs (CreatePool, PutOptedOutNumber, CreateNotifyConfiguration, PutProtectConfigurationRuleSetNumberOverride), the CreateProtectConfiguration id-format issue and CloudFormation issues.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false, score 64.2%, 34 steps mismatched, 8 divergence clusters). Both clusters below carry an empty stub_path and an empty owned_by, i.e. they are net-new.

Cause 1 — PutKeyword, fixture pinpoint-sms-voice-v2-pool-keyword-lifecycle, step task#5 (affected_count 1, verdict mismatch):
  expected status 400, got 200
  $.__type: missing (expected 'com.amazonaws.smsvoice.exceptions#ConflictException', got None)
  $.Message: missing (expected 'Conflict Occurred - Reason="PHONE_NUMBER_ASSOCIATED_TO_POOL" ResourceType="phone-number" ResourceId="<phoneNumberId>"', got None)
  $.Reason: missing (expected 'PHONE_NUMBER_ASSOCIATED_TO_POOL', got None)
  $.ResourceId: missing (expected the request's resolved phone-number id, got None)
  $.ResourceType: missing (expected 'phone-number', got None)
  divergence_key: service=pinpoint-sms-voice-v2|PutKeyword|status=400->200|keys=$.Message,$.Reason,$.ResourceId,$.ResourceType,$.__type,status

Cause 2 — DescribeKeywords, fixture pinpoint-sms-voice-v2-pool-keyword-lifecycle, step task#6 (affected_count 1, verdict mismatch):
  expected status 400, got 200
  $.__type: missing (expected 'com.amazonaws.smsvoice.exceptions#ResourceNotFoundException', got None)
  $.Message: missing (expected 'Resource Not Found - ResourceType="keyword" ResourceId="<keyword>"', got None)
  $.ResourceId: missing (expected the requested keyword string, got None)
  $.ResourceType: missing (expected 'keyword', got None)
  divergence_key: service=pinpoint-sms-voice-v2|DescribeKeywords|status=400->200|keys=$.Message,$.ResourceId,$.ResourceType,$.__type,status

Model evidence (services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/smithy-model/com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2.json): PutKeyword errors = [AccessDeniedException, ConflictException, InternalServerException, ResourceNotFoundException, ServiceQuotaExceededException, ThrottlingException, ValidationException], all client errors defaulted to httpError 400; DescribeKeywords errors = [AccessDeniedException, InternalServerException, ResourceNotFoundException, ThrottlingException, ValidationException]. ConflictException { Message, Reason: ConflictExceptionReason, ResourceType: ResourceType, ResourceId: String }; ConflictExceptionReason includes PHONE_NUMBER_ASSOCIATED_TO_POOL. ResourceNotFoundException { Message, ResourceType: ResourceType, ResourceId: String }; ResourceType enum includes 'phone-number' and 'keyword'. DescribeKeywordsRequest.Keywords is a KeywordList with @length max 5; PutKeywordRequest requires OriginationIdentity (PhoneOrPoolIdOrArn), Keyword and KeywordMessage.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture pinpoint-sms-voice-v2-pool-keyword-lifecycle step task#5 — after the fixture's RequestPhoneNumber + CreatePool + AssociateOriginationIdentity setup, call PutKeyword with OriginationIdentity set to the pool-associated phone-number id. Expect HTTP 400 with __type 'com.amazonaws.smsvoice.exceptions#ConflictException', Reason 'PHONE_NUMBER_ASSOCIATED_TO_POOL', ResourceType 'phone-number', ResourceId the phone-number id, and Message 'Conflict Occurred - Reason="PHONE_NUMBER_ASSOCIATED_TO_POOL" ResourceType="phone-number" ResourceId="<phoneNumberId>"'. The emulator answers 200.
4. Cause 2: replay the same fixture step task#6 — call DescribeKeywords naming an explicit keyword that is not configured on the origination identity. Expect HTTP 400 with __type 'com.amazonaws.smsvoice.exceptions#ResourceNotFoundException', ResourceType 'keyword', ResourceId the requested keyword, and Message 'Resource Not Found - ResourceType="keyword" ResourceId="<keyword>"'. The emulator answers 200.
5. Both causes must pass before this issue is closed.
