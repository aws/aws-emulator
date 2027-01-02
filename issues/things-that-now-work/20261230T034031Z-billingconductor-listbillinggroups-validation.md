Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 71fe23463587bbba35be62ec4cec809d09cab696

# The Filters.Names.SearchOption refusal lives inside the per-group predicate, so an unsupported search option is served 200 whenever no billing group reaches it

_Filed: 2026-12-30T03:40:31Z_
_Operation: ListBillingGroups | Class: validation_

> _Note: this issue was identified against the code base at commit `71fe23463587bbba35be62ec4cec809d09cab696`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListBillingGroups` refuses a `Filters.Names[].SearchOption` it cannot apply with the modelled 400 `ValidationException` (`INVALID_FILTER`). That refusal, however, is raised from inside `matches(...)` — the per-billing-group predicate — and `matches` is only ever called once per group that the period holds, after six other filter members have each had a chance to short-circuit with `Ok(false)`.

Two consequences, both of which turn a refusal into a success on input the model admits:

1. A billing period that holds NO billing group never calls `matches` at all, so a request carrying an unsupported `SearchOption` is answered HTTP 200 with an empty `BillingGroups` list instead of the refusal the handler's own comment says it earns.
2. Even when the period does hold groups, the `SearchOption` check is the LAST filter in `matches`, so a request that pairs the bad search option with any other filter that excludes every group (an `Arns` list naming nothing stored, a `Statuses` value no group carries, a `PrimaryAccountIds` list of non-members, …) returns `Ok(false)` from the earlier filter for every group and never reaches the check — again 200 with an empty list.

Whether the service refuses the request therefore depends on what the store happens to hold rather than on the request, which is the opposite of what the comment above the check states. The sibling handler in this same crate that validates the other enum-valued request member, `GetBillingGroupCostReport`'s `GroupBy`, does it the other way round: unconditionally, from the request alone, before a single row is built.

The defect is the placement of the check, not its wording or its reason code: nothing about the `INVALID_FILTER` refusal itself needs to change.

## Evidence

The refusal and the rule it states — `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/list_billing_groups.rs:189-199`:
```
    for search in filters.names.iter().flatten() {
        // `SearchOption` models exactly one option today; any other value is a
        // filter this service cannot apply, which is a refusal rather than a
        // silently-ignored member.
        if search.search_option != "STARTS_WITH" {
            return Err(validation(
                "INVALID_FILTER",
                "Filters.Names.SearchOption",
                format!("unsupported search option {}", search.search_option),
            ));
        }
```

Its only caller, inside the per-group loop — `src/ops/list_billing_groups.rs:313-317`:
```
        for (arn, (group, version)) in state.billing_groups_in(&billing_period) {
            if matches(group, &version, &filters)? {
                selected.push((arn, (group, version)));
            }
        }
```
So with an empty `billing_groups_in(&billing_period)` the body — and therefore `matches`, and therefore the refusal — never runs.

The earlier filters that short-circuit ahead of it, all in the same function — `src/ops/list_billing_groups.rs:145-153`:
```
    if let Some(arns) = &filters.arns {
        let wanted: Vec<String> = arns
            .iter()
            .map(|arn| crate::state::normalize_billing_group_arn(arn))
            .collect();
        if !wanted.contains(&group.arn) {
            return Ok(false);
        }
    }
```
and `src/ops/list_billing_groups.rs:159-166`:
```
    if let Some(statuses) = &filters.statuses {
        if !statuses
            .iter()
            .any(|status| status == group.status_of(version))
        {
            return Ok(false);
        }
    }
```
(the same shape for `pricing_plan`, `auto_associate`, `primary_account_ids`, `billing_group_types` and `responsibility_transfer_arns`, lines 154-188) — each of which returns before the `names` loop at line 189.

The sibling handler in this crate that validates the other enum-valued request member does it unconditionally from the request alone, before any row is produced — `src/ops/get_billing_group_cost_report.rs:325-344`:
```
        let mut group_by: Vec<&str> = Vec::new();
        for attribute in input.group_by.iter().flatten() {
            let Some(attribute) = GROUP_BY_ATTRIBUTE_NAME_VALUES
                .iter()
                .find(|known| *known == attribute)
            else {
                return Err(validation(
                    "FIELD_VALIDATION_FAILED",
                    "GroupBy",
                    format!(
                        "Value at 'GroupBy' failed to satisfy constraint: each attribute must \
                         be one of {}",
                        GROUP_BY_ATTRIBUTE_NAME_VALUES.join(", ")
                    ),
                ));
            };
```
That the handler validates the value at all shows the boundary walk does not: `src/ops/types/list_billing_groups_types.rs:36-41` declares the member as a plain string, not an enum —
```
#[smithy_macros::smithy(shape = "com.amazonaws.billingconductor#StringSearch")]
#[derive(Debug, Clone, Default)]
pub struct StringSearch {
    pub search_option: String,
    pub search_value: String,
}
```

Test coverage: every test in this suite that exercises the `Names` filter passes the one supported option, so the refusal path is never driven and the ordering is not caught — `tests/all/billing_group_core_loop.rs:1032-1042`, `tests/all/billing_group_billing_periods.rs:713-718`, `tests/all/deleted_billing_group_period_reads.rs:622`, `tests/all/validation_message_value_sensitivity.rs:240,401,433` all send `"SearchOption": "STARTS_WITH"`. A repo-wide search for an unsupported option or for the `INVALID_FILTER` reason under `tests/` finds no case.

## Steps to Reproduce

1. Start the emulator with an empty billingconductor store whose payer account is designated (so the payer gate passes).
2. POST /list-billing-groups with body {"Filters": {"Names": [{"SearchOption": "CONTAINS", "SearchValue": "Alpha"}]}} — a value `SearchOption` does not enumerate.
3. Observe HTTP 200 with an empty `BillingGroups` list, not the 400 `ValidationException` with reason `INVALID_FILTER` that `src/ops/list_billing_groups.rs:193-199` builds: `state.billing_groups_in(&billing_period)` at line 313 yields nothing, so `matches` — and the check inside it — never runs.
4. Now CreateBillingGroup a group named `Alpha...` and repeat the same request: the loop body runs, `matches` reaches line 193 and the SAME request is now refused 400 `INVALID_FILTER`. The outcome depends on the store, not the request.
5. Second path, with groups present: POST /list-billing-groups with {"Filters": {"Arns": ["000000000000"], "Names": [{"SearchOption": "CONTAINS", "SearchValue": "Alpha"}]}} naming an ARN no stored group carries. Every group returns `Ok(false)` at `src/ops/list_billing_groups.rs:150-152` before the `names` loop at line 189, so the unsupported option is again served 200.
6. Contrast with the sibling: POST /get-billing-group-cost-report with {"Arn": "<any>", "GroupBy": ["NOT_AN_ATTRIBUTE"]} — `src/ops/get_billing_group_cost_report.rs:327-340` refuses it from the request alone, whatever the store holds.
