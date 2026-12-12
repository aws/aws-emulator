Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-messaging-channel-membership-create-list-and-delete
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-messaging-channel-membership-create-list-and-delete
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging|DescribeChannelMembership|4xx->4xx|$.Code
Issue-Key: chime-sdk-messaging|DescribeChannelMembership|4xx->4xx|$.Message
Issue-Key: chime-sdk-messaging|DescribeChannelMembership|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|DescribeChannelMembership|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: cfd4ca4e93bcec8f793a88c7c969a0a067f76042

# DescribeChannelMembership answers 404 NotFoundException for a membership a readable channel does not hold, where AWS answers 403 ForbiddenException

> _Note: this issue was identified against the code base at commit `cfd4ca4e93bcec8f793a88c7c969a0a067f76042`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChannelMembership

## Description
One root cause, reached by one recorded wire step.

Cause 1 of 1: DescribeChannelMembership classifies "the channel ARN resolved and the caller may read the channel, but the channel holds no membership for the requested MemberArn" as the modelled NotFoundException (404) with this crate's own sentence. Real Chime SDK messaging refuses that lookup with ForbiddenException (403) and the sentence "You do not have sufficient access to perform this action." — a membership the service will not serve is reported as an access refusal, never as an absent sub-resource, so a caller cannot distinguish "this identity was never a member / was just removed" from "you may not ask". The recorded step reaches the branch the normal way: the membership is created, listed, then DeleteChannelMembership removes it, and the read-back of the now-removed member by a caller who may still read the channel is refused 403 by AWS.

AWS: Smithy DescribeChannelMembership (GET /channels/{ChannelArn}/memberships/{MemberArn}, success 200) models both ForbiddenException (httpError 403) and NotFoundException (httpError 404) — alongside BadRequestException 400, UnauthorizedClientException 401, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503. The model does not state WHICH of the two a non-held membership takes, so this is recorded behavior only: the recording shows HTTP 403, Error.Code "Forbidden", x-amzn-errortype "ForbiddenException", Error.Message "You do not have sufficient access to perform this action." That whole sentence is FIXED text — it interpolates nothing from the request (no channel ARN, no member ARN) and nothing from state, so there is no variable part to fill in. This matches the already-open issue 20261211T130215Z-chime-sdk-messaging-getchannelmessage-answers-404-notfoundexception-for-a-message-id.md, which records the same AWS rule for GetChannelMessage's unservable MessageId; that issue covers GetChannelMessage/GetChannelMessageStatus only and does NOT cover this membership read.

Emulator: answers HTTP 404 with Error.Code "NotFound", x-amzn-errortype "NotFoundException" and Error.Message "App instance user is not a member of the specified Channel." (crate::state::NOT_A_MEMBER_MESSAGE). The choice is deliberate in the handler, which reasons by analogy with the ban and moderator sub-resource reads: once readable_channel has granted access it treats the missing membership as an absent resource. That analogy is what diverges — a membership is not reported like a ban or a moderator. Status (403 vs 404), error code (ForbiddenException vs NotFoundException) and message text all diverge.

Why: a client probing a membership gets a 404 that reads as "the channel is fine, this identity simply is not a member" instead of the 403 AWS uses to deny the read. Error-handling branches keyed on ForbiddenException (surface "no access", re-check after a membership or admin grant lands, stop polling a removed member) never fire, while NotFoundException handlers — unreachable for this case on real AWS — fire instead. It also leaks the existence information AWS deliberately hides: the emulator tells the caller specifically that this identity holds no membership.

Fix: the membership-resolution branch of the DescribeChannelMembership handler (the ok_or_else on the resolved channel's membership lookup, after the readable_channel gate) must answer the modelled ForbiddenException carrying AWS's fixed access sentence instead of NotFoundException/NOT_A_MEMBER_MESSAGE. The channel gate, the sub-channel admission check and the successful projection are all correct — only the not-held-membership classification is wrong.

Traces: chime-sdk-messaging-channel-membership-create-list-and-delete#task#9 (DescribeChannelMembership on a membership that was created, listed and then deleted). Handler citation: services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/describe_channel_membership.rs:210-217 (and the not_found helper at :246-253).

## Evidence
Fixture chime-sdk-messaging-channel-membership-create-list-and-delete, step task#9, operation DescribeChannelMembership, verdict mismatch:

  status: expected 403, got 404
  $.Code: expected 'Forbidden', got 'NotFound'
  $.Message: expected 'You do not have sufficient access to perform this action.', got 'App instance user is not a member of the specified Channel.'
  $headers.x-amzn-errortype: expected a ForbiddenException-shaped error type, got 'NotFoundException'

Expected (AWS, from the recording): HTTP 403; Error.Code = "Forbidden"; x-amzn-errortype = "ForbiddenException"; Error.Message = "You do not have sufficient access to perform this action." — entirely fixed text, no request- or state-derived parts.
Actual (emulator): HTTP 404; Error.Code = "NotFound"; x-amzn-errortype = "NotFoundException"; Error.Message = "App instance user is not a member of the specified Channel." — also fixed text, but the wrong error class, status and sentence.

Model support: smithy_query(operation="DescribeChannelMembership") on services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json lists ForbiddenException (403) and NotFoundException (404) among the errors and states no rule for which one a non-held membership takes; the recording settles it as the 403.

## Steps to Reproduce
1. CreateAppInstance; create two AppInstanceUsers, e.g. an owner/moderator `owner` and a member `member`.
2. As `owner` (x-amz-chime-bearer = owner's AppInstanceUser ARN), CreateChannel.
3. CreateChannelMembership adding `member` (Type=DEFAULT) to that channel; confirm GET /channels/{ChannelArn}/memberships/{memberArn} returns 200 with the ChannelMembership.
4. ListChannelMemberships on the channel — the member is listed.
5. DeleteChannelMembership for `member` on that channel (204).
6. Re-issue GET /channels/{ChannelArn}/memberships/{memberArn} with x-amz-chime-bearer = owner's ARN (a caller who may still read the channel).
   Observed: HTTP 404, x-amzn-errortype NotFoundException, Code "NotFound", Message "App instance user is not a member of the specified Channel."
   Expected: HTTP 403, x-amzn-errortype ForbiddenException, Code "Forbidden", Message "You do not have sufficient access to perform this action."
7. Controls that must keep passing: the 200 read in step 3 still projects the membership; an unresolvable ChannelArn and a PRIVATE channel the caller is not in still take the existing 403 channel gate; ListChannelMemberships after the delete returns an empty/no-longer-containing list.
