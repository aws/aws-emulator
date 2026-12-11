Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 3ff710ae9523b9618cd5ce7196e5edbbf6733098

# The licensed-instance observation is a fixed in-crate list, so license recommendations name EC2 instances no inventory holds and no instance the account runs can ever get one

_Filed: 2026-12-08T16:49:41Z_
_Operation: GetLicenseRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3ff710ae9523b9618cd5ce7196e5edbbf6733098`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The state module states that the licensed Amazon EC2 instances this service reports are analysed the way the Lambda function versions are — from the owning service's own inventory and the utilization published for them. They are not: `ObservedLicensedInstance` rows come from `observed_licensed_instances()`, a hardcoded `vec![...]` of five synthetic instances wired into the store's `Default`, and no code path in the crate reads the Amazon EC2 inventory (or any metric store) for them. `GetLicenseRecommendations` and `ExportLicenseRecommendations` both report that fixed list (`visible_licenses()`), and the `License` rows of the findings catalog — which `GetRecommendationSummaries` aggregates — are projected from the same list.

Observable consequences:

* every license recommendation names `arn:aws:ec2:<region>:<account>:instance/i-0a1b2c3d4e5f7000N`, an instance EC2's own store never holds and that this crate's `GetEC2InstanceRecommendations` never reports, so the two Compute Optimizer surfaces that report EC2 instance ARNs for one account describe disjoint, mutually unknown instance sets;
* no instance a client actually launches can EVER get a license recommendation, whatever platform it runs, so the whole `License` surface is unreachable from a realistic workflow;
* the `License` group of `GetRecommendationSummaries` counts those synthetic rows.

The reason the license module gives — "The emulator watches no real workload" — is contradicted by the crate's own instance analysis, which requires published CloudWatch utilization and the live EC2 record, and which already derives a Windows-licence signal from that record (`ec2_inventory.rs:247-249`). So this surface skips inventory readers the crate already owns rather than lacking them.

## Evidence

What the state module says the licensed instances are — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:43-49:
```
//! here. The Lambda function versions the account holds are analysed from AWS Lambda's own
//! inventory, the utilization published for them and the run reports their invocations left
//! ([`analysed_functions`], [`ObservedFunction`]), from which
//! `GetLambdaFunctionRecommendations` DERIVES every recommendation it reports, and so are the
//! licensed Amazon EC2 instances
//! ([`ObservedLicensedInstance`]), from which `GetLicenseRecommendations` DERIVES every
//! license recommendation it reports.
```
What they actually are — src/state/licenses.rs:529-534 and :546:
```
/// The licensed Amazon EC2 instances this emulator observes, generated once when the store
/// is created.
///
/// The emulator watches no real workload, so WHICH instances run a commercial software
/// license, and what their metric source reports, is a fixed observation rather than
/// something derived from traffic.
...
pub(super) fn observed_licensed_instances() -> Vec<ObservedLicensedInstance> {
```
with the first hardcoded row at licenses.rs:584-595:
```
        instance(
            "i-0a1b2c3d4e5f70001",
            "r5.4xlarge",
            16,
            LICENSE_EDITION_ENTERPRISE,
            LICENSE_MODEL_LICENSE_INCLUDED,
            ApplicationInsights::Reporting,
            Some("sql-reporting"),
            LICENSE_EDITION_STANDARD,
            93.0,
```
and the only path that fills the store — src/state.rs:4171-4174:
```
            licenses: observed_licensed_instances()
                .into_iter()
                .map(|license| (license.instance_id.clone(), license))
                .collect(),
```
The reader serves exactly that store — src/ops/get_license_recommendations.rs:323-327:
```
        let observed: Vec<(&crate::state::ObservedLicensedInstance, String)> = guard
            .visible_licenses()
            .filter(|license| license.account_id == account_id)
            .map(|license| (license, license.instance_arn(&region)))
            .collect();
```
and the ARN it reports is an EC2 instance ARN — src/state/licenses.rs:194-207:
```
    /// This instance's ARN in `region`: "arn:aws:ec2:region:aws_account_id:instance/
    /// instance-id" (`GetLicenseRecommendations$resourceArns`).
...
        ::engine::emulator_arn("ec2", region, &self.arn_resource())
```
The sibling analysis of the SAME resource kind, which does read the owning service's store — src/state/ec2_inventory.rs:215-234:
```
    let (Some(inventory), Some(observations)) = (
        ec2::state::service_state(engine),
        cloudwatch::state::service_state(engine),
    ) else {
        return Vec::new();
    };
    // Pass one, under the Amazon EC2 store's lock alone: the instances of this Region and what
    // each of them runs. The lock is released before the metric store is read.
    let candidates = analysed_candidates(&inventory.lock(), region);
```
and which already carries the licence signal off that live record — src/state/ec2_inventory.rs:247-249:
```
    /// Whether the hour of this instance carries a Windows licence premium
    /// ([`windows_licence`]), which is the basis a candidate type's hour is priced on too.
    windows_licence: bool,
```
Test coverage: tests/all/license_recommendations.rs and tests/all/license_recommendations_export.rs assert the five hardcoded rows (findings, editions, license names) and never create an EC2 instance, so nothing pins the synthetic identities themselves; the crate's own cross-surface suites (tests/all/unanalysed_resources_are_empty_results.rs) never cross a license ARN with the EC2 instance reader.

## Steps to Reproduce

1. Boot the emulator with Compute Optimizer, EC2 and CloudWatch mounted; UpdateEnrollmentStatus(status="Active") and wait out crate::state::ANALYSIS_DELAY.
2. Call GetLicenseRecommendations with no parameters: observe five recommendations naming arn:aws:ec2:<region>:<account>:instance/i-0a1b2c3d4e5f70001 … 70005.
3. Call EC2 DescribeInstances for those instance ids: none of them exists. Call GetEC2InstanceRecommendations: none of them is reported either, because that reader sweeps the live EC2 store (src/state/ec2_inventory.rs:224-234).
4. Run an EC2 instance of your own (any type/platform), publish CloudWatch utilization for it so GetEC2InstanceRecommendations reports it, then call GetLicenseRecommendations again: the answer is unchanged — the account's real instance can never appear, since src/state.rs:4171 is the only path that fills the license store and it takes a hardcoded list.
5. Call GetRecommendationSummaries: the License group's counts and savings are those of the five synthetic rows (projected at src/state.rs:4221 via ObservedLicensedInstance::to_analysed_resource).
