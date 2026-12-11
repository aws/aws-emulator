Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 86bcdd86ac3b52e85264c2885c7ab4c044ffd2d8

# A GroupBy=BILLING_PERIOD margin summary reports a row for billing periods the addressed group was not billing in, contradicting the same handler's own period-scoping rule

_Filed: 2026-12-11T20:52:00Z_
_Operation: GetBillingGroupCostReport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `86bcdd86ac3b52e85264c2885c7ab4c044ffd2d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetBillingGroupCostReport` resolves the addressed billing group, then gates the whole request on the range covering AT LEAST ONE billing period the group was billing in (`billing_group_billing_in`). Having stated that rule, the handler then builds one row per billing period the RANGE enumerates — `crate::state::billing_periods_in_range` — without asking that question again per period. So a request whose `BillingPeriodRange` straddles the group's life (or straddles the delete that took it) and whose `GroupBy` names `BILLING_PERIOD` is answered HTTP 200 with a margin-summary row, naming the group's `Arn` and carrying a `BILLING_PERIOD` attribute, for every month of the range — including the months before the group was created and the months from its delete on, which the handler's own gate and the sibling period-scoped reads say held no such group.

This is the same divergence the already-FIXED issue `20261109T065155Z-billingconductor-getbillinggroupcostreport-error-response` named, closed only for the all-or-nothing case: a range covering NO billing period of the group's life is now a 404, but a range covering SOME still reports rows for the periods outside it. Three places in the crate state the rule the row loop breaks:

* the handler's own comment above the gate, which calls `billing_group_billing_in` "the crate's ONE period-scoped answer about a group ... the same rule `crate::state::billing_groups_in` answers for a whole period";
* the sibling cost report `ListBillingGroupCostReports`, which selects its elements through `state.billing_groups_in(&billing_period)` and therefore reports NO element for the group in a period that precedes its creation;
* this crate's own period-scope suite header, which states the rule as "the periods `GetBillingGroupCostReport` is served for are exactly the periods the period-scoped listings report the group in (`ListBillingGroups`, `ListBillingGroupCostReports`)".

The spurious rows are not merely cosmetic: they occupy the page `MaxResults` bounds and they enter the sequence the `NextToken` cursor is cut over (`row_key` is built from the period), so a caller paging a straddling range is served rows for months the service says held no such group and can be cut off before the months it did.

This does NOT reverse the rule the FIXED issue `...-getbillinggroupcostreport-wrong-behavior--r2` introduced ("a breakdown by billing period reports every period of the range that carries no custom line item"): a period the group WAS billing in but has no custom line item still gets its zero row. Only the periods the group was not billing in would stop being rows.

## Evidence

The rule the handler states, and enforces once for the whole range rather than per period — services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/get_billing_group_cost_report.rs:297-310:

```
        // Which billing periods the addressed group was billing in is the crate's ONE
        // period-scoped answer about a group
        // (`crate::state::ComAmazonawsBillingconductorAwsbillingconductorState::billing_group_billing_in`,
        // the same rule `crate::state::billing_groups_in` answers for a whole period): a
        // stored group bills from the period it was created in on, and a group a delete
        // has removed up to the period that delete was made in. A range that covers none
        // of those periods asks only about periods that held no such group — the same
        // answer whether or not the store still holds the group.
        if !billing_periods
            .iter()
            .any(|period| state.billing_group_billing_in(&group_arn, period))
        {
            return Err(no_such_billing_group(&group_arn));
        }
```

and the row loop under it, which seeds a row for EVERY period the range enumerates with no such test — src/ops/get_billing_group_cost_report.rs:359-373:

```
        let mut rows: BTreeMap<String, ReportRow> = BTreeMap::new();
        if !by_product_name {
            if by_billing_period {
                for billing_period in &billing_periods {
                    rows.insert(
                        row_key(Some(billing_period), None),
                        ReportRow {
                            attributes: vec![Attribute {
                                key: Some(GROUP_BY_BILLING_PERIOD.to_string()),
                                value: Some(crate::state::reported_billing_period(billing_period)),
                            }],
                            proforma_cost: 0.0,
                        },
                    );
                }
```

(`billing_periods` is the whole range — src/ops/get_billing_group_cost_report.rs:293: `crate::state::billing_periods_in_range(start, end)`.)

