Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 3602787198b9aef10a077d0efb421e3fef0e992a

# The deletion's "unlike the sibling deletions" comment names two of the three state-gated configuration deletions, omitting DeleteCampaignEntryLimits

_Filed: 2026-12-26T13:39:37Z_
_Operation: DeleteCampaignChannelSubtypeConfig | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3602787198b9aef10a077d0efb421e3fef0e992a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteCampaignChannelSubtypeConfig`'s handler explains why it does NOT consult the campaign's lifecycle state by contrasting itself with "the sibling deletions", and then names only two of them. This crate has THREE configuration deletions whose own model declares `InvalidCampaignStateException` and which therefore go through the shared configuration state gate: `DeleteCampaignCommunicationTime`, `DeleteCampaignCommunicationLimits` and `DeleteCampaignEntryLimits`. The third is missing from the comment, although the crate's own authoritative enumeration of that gate's membership — the doc of `configurable_campaign`, which the same comment's rule derives from — explicitly includes "the ... entry-limits updates and their deletions", and `DeleteCampaignEntryLimits`'s handler does call `configurable_campaign` and does answer `InvalidCampaignStateException`.

So the crate holds two statements of "which deletions are state-gated" and they disagree: the gate's own entry point says three, this handler's comment says two. The hazard is the same one the already-fixed `20261206T005052Z-connectcampaignsv2-updatecampaignchannelsubtypeconfig-maintainability` was written to prevent, in miniature: a reader who takes the comment at face value concludes `DeleteCampaignEntryLimits` is ungated like this operation, and either drops its gate or adds one here.

There is no wire-visible divergence today — the handlers do the right thing and `tests/all/configuration_state_gate_membership.rs` drives both sides — which is why this is LOW. The fix is comment-only: name all three sibling deletions (or point at `configurable_campaign`'s enumeration instead of restating a subset). No handler, response or existing assertion changes.

## Evidence

The comment that names two — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/delete_campaign_channel_subtype_config.rs:235-239:

```
        // The campaign's lifecycle state is not consulted: unlike the sibling
        // deletions (`DeleteCampaignCommunicationTime`,
        // `DeleteCampaignCommunicationLimits`), this operation models no
        // `InvalidCampaignStateException`, so the deletion turns on the campaign
        // existing in this region and on nothing else.
```

The crate's authoritative enumeration of the same membership, which names the third — src/state.rs:4018-4022 (doc of `configurable_campaign`, defined at :4047):

```
    /// The one place the configuration-change rule of this service lives, so the
    /// configuration writers whose own model declares `InvalidCampaignStateException` —
    /// `UpdateCampaignSource`, `UpdateCampaignSchedule`,
    /// `UpdateCampaignFlowAssociation`, the communication-limits, communication-time
    /// and entry-limits updates and their deletions — cannot disagree about it: the id is
```

The omitted sibling, which is gated exactly like the two named — src/ops/delete_campaign_entry_limits.rs:186 and :197:

```
        // (`configurable_campaign`), so this call and every sibling configuration call
...
        let campaign = match store.configurable_campaign(
```

and its model declares the error the comment makes the criterion — OPERATIONS.md:71 (`DeleteCampaignEntryLimits`):

```
- **Errors:** `AccessDeniedException (HTTP 403)`, `ConflictException (HTTP 409)`, `InternalServerException (HTTP 500)`, `InvalidCampaignStateException (HTTP 409)`, `ResourceNotFoundException (HTTP 404)`, `ValidationException (HTTP 400)`
```

Test coverage that pins the CODE side, so the fix is comment-only — tests/all/configuration_state_gate_membership.rs:99-102 and :152-162, whose row set drives this operation as one of "the ungated three" and asserts it writes in every state:

```
/// The gated three are the configuration writers the store's enumeration names; the
/// ungated three are the writers of a campaign whose model declares no
/// `InvalidCampaignStateException` — the rename and both channel-subtype-config
/// operations.
```
```
        Writer {
            operation: "DeleteCampaignChannelSubtypeConfig",
            method: "DELETE",
            // The campaign keeps its telephony block, so this removal is not the one that
            // would leave it configured for no channel at all.
            suffix: "/channel-subtype-config?channelSubtype=SMS",
            body: |_| Value::Null,
            declares_invalid_state: false,
```

This is NOT the open issue `20261220T092441Z-connectcampaignsv2-startcampaign-wrong-behavior`: that one is about the membership RULE sentence in `src/state.rs`'s `accepts_configuration_change` and in `tests/all/configuration_state_gate_membership.rs`'s header, neither of which is cited here; this one is about the sibling enumeration in `src/ops/delete_campaign_channel_subtype_config.rs`, which that issue does not mention.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/delete_campaign_channel_subtype_config.rs:235-239: it contrasts this operation with "the sibling deletions" and names `DeleteCampaignCommunicationTime` and `DeleteCampaignCommunicationLimits`.
2. Read src/state.rs:4018-4022: the gate's only entry point enumerates "the communication-limits, communication-time and entry-limits updates and their deletions" — three deletions, not two.
3. Run `grep -n 'configurable_campaign(' src/ops/delete_campaign_*.rs`: delete_campaign_communication_time.rs:227, delete_campaign_communication_limits.rs:229 AND delete_campaign_entry_limits.rs:197 all call it, so three deletions are state-gated.
4. Run `smithy_query(query="operation", operation="DeleteCampaignEntryLimits")` (mirrored at OPERATIONS.md:71): it declares `InvalidCampaignStateException` (HTTP 409), the very criterion the comment states.
5. Read tests/all/configuration_state_gate_membership.rs:99-102 and :152-162: the suite's own census calls this operation one of the ungated three and pins that it writes in every state, confirming only the comment's sibling list is wrong and the fix changes no response.
