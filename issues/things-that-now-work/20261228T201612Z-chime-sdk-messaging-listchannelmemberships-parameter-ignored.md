Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 073a12ac6dd4dd142d66c4efdf58e9560f0baf0a

# ListChannelMemberships accepts SubChannelId but never narrows the view to that sub-channel, contradicting its own paging comment and ListSubChannels' count

_Filed: 2026-12-28T20:16:12Z_
_Operation: ListChannelMemberships | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `073a12ac6dd4dd142d66c4efdf58e9560f0baf0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

On an ELASTIC channel every membership records the one sub-channel it was placed in, and this crate computes a sub-channel's member set by filtering the channel's memberships on that field (`ChannelRecord::membership_count_in`, which is what `ListSubChannels` reports as `MembershipCount`).

`ListChannelMemberships` takes `SubChannelId` (httpQuery `sub-channel-id`). The handler ADMITS the member (it calls `channel.sub_channel_admission(...)`, so a non-elastic channel is refused for carrying one) and it feeds `input.sub_channel_id` into the pagination VIEW IDENTITY — but the view itself is built from `channel.memberships.iter().filter(|m| m.r#type == wanted)` with no filter on `m.sub_channel_id`. The value is therefore accepted, used only to key the continuation token, and never applied to the rows.

Two concrete consequences:

1. On an elastic channel with sub-channels A and B, `ListChannelMemberships?sub-channel-id=A` returns EVERY member of the channel, including the ones placed in B. `ListSubChannels` on the same channel reports sub-channel A's `MembershipCount` computed by the opposite rule (only the memberships whose `sub_channel_id` is A), so the two readers of the same stored field disagree about which members belong to A.

2. The handler's own comment above the token says the view is "this channel's and sub-channel's memberships of the requested type", and the view identity includes the sub-channel id — so two requests that differ ONLY in `sub-channel-id` are given mutually non-resumable tokens for row sets that are byte-for-byte identical. The code treats the sub-channel as a view dimension in one half of the function and ignores it in the other.

The fix is to narrow the view the same way the sibling count does — add `.filter(|m| m.sub_channel_id.as_deref() == input.sub_channel_id.as_deref())` (for the elastic case) so the rows match the view the token is already issued for.

## Evidence

* Model, `smithy_query(query="doc", shape="ListChannelMembershipsRequest", member="SubChannelId")`: "<p>The ID of the SubChannel in the request.</p> <note><p>Only required when listing a user's memberships in **a particular sub-channel of an elastic channel**.</p></note>" — the member names the sub-channel whose memberships are being listed.

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/list_channel_memberships.rs:235-250` — the member is admitted and then the view is built WITHOUT it:
```
        // `SubChannelId` addresses a sub-channel of the resolved channel, which only an
        // elastic one has.
        if let Err(refusal) = channel.sub_channel_admission(input.sub_channel_id.as_deref()) {
            return Err(sub_channel_refused(refusal, Self::NAME));
        }

        // HIDDEN memberships are listed ONLY when the filter names them; every other
        // request lists the DEFAULT ones.
        let wanted = input.r#type.as_deref().unwrap_or("DEFAULT");
        // One stable ordered view: the member ARN is unique per membership, so successive
        // pages agree.
        let mut view: Vec<&crate::state::ChannelMembershipRecord> = channel
            .memberships
            .iter()
            .filter(|m| m.r#type == wanted)
            .collect();
```
  — `sub_channel_id` appears nowhere in the filter chain.

* The SAME file, `list_channel_memberships.rs:253-262`, states the opposite and keys the token on it:
```
        // A `NextToken` names the last membership of the previous page AND the view it was
        // issued for — this channel's and sub-channel's memberships of the requested type —
        // so this page resumes at the one after it in THAT ordered view, and a token
        // presented to another of this listing's views, where the same member ARN sits at
        // another position, is refused instead ([`crate::state::page_of`]).
        let identity = crate::state::view_identity(&[
            Some(channel.arn.as_str()),
            input.sub_channel_id.as_deref(),
            Some(wanted),
        ]);
```

* The crate's one statement of what a sub-channel's member set IS — `services/.../src/state.rs:1823-1833`:
```
    /// How many of this channel's memberships were placed in `sub_channel_id`.
    ///
    /// COUNTED from the memberships themselves, so a member removed from the channel —
    /// or banned out of it — leaves its sub-channel by the same act, and the count a
    /// reader reports can never drift from the set of memberships the store holds.
    pub fn membership_count_in(&self, sub_channel_id: &str) -> usize {
        self.memberships
            .iter()
            .filter(|m| m.sub_channel_id.as_deref() == Some(sub_channel_id))
            .count()
    }
```
  reached by `services/.../src/ops/list_sub_channels.rs:257` — `.map(|sub_channel_id| channel.sub_channel_summary(sub_channel_id))`.

* `services/.../src/state.rs:39-45` (module header): "An ELASTIC channel's memberships belong to its SUB-CHANNELS: the channel keeps the ids of the sub-channels it has in the order they were created, and each membership records the one it was placed in ... so a sub-channel's membership count is COUNTED from the memberships rather than kept beside them and no second number can disagree with the set."

* Test coverage: `tests/all/sub_channels.rs` exercises the per-sub-channel `MembershipCount` ("RULE: a `MembershipCount` is COUNTED from the memberships the store holds", `tests/all/sub_channels.rs:696`) but never calls `ListChannelMemberships` with `sub-channel-id`. `tests/all/channel_resource_refusals.rs:1585-1588` sends `"/channels/{}/memberships?sub-channel-id={}"` only to assert the NON-elastic refusal. `tests/all/paged_listings.rs:355` pages `ListChannelMemberships` without the member. No test pins the current (unnarrowed) behaviour or states a reason for it.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance -> <instance>; CreateAppInstanceUser for alice (the creator) plus four more users.
2. chime-sdk-messaging: CreateChannel(AppInstanceArn=<instance>, Name='elastic', ChimeBearer=alice, ElasticChannelConfiguration={MaximumSubChannels:3, TargetMembershipsPerSubChannel:2, MinimumMembershipPercentage:40}) -> <channel>.
3. CreateChannelMembership(<channel>, MemberArn=<each of the four users>, Type=DEFAULT, ChimeBearer=alice) four times; note the SubChannelId each response reports — the members land in at least two distinct sub-channels, say A and B.
4. ListSubChannels(ChannelArn=<channel>, ChimeBearer=alice) -> 200; sub-channel A reports MembershipCount = n_A, strictly fewer than the channel's total DEFAULT members.
5. ListChannelMemberships(ChannelArn=<channel>, ChimeBearer=alice, SubChannelId=A) -> 200 carrying ChannelMemberships for EVERY DEFAULT member of the channel, including the ones ListSubChannels counts under B.
6. Expected (by the member's own documentation and by `membership_count_in`, the rule ListSubChannels' count is computed with): exactly the n_A memberships placed in A.
7. Also: ListChannelMemberships(<channel>, SubChannelId=A, MaxResults=1) and ListChannelMemberships(<channel>, SubChannelId=B, MaxResults=1) return the same first row, yet each one's NextToken is refused by the other — the handler keys the token on a sub-channel it never applies to the rows.
