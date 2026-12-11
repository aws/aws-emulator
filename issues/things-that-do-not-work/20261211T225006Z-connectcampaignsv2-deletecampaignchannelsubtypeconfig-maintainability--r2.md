Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 493edb5423543bebc8f84889084191d549e4c473

# The ChannelSubtype-value -> ChannelSubtypeConfig-block mapping is written twice in state.rs, and the removal's last-block guard does not use the shared emptiness test its own doc names

_Filed: 2026-12-11T22:50:06Z_
_Operation: DeleteCampaignChannelSubtypeConfig | Class: maintainability_

> _Note: this issue was identified against the code base at commit `493edb5423543bebc8f84889084191d549e4c473`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` encodes the rule "which member of `ChannelSubtypeConfig` is the block for a given `ChannelSubtype` catalog value" TWICE, in two adjacent methods of the same `impl StoredCampaign`:

* `StoredCampaign::channel_subtypes()` maps each `CHANNEL_SUBTYPE_VALUES` entry to the presence of its block (`"EMAIL" => config.email.is_some()`, ...). This is what `ListCampaigns`' `CampaignSummary.channelSubtypes` is derived from and what `PutOutboundRequestBatch` compares a request's channel against.
* `StoredCampaign::clear_channel_subtype_config()` maps the SAME catalog values to the SAME members again, to take one out (`"EMAIL" => config.email.take().is_some()`, ...), with the same `_ => false` fallback arm.

The two copies can drift: if `ChannelSubtypeConfig` ever gains a block and the catalog a value (the crate already anticipates that with the `_ =>` arms documented as "a catalog value with no block on `ChannelSubtypeConfig`"), updating one table and not the other makes `DeleteCampaignChannelSubtypeConfig` answer 200 having removed nothing for a channel `DescribeCampaign` / `ListCampaigns` keep reporting as configured, and makes the "last configured block" guard count a different set of channels from the one a reader sees.

The crate centralizes exactly this kind of mapping everywhere else it occurs: `requested_channel_subtype` is documented as "The one place the union is read as a channel name", and `OptionalMembersOnly for ChannelSubtypeConfig::holds_no_member` is documented as the one emptiness test "every writer of the member decides by".

The second half of the finding is that `clear_channel_subtype_config`'s own doc claims it uses that shared emptiness test, and the code does not: the doc says "The emptiness test is the one every writer of the member decides by ([`OptionalMembersOnly`])", while the guard is hand-rolled as `self.channel_subtypes() == [channel_subtype]` and `holds_no_member` is never called on this path. The two are equivalent only because the two member tables above agree today — which is the drift the doc claims cannot happen.

A fix states the member table once (a single catalog-value -> block accessor/predicate pair that both methods read, with the removal's guard expressed through the shared emptiness test) and changes no response: every status, body and message stays as it is, and the existing suites below keep passing unchanged.

## Evidence

Copy 1 — presence, services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1787-1805:
```
    pub fn channel_subtypes(&self) -> Vec<String> {
        let Some(config) = self.channel_subtype_config.as_ref() else {
            return Vec::new();
        };
        crate::ops::types::CHANNEL_SUBTYPE_VALUES
            .iter()
            .filter(|subtype| match **subtype {
                "EMAIL" => config.email.is_some(),
                "SMS" => config.sms.is_some(),
                "TELEPHONY" => config.telephony.is_some(),
                "WHATSAPP" => config.whats_app.is_some(),
                // A catalog value with no block on `ChannelSubtypeConfig` is a
                // channel this emulator cannot be configured for, so it is not
                // reported as configured.
                _ => false,
            })
```

Copy 2 — removal, src/state.rs:1968-1976 (the same four values mapped to the same four members):
```
        let removed = match channel_subtype {
            "EMAIL" => config.email.take().is_some(),
            "SMS" => config.sms.take().is_some(),
            "TELEPHONY" => config.telephony.take().is_some(),
            "WHATSAPP" => config.whats_app.take().is_some(),
            // A catalog value with no block on `ChannelSubtypeConfig` is a channel
            // this emulator cannot be configured for, so it holds nothing to remove.
            _ => false,
        };
```

The doc on that same method, claiming the shared emptiness test — src/state.rs:1948-1951:
```
    /// campaign that can reach nobody. The emptiness test is the one every writer of the
    /// member decides by ([`OptionalMembersOnly`]), so the replacement a request carries
    /// is refused for configuring no channel exactly as this removal is
    /// ([`channel_subtype_config_violation`]).
```
and the guard the code actually uses, which never calls `holds_no_member` — src/state.rs:1960-1964:
```
        // Judged BEFORE anything is taken out, so a refusal leaves the config exactly
        // as it was: the campaign keeps this block when it is the only one it holds.
        if self.channel_subtypes() == [channel_subtype] {
            return Err(LastChannelSubtype);
        }
```
The shared test it names, stated once over the same four members — src/state.rs:1394-1403:
```
impl OptionalMembersOnly for ChannelSubtypeConfig {
    /// Every member of `ChannelSubtypeConfig` is a channel block, and the model marks
    /// none of them `@required`, so a config holding no block is configured for no
    /// channel.
    fn holds_no_member(&self) -> bool {
        self.email.is_none()
            && self.sms.is_none()
            && self.telephony.is_none()
            && self.whats_app.is_none()
    }
}
```
The crate's own statement that a mapping of this kind lives in ONE place — src/state.rs:1038-1041 (`requested_channel_subtype`):
```
/// The one place the union is read as a channel name: both the check a batch makes
/// against the campaign's configuration and [`StoredOutboundRequest::channel_subtype`]
/// go through it, so a stored request's channel is derived from the parameters it was
/// submitted with rather than kept as a second copy of them.
```
The caller of copy 2 — src/ops/delete_campaign_channel_subtype_config.rs:248-251:
```
        if campaign
            .clear_channel_subtype_config(&input.channel_subtype, ::std::time::SystemTime::now())
            .is_err()
```

Test coverage that must stay unchanged: `tests/all/campaign_channel_subtype_config_deletion.rs::deleting_one_channel_subtype_leaves_every_other_part_of_the_campaign` (line 281), `::the_summary_lists_only_the_channel_subtypes_still_configured` (line 373), `::deleting_from_a_campaign_with_no_config_stores_nothing` (line 448) and its `is_the_last_block` / `assert_last_subtype_refusal` helpers (lines 234, 240) drive copy 2 and the guard over every catalog value; `tests/all/campaign_config_configuring_nothing.rs::a_channel_subtype_config_configuring_no_channel_is_refused_by_every_writer` (line 611) and `::an_emptied_config_is_the_same_record_whichever_call_emptied_it` (line 437) cover the `holds_no_member` side the doc names.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1787-1805 and note the four-arm match from each `CHANNEL_SUBTYPE_VALUES` entry to the `ChannelSubtypeConfig` member that holds its block.
2. Read src/state.rs:1968-1976 and note the same four values mapped to the same four members a second time, with the same `_ => false` fallback.
3. Read src/state.rs:1948-1951 (the doc of the method containing the second copy): it states the emptiness test is `OptionalMembersOnly`'s, the one every writer of the member decides by.
4. Read src/state.rs:1960-1964: the guard is `self.channel_subtypes() == [channel_subtype]`; grep the method for `holds_no_member` — it is never called, so the removal path's emptiness judgement is a second, hand-rolled statement of it that happens to agree with src/state.rs:1394-1403 only because the two member tables above agree.
5. Contrast with src/state.rs:1038-1041, where the crate states that the analogous channel mapping for the `ChannelSubtypeParameters` union lives in exactly one place.
