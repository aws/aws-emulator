Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: c707220623ab0ebda5db9184667100ea86ff6a4e

# The missing-resource census in missing_resource_refusal_has_one_constructor.rs asserts it drives "every operation that resolves a resource by ARN" but counts 18 of the 20 this service has (StartVirtualMachinesMetadataSync and TestHypervisorConfiguration are absent from the count)

_Filed: 2026-12-08T01:06:33Z_
_Operation: StartVirtualMachinesMetadataSync | Class: error-response_

> _Note: this issue was identified against the code base at commit `c707220623ab0ebda5db9184667100ea86ff6a4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service answers a well-formed ARN it holds no record under from ONE place (`crate::state::MissingResource::refusal`), and `tests/all/missing_resource_refusal_has_one_constructor.rs` is the suite that holds every handler to that one answer. It closes with a NUMERIC census: it collects each operation it drove into an `exercised` set and asserts the set has exactly 18 members, under the comment "every operation of this service that resolves a resource is driven above" and with the failure message "every operation that resolves a resource by ARN must be driven".

The count is not that class. The four groups the test drives name 18 operations (9 gateway-resolving + 5 hypervisor-resolving + `GetVirtualMachine` + 3 tagging), while this service has 20 operations that resolve a resource by ARN through `crate::state::resolve_resource_arn` — the 19 single-ARN operations the crate's own complete census (`tests/all/regional_single_resource_scope.rs:145`, "Every operation of this service that resolves a single ARN.") enumerates, plus the two-ended `AssociateGatewayToServer`. The two that are missing from the count are:

* `StartVirtualMachinesMetadataSync` — it resolves a `HypervisorArn` through the shared gate and then resolves the record itself, but it appears NOWHERE in the file (`grep StartVirtualMachinesMetadataSync` on it returns no match). It is the one operation of this class whose answer for an ARN naming no record is deliberately NOT the shared constructor (it answers `AccessDeniedException` / `MappingsNotConfigured` first), which is exactly the fact the census sentence hides: a reader cannot tell from the sentence whether the operation is absent because it was forgotten or because it is out of class.
* `TestHypervisorConfiguration` — it DOES reach the shared constructor (`MissingResource::Hypervisor`, via its `Host` member), and the file drives it, but only in the separate `a_hypervisor_named_by_host_takes_the_same_refusal` test, which never touches `exercised`. So the hard-coded 18 is not "every operation" even counting the ones the file exercises.

The behaviour under test is correct today; what is wrong is the completeness claim and the magic number under it. A maintainer who adds a twenty-first ARN-resolving operation, or who changes which refusal `StartVirtualMachinesMetadataSync` answers, gets no signal from this suite, and the `18` reads as a census of a class it does not span. This is the third census in this crate whose sentence overstates its table (see the two already-filed ones for `single_arn_scope_has_one_gate.rs` and `region_scope_is_an_arn_validation_fault.rs` / `region_scope_refusal_is_the_operations_own.rs`); the fix is to state what the table really spans — the operations that answer the shared missing-resource refusal — and to say why the two others are not in it.

## Evidence

The claim and the number under it — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/missing_resource_refusal_has_one_constructor.rs:446-452`:
```
    // The census: every operation of this service that resolves a resource is driven above,
    // so the shared refusal is exercised through each of them and not through a sample.
    assert_eq!(
        exercised.len(),
        18,
        "every operation that resolves a resource by ARN must be driven, got {exercised:?}"
    );
```

The same file's module doc stating the narrower truth — `:10-14`:
```
//! The behaviour is not new: the branch used to be written out once per handler, and this
//! suite is what holds the handlers to one answer now that the branch is constructed in one
//! place. It drives EVERY operation that had a copy of it — one per handler file that
//! resolved a resource — ...
```

