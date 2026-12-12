Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c0f14851eb1d0a18f53d5d8197415c46cdfa6abc

# DescribeChannelMembership answers 403 for a membership a resolved, readable channel does not hold, although it models NotFoundException and its two sibling sub-resource reads answer that 404

_Filed: 2026-12-10T16:16:10Z_
_Operation: DescribeChannelMembership | Class: error-response_

> _Note: this issue was identified against the code base at commit `c0f14851eb1d0a18f53d5d8197415c46cdfa6abc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DescribeChannelMembership` declares `NotFoundException` (HTTP 404) in its own model, and the handler module generates the variant — yet the handler never constructs it. When the channel resolves and the caller may read it, but the channel holds no membership for the requested `MemberArn`, it answers the modelled `ForbiddenException` instead, so the generated `NotFoundException` variant is dead code.

The crate words exactly this situation the other way for the two other sub-resources a resolved, readable channel can lack: `DescribeChannelBan` and `DescribeChannelModerator` — whose error lists are identical to this one's — call their own `not_found(..)` helper with a fixed sentence. One of the three sibling reads on `/channels/{ChannelArn}/<sub-resource>/{arn}` therefore reports "the resolved channel does not hold it" as an access refusal while the other two report it as absence.

The behaviour is pinned by the refusal suite, but with a stated reason the model contradicts: the case sits under the comment "on an operation that declares no `NotFoundException` for it", while `smithy_query` shows this operation declares one.

## Evidence

The model declares the 404 — `smithy_query(query="operation", operation="DescribeChannelMembership")` errors: `{"shape": "NotFoundException", "errorKind": "client", "httpError": 404}`, which the handler file repeats at `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/describe_channel_membership.rs:77` ("`NotFoundException` (HTTP 404) — One or more of the resources in the request does not exist") and generates at `:104` (`NotFoundException(NotFoundException),`).

The handler that refuses with 403 instead — `src/ops/describe_channel_membership.rs:210-215`:
```
        // The membership is what the access decision resolves, so a membership this
        // channel does not hold is refused as forbidden rather than reported as absent:
        // a membership that is not the caller's to see is not disclosed either way.
        let membership = channel
            .membership(&input.member_arn)
            .ok_or_else(|| forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE))?;
```

The two siblings with the SAME modelled error list that answer the modelled 404 — `src/ops/describe_channel_ban.rs:196-201`:
```
        let ban = channel.ban(&input.member_arn).ok_or_else(|| {
            // A ban a RESOLVED channel does not hold is reported absent to a reader that
            // may read the channel, the way the service words a ban it DOES hold on the
            // operations a banned member is refused.
            not_found(crate::state::NOT_BANNED_MESSAGE)
        })?;
```
and `src/ops/describe_channel_moderator.rs:199-204`:
```
        // A moderator a RESOLVED channel does not hold is reported absent to a reader that
        // may read the channel, with this service's own sentence for it ...
        let moderator = channel
            .moderator(&input.channel_moderator_arn)
            .ok_or_else(|| not_found(crate::state::NOT_A_MODERATOR_MESSAGE))?;
```

Test coverage, and the reason the model contradicts — `tests/all/channel_resource_refusals.rs:449-465`:
```
        // ---- the channel resolves, but the SUB-RESOURCE the bearer asked for does not,
        // ---- on an operation that declares no `NotFoundException` for it ----
        Case {
            label: "DescribeChannelMembership, an identity that is no member",
            ...
            status: 403,
            code: "Forbidden",
            error_type: "ForbiddenException",
            message: INSUFFICIENT_ACCESS,
```
while the same file's header claims "all but one of the operations below declare no `NotFoundException` at all, and the two that report a channel ATTRIBUTE a resolved channel does not hold to a permitted reader (a ban, a moderator) answer the modelled 404 with their own fixed sentence" (`tests/all/channel_resource_refusals.rs:11-14`). Both statements are false for `DescribeChannelMembership`, which declares the 404.

## Steps to Reproduce

1. CreateAppInstance; create AppInstanceUsers alice and outsider.
2. As alice, CreateChannel C (UNRESTRICTED/PUBLIC).
3. As alice, GET /channels/C/memberships/{outsider} (an identity that is no member of C).
4. Observe 403 ForbiddenException, Code 'Forbidden', Message 'You do not have sufficient access to perform this action.' — although the operation models NotFoundException (404) for "one or more of the resources in the request does not exist in the system".
5. Compare the sibling sub-resource reads on the same resolved channel: GET /channels/C/bans/{outsider} → 404 NotFoundException 'App instance user is not banned from the specified Channel.'; GET /channels/C/moderators/{outsider} → 404 NotFoundException.
6. One resolved, readable channel; three absent sub-resources; two reported as 404 and the membership as 403.
