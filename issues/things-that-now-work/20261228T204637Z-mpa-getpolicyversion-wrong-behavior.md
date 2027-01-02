Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 077c3c83af23954b5857d5a6ec019a6bd05f02b5

# The policy-catalog field's census of its readers names ListPolicies and ListPolicyVersions "alike", while GetPolicyVersion, both resource-policy reads and the attach gate read the same map

_Filed: 2026-12-28T20:46:37Z_
_Operation: GetPolicyVersion | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `077c3c83af23954b5857d5a6ec019a6bd05f02b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsMpaAwsfluffycoreserviceState::policies` is the one map this service's published policy catalog lives in, and the field's own doc closes with an explicitly exhaustive census of who answers out of it: "every reader — `ListPolicies` and `ListPolicyVersions` alike — answers out of this one map".

That census names two readers; the crate has five. `GetPolicyVersion` resolves its answer out of the same map through `policy_version` -> `policy` -> `self.policies.get(arn)`; `GetResourcePolicy` and `ListResourcePolicies` resolve every attachment through `attached_resource_policy` -> `policy_version` -> the same map; and `CreateApprovalTeam`'s attach gate (`unattachable_policy_reference`) reads it to decide whether a `Policies` reference may be attached at all.

The same file contradicts the census 757 lines below it: `policy_version`'s own doc says "every reader of a qualified policy ARN — the resource-policy reads and `GetPolicyVersion` alike — resolves one through this one function", i.e. it names exactly the readers the field doc's census leaves out, and `get_policy_version.rs`'s header says this handler "only reads" the seeded catalog.

Nothing behavioural follows — every one of those readers really does answer out of the single map, which is the property the census exists to state. The defect is that the census is false as written: a maintainer who adds a catalog read (or changes how an entry is keyed) reads "every reader" as a two-item list and misses the three paths that also resolve through it.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3374-3381`:
```
    /// The policy catalog, keyed by each policy's ARN — the stable ordering
    /// `ListPolicies` pages over.
    ///
    /// Seeded by [`Default`] from [`seeded_policy_catalog`]: a policy is AWS's, so no
    /// operation in this model mints or removes one or one of its versions, and every
    /// reader — `ListPolicies` and `ListPolicyVersions` alike — answers out of this one
    /// map.
    pub policies: BTreeMap<String, CatalogPolicy>,
```

The other side, same file, `state.rs:4138-4140` — the resolver's own doc names the readers the census omits:
```
    /// The grammar is [`parse_policy_version_arn`]'s, so every reader of a qualified
    /// policy ARN — the resource-policy reads and `GetPolicyVersion` alike — resolves one
    /// through this one function and accepts exactly the ARNs the model's pattern fixes.
```
and the code that bears it out, `state.rs:4144-4152`:
```
    pub fn policy_version(&self, arn: &str) -> Option<(&CatalogPolicy, &CatalogPolicyVersion)> {
        let reference = parse_policy_version_arn(arn)?;
        let policy = self.policy(&reference.policy_arn)?;
```
with `state.rs:4100-4102`:
```
    pub fn policy(&self, arn: &str) -> Option<&CatalogPolicy> {
        self.policies.get(arn)
    }
```

The three omitted readers:
- `src/ops/get_policy_version.rs:209` — `let Some((policy, version)) = state.policy_version(&input.policy_version_arn) else {`, under a header that states at `get_policy_version.rs:4` "Reports ONE version of a catalog policy in [`crate::state`]";
- `src/ops/get_resource_policy.rs:249-250` — `state.resource_policy(&input.resource_arn, &input.policy_name, policy_type)`, and `src/ops/list_resource_policies.rs:234` — `state.resource_policies(&input.resource_arn)`, both of which reach the map through `state.rs:4086` `let (policy, version) = self.policy_version(attached_arn)?;`;
- `src/ops/create_approval_team.rs:432` — `if let Some(refusal) = state.unattachable_policy_reference(`, whose body is `state.rs:4126` `.find_map(|reference| match self.policy_version(reference) {`.

Test coverage the fix must leave untouched: `tests/all/policy_catalog.rs`, `tests/all/policy_versions.rs`, `tests/all/policy_version_detail.rs`, `tests/all/resource_policies.rs` and `tests/all/policy_attachment_status.rs` pin the answers of all five readers; a documentation correction changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3377-3380`: the `policies` field doc states that "every reader — `ListPolicies` and `ListPolicyVersions` alike — answers out of this one map".
2. Grep the crate for `policy_version(` and `self.policies`: `GetPolicyVersion` (`src/ops/get_policy_version.rs:209`), `GetResourcePolicy` (`src/ops/get_resource_policy.rs:249`), `ListResourcePolicies` (`src/ops/list_resource_policies.rs:234`) and `CreateApprovalTeam`'s attach gate (`src/ops/create_approval_team.rs:432`) all resolve through `state.rs:4144 policy_version` -> `state.rs:4100 policy` -> `self.policies.get(arn)`.
3. Read `state.rs:4138-4140`: the same file's resolver doc names "the resource-policy reads and `GetPolicyVersion` alike" as readers — the three the census above omits.
4. Conclude the field's census of its readers names two of five.
