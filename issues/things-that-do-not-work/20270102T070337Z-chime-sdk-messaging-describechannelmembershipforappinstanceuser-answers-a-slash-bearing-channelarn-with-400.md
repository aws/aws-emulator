Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$.Code
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 2cfeca4e42ebdabd351a64e219628e5f4a8e044f

# DescribeChannelMembershipForAppInstanceUser answers a slash-bearing ChannelArn with 400 BadRequestException instead of the frontend's 403 Forbidden

> _Note: this issue was identified against the code base at commit `2cfeca4e42ebdabd351a64e219628e5f4a8e044f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChannelMembershipForAppInstanceUser

## Description
One net-new cause in the chime-sdk-messaging emulator, surfaced by one wire fixture step.

=== Cause 1 of 1: a ChannelArn path label whose resource part starts with '/' is refused as a modeled Chime validation error (400 BadRequestException) instead of as an unroutable request (403, body Code=Forbidden, no modeled errortype header) ===
Fixture chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected, step task#7.

AWS: Smithy (com.amazonaws.chimesdkmessaging#ChimeMessagingService) binds DescribeChannelMembershipForAppInstanceUser to GET /channels/{ChannelArn}?scope=app-instance-user-membership, with ChannelArn -> ChimeArn as an @httpLabel (@required, @length 5..1600, pattern ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$) and errors BadRequestException(400), ForbiddenException(403), UnauthorizedClientException(401), ThrottledClientException(429), ServiceFailureException(500), ServiceUnavailableException(503). The [^/] in that pattern is the point: a ChannelArn whose sixth field begins with a slash cannot be carried in a single path segment, so once it is spelled into the URI the request no longer matches any route this service publishes. The model says nothing about what happens to an unroutable path, so: recorded behavior only. The recording shows such a request answered by the REST frontend, NOT by the service: HTTP 403 with a body whose `Code` member is `Forbidden` (a frontend refusal, not one of the six modeled Chime exception shapes) and with no modeled x-amzn-errortype error header on the response at all. The fixed part of that refusal is the status 403 and the literal code `Forbidden`; nothing in it is interpolated from the request, which is exactly why it is distinguishable from a modeled Chime error.

Emulator: answers the same request with HTTP 400, body `$.Code` = `BadRequest`, and sets the header `x-amzn-errortype: BadRequestException` — i.e. it routes the request to the operation anyway, decodes the slash-bearing label as if it were a valid path segment, and then rejects it through the operation's own ARN validation as a modeled client error. Hypothesis: the crate's REST router URL-decodes (or percent-decodes) the {ChannelArn} label permissively and accepts a multi-segment value there, so a path AWS never routes reaches the handler and is refused by the ChimeArn pattern check instead.

Why: a client learns the wrong thing about its request, at the wrong layer. 403/`Forbidden` with no errortype header is not a modeled operation error, so a generated SDK surfaces it as an unmodeled/frontend failure and a caller treats the request as never having reached Chime; the emulator instead hands back a modeled BadRequestException, so SDK error handling matches on the modeled shape, retry and alarm logic that branches on status class takes the 400 branch, and any code or conformance test that distinguishes "the router rejected this" from "the operation rejected this" is driven down the wrong path. Clients written against the emulator will also believe a slash-bearing ARN is accepted into the operation and reported per-parameter, which it never is on AWS.

Fix: the chime-sdk-messaging crate's REST routing/path-label decoding for the /channels/{ChannelArn} family (and, behind it, DescribeChannelMembershipForAppInstanceUser's handler): a path whose {ChannelArn} label would have to span more than one segment must fail to match the route and be answered by the frontend refusal — HTTP 403, body Code `Forbidden`, no x-amzn-errortype header — rather than being decoded into the operation and refused by its ARN validation. Related but NOT covering this: open issue 20261230T030553Z-chime-sdk-messaging-listchannelmembershipsforappinstanceuser-classifies-a-malformed-appinstanceuserarn-as-403-forbiddenexception, which concerns the opposite mis-classification (403 where 400 is due) for a pattern-SATISFYING AppInstanceUserArn on a different operation; closing it does not close this, and a naive "always answer malformed ARNs with 400" fix for it would cement this divergence.

Traces: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected#task#7.

## Evidence
Replay of fixture chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected, step task#7 (verdict: mismatch; divergence key service=chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|status=403->400|keys=$.Code,$headers.x-amzn-errortype,status):

  status: expected 403, got 400
  $.Code: value_mismatch (expected 'Forbidden', got 'BadRequest')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')

Expected (recorded AWS): HTTP 403, response body Code = `Forbidden`, no modeled x-amzn-errortype error header.
Actual (emulator):       HTTP 400, response body Code = `BadRequest`, header x-amzn-errortype = `BadRequestException`.

All three asserted facets of the refusal diverge together — status class, error code and the presence of a modeled errortype header — which is what distinguishes a frontend/unroutable-path refusal from a modeled operation error. The remaining 410 of 411 replayed steps passed, including the other steps of this fixture, so the channel/membership set-up the fixture performs before step 7 behaves correctly; only the classification of the slash-bearing ChannelArn diverges. The literal ARN the fixture uses is an example: what matters is the shape — a ChimeArn whose resource field begins with '/', i.e. one the modeled [^/] pattern excludes.

## Steps to Reproduce
1. Via chime-sdk-identity, CreateAppInstance and CreateAppInstanceUser to obtain an app-instance-user ARN to use as the bearer.
2. CreateChannel (chime-sdk-messaging) under that AppInstance with header x-amz-chime-bearer: <user ARN>, and CreateChannelMembership so the user is a DEFAULT member (as fixture chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected does in its earlier steps, which all pass).
3. Issue DescribeChannelMembershipForAppInstanceUser with a ChannelArn whose resource part begins with a slash — i.e. GET /channels/arn:aws:chime:us-east-1:<account>:/channel/<id>?scope=app-instance-user-membership&app-instance-user-arn=<user ARN>, header x-amz-chime-bearer: <user ARN>. The label therefore spans an extra path segment, which the modeled ChimeArn pattern's [^/] forbids.
   Expected: HTTP 403, body Code `Forbidden`, no x-amzn-errortype header.
   Actual:   HTTP 400, body Code `BadRequest`, header x-amzn-errortype: BadRequestException.
4. Repeat with a well-formed ChannelArn for the same channel to confirm the operation itself answers 200 with the membership summary (it does, in both AWS and the emulator).
