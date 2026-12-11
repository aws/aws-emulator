Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: 02ce83c9892f4b0a087af52814f5b2d8b2f58451

# A MultiAvailabilityZone create is refused unless it carries the PolicyDetails structure the model says such a policy cannot use

_Filed: 2026-12-08T18:46:10Z_
_Operation: CreateLifecyclePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `02ce83c9892f4b0a087af52814f5b2d8b2f58451`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateLifecyclePolicyRequest$PolicyDetails` carries ONE `important` block with TWO sentences. The crate implements the first ("If you create a default policy, you can specify the request parameters either in the request body, or in the PolicyDetails request structure, but not both") verbatim and in several places, and never reads the second: "If you create a MultiAvailabilityZone policy, specify the request parameters in the request body. You can't use the PolicyDetails request structure."

The result is wrong in BOTH directions for the one policy class the model declares:

(a) THE DOCUMENTED FORM IS REFUSED. For a request stating `PolicyClass: MULTI_AVAILABILITY_ZONE_POLICY`, `is_default` is false (`create_lifecycle_policy.rs:235-237`, because a MultiAvailabilityZone policy is not a default policy), so a request that states its parameters in the request body and carries NO `PolicyDetails` falls into the `None` arm at `create_lifecycle_policy.rs:399-404` and is answered HTTP 400 `InvalidRequestException` with `Message` "The following required parameter(s) are missing: {PolicyDetails}" and `RequiredParameters: ["PolicyDetails"]` (`state.rs:2615-2617` -> `state.rs:1562-1574`). The only form the model documents for creating a MultiAvailabilityZone policy therefore cannot succeed at all.

(b) THE FORBIDDEN FORM IS ACCEPTED, AND REQUIRED. A MultiAvailabilityZone request is classified `PolicyKind::Custom` (`create_lifecycle_policy.rs:366-374`), so `omitted_configuration_members` requires its `PolicyDetails` to state a custom policy's `ResourceTypes`, `TargetTags` and `Schedules` (`state.rs:2555-2566`); and the crate goes further, treating the structure as one of two LEGAL places for such a policy's `CrossRegionCopyConfiguration` (`create_lifecycle_policy.rs:265-272`, `state/policy_class_configuration.rs:20-25`), with a "but not both" refusal built for that pair. So a MultiAvailabilityZone policy is stored and read back carrying the very structure the model rules out.

The gap is scoped to this operation: `UpdateLifecyclePolicyRequest$PolicyDetails` carries no such sentence (its doc is "The configuration of the lifecycle policy. You cannot update the policy type or the resource type").

NOTE FOR A FIXER: several existing rows pin the forbidden form as accepted and will have to be revised with the rule - `tests/all/policy_class.rs:502-556` (the row "stated inside PolicyDetails"), `tests/all/policy_language_kinds.rs:349-390` (three MultiAvailabilityZone rows, each carrying `snapshot_details`), `tests/all/default_policy_and_class_are_exclusive.rs:713-729`, `tests/all/either_place_configuration_one_mapping.rs:456`, `tests/all/configuration_member_own_sentence_admission.rs:443-567`. No existing row sends a body-only MultiAvailabilityZone create, so symptom (a) is pinned by nothing.

## Evidence

MODEL (the sentence the handler does the opposite of) - `smithy_query(query="doc", shape="CreateLifecyclePolicyRequest", member="PolicyDetails")`:
"The configuration details of the lifecycle policy.
  If you create a default policy, you can specify the request parameters either in the request body, or in the PolicyDetails request structure, but not both.
  If you create a MultiAvailabilityZone policy, specify the request parameters in the request body. You can't use the PolicyDetails request structure."

THE CRATE READS ONLY THE FIRST SENTENCE OF THAT BLOCK - services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:239-247:
```
        // The two cross-member rules the `[Default policies only]` parameters
        // follow, composed where the member list they read lives: the one
        // `CreateLifecyclePolicy` documents and the model cannot express — "If
        // you create a default policy, you can specify the request parameters
        // either in the request body, or in the PolicyDetails request structure,
        // but not both" — and, for a request that is not creating a default
        // policy, that it may state none of those members anywhere.
