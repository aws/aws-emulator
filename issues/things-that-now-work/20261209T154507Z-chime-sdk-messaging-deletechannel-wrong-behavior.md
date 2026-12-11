Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# DeleteChannel destroys a channel and all its messages for any caller, skipping the moderator gate every sibling channel write applies

_Filed: 2026-12-09T15:45:07Z_
_Operation: DeleteChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other channel-level write in this crate resolves the channel and then requires the `x-amz-chime-bearer` caller to hold a role on it before mutating state. `DeleteChannel` — the single most destructive write, which removes the channel record together with every message, membership, ban and moderator it holds — performs NO role check at all: it resolves the ARN (a pure `HashMap::get`, which only establishes that the channel exists) and immediately removes it.

The bearer is only checked for ARN GRAMMAR (`ArnMember::Bearer` → `names_app_instance_identity`), not for membership, moderation or app-instance administration. The consequence is that any caller that can shape an app-instance-identity ARN and knows a `ChannelArn` — a plain member, a non-member, a banned member, or an identity of a DIFFERENT app instance entirely — deletes the channel and permanently loses its message history, while the same caller is refused 403 if it merely tries to rename the channel (`UpdateChannel`), remove one ban (`DeleteChannelBan`) or set the expiry (`PutChannelExpirationSettings`).

The crate already has the exact gate the handler needs (`ChannelRecord::is_moderator`, used by five sibling handlers in this same crate, and `app_instance_admins(..).administers(..)` used by `AssociateChannelFlow` / `DisassociateChannelFlow` / `ListSubChannels`), so this is a skipped check and not a new feature.

## Evidence

The gap — `services/.../src/ops/delete_channel.rs:203-218`, resolve then delete, with no role weighed in between:
```
203        let mut store = state.lock();
...
208        store
209            .resolve_channel(&input.channel_arn)
210            .map_err(forbidden)?;
...
217        store.channels.remove(&input.channel_arn);
218        tag_directory.lock().forget(&input.channel_arn);
```
And `resolve_channel` establishes existence only — `services/.../src/state.rs:773-777`:
```
773    pub fn resolve_channel(&self, channel_arn: &str) -> Result<&ChannelRecord, &'static str> {
774        self.channels
775            .get(channel_arn)
776            .ok_or(INSUFFICIENT_ACCESS_MESSAGE)
777    }
```

The sibling rule it skips — `services/.../src/ops/update_channel.rs:195-200`:
```
195        // Editing the channel itself is a moderator's action, as creating a ban or
196        // promoting a moderator is: the channel's own configuration is not a plain
197        // member's to rewrite.
198        if !channel.is_moderator(&input.chime_bearer) {
199            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
200        }
```
The same gate in three more siblings of this crate:
- `services/.../src/ops/delete_channel_ban.rs:205-207`: `if !channel.is_moderator(&input.chime_bearer) { return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE)); }`
- `services/.../src/ops/delete_channel_moderator.rs:204-206`: identical check
- `services/.../src/ops/put_channel_expiration_settings.rs:199-203`: `// When a channel expires is part of the channel's own configuration, so it is a moderator's to set, exactly as UpdateChannel's members are.` / `if !channel.is_moderator(bearer) { return Err(forbidden(..)); }`
- `services/.../src/ops/delete_channel_membership.rs:216-220`: `// A member leaves on their own account; anyone else removing a member has to moderate the channel.` / `if input.member_arn != input.chime_bearer && !channel.is_moderator(&input.chime_bearer) { return Err(forbidden(..)); }`

Test coverage: `tests/all/channel_messaging.rs:1398-1445` drives DeleteChannel only as the channel's creator (who is seeded as a moderator by `create_channel.rs:369-373`), and `tests/all/channel_resource_refusals.rs:286` covers only the already-deleted case — so no existing test pins deletion by a caller with no role, and adding the gate leaves them passing.

## Steps to Reproduce

1. CreateAppInstance + two AppInstanceUsers, `creator` and `outsider`, in the family's identity directory.
2. As `creator`, CreateChannel (so `creator` is its only member and moderator), then SendChannelMessage a few times.
3. As `outsider` (x-amz-chime-bearer = outsider's ARN, which is neither a member nor a moderator of the channel, and may even belong to another app instance): call `UpdateChannel` on that ChannelArn — observe the modelled 403 ForbiddenException, correct.
4. As the same `outsider`: call `DELETE /channels/{ChannelArn}` — observe HTTP 204 and the channel plus every message gone (`DescribeChannel` and `ListChannelMessages` now refuse, `ListChannels` no longer lists it).
5. Regression check: deletion by the creator/moderator must keep answering 204.
