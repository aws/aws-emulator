Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: d285578d361164ee188ec984a110e948bfb05699

# GetIdleRecommendations reports the default look-back period while the idle analysis measured the resource under its own preference

_Filed: 2026-12-11T22:31:28Z_
_Operation: GetIdleRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d285578d361164ee188ec984a110e948bfb05699`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The idle reader hardcodes the service default look-back period when turning a stored idle analysis into the modelled `IdleRecommendation`, but the idle ANALYSIS that produced that record resolved the look-back period PER RESOURCE, through the preference store, under the underlying resource type's key (`Ec2Instance`, `EbsVolume`, `RdsDBInstance`, `AutoScalingGroup`, `EcsService`) — all of which `PutRecommendationPreferences` accepts a `lookBackPeriod` for.

So one record's window is resolved two different ways in two places. `IdleResourceAnalysis::days_observed` is the window the evidence was actually folded over (e.g. 93 days when the account stored `lookBackPeriod: DAYS_93` for `Ec2Instance`), while `analysed_days` then reports `min(14, days_observed)` = 14 because the handler passes `DEFAULT_LOOK_BACK_PERIOD`. The response therefore claims 14 days were analysed — and `findingDescription` says "over the last 14 days" — beside utilization peaks that were measured over 93 days, and contradicts what `GetEC2InstanceRecommendations` reports for the very same instance (93).

The same handler resolves its OTHER preference (`savingsEstimationMode`, via `reports_savings_after_discounts`) per resource through the store, so the hardcoded period is the odd one out inside one handler, and the Lambda sibling explicitly states why naming the default instead of resolving it is wrong.

## Evidence

The idle reader names the default instead of resolving it:

`src/ops/get_idle_recommendations.rs:381-387`:
```
// The look-back period in force is the service's documented default for every idle
// resource: `PutRecommendationPreferences$lookBackPeriod` "can only be set for the
// Amazon EC2 instance, Auto Scaling group, Amazon EBS volume, Amazon ECS service on
// Fargate, Amazon RDS DB instance, and Aurora DB cluster storage resource types", so
// no stored preference can apply to an idle resource.
let look_back_period = crate::state::DEFAULT_LOOK_BACK_PERIOD;
```
and `src/ops/get_idle_recommendations.rs:414-419`: `analysis.to_recommendation(&region, look_back_period, after_discounts, last_refresh_timestamp)`.

But the analysis that built the record DID resolve a stored preference, keyed on the underlying resource type — `src/state/idle_inventory.rs:416-426`:
```
for instance in analysed_instances(engine, store, region, account_id, now) {
    let look_back_days = look_back_period_in_days(
        &store
            .effective_preferences_for(
                &instance.instance_arn(region),
                RESOURCE_TYPE_EC2_INSTANCE,
                &instance.account_id,
            )
            .look_back_period,
    );
    live.extend(idle_instance_analysis(&instance, look_back_days));
```
and that figure is stored as the record's window — `src/state/idle_inventory.rs:221`: `days_observed: look_back_days,`.

The report is then capped back to 14 — `src/state/idle.rs:112-113`:
```
pub fn analysed_days(&self, look_back_period: &str) -> f64 {
    look_back_period_in_days(look_back_period).min(self.days_observed)
```
with `src/state/idle.rs:162,176,195`: `let look_back_days = self.analysed_days(look_back_period); ... finding_description(look_back_days) ... look_back_period_in_days: look_back_days,` and `src/state.rs:182`: `pub const DEFAULT_LOOK_BACK_PERIOD: &str = "DAYS_14";`.

Siblings in the same crate do the opposite. `src/ops/get_ec2_instance_recommendations.rs:618-622`:
```
// "The number of days for which utilization metrics were analyzed for the instance",
// which is the length of the look-back period in force for it.
look_back_period_in_days: crate::state::look_back_period_in_days(
    &preferences.look_back_period,
),
```
`src/ops/get_lambda_function_recommendations.rs:272-280`:
```
// The look-back period in force ... is resolved once per request through
// this service's ONE resolution. Compute Optimizer does not let a `lookBackPeriod`
// preference be set for the `LambdaFunction` resource type ... resolving it here rather
// than naming the default is what keeps that a property of the preference rules instead
// of a second rule stated here.
```
And inside the idle handler itself the other preference IS resolved per resource — `src/ops/get_idle_recommendations.rs:409-413`: `guard.reports_savings_after_discounts(&analysis.arn_in(&region), crate::state::RESOURCE_TYPE_IDLE, &analysis.account_id)`.

Test coverage: `tests/all/idle_recommendations.rs:113-186` pins `look_back_days: 14.0` only for the DEFAULT preference state; no test stores a `lookBackPeriod` preference and then reads idle recommendations, so nothing pins the behaviour under a preference in force.

## Steps to Reproduce

1. Start the emulator with an EC2 instance in the inventory whose published utilization leaves it idle, and call `UpdateEnrollmentStatus {"status":"Active"}`; wait for the analysis to become due.
2. Call `PutRecommendationPreferences {"resourceType":"Ec2Instance","lookBackPeriod":"DAYS_93"}` (no scope — the account-level record).
3. Call `GetEC2InstanceRecommendations` and note `lookBackPeriodInDays: 93` for the instance.
4. Call `GetIdleRecommendations` and read the entry for the same instance: `lookBackPeriodInDays` is 14 and `findingDescription` says "over the last 14 days", although the `utilizationMetrics` beside it were folded over the 93-day window the idle analysis used (`idle_inventory.rs:416-426`, `ec2_inventory.rs:498`).