What the 18 are: `gateway_resolving_requests` (`:154-178`) names `GetGateway`, `DeleteGateway`, `UpdateGatewayInformation`, `UpdateGatewaySoftwareNow`, `PutMaintenanceStartTime`, `PutBandwidthRateLimitSchedule`, `GetBandwidthRateLimitSchedule`, `DisassociateGatewayFromServer`, `AssociateGatewayToServer`; `hypervisor_resolving_requests` (`:182-211`) names `GetHypervisor`, `UpdateHypervisor`, `DeleteHypervisor`, `GetHypervisorPropertyMappings`, `PutHypervisorPropertyMappings`; `GetVirtualMachine` at `:367`; `tagging_requests` (`:219-231`) names `TagResource`, `ListTagsForResource`, `UntagResource`. `exercised.insert(operation)` is reached only from that loop (`:397`).

That `StartVirtualMachinesMetadataSync` really is of the class and really is absent: `grep -n 'StartVirtualMachinesMetadataSync' tests/all/missing_resource_refusal_has_one_constructor.rs` returns no match, while `src/ops/start_virtual_machines_metadata_sync.rs:214-219` resolves its single ARN through the very gate the census is about:
```
        crate::state::resolve_resource_arn(
            &input.hypervisor_arn,
            &[crate::state::MintedResource::Hypervisor],
            ctx.parts(),
            StartVirtualMachinesMetadataSyncErrorModeled::ValidationException,
        )?;
```

That `TestHypervisorConfiguration` reaches the shared constructor yet is not in `exercised`: `src/ops/test_hypervisor_configuration.rs:253-255`:
```
            return Err(crate::state::MissingResource::Hypervisor.refusal(
                TestHypervisorConfigurationErrorModeled::ResourceNotFoundException,
            ));
```
and it is driven only by the second test (`tests/all/missing_resource_refusal_has_one_constructor.rs:475-525`, `a_hypervisor_named_by_host_takes_the_same_refusal`), which never inserts into `exercised`.

The crate's own COMPLETE census of the class, carrying the same kind of sentence — `tests/all/regional_single_resource_scope.rs:145`:
```
/// Every operation of this service that resolves a single ARN.
```
whose rows include `TestHypervisorConfiguration` (`:199`) and `StartVirtualMachinesMetadataSync` (`:251`).

The rule all of these are censuses of, stated once in the store — `src/state.rs:3646-3647`:
```
/// How EVERY operation of this service refuses an `arn` that does not identify a resource
/// of one of `kinds` at THIS endpoint, and the kind it names where it does.
```

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/missing_resource_refusal_has_one_constructor.rs:446-452` and read the census comment ("every operation of this service that resolves a resource is driven above") and the assertion `assert_eq!(exercised.len(), 18, "every operation that resolves a resource by ARN must be driven, ...")`.
2. List what feeds `exercised`: the four `Group`s built at `:353-374` from `gateway_resolving_requests` (`:154-178`, 9 operations), `hypervisor_resolving_requests` (`:182-211`, 5 operations), `GetVirtualMachine` (`:367`) and `tagging_requests` (`:219-231`, 3 operations) — 18 operations, inserted at `:397`.
3. Run `grep -n 'StartVirtualMachinesMetadataSync' tests/all/missing_resource_refusal_has_one_constructor.rs` — no match anywhere in the file.
4. Run `grep -n 'TestHypervisorConfiguration' tests/all/missing_resource_refusal_has_one_constructor.rs` — it appears only at `:458`, `:489`, `:496`, `:511`, all inside `a_hypervisor_named_by_host_takes_the_same_refusal` (`:475-525`), which never inserts into `exercised`.
5. Confirm both omitted operations resolve a resource by ARN through the gate the census is about: `src/ops/start_virtual_machines_metadata_sync.rs:214-219` and `src/ops/test_hypervisor_configuration.rs:194-199` both call `crate::state::resolve_resource_arn(..)`, documented at `src/state.rs:3646-3647` as how EVERY operation of this service refuses such an ARN.
6. Compare with the complete census carrying the same sentence — `tests/all/regional_single_resource_scope.rs:145` with rows at `:199` (`TestHypervisorConfiguration`) and `:251` (`StartVirtualMachinesMetadataSync`) — and conclude the `18` spans 18 of the 20 ARN-resolving operations while its message claims all of them.
