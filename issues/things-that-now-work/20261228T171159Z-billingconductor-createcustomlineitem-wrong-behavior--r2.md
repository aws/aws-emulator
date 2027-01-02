Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 8b396f64f6b02542632727387ff2f3bcf9a64d8c

# state.rs's module header names three of the four resource kinds this store persists, and three of the four ARN normalisers that keep "one resource, one record"

_Filed: 2026-12-28T17:11:59Z_
_Operation: CreateCustomLineItem | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8b396f64f6b02542632727387ff2f3bcf9a64d8c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` opens with the crate's own statement of what the store holds and of the invariant that keeps it consistent: it names the "pricing-rule / pricing-plan / billing-group core loop" as what is persisted, and names `normalize_billing_group_arn` / `normalize_pricing_plan_arn` / `normalize_pricing_rule_arn` as the helpers a handler puts its input through "before touching the maps" so that "two spellings of one resource cannot become two records".

The same file persists a FOURTH record kind under exactly the same rule: `custom_line_items`, documented three thousand lines below as "Custom line items by full ARN", minted and inserted by `CreateCustomLineItem`, and addressed by a fourth normaliser, `normalize_custom_line_item_arn`, whose own doc states the same dual-spelling premise ("the pattern accepts the full ARN or the bare `[a-zA-Z0-9]{10}` id") and defers to `normalize_billing_group_arn` for the reasoning. Seven handlers call that fourth helper (`CreateCustomLineItem` via the billing-group form, then `UpdateCustomLineItem`, `DeleteCustomLineItem`, both batch association operations, `ListCustomLineItems`, `ListCustomLineItemVersions`, `ListResourcesAssociatedToCustomLineItem`).

So the header's census is contradicted by the module under it on both halves: the set of resources the store persists, and the set of normalisers that enforce the one-resource-one-record invariant. There is no behavioral impact — the fourth helper is called everywhere it is needed — but the header is the one place a later change reads to learn which maps are keyed by full ARN and which inputs must be normalised, and it currently states that custom line items are neither. A reader following it would add a custom-line-item path that keys the map on the caller's raw spelling and split one item into two records, which is precisely the failure the sentence exists to prevent.

## Evidence

The census, `src/state.rs:3-11`:
```
//! Engine state for the com-amazonaws-billingconductor-awsbillingconductor service.
//!
//! The pricing-rule / pricing-plan / billing-group core loop is persisted here.
//! Every record is keyed by its FULL ARN, because that is the identity the wire
//! uses: the modeled `BillingGroupArn` / `PricingPlanArn` / `PricingRuleArn`
//! patterns accept either the full ARN or the bare resource id, so a handler
//! normalises its input through [`normalize_billing_group_arn`] /
//! [`normalize_pricing_plan_arn`] / [`normalize_pricing_rule_arn`] before touching
//! the maps and two spellings of one resource cannot become two records.
```

The fourth map the same file declares, `src/state.rs:3028-3034`:
```
    /// Custom line items by full ARN, at most [`MAX_CUSTOM_LINE_ITEMS`]; each one
    /// holds at most [`MAX_RESOURCES_PER_CUSTOM_LINE_ITEM`] associated resources —
    /// one per resource in scope of its billing group.
    ...
    pub custom_line_items: BTreeMap<String, CustomLineItemRecord>,
```

The fourth normaliser the same file defines, `src/state.rs:105-113`:
```
/// A `CustomLineItemArn` as this service stores it: the pattern accepts the full ARN
/// or the bare `[a-zA-Z0-9]{10}` id. See [`normalize_billing_group_arn`].
pub fn normalize_custom_line_item_arn(value: &str) -> String {
    if value.starts_with("arn:") {
        value.to_string()
    } else {
        custom_line_item_arn(value)
    }
}
```

The handler that persists the record the header does not mention, `src/ops/create_custom_line_item.rs:461-499`:
```
        let id = state.mint_resource_id(crate::state::TaggableResourceKind::CustomLineItem);
        let arn = crate::state::custom_line_item_arn(&id);
        ...
        state.custom_line_items.insert(arn.clone(), record);
```

A caller of the unnamed helper, `src/ops/update_custom_line_item.rs:205-208`:
```
        // "The ARN of the custom line item to be updated." The `CustomLineItemArn`
        // pattern accepts the full ARN or the bare 10-character id, and both name the
        // same stored item.
        let item_arn = crate::state::normalize_custom_line_item_arn(&input.arn);
```

Test coverage of the surface this touches (all of which exercise the full-ARN keying the header describes, and none of which read the header): `tests/all/custom_line_item_billing_group_scope.rs`, `tests/all/shared_name_uniqueness_lookup.rs`, `tests/all/custom_line_item_periods_and_its_groups_life.rs`, `tests/all/delete_custom_line_item.rs`. Every response and every existing test stays unchanged by correcting the census.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:3-11`: the module header says the "pricing-rule / pricing-plan / billing-group core loop is persisted here" and names three normalisers as the ones a handler uses "before touching the maps".
2. Read `src/state.rs:3028-3034` in the same file: a fourth map, `custom_line_items`, is documented as holding "Custom line items by full ARN".
3. Read `src/state.rs:105-113`: a fourth normaliser, `normalize_custom_line_item_arn`, exists for exactly the dual-spelling reason the header gives for the other three, and its doc points back at `normalize_billing_group_arn`.
4. Read `src/ops/create_custom_line_item.rs:461-499`: `CreateCustomLineItem` mints the full ARN and inserts into `state.custom_line_items`, so the store does persist a fourth kind.
5. Grep the crate for `normalize_custom_line_item_arn`: seven handlers call it, so the invariant the header states is in fact maintained for a kind the header names neither among the persisted resources nor among the normalisers.