```
(the handler's own clipped doc header stops at exactly that sentence: create_lifecycle_policy.rs:97-99 "`PolicyDetails` (PolicyDetails) — The configuration details of the lifecycle policy. If you create a default policy, you can specify the request parameters either in the request body, or in the PolicyDetails request structure, but not both." — the MultiAvailabilityZone paragraph is absent from the rendered header.)

SYMPTOM (a), the refusal of the documented form - services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:235-237:
```
        let is_default = !multi_availability_zone
            && (input.default_policy.is_some()
                || states_simplified_policy_language(input.policy_details.as_ref()));
```
and services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:389-405:
```
        let omitted = match input.policy_details.as_ref() {
            Some(details) => crate::state::omitted_configuration_members(details, kind),
            ...
            None if is_default => {
                crate::state::omitted_default_policy_members(default_policy_kind.as_deref())
            }
            None => {
                return Err(CreateLifecyclePolicyErrorModeled::InvalidRequestException(
                    crate::state::no_policy_configuration(),
                )
                .into())
            }
        };
```
with services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2615-2617:
```
pub fn no_policy_configuration() -> InvalidRequestException {
    required_parameters_missing(vec![POLICY_DETAILS_MEMBER.to_string()])
}
```
and the wording it carries, services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1562-1566: `"The following required parameter(s) are missing: {{{}}}"`.

SYMPTOM (b), the forbidden form treated as legal - services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:265-272:
```
        // And the member of that same set the model gives to a
        // MultiAvailabilityZone policy alone: `CrossRegionCopyConfiguration` is
        // "[MultiAvailabilityZone policies only]", so a request creating a
        // policy of any other kind may state it nowhere, and one creating a
        // MultiAvailabilityZone policy states it in the request body or inside
        // `PolicyDetails` but not both.
```
and services/service-com-amazonaws-dlm-dlm-20180112/src/state/policy_class_configuration.rs:21-25:
```
//! and the member is declared BOTH at the request-body level and inside
//! `PolicyDetails`, so one request states it in one place or the other — "either
//! in the request body, or in the PolicyDetails request structure, but not both"
//! — and the record keeps the one copy
```
plus the completeness rule that forces the structure on such a policy, services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:366-374 (`PolicyKind::Custom { multi_availability_zone }`) and services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2561-2565:
```
        vec![
            ("ResourceTypes", details.resource_types.is_some()),
            ("TargetTags", details.target_tags.is_some()),
            (SCHEDULES_MEMBER, details.schedules.is_some()),
        ]
```

TEST COVERAGE - the forbidden form is pinned as accepted at tests/all/policy_class.rs:502-556 ("RULE — `CrossRegionCopyConfiguration` ... stated in the request body or inside `PolicyDetails`", row "stated inside PolicyDetails, daily copies to three Regions" at :526-542 asserting HTTP 200 and the read-back), tests/all/policy_language_kinds.rs:349-390 and tests/all/default_policy_and_class_are_exclusive.rs:713-729; NO test sends a MultiAvailabilityZone create without `PolicyDetails`, so the 400 of symptom (a) is pinned by nothing.

## Steps to Reproduce

1. Symptom (a) — the documented form: POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "maz body only", "State": "ENABLED", "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY", "CrossRegionCopyConfiguration": {"CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"}, "Destinations": [{"TargetRegion": "us-west-2"}]}} — i.e. the request parameters in the request body and no PolicyDetails, which is what CreateLifecyclePolicyRequest$PolicyDetails documents for this class
2. Observe HTTP 400 InvalidRequestException with Message "The following required parameter(s) are missing: {PolicyDetails}" and RequiredParameters ["PolicyDetails"], and GET /policies reporting no policy — so no MultiAvailabilityZone policy can be created in the documented form
3. Symptom (b) — the forbidden form: POST the same request with "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "tier", "Value": "prod"}], "Schedules": [{"CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 3}}]} added
4. Observe HTTP 200 and a PolicyId; GET /policies/{PolicyId} reports the whole PolicyDetails structure back, although the model says "You can't use the PolicyDetails request structure" for this class
5. Symptom (b), second form: POST the same request moving CrossRegionCopyConfiguration INSIDE PolicyDetails — observe HTTP 200 as well (tests/all/policy_class.rs:526 pins this row), so the structure is treated as a legal second place for a MultiAvailabilityZone policy's parameters
