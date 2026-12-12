Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-asgdx-traj-remove-instance-min-size-and-in-use-refusals
Issue-Step: task#19
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-asgdx-traj-remove-instance-min-size-and-in-use-refusals autoscaling-asgdx-traj-standby-park-and-return
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeScalingActivities|2xx->2xx|$.DescribeScalingActivitiesResponse.DescribeScalingActivitiesResult.NextToken
Issue-Commit: 768b837936ae8511cfbd9cf6772d288b40417472

# autoscaling DescribeScalingActivities NextToken is a decodable internal offset cursor, not an opaque AWS continuation token

> _Note: this issue was identified against the code base at commit `768b837936ae8511cfbd9cf6772d288b40417472`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
One cause. Cause 1 of 1: the NextToken DescribeScalingActivities hands back on a truncated page is a thinly-encoded internal list offset instead of the opaque continuation token AWS issues for that member, so it is the wrong value class on the wire.

AWS: Smithy (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json) models DescribeScalingActivities with @paginated {inputToken: NextToken, outputToken: NextToken, items: Activities, pageSize: MaxRecords}; ActivitiesType$NextToken targets XmlString (pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$) and is documented as "A string that indicates that the response contains more items than can be returned in a single response. To receive additional items, specify this string for the NextToken value when requesting the next set of items. This value is null when there are no more items to return." — i.e. a token the SERVICE mints and the service alone resolves; the operation models InvalidNextToken (HTTP 400, awsQueryError code InvalidNextToken) for a token it did not issue. The recording asserts this member by SHAPE only (the fixture's expected value is the placeholder '<shaped-not-asserted>'), which is exactly how an opaque, per-run, service-minted continuation token is recorded: its literal bytes are not a requirement, but its value class is. The emulator's value is not of that class, so the shaped assertion fails rather than normalising.

Emulator: the response carries NextToken 'YXV0b3NjYWxpbmc6b2Zmc2V0OjE', which is base64url (unpadded) of the plain text "autoscaling:offset:1" — a fixed literal marker followed by the decimal index of the next item in the service's own in-memory list. The token therefore (a) states its own position in clear text once decoded, (b) is derivable for ANY position by a caller who has seen one token, since the scheme is the fixed marker plus an integer, and (c) carries nothing about the selection it was produced for: the group name, ActivityIds, Filters and MaxRecords the page was computed under are not part of the payload, so a token minted for one activities query resumes a different query at the same ordinal.

Why: a client relying on AWS's behaviour gets three things wrong. A consumer that records, diffs or asserts the form of the continuation token it received (SDK pagination tests, replay/fixture tooling, anything that stores a resume cursor and checks it round-trips) sees a value in a different class from the one AWS emits — which is precisely what the recorded step detects. A client (or an attacker) can mint 'autoscaling:offset:<N>' for a position it was never issued and have the emulator resume there, where AWS refuses an unissued token with 400 InvalidNextToken; the identity re-encode check in decode_next_token does not prevent this, because the scheme itself is public once any one token is decoded. And because the token is not bound to the query, carrying a token across a change of AutoScalingGroupName/Filters/MaxRecords silently yields a page of a different list instead of the refusal AWS gives, so a paging walk can skip or duplicate activities with no error.

Fix: autoscaling's shared pagination token mint/resolve pair and the paging helper this operation calls — the NextToken must be an opaque value a caller cannot read a position out of or construct, and it must be bound to the selection the page was produced under (group/ActivityIds/Filters/MaxRecords), with a token that does not resolve against the current selection refused as the modelled InvalidNextToken whose message is the fixed text "The token '<token>' was invalid" with the token the caller submitted as its only variable part. The change belongs in the crate's pagination module (so every paginated read of the service shares it) plus the DescribeScalingActivities handler's cursor read, not in the response serializer.

Traces: autoscaling-asgdx-traj-remove-instance-min-size-and-in-use-refusals#task#19 and autoscaling-asgdx-traj-standby-park-and-return#task#16. Code: services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/state/pagination.rs lines 114-116 (encode_next_token: NEXT_TOKEN_CODEC.encode(format!("{NEXT_TOKEN_PAYLOAD}{offset}"))), line 130 (NEXT_TOKEN_PAYLOAD = "autoscaling:offset:"), lines 27-31 (decode_next_token) and lines 140-146 (page); services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/ops/describe_scaling_activities.rs lines 222-235 (cursor read) and 333-343 (page call that returns the token). No existing open issue carries this replay key; the open autoscaling issues (e.g. 20261022T112459Z-autoscaling-group-round-trip-create-skips-min-max.md) cover group create/describe/delete, not the activities pagination token.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: steps_total 1162, steps_passed 1150, steps_mismatched 12, divergence clusters 4 (three already owned by open issues).

Cluster (verdict mismatch, 2 steps affected), divergence_key service=autoscaling|DescribeScalingActivities|status=200->200|keys=$.DescribeScalingActivitiesResponse.DescribeScalingActivitiesResult.NextToken:
  expected_status 200, actual_status 200
  detail: "$.DescribeScalingActivitiesResponse.DescribeScalingActivitiesResult.NextToken: value_mismatch (expected '<shaped-not-asserted>', got 'YXV0b3NjYWxpbmc6b2Zmc2V0OjE')"
  affected: autoscaling-asgdx-traj-remove-instance-min-size-and-in-use-refusals#task#19, autoscaling-asgdx-traj-standby-park-and-return#task#16
  owned_by: (none), stub_path: (none)

Expected side: the recorded AWS response carries a continuation token whose literal bytes are per-run and therefore asserted only by shape ('<shaped-not-asserted>'); the status and the presence of the member match, the value class does not.
Actual side: base64url-nopad('autoscaling:offset:1') — decoding the emulator's token yields the clear-text internal cursor "autoscaling:offset:1".

Model evidence (smithy_query, services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json): DescribeScalingActivities input/output both declare NextToken (XmlString); paginated {inputToken NextToken, outputToken NextToken, items Activities, pageSize MaxRecords}; errors InvalidNextToken (client, httpError 400, awsQueryError InvalidNextToken) and ResourceContentionFault (500). Doc for ActivitiesType$NextToken quoted in the description.

Source evidence: src/state/pagination.rs mints the token as the fixed marker "autoscaling:offset:" concatenated with the offset and base64url-encodes it (lines 114-116, 130); the only validation on resume is a re-encode identity check plus offset > 0 and offset < list length (lines 27-31, and src/ops/describe_scaling_activities.rs lines 222-235, 325-332) — nothing binds the token to the group, ActivityIds, Filters or MaxRecords the page was produced under.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture autoscaling-asgdx-traj-remove-instance-min-size-and-in-use-refusals up to step task#19 (DescribeScalingActivities on a group whose activity list exceeds the requested page size). Observe 200 with $.DescribeScalingActivitiesResponse.DescribeScalingActivitiesResult.NextToken = 'YXV0b3NjYWxpbmc6b2Zmc2V0OjE'.
3. base64url-decode that value: it reads 'autoscaling:offset:1' — the service's own list offset in clear text, where AWS returns an opaque token the fixture asserts by shape only.
4. Mint your own token by base64url-encoding 'autoscaling:offset:<N>' for any N inside the activity list and send it as NextToken on a DescribeScalingActivities the emulator never issued a token for: the page is served instead of the modelled 400 InvalidNextToken.
5. Send a token obtained from a DescribeScalingActivities for one AutoScalingGroupName on a DescribeScalingActivities for a different group/Filters/MaxRecords: a page of the second list is served at the same ordinal rather than being refused.
6. After fixing, re-replay autoscaling-asgdx-traj-remove-instance-min-size-and-in-use-refusals#task#19 and autoscaling-asgdx-traj-standby-park-and-return#task#16.
