Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 2f3f719ed99e11fba59e3024b05397c4d98a5d72

# The plan-tier-incompatibility ValidationException is constructed in three places, though the crate says it is worded in one

_Filed: 2026-12-26T21:17:27Z_
_Operation: AssociateResourcesToSubscription | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2f3f719ed99e11fba59e3024b05397c4d98a5d72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule for how a resource set that a plan tier does not admit is refused: the modelled `ValidationException` carrying `resources_incompatible_with_plan_tier_message(plan_tier)` and NO `resourceId` (because what failed is the set against the tier rather than any one resource). `resource_eligibility.rs` declares that rule is held in a single place, and even exposes `plan_tier_coverage_refusal` as the shared entry point for callers that only need the tier half.

But two sibling sites in `subscription_resources.rs` build that same exception themselves instead of going through it: `composition_refusal` (the gate `CreateSubscription` calls as `plan_composition_refusal`) and the `ResourceChangeRefusal::IncompatibleWithPlanTier` arm (the refusal `AssociateResourcesToSubscription`'s `plan_resource_addition` and `DisassociateResourcesFromSubscription`'s `plan_resource_removal` hand back). So the pairing of that sentence with `resource_id: None` is written out three times and can drift: a change to which identifier this refusal class carries, or to its envelope, has to be repeated in three places, and nothing makes the copies move together.

The fix is a pure refactor — have the two `subscription_resources.rs` sites reach the refusal through the one constructor `resource_eligibility` already owns (`IneligibleResources::refusal` / a small shared `resources_incompatible_with_plan_tier(tier)` helper beside it). All three currently produce byte-identical exceptions, so every response and every existing test stays exactly as it is.

## Evidence

THE CRATE'S OWN RULE — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state/resource_eligibility.rs:45-46:
```
//! error, so the message is the only thing that tells a client which rule it broke, and
//! [`IneligibleResources::refusal`] is the one place either is worded.
```
and the shared entry point it names, resource_eligibility.rs:289-298:
```
/// The refusal is worded by [`IneligibleResources::refusal`], the one place either
/// eligibility question is worded, so a tier a resource set does not fit is stated the same
/// way whichever operation weighed it.
pub fn plan_tier_coverage_refusal(
```

COPY 1 (the canonical one) — resource_eligibility.rs:187-196:
```
    pub fn refusal(&self, plan_tier: &str) -> Option<crate::ops::types::ValidationException> {
        if !self.outside_plan_tier.is_empty() {
            return Some(crate::ops::types::ValidationException {
                message: resources_incompatible_with_plan_tier_message(plan_tier),
                // "The identifier of the resource that failed validation" — and what failed
                // here is the set against the tier rather than one resource, which is why
                // AWS's sentence names none either.
                resource_id: None,
            });
        }
```

COPY 2 — src/state/subscription_resources.rs:191-199 (`composition_refusal`, called by `CreateSubscription` as `crate::state::plan_composition_refusal`, src/ops/create_subscription.rs:238-242):
```
) -> Option<ValidationException> {
    if satisfies_required_composition(plan_family, resource_arns) {
        return None;
    }
    Some(ValidationException {
        message: resources_incompatible_with_plan_tier_message(plan_tier),
        resource_id: None,
    })
}
```

COPY 3 — src/state/subscription_resources.rs:308-313 (the arm reached by `plan_resource_addition` at subscription_resources.rs:461-465 — which `AssociateResourcesToSubscription` calls at src/ops/associate_resources_to_subscription.rs:267 — and by `plan_resource_removal` at subscription_resources.rs:404-408):
```
            Self::IncompatibleWithPlanTier(plan_tier) => {
                ResourceChangeError::Validation(ValidationException {
                    message: resources_incompatible_with_plan_tier_message(&plan_tier),
                    resource_id: None,
                })
            }
```

TEST COVERAGE that pins the responses the refactor must not move: tests/all/plan_tier_incompatibility_refusal.rs:62-67 writes the expected sentence out independently (`incompatible_with_tier(tier)`) and drives it through `AssociateResourcesToSubscription`; tests/all/plan_catalog_and_resource_changes.rs:72 and :1307 assert the same sentence for the composition and resource-change paths; tests/all/subscription_plan_composition.rs and tests/all/update_tier_covers_held_resources.rs exercise the create-time composition gate and the tier-coverage gate; subscription_resources.rs:705 asserts the message inside the module's own unit tests.

## Steps to Reproduce

1. Open src/state/resource_eligibility.rs and read the module-header claim at line 46: "[`IneligibleResources::refusal`] is the one place either is worded", then the construction it names at lines 187-196.
2. Open src/state/subscription_resources.rs and read lines 195-198 (`composition_refusal`) and lines 308-313 (the `IncompatibleWithPlanTier` arm): both build `ValidationException { message: resources_incompatible_with_plan_tier_message(..), resource_id: None }` directly, bypassing that one place.
3. Note that neither site calls `plan_tier_coverage_refusal`/`IneligibleResources::refusal`, so the `resource_id: None` decision for this refusal class exists in three independent copies.
4. Confirm the copies are currently identical by running the suites that pin the sentence for all three paths (tests/all/plan_tier_incompatibility_refusal.rs, tests/all/plan_catalog_and_resource_changes.rs, tests/all/subscription_plan_composition.rs) — a fix routing all three through the single constructor must leave them green and unchanged.
