Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: c3dbbf76826cedbb661c53272d5aba3db507cd37

# GetBillingPreferences decides the per-feature access gate AFTER the filter validation its own comment says the gate precedes, and after the sibling writer takes it

_Filed: 2026-12-26T13:43:20Z_
_Operation: GetBillingPreferences | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c3dbbf76826cedbb661c53272d5aba3db507cd37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler's comment above the `has_feature_access` gate states that the access decision is taken before any other part of the request is considered. The code above it does the opposite: `requested_selection(&input, feature)?` — which can refuse the request with a 400 `ValidationException` for a filter name this service does not support (`validate_filters`) or for a benefit-scoped feature whose required single filter value is absent or malformed (`benefit_selection`) — runs first, and only then is the 403 gate consulted. `UpdateBillingPreferences`, the sibling that consults the very same shared decision, really does take the gate before every feature-specific check and says so in its own comment, and `crate::state::has_feature_access` is documented as "The one access decision both preference operations make, so a read and a write of the same feature can never disagree about it" — the two operations now disagree about WHEN that decision is made. The read's comment therefore describes an ordering the code under it does not have, and a maintainer who later widens either the filter rules or `ORGANIZATION_SCOPED_FEATURES` would silently start answering a no-access caller with a filter-shaped 400 instead of the 403 the comment promises.

## Evidence

services/service-com-amazonaws-billing-awsbilling/src/ops/get_billing_preferences.rs:513-534 — the filter validation runs first:
```
        // What the request selects from the feature's entries, refused here if
        // its filters select nothing the model admits.
        let selection = requested_selection(&input, feature)?;

        // The access decision is per FEATURE, and it is made BEFORE the rest of
        // the request is considered and before anything is read: a feature this
        // caller has no access to is refused with the modeled
        // `AccessDeniedException` (403) whether or not a preference is stored
        // under it, ...
        if !crate::state::has_feature_access(
            &*self.engine,
            crate::state::caller_account_id(),
            feature,
        ) {
            return Err(GetBillingPreferencesErrorModeled::AccessDeniedException(
                crate::state::feature_access_denied(Self::NAME, feature),
            )
            .into());
        }
```
The refusals `requested_selection` can return before that gate: get_billing_preferences.rs:293-302 (`validate_filters` → `invalid_field("filters", "name is not a filter this service supports")`) and get_billing_preferences.rs:450-470 (`benefit_selection` → `invalid_field("filters", "for {feature}, this filter is required: ...")`).

The sibling takes the gate first — services/service-com-amazonaws-billing-awsbilling/src/ops/update_billing_preferences.rs:291-315:
```
        // The access decision is per FEATURE, and the gate is reached BEFORE any
        // feature-specific validation: a feature this caller has no access to
        // is refused with the modeled `AccessDeniedException` (403) and stores
        // nothing, whether or not the write would have been legal for it.
        if !crate::state::has_feature_access(...) { ... }

        // "The history features (RI_SHARING_HISTORY and CREDIT_SHARING_HISTORY)
        // are read-only and cannot be updated." (`feature` doc.)
        if crate::state::is_history_feature(feature) { ... }
```
And the shared decision's own doc — services/service-com-amazonaws-billing-awsbilling/src/state.rs:2362-2365: "The one access decision both preference operations make, so a read and a write of the same feature can never disagree about it."

Test coverage that must stay unchanged: tests/all/billing_feature_access.rs (the per-feature 403 on read and write alike; its `get_body` helper deliberately "satisfies the modelled per-feature filter rule, so every row below is about the access gate rather than about the filter"), tests/all/benefit_level_sharing_filter.rs and tests/all/billing_preference_filter_name_omitted.rs (the filter rule itself).

## Steps to Reproduce

1. Open services/service-com-amazonaws-billing-awsbilling/src/ops/get_billing_preferences.rs and read lines 513-534: `requested_selection(&input, feature)?` (filter validation, 400) is evaluated before the `has_feature_access` gate (403), while the comment between them says the access decision "is made BEFORE the rest of the request is considered".
2. Read `requested_selection` (lines 415-427) and the two refusals it can return (lines 293-302 and 450-470) to confirm a 400 can be produced before the gate.
3. Compare with services/service-com-amazonaws-billing-awsbilling/src/ops/update_billing_preferences.rs:291-315, where the same shared gate is consulted before every feature-specific check, and with state.rs:2362-2365, which says a read and a write of one feature "can never disagree" about that decision.