The sibling cost report DOES period-scope the group, per period — src/ops/list_billing_group_cost_reports.rs:204-213:

```
        let mut selected: Vec<(String, &crate::state::BillingGroupRecord)> = Vec::new();
        for (arn, (group, _version)) in state.billing_groups_in(&billing_period) {
            if wanted_arns
                .as_ref()
                .is_some_and(|wanted| !wanted.contains(&arn))
            {
                continue;
            }
            selected.push((arn, group));
        }
```

The rule as this crate's own suite states it — tests/all/billing_group_cost_report_period_scope.rs:7-15:

```
//! RULE: a billing group bills a consolidated family FOR a billing period, so a margin
//! summary report is of a group that was BILLING in the periods the request's
//! `BillingPeriodRange` covers — from the period the group was created in through the last
//! period before a delete took it — and a range that covers none of those periods
//! references a resource that doesn't exist (HTTP 404 `ResourceNotFoundException`). ONE
//! rule, so the answer does not turn on whether the store still holds the group, and the
//! periods `GetBillingGroupCostReport` is served for are exactly the periods the
//! period-scoped listings report the group in (`ListBillingGroups`,
//! `ListBillingGroupCostReports`).
```

Test coverage, and why the gap survived: that suite drives only requests with NO breakdown, so it never sees a per-period row — tests/all/billing_group_cost_report_period_scope.rs:176-178: `"case {case}: a report asking for no breakdown is one row, got {answer:?}"`.

The one place that currently DEPENDS on the behaviour is the month-name suite, which creates its group NOW and then asks for the twelve months up to and including the current one with `GroupBy: ["BILLING_PERIOD"]`, asserting twelve rows — tests/all/billing_group_cost_report_period_attribute.rs:235-254:

```
    let covered: Vec<String> = (-11..=0).map(period).collect();
    let rows = em
        .rows(
            "the twelve months up to the current one",
            json!({
                "Arn": group.clone(),
                "BillingPeriodRange": {
                    "InclusiveStartBillingPeriod": covered[0].clone(),
                    "ExclusiveEndBillingPeriod": period(1),
                },
                "GroupBy": ["BILLING_PERIOD"],
            }),
        )
        .await;
    assert_eq!(
        rows.len(),
        covered.len(),
        "case the twelve months up to the current one: expected one row per month, got \
         {rows:?}"
    );
```

That assertion's stated reason is the ATTRIBUTE's display form (suite header, lines 6-11: "a reported breakdown attribute carries the value the attribute DISPLAYS, so a billing period is reported as its month name and four-digit year"), not which periods are served — the eleven pre-creation rows are an unexamined dependency. The sibling period-scope suite already shows how to keep the twelve month names while making them real periods of the group's life: it backdates the stored creation instant through `em.created_in(&group, &shift_period(&now, row.created))` (tests/all/billing_group_cost_report_period_scope.rs:242).

## Steps to Reproduce

1. Start the emulator with this service and make the emulated account the payer so the control plane is reachable.
2. POST /create-pricing-plan {"Name":"P1"}, then POST /create-billing-group naming that plan, a PrimaryAccountId and one linked account — the group G is created in the CURRENT billing period C.
3. POST /get-billing-group-cost-report {"Arn":"<G>","BillingPeriodRange":{"InclusiveStartBillingPeriod":"<C minus 2 months>","ExclusiveEndBillingPeriod":"<C plus 1 month>"},"GroupBy":["BILLING_PERIOD"]}.
4. Observe HTTP 200 with THREE BillingGroupCostReportResults rows, each naming G's Arn: one for C-2, one for C-1 and one for C — although G was billing only in C.
5. POST /list-billing-group-cost-reports {"BillingPeriod":"<C minus 2 months>","Filters":{"BillingGroupArns":["<G>"]}} — the sibling report returns no element for that period, and POST /list-billing-groups {"BillingPeriod":"<C minus 2 months>"} does not list G either.
6. Narrow the same request to the pre-creation months alone ({"InclusiveStartBillingPeriod":"<C minus 2 months>","ExclusiveEndBillingPeriod":"<C>"}): it is refused HTTP 404 ResourceNotFoundException, showing the handler already holds the rule its per-period rows break.
7. Repeat step 3 with "MaxResults": 200 against a 12-month range that covers one billing period of G: the page is filled with rows for months the service says held no such group.
