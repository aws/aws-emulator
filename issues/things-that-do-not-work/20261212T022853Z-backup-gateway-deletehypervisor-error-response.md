Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 8d7c7a536e873091c90beca5f31e94de03cf56f8

# state.rs says HypervisorNotFound/MissingResource::Hypervisor is the answer for EVERY operation that resolves a hypervisor, while StartVirtualMachinesMetadataSync resolves one and never constructs it

_Filed: 2026-12-12T02:28:53Z_
_Operation: DeleteHypervisor | Class: error-response_

> _Note: this issue was identified against the code base at commit `8d7c7a536e873091c90beca5f31e94de03cf56f8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service states its missing-hypervisor refusal in exactly one place (`crate::state::HYPERVISOR_NOT_FOUND` + `crate::state::MissingResource::Hypervisor`), and both of those declarations claim the class they cover is TOTAL: every operation of this service that resolves a hypervisor. `DeleteHypervisor`, `GetHypervisor`, `UpdateHypervisor`, `Get`/`PutHypervisorPropertyMappings`, `TestHypervisorConfiguration` and `AssociateGatewayToServer` all do reach the arm, so the sentence reads as a complete census of the class.

It is not complete. `StartVirtualMachinesMetadataSync` resolves a hypervisor ARN through the very shared gate (`crate::state::resolve_resource_arn` with `&[MintedResource::Hypervisor]`) and then resolves the record itself (`property_mappings_configured` looks the ARN up in the `hypervisors` map), yet it never constructs `MissingResource::Hypervisor` at all: `grep -n 'MissingResource' src/ops/start_virtual_machines_metadata_sync.rs` returns no match, and the modelled `ResourceNotFoundException` variant its error enum declares is never built. An ARN of this region that names no hypervisor takes `AccessDeniedException` / `MappingsNotConfigured` instead, which that handler's own `## Errors` census states outright ("this shape is not answered here").

The sibling constant `GATEWAY_NOT_FOUND` carries exactly the carve-out paragraph this one is missing: it names the one operation whose gateway ARN is a parameter of something being judged (`TestHypervisorConfiguration`) and says so, so "this is the answer of the operations that act on the gateway, not of every member that carries a gateway ARN". `HYPERVISOR_NOT_FOUND`'s doc and `MissingResource::Hypervisor`'s "By ARN" sentence carve out only two cases (a contradicted credential pair, and a record whose mappings are missing) and omit the metadata-sync precondition entirely.

The behaviour is correct today on both sides; what is wrong is the completeness claim in the one place a reader goes to learn which refusal an operation that resolves a hypervisor must answer. A maintainer adding a new hypervisor-resolving operation, or changing which refusal the sync answers, is told by `state.rs` that there is one answer for the whole class when the crate itself holds an exception.

## Evidence

The claim — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:303-312`:
```
/// It is `ResourceNotFoundException$ErrorCode` — "a description of which resource wasn't
/// found" (`smithy_query(query="shape",shape="ResourceNotFoundException")`) — for EVERY
/// operation of this service that resolves a hypervisor, including one whose own `errors`
/// list declares that shape nowhere: `AssociateGatewayToServer` models only `ConflictException`
...
/// and not an input-validation failure. So one condition is named one way AND carried by
/// one shape, rather than re-told per operation.
pub const HYPERVISOR_NOT_FOUND: &str = "HypervisorNotFound";
```

The same claim on the enum arm — `src/state.rs:3720-3724`:
```
    /// are routes to this arm. By ARN: every operation that resolves a `hypervisor/<id>` ARN
    /// in order to read, write or act on the record it names reaches this arm when the store
    /// holds none under it, and the tagging operations, which take any of this service's
    /// resources in one member, reach it through the kind their `ResourceARN` named
    /// ([`MintedResource::missing`]) — the same two ways [`Self::Gateway`] is reached.
```
and its only carve-outs, which do NOT mention the sync — `src/state.rs:3732-3737`:
```
    /// What a request states ABOUT a record the store does hold is never this arm: a stated
    /// credential pair that is none of that record's makes the whole request one this service
    /// will not act on ([`invalid_request_parameters`], ...) ... and a record that carries
    /// no property mappings is [`Self::PropertyMappings`] instead.
