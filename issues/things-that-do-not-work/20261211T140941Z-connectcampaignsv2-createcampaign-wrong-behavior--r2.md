Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 2075fe95536326dab068feaa4dd55b104fa437fa

# The campaign ARN is minted from the raw credential-scope region, so a campaign can be born with an ARN its own tag operations can never receive

_Filed: 2026-12-11T14:09:41Z_
_Operation: CreateCampaign | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2075fe95536326dab068feaa4dd55b104fa437fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateCampaign` mints the campaign's ARN by interpolating `crate::state::request_region(ctx)` — the Region field of the caller's SigV4 credential scope — straight into `crate::state::campaign_arn`, which hands it on to `emulator_server::emulator_arn` unchanged. Nothing reduces or weighs that value: the credential-scope parser only rejects an EMPTY Region, so `us_east_1`, `us.east.1`, `local`, `US-EAST-1` or a 400-character string all reach `campaign_arn` verbatim, and the crate's own `MAX_REGIONS` doc states outright that this value is the caller's to choose.

The ARN that comes out is then stored on the record, echoed in the create's `arn` member and projected by `DescribeCampaign` / `ListCampaigns` — but the three operations that address a campaign BY ARN (`ListTagsForResource`, `TagResource`, `UntagResource`) bind their `arn` to the model's `Arn` shape, whose `@pattern` admits only a Region field of the form `[a-z]{2}-[a-z]+-\d{1,2}` (and whose `@length` caps the whole ARN at 500). An ARN carrying a Region outside that grammar is therefore refused by the centralized constraint walk at the boundary, with HTTP 400 `ValidationException`, before `tagged_campaign` / `tagged_campaign_mut` are ever reached.

So a campaign created through such a credential scope is a stored record whose whole tag plane is unreachable: the tag map `CreateCampaign` itself accepted and persisted can never be listed, added to or removed, even though `DescribeCampaign` keeps reporting both the tags and the ARN that cannot be presented back. That contradicts the crate's own statement that the ARN `campaign_arn` builds IS the ARN family its tag operations recognise. No comment, constant or test in the crate states a bound on the region the service will mint an ARN from, so nothing here justifies the raw interpolation; `service_common::arn::region_label` (already in this workspace, services/common/src/arn.rs:338) and this crate's own `DEFAULT_REGION` are the material a fix would be built from.

## Evidence

The mint, from the caller's credential scope — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/create_campaign.rs:298 and :356-357:

        let region = crate::state::request_region(ctx);
        ...
        let id = store.next_campaign_id();
        let arn = crate::state::campaign_arn(&region, &id);

and the minter, which weighs nothing about `region` — src/state.rs:88-94:

    /// The ARN of a campaign: `arn:aws:connect-campaigns:<region>:<account>:campaign/<id>`.
    ///
    /// Built through [`emulator_server::emulator_arn`] so the account segment is the
    /// emulator's canonical placeholder account rather than a literal.
    pub fn campaign_arn(region: &str, id: &str) -> String {
        ::emulator_server::emulator_arn(ARN_NAMESPACE, region, &format!("campaign/{id}"))
    }

where the value comes from — src/state.rs:82-86:

    pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
        ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
            .map(|scope| scope.region)
            .unwrap_or_else(|| DEFAULT_REGION.to_string())
    }

The crate's own statement that this value is arbitrary caller text — src/state.rs:2642-2644 (the `MAX_REGIONS` doc):

    /// The region of a request is its SigV4 credential scope, which the caller chooses,
    /// so without a ceiling a caller could repeat a write under fresh region names until
    /// the process runs out of memory.

and the only check that field gets — vendor/server/src/lib.rs:1985-1987:

        if access_key_id.is_empty() || date.is_empty() || region.is_empty() || service.is_empty() {
            return None;
        }

with vendor/server/src/lib.rs:170-172 interpolating it as-is:

    pub fn emulator_arn(service: &str, region: &str, resource: &str) -> String {
        format!("arn:aws:{service}:{region}:{EMULATOR_ACCOUNT_ID}:{resource}")
    }

The other side — the model's `Arn` shape, which every tag operation's `arn` @httpLabel targets (`smithy_query(query="shape", shape="Arn")`):

    "Arn": {"type": "string", "length": {"min": 20, "max": 500},
      "pattern": "^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-z]{2}-[a-z]+-\\d{1,2}:[a-zA-Z0-9-]+:[^:]+(?:/[^:]+)*(?:/[^:]+)?(?:\\:[^:]+)?$"}

OPERATIONS.md:161 states the same for the read (`ListTagsForResource`), :237 for `TagResource` and :245 for `UntagResource`:

    - **Input:** `arn` (string, len 20..500, pattern ^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-z]{2}-[a-z]+-\d{1,2}:[a-zA-Z0-9-]+:[^:]+(?:/[^:]+)*(?:/[^:]+)?(?:\:[^:]+)?$, @httpLabel, required)

The crate's claim that the minted ARN is the one those operations recognise — src/state.rs:96-99:

    /// The resource-type segment of the only ARN family this service's tag operations
    /// recognise: a campaign, the one taggable resource its model mints an ARN for
    /// (`CampaignArn`, built by [`campaign_arn`]).
    pub const CAMPAIGN_RESOURCE_TYPE: &str = "campaign";

Test coverage: tests/all/region_scoping.rs:529-541 (`a_campaign_arn_is_tagged_only_through_its_own_regions_endpoint`) is the suite that drives `ListTagsForResource` and `TagResource` on the minted ARN, and it runs only over tests/all/region_scoping.rs:47-54's `region_pairs()` — `us-east-1`, `eu-west-1`, `eu-central-1`, `ap-southeast-2`, `us-west-2`, `us-east-2` — every one of them inside the `Arn` pattern's Region grammar, with the stated reason being that "the rule is about the credential scope as a whole and not about any one region". No case in the crate signs for a Region outside that grammar, so neither the mint nor the unreachable tag plane is pinned in either direction.

## Steps to Reproduce

1. Boot the emulator with this service mounted, register a Connect instance and onboard it (PUT /v2/connect-instance/{id}/onboarding with {"encryptionConfig":{"enabled":false}}), signing every call with the credential scope region `us_east_1` — note the underscores, which `sigv4_credential_scope` accepts because it only rejects an empty Region.
2. PUT /v2/campaigns with {"name":"stranded","connectInstanceId":"<instance>","channelSubtypeConfig":{"telephony":{"outboundMode":{"agentless":{}},"defaultOutboundConfig":{"connectContactFlowId":"flow-0001"}}},"tags":{"owner":"x"}} — answered 200 with arn = arn:aws:connect-campaigns:us_east_1:000000000000:campaign/000000000000 and the tag map echoed back.
3. GET /v2/tags/<that arn, percent-encoded as tests/all/region_scoping.rs:193-195 encodes one>, signed for the same region: the centralized constraint walk refuses the `arn` @httpLabel with HTTP 400 ValidationException (its Region field fails `Arn`'s @pattern), so `ListTagsForResource`'s handler never runs and the tags the create stored cannot be read.
4. Repeat step 3 as POST (TagResource) and DELETE (UntagResource) on the same path: both are refused the same way, so the campaign's tag map can never be added to or removed from either.
5. GET /v2/campaigns/000000000000 signed for `us_east_1`: the campaign is still there, still projecting that arn and those tags — the record exists and only its ARN-addressed plane is unreachable.
6. Contrast the identical sequence signed for `us-east-1`: the three tag calls are served, as tests/all/region_scoping.rs:529 drives them.
