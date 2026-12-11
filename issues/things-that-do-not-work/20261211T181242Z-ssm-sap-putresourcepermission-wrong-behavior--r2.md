Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 0d830f4d733ed517037ddefb138e35295c89cbeb

# The state module's own invariant says a grant target is resolved like a tagging call's ARN, while all three permission handlers (and the tests) resolve it strictly narrower

_Filed: 2026-12-11T18:12:42Z_
_Operation: PutResourcePermission | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0d830f4d733ed517037ddefb138e35295c89cbeb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs`'s module header states the crate-wide rule for resource permissions: the target of a grant "is a resource this Region holds ([`RegionState::holds_resource`], the same resolution the tagging calls run)". No handler implements that rule. `PutResourcePermission`, `GetResourcePermission` and `DeleteResourcePermission` all gate on `RegionState::holds_database`, whose own doc says it is "Narrower than [`Self::holds_resource`] on purpose" and that "an application's own ARN or a component's resolves nothing here even though this Region holds that resource". So the two halves of the crate's own text disagree about which ARNs a grant may name: the header says any resource of the registration (which is what `TagResource`/`UntagResource`/`ListTagsForResource` really accept, through `holds_resource`), the resolver and the handlers say SAP HANA databases only.

The narrow rule is the correct, deliberate one: it is what the three handlers implement, what `crate::state::invalid_database_arn` words, and what the suite pins (a component ARN is refused by the permission calls while the very same ARN is still a tagging resource). The defect is the stale sentence in the state module header, which a reader of this crate's stated invariants would take as licence to widen the permission gate back to `holds_resource` — exactly reversing the rule two already-fixed issues introduced ("PutResourcePermission grants RESTORE on ARNs that name nothing" and "PutResourcePermission stores a grant for an ARN the crate itself reports as nonexistent").

Fix by restating the header sentence as the database-scoped rule the handlers apply (pointing at `RegionState::holds_database`) and saying that this is where the permission calls deliberately differ from the tagging calls. No handler, no response and no test may change.

## Evidence

The crate-wide rule the module header states — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:147-150:
```
//! writes a policy document of its own. The target of a
//! grant is a resource this Region holds ([`RegionState::holds_resource`], the same
//! resolution the tagging calls run), so the policy a read reports always belongs to a
//! resource some registration brought into being, and the grants go when it does.
```

What the resolver the handlers actually call says about itself — src/state.rs:2567-2583:
```
    /// Whether `arn` names a SAP HANA DATABASE this Region holds.
    ///
    /// Narrower than [`Self::holds_resource`] on purpose: the resource-permission calls
    /// are database-scoped, so the ARN they take has to name one of the databases the
    /// registrations of this Region named ([`Self::resolve_database`], ...) —
    /// an application's own ARN or a component's
    /// resolves nothing here even though this Region holds that resource.
    pub fn holds_database(&self, region: &str, arn: &str) -> bool {
```

The grant handler — src/ops/put_resource_permission.rs:204-215 (and the same gate at src/ops/get_resource_permission.rs:172 and src/ops/delete_resource_permission.rs:196-199):
```
        if !state
            .region(&region)
            .holds_database(&region, &input.resource_arn)
        {
            return Err(PutResourcePermissionErrorModeled::ValidationException(
                crate::state::invalid_database_arn(
                    Some(RESOURCE_ARN_MEMBER),
                    &input.resource_arn,
                ),
            )
            .into());
        }
```

The tagging calls, which the header claims use the SAME resolution, really do use `holds_resource` — src/ops/tag_resource.rs:190-197:
```
        // Resolved through [`crate::state::RegionState::holds_resource`], the one
        // place this service decides what an ARN names, so `TagResource` and
        // `ListTagsForResource` cannot disagree about it. ...
        if !state
            .region(&region)
            .holds_resource(&region, &input.resource_arn)
```

Test coverage pins the narrow rule, i.e. the header is the wrong half — tests/all/component_arn_resolution.rs:495-528:
```
        let granted = emulator.send("/put-resource-permission", json!({..."ResourceArn": item.arn...})).await;
        assert_invalid_database_arn(&granted, Some(RESOURCE_ARN_MEMBER), &item.arn, ...);
        ...
        // The component itself still resolves for the calls it IS a resource of: the
        // refusal is about the kind of ARN the permission calls take, not about the
        // component having stopped existing.
        let held = tags_held(&emulator, &label, &item.arn).await;
```
Also tests/all/resource_permissions.rs:691-698 and tests/all/validation_refusal_wording.rs:206-225 assert the invalid-database-ARN refusal for the three permission calls, so the implemented behaviour is fixed by tests and only the header sentence can move.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:147-150: the module header states that a grant's target is resolved by `RegionState::holds_resource`, "the same resolution the tagging calls run".
2. Grep the crate for the resolver the permission handlers call: `grep -n 'holds_resource\|holds_database' src/ops/*.rs` — tag_resource.rs:196, untag_resource.rs:200 and list_tags_for_resource.rs:184 call `holds_resource`; put_resource_permission.rs:206, get_resource_permission.rs:172 and delete_resource_permission.rs:198 call `holds_database`.
3. Read src/state.rs:2567-2583: `holds_database` documents itself as "Narrower than [`Self::holds_resource`] on purpose", where "an application's own ARN or a component's resolves nothing here even though this Region holds that resource".
4. Read tests/all/component_arn_resolution.rs:495-528: the same component ARN is refused by PutResourcePermission/GetResourcePermission as an invalid database ARN while remaining a resource the tagging calls resolve — so the header's claim that the two share one resolution is false, and the header is the half to correct.