```

The carve-out the SIBLING constant does carry — `src/state.rs:327-331`:
```
/// An operation that resolves such an ARN as one PARAMETER of something the caller asked
/// this service to judge, rather than as the resource the call is about, refuses the whole
/// request instead ([`invalid_request_parameters`], stated at [`INVALID_PARAMETER`]) — so
/// this is the answer of the operations that act on the gateway, not of every member that
/// carries a gateway ARN.
pub const GATEWAY_NOT_FOUND: &str = "GatewayNotFound";
```

The other side — `src/ops/start_virtual_machines_metadata_sync.rs:101-104`:
```
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found. The only resource this operation resolves is the hypervisor, and an ARN
//!   of this region naming none takes the recorded permissions refusal above instead, so
//!   this shape is not answered here.
```
That it really does resolve a hypervisor through the shared gate — `src/ops/start_virtual_machines_metadata_sync.rs:214-219`:
```
        crate::state::resolve_resource_arn(
            &input.hypervisor_arn,
            &[crate::state::MintedResource::Hypervisor],
            ctx.parts(),
            StartVirtualMachinesMetadataSyncErrorModeled::ValidationException,
        )?;
```
and resolves the record itself, answering the precondition refusal for an ARN with no record — `:244-246`:
```
        if !store.property_mappings_configured(&input.hypervisor_arn) {
            return Err(mappings_not_configured());
        }
```
with `property_mappings_configured` reading the record map — `src/state.rs:2704-2708`:
```
    pub fn property_mappings_configured(&self, arn: &str) -> bool {
        self.hypervisors
            .get(arn)
            .is_some_and(|record| record.property_mappings.is_some())
    }
```

That the arm is never constructed there: `grep -n 'MissingResource|HYPERVISOR_NOT_FOUND|ResourceNotFoundException' src/ops/start_virtual_machines_metadata_sync.rs` matches only the doc line `:101` and the enum variant declaration `:127` (`ResourceNotFoundException(ResourceNotFoundException),`) — no construction.

A handler that DOES reach the arm, for contrast — `src/ops/delete_hypervisor.rs:179-183`:
```
        let Some(removed) = removed else {
            return Err(crate::state::MissingResource::Hypervisor.refusal(
                DeleteHypervisorErrorModeled::ResourceNotFoundException,
            ));
        };
```

Test coverage of the real sync answer, which the claim contradicts — `tests/all/metadata_sync_requires_property_mappings.rs:11-19`:
```
//! The rule under test: a metadata sync of a hypervisor's virtual machines requires that
//! hypervisor's property mappings to be CONFIGURED — a `HypervisorArn` this service holds
//! no mappings under is refused and nothing is written, with the modelled
//! `AccessDeniedException`, `ErrorCode` `MappingsNotConfigured` ...
//! The gate is asked
//! BEFORE any resource-existence lookup, so a record whose mappings were never put and an
//! ARN naming no record at all take the one answer and it reveals neither.
```
The missing-hypervisor side is covered by `tests/all/missing_hypervisor_is_named_two_ways.rs` and `tests/all/missing_resource_refusal_is_one_answer.rs`, neither of which drives `StartVirtualMachinesMetadataSync`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:303-312` and read the claim on `HYPERVISOR_NOT_FOUND`: the code is `ResourceNotFoundException$ErrorCode` "for EVERY operation of this service that resolves a hypervisor".
2. Read the same claim on the enum arm at `src/state.rs:3720-3724` ("every operation that resolves a `hypervisor/<id>` ARN in order to read, write or act on the record it names reaches this arm") and its only two carve-outs at `:3732-3737` (contradicted credentials; a record with no property mappings).
3. Run `grep -n 'MissingResource' src/ops/start_virtual_machines_metadata_sync.rs` — no match; `grep -n 'ResourceNotFoundException' ` on the same file matches only the doc line `:101` and the enum variant declaration `:127`, so the shape is declared and never constructed.
4. Confirm that handler does resolve a hypervisor: `src/ops/start_virtual_machines_metadata_sync.rs:214-219` calls `crate::state::resolve_resource_arn(.., &[MintedResource::Hypervisor], ..)`, and `:244-246` calls `property_mappings_configured`, which reads the `hypervisors` map (`src/state.rs:2704-2708`).
5. Read that handler's own `## Errors` census at `:101-104`: "an ARN of this region naming none takes the recorded permissions refusal above instead, so this shape is not answered here" — the direct contradiction of the state.rs sentence.
6. Compare with the sibling constant `GATEWAY_NOT_FOUND` at `src/state.rs:327-331`, which carries exactly the carve-out paragraph the hypervisor side lacks, naming the one operation of its class that answers something else.
