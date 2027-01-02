Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 077c3c83af23954b5857d5a6ec019a6bd05f02b5

# state.rs's "Policies attached to a resource" census names ONE of the two resource-policy reads, while the same paragraph cites the resolver only the other one uses

_Filed: 2026-12-28T20:46:37Z_
_Operation: GetResourcePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `077c3c83af23954b5857d5a6ec019a6bd05f02b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs`'s header section "Policies attached to a resource" is where this crate states that a team's `Policies` references ARE the policies attached to that team, so that the resource-policy reads answer from the team record rather than from a second copy. It glosses who those reads are: "so the resource-policy reads (`GetResourcePolicy`) answer from the same records rather than from a second copy".

There are two resource-policy reads, not one. `ListResourcePolicies` answers from the very same records, through `resource_policies` — which the same paragraph goes on to cite three lines later, beside the singular `resource_policy` that only `GetResourcePolicy` uses — and the paragraph itself switches to the plural ("the [`ResourcePolicy`] those reads report"). `ListResourcePolicies`' own header states the pair outright: "each resolved through the policy catalog by the same resolver `GetResourcePolicy` uses, so the two reads cannot disagree".

Nothing behavioural follows: both reads really do resolve through `attached_resource_policy`, which is the property the census exists to state. The defect is that the one service-level statement of the rule names half the operations it governs, while the links under it and the sibling handler name both — so a maintainer reading the census to learn which reads must not grow a second copy of the attachment list is told about one of them.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:10-22`:
```
//! # Policies attached to a resource
//!
//! A team's `Policies` references are also the POLICIES ATTACHED to that team as a
//! resource, so the resource-policy reads (`GetResourcePolicy`) answer from the same
//! records rather than from a second copy, and resolve each reference through the
//! catalog below so that every member they report is the policy record's own:
//! [`ComAmazonawsMpaAwsfluffycoreserviceState::attached_resource_policy`] turns one
//! attached `QualifiedPolicyArn` into the [`ResourcePolicy`] those reads report
//! ([`parse_policy_version_arn`] reading the ARN back, `$DEFAULT` resolving to the
//! policy's current default version), and
//! [`ComAmazonawsMpaAwsfluffycoreserviceState::resource_policies`] /
//! [`ComAmazonawsMpaAwsfluffycoreserviceState::resource_policy`] resolve them for a
//! resource ARN.
```

The other side, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_resource_policies.rs:5-8`:
```
//! Reports the policies attached to the resource `ResourceArn` names, out of this
//! service's store — for an approval team, the `Policies` its record holds, in
//! attachment order, each resolved through the policy catalog by the same resolver
//! `GetResourcePolicy` uses, so the two reads cannot disagree.
```

and the code that bears it out — the plural resolver the census links but does not attribute, `src/ops/list_resource_policies.rs:234`:
```
        let Some(attached) = state.resource_policies(&input.resource_arn) else {
```
against `src/ops/get_resource_policy.rs:249-250`:
```
        let Some(policy) =
            state.resource_policy(&input.resource_arn, &input.policy_name, policy_type)
```
both of which reach the team's `Policies` through `src/state.rs:4051`:
```
                .filter_map(|attached| self.attached_resource_policy(resource_arn, attached))
```

Test coverage the fix must leave untouched: `tests/all/resource_policies.rs` and `tests/all/resource_arn_reads.rs` pin both reads against the same attachment list; a documentation correction changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:12-14`: the census glosses "the resource-policy reads" as `(GetResourcePolicy)`.
2. Read on to `state.rs:17-22` in the same paragraph: it says "the [`ResourcePolicy`] those reads report" (plural) and links `resource_policies` — the resolver only `ListResourcePolicies` calls (`src/ops/list_resource_policies.rs:234`) — beside `resource_policy`, the one `GetResourcePolicy` calls (`src/ops/get_resource_policy.rs:249`).
3. Read `src/ops/list_resource_policies.rs:5-8`: the sibling header states there are "the two reads", resolved by the same resolver.
4. Conclude the service-level census names one of the two resource-policy reads it governs.
