Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# SearchChannels restricts every caller to its own channels, never honouring the AppInstanceAdmin role the model documents

_Filed: 2026-12-09T15:45:07Z_
_Operation: SearchChannels | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model's own documentation for `SearchChannels` states two scopes: an ordinary user or bot searches the channels it belongs to, and an `AppInstanceAdmin` searches across ALL channels. The handler implements only the first: the view is unconditionally filtered by `channel.is_member(bearer)`, and the handler never reads the app-instance administrator directory at all.

So an identity the Chime SDK Identity service promoted to `AppInstanceAdmin` over the app instance gets the same answer as any unprivileged user: every channel it does not personally belong to is invisible, and a search whose `Fields` name OTHER members' ARNs returns an empty page for an admin even when matching channels exist.

This is not a new capability for the crate: the admin role is already read in this same crate by `ListChannels` (for the PRIVATE listing), `ListSubChannels`, `DeleteChannelMessage`, `AssociateChannelFlow`, `DisassociateChannelFlow`, `ListChannelMembershipsForAppInstanceUser` and `ListChannelsModeratedByAppInstanceUser` through `crate::state::app_instance_admins(..).administers(..)`. `SearchChannels` is the one caller of the member filter that never consults it.

## Evidence

Smithy, `smithy_query(query="doc", shape="SearchChannels")` — the sentence states the behaviour itself:
> "Allows the `ChimeBearer` to search channels by channel members. Users or bots can search across the channels that they belong to. **Users in the `AppInstanceAdmin` role can search across all channels.**"

The handler, `services/.../src/ops/search_channels.rs:228-238` — one unconditional membership filter, no admin branch anywhere in the file:
```
228        let mut view: Vec<&crate::state::ChannelRecord> = store
229            .channels
230            .values()
231            .filter(|channel| channel.is_member(bearer))
232            .filter(|channel| {
233                input
234                    .fields
235                    .iter()
236                    .all(|field| matches_membership(channel, field))
237            })
238            .collect();
```
(`grep 'app_instance_admins' src/ops/search_channels.rs` → no matches.)

The sibling that does read the role, `services/.../src/ops/list_channels.rs:206-221`:
```
206            // Listing the private channels of an app instance is an ADMINISTRATOR's
207            // action: the caller has to be one of the identities the Chime SDK Identity
208            // service promoted over this app instance.
...
218                let administers = directory
219                    .lock()
220                    .administers(&input.app_instance_arn, &input.chime_bearer);
```

Test coverage: `tests/all/channel_membership.rs:1333-1336` pins only the member-scoped rule ("RULE: `SearchChannels` searches the channels the `ChimeBearer` BELONGS to by their membership"), and `grep -i admin tests/all/search_channels_fields.rs` → no matches, so no test states a reason for the admin scope being absent.

## Steps to Reproduce

1. CreateAppInstance; create AppInstanceUsers `admin`, `alice`, `bob`; promote `admin` with CreateAppInstanceAdmin (chime-sdk-identity).
2. As `alice`, CreateChannel and add `bob` with CreateChannelMembership. `admin` is NOT a member of that channel.
3. As `admin` (x-amz-chime-bearer = admin's ARN) call `POST /channels?operation=search` with `Fields: [{Key: "MEMBERS", Values: [<bob's ARN>], Operator: "INCLUDES"}]`.
4. Observe HTTP 200 with `Channels: []` — the channel `bob` belongs to is not reported, because the handler filtered it out on `is_member(admin)`.
5. Expected per the operation's own documentation: an `AppInstanceAdmin` searches across all channels, so that channel is reported. Regression check: a non-admin caller must keep seeing only the channels it belongs to.
