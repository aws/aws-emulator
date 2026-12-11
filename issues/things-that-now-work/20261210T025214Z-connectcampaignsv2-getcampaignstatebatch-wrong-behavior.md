Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 0f652194a79ad99bab27dca895672325eed550b8

# GetCampaignStateBatch answers one entry per requested id on the strength of a campaignIds @length the model does not declare, so its response lists run past their own modelled maximum

_Filed: 2026-12-10T02:52:14Z_
_Operation: GetCampaignStateBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0f652194a79ad99bab27dca895672325eed550b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler walks `input.campaign_ids` and pushes exactly one entry per id into `successfulRequests` or `failedRequests`, with no bound of its own, on the stated grounds that the centralized constraint walk already bounded the batch: "a list outside `campaignIds`' own `@length` [is] refused ... BEFORE this handler runs ... so the batch is bounded by the list's maximum".

`campaignIds` has no `@length`. `CampaignIdList` declares constraints on its MEMBER only, so there is no list maximum for the walk to enforce and nothing bounds the batch at all. Meanwhile both output lists the handler fills DO carry one: `SuccessfulCampaignStateResponseList` and `FailedCampaignStateResponseList` are each `@length(min: 0, max: 25)`.

The consequence is a response the service's own output shapes do not admit: a request naming 26 or more campaign ids is answered HTTP 200 with a `successfulRequests`/`failedRequests` pair holding more entries than their modelled maximum. The handler's comment is the only statement in the crate about this bound and it asserts a constraint the model does not carry, so nothing in the crate justifies the divergence either.

## Evidence

The handler's claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/get_campaign_state_batch.rs:158-162:

        // An id outside `CampaignId`'s modelled `@length` or `@pattern`, and a list
        // outside `campaignIds`' own `@length`, are refused as HTTP 400
        // `ValidationException` by the centralized constraint walk BEFORE this handler
        // runs — that walk reaches a list's scalar elements — so every id reaching here
        // is one the shape admits, and the batch is bounded by the list's maximum.

The model, which declares no such list `@length` — `smithy_query(query="shape", shape="CampaignIdList")`:

    "CampaignIdList": {"type": "list",
      "member": {"target": "CampaignId", "length": {"min": 1, "max": 256}, "pattern": "^[-:/a-zA-Z0-9]+$"},
      "doc": "List of CampaignId"}

while the two lists the handler fills do — `smithy_query(query="shape", shape="SuccessfulCampaignStateResponseList,FailedCampaignStateResponseList")`:

    "SuccessfulCampaignStateResponseList": {"type": "list", "length": {"min": 0, "max": 25}, "member": "SuccessfulCampaignStateResponse"}
    "FailedCampaignStateResponseList": {"type": "list", "length": {"min": 0, "max": 25}, "member": "FailedCampaignStateResponse"}

(OPERATIONS.md:114-115 states the same asymmetry: `campaignIds` (list<string>, required) with no bound; `successfulRequests` / `failedRequests` `len 0..25`.)

The unbounded fill — src/ops/get_campaign_state_batch.rs:188-212:

        let mut successful_requests = Vec::new();
        let mut failed_requests = Vec::new();
        for id in &input.campaign_ids {
            match store.campaign(&region, id) {
                Some(stored) => successful_requests.push(SuccessfulCampaignStateResponse { ... }),
                None => failed_requests.push(FailedCampaignStateResponse { ... }),
            }
        }

and src/ops/get_campaign_state_batch.rs:216-219, which returns both lists as built:

        Ok(GetCampaignStateBatchOutput {
            successful_requests: Some(successful_requests),
            failed_requests: Some(failed_requests),
        })

Test coverage: tests/all/campaign_state_batch.rs is the suite for this operation and pins no batch size at or past 25, so neither the comment's claim nor the over-long response is covered in either direction.

## Steps to Reproduce

1. Create 26 campaigns in one region, as tests/all/campaign_state_batch.rs's helpers do, and collect their ids.
2. `POST /v2/campaigns-state` with `{"campaignIds": [<all 26 ids>]}`.
3. The call is answered HTTP 200 with `successfulRequests` holding 26 entries — past `SuccessfulCampaignStateResponseList`'s modelled `@length` maximum of 25.
4. Repeat with 26 ids no campaign exists under: `failedRequests` holds 26 entries, past `FailedCampaignStateResponseList`'s own maximum of 25.
5. Read src/ops/get_campaign_state_batch.rs:158-162 against `smithy_query(query="shape", shape="CampaignIdList")`: the comment's "the batch is bounded by the list's maximum" names a `@length` the input list does not declare, so no layer bounded it.
