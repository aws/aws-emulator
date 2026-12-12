Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: f7c77341f9aac9bd0a6e42aa7944fa4477b38463

# BatchCreateChannelMembership answers 404 NotFoundException for an unresolvable channel ARN instead of the crate's one 403 channel-resolution refusal

_Filed: 2026-12-12T02:46:23Z_
_Operation: BatchCreateChannelMembership | Class: error-response_

> _Note: this issue was identified against the code base at commit `f7c77341f9aac9bd0a6e42aa7944fa4477b38463`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Same defect as the single-member add, in the batch path: the handler resolves the channel with a raw `store.channels.get_mut(...)` and answers `NotFoundException` (HTTP 404) carrying the request's own `ChannelArn`, instead of going through `resolve_channel_mut` and answering the modelled `ForbiddenException` (403, `Code` `Forbidden`, fixed sentence) that this crate's state module requires for any channel ARN it holds no channel for. The batch and the single add are documented as sharing ONE membership write so that "a membership written either way is the same record every reader reports", but they diverge from every other channel-addressed operation in the crate on the refusal for a channel that is not there.

## Evidence

The crate's rule — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:764-772`:

    /// Resolving a channel ARN for the caller is an ACCESS decision, not a lookup that
    /// reports absence: ... so the REQUIREMENT is the modelled `ForbiddenException` — HTTP 403
    /// with `Code` `Forbidden` — carrying [`INSUFFICIENT_ACCESS_MESSAGE`]. That holds
    /// whatever else the operation's own error list declares

The handler — `src/ops/batch_create_channel_membership.rs:263-268`:

        let channel = store.channels.get_mut(&input.channel_arn).ok_or_else(|| {
            BatchCreateChannelMembershipErrorModeled::NotFoundException(NotFoundException {
                code: Some("NotFound".to_string()),
                message: Some(format!("channel {} not found", input.channel_arn)),
            })
        })?;

Every sibling that writes a channel sub-resource uses the resolver instead, e.g. `src/ops/delete_channel_ban.rs:201-203` and `src/ops/create_channel_ban.rs:207-209`:

        let channel = store
            .resolve_channel_mut(&input.channel_arn)
            .map_err(forbidden)?;

Test coverage: `tests/all/channel_resource_refusals.rs:6-15` states the 403 rule and line 19 claims the table spans every create, update and delete that resolves a channel resource; the case labels (lines 181-407) contain no `BatchCreateChannelMembership` case, so the 404 is unpinned. `tests/all/batch_channel_membership.rs` only exercises existing channels (line 296 asserts 200).

## Steps to Reproduce

1. DeleteChannel a channel you created (or take an app-instance channel ARN nothing created).
2. POST /channels/{thatChannelArn}/memberships?operation=batch-create with {"MemberArns": ["<registered identity>"], "Type": "DEFAULT"} and header x-amz-chime-bearer: <CREATOR>.
3. Observe HTTP 404 NotFoundException with the request's ChannelArn echoed in the message.
4. Repeat the same request path against DELETE /channels/{thatChannelArn}/bans/{member}: observe the 403 Forbidden refusal the crate's rule requires for an unresolvable channel ARN.
