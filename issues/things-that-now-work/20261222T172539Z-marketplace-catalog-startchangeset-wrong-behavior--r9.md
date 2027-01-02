Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: bd39ba769b284e0e5a6323af8d295e5593f01d68

# A SubsidiaryAuthorization entity is minted an `ent-…` id, although the model documents its ids as `subauthz-` + 13 alphanumerics — so no Offer can name the authorization it was created from

_Filed: 2026-12-22T17:25:39Z_
_Operation: StartChangeSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bd39ba769b284e0e5a6323af8d295e5593f01d68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartChangeSet` mints the id of a newly created entity through `crate::state::mint_entity_id`, which takes the per-type prefix from `PREFIXED_ENTITY_ID_TYPES`. That table lists exactly one type (`OfferSet`), so an entity of type `SubsidiaryAuthorization` is minted `ent-<12 hex>`.

The model, however, documents a SubsidiaryAuthorization entity id as a PREFIXED, counted form in two places: `SubsidiaryAuthorizationEntityIdFilter` ("Each ID begins with `subauthz-` followed by 13 alphanumeric characters") and `OfferSummary$SubsidiaryAuthorizationId`, whose target `OfferSubsidiaryAuthorizationIdString` is `@length(min: 1, max: 22)` / `@pattern("^subauthz-[a-zA-Z0-9]{13}$")` and is documented "The ID of the subsidiary authorization that the offer was created from. The ID begins with `subauthz-` followed by 13 alphanumeric characters."

This crate already enforces that exact form on the reporting side — `detail_contracts.rs` declares `SUBSIDIARY_AUTHORIZATION_ID` with `DetailSyntax::PrefixedCode("subauthz-", 13)` and `details_defects` fails any change whose `Details.SubsidiaryAuthorizationId` is outside it. The two halves therefore contradict each other: an id this catalog MINTS for a SubsidiaryAuthorization entity is an id this same catalog REFUSES when an Offer names it. The documented link between a subsidiary authorization and the offer created from it is unreachable in the emulator — a change set carrying it always ends FAILED with an `INVALID_VALUE` `ErrorDetail`.

The rule the minter is supposed to follow is stated in its own doc (`entity_id_prefix`): a minted value "has to satisfy every member that takes it back, or it would be answered in a member that reports it and then refused as input by the very operation that reported it". That is precisely what happens here.

## Evidence

Smithy (`smithy_query(query="shape", shape="SubsidiaryAuthorizationEntityIdFilter")`):
  "doc": "<p>The filter for subsidiary authorization entity IDs. Each ID begins with <code>subauthz-</code>\n            followed by 13 alphanumeric characters.</p>"

Smithy (`smithy_query(query="shape", shape="OfferSummary")`), member `SubsidiaryAuthorizationId`:
  "target": "OfferSubsidiaryAuthorizationIdString", "length": {"min": 1, "max": 22}, "pattern": "^subauthz-[a-zA-Z0-9]{13}$",
  "doc": "<p>The ID of the subsidiary authorization that the offer was created from. The ID begins with\n            <code>subauthz-</code> followed by 13 alphanumeric characters.</p>"

Repo side 1 — the minter has no prefix for the type:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:724
  `pub const PREFIXED_ENTITY_ID_TYPES: &[(&str, &str)] = &[("OfferSet", OFFER_SET_ID_PREFIX)];`
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:738-743
  `pub fn entity_id_prefix(entity_type: &str) -> &'static str {`
  `    PREFIXED_ENTITY_ID_TYPES.iter().find(|(named, _)| *named == entity_type)`
  `        .map_or(ENTITY_ID_PREFIX, |(_, prefix)| *prefix)`
  `}`
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:695
  `pub const ENTITY_ID_PREFIX: &str = "ent-";`

Repo side 2 — the rule that minter's own doc states (src/state.rs:730-737):
  "This is the same rule every other value this service mints follows ...: a minted value has to satisfy every member that takes it back, or it would be answered in a member that reports it and then refused as input by the very operation that reported it. An entity's id is reported by `ListEntities` / `DescribeEntity` / `BatchDescribeEntities` and taken back by the `EntityId` filter the model provides for exactly that entity type, so the form that filter declares is the form the id is minted in."

Repo side 3 — the crate already enforces the `subauthz-` form on the reporting side:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/detail_contracts.rs:298-303
  `pub(super) const SUBSIDIARY_AUTHORIZATION_ID: DetailContract = DetailContract {`
  `    values: &[], length: (1, 22),`
  `    syntax: &[DetailSyntax::PrefixedCode("subauthz-", 13)],`
  `    items: None,`
  `};`
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/detail_contracts.rs:338
  `("SubsidiaryAuthorizationId", SUBSIDIARY_AUTHORIZATION_ID),`  (in `OFFER_SUMMARY_MEMBERS`, consumed by `details_defects`)

Repo side 4 — the call site that mints it:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/start_change_set.rs (handle, the create branch)
  `None => (store.mint_entity_id(target_entity_type), true),`

Test coverage, and why it does not justify the gap:
- services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/minted_entity_id_type_form.rs:65 pins `("SubsidiaryAuthorization", "")`, and its stated reason (lines 44-49) is read ONLY off the value-list member's `@pattern`: "ten of them bound their member with the bare entity-id pattern `^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$` and so state no prefix at all". The filter's own DOCUMENTATION sentence quoted above states a prefix for this one type, which that reason overlooks.
- services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/subsidiary_authorization_entities.rs:661-662 corroborates the gap: the Offer-to-authorization link can only be exercised with a hand-written value, `let authorized = "subauthz-0123456789abc";`, never with the id of a SubsidiaryAuthorization entity this catalog created.

## Steps to Reproduce

1. POST /StartChangeSet with Catalog=AWSMarketplace and one change whose Entity.Type is `SubsidiaryAuthorization@1.0` and that names no Entity.Identifier (so the change creates the entity), Intent=APPLY.
2. Wait for the change set to reach SUCCEEDED, then GET /DescribeChangeSet (or POST /ListChangeSets) and read the created EntityIdList entry — it is `ent-<12 hex>`, not `subauthz-<13 alphanumerics>`, contradicting `SubsidiaryAuthorizationEntityIdFilter`'s documented id form.
3. POST /StartChangeSet with a second change set creating an `Offer@1.0` whose Details carry `{"Name":"an offer","ProductId":"prod-aaa111","SubsidiaryAuthorizationId":"<the ent-… id from step 2>"}`.
4. Wait for that change set to settle and GET /DescribeChangeSet: it is Status=FAILED, FailureCode=CLIENT_ERROR, with ChangeSet[0].ErrorDetailList carrying ErrorCode=INVALID_VALUE and a message of the form `Details.SubsidiaryAuthorizationId accepts 1 to 22 characters matching ^subauthz-[a-zA-Z0-9]{13}$, not "ent-…"` — so no Offer can ever report the SubsidiaryAuthorization entity this catalog created, although `OfferSummary$SubsidiaryAuthorizationId` is documented as exactly that link.
