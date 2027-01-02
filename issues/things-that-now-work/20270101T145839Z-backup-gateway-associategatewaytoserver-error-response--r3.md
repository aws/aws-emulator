Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: f68823a11f94930708da638394237625560f5d68

# AssociateGatewayToServer (and its disassociate twin) state that EVERY operation of this service refuses a record-less ARN as a missing resource "not a malformed request", the scope both not-found codes in state.rs explicitly disclaim

_Filed: 2027-01-01T14:58:39Z_
_Operation: AssociateGatewayToServer | Class: error-response_

> _Note: this issue was identified against the code base at commit `f68823a11f94930708da638394237625560f5d68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps the missing-resource refusal in ONE place (`crate::state::MissingResource` / `GATEWAY_NOT_FOUND` / `HYPERVISOR_NOT_FOUND`), and BOTH of those codes now carry an explicit carve-out: the refusal is the answer of the operations the record is the SUBJECT of, and several operations answer a record-less ARN a different way on purpose — `GetGateway`, `UpdateGatewaySoftwareNow` and `TestHypervisorConfiguration` refuse the whole REQUEST (`ValidationException` / `ErrorCode` `InvalidParameter`, via `crate::state::invalid_request_parameters`), while `StartVirtualMachinesMetadataSync` and `ListVirtualMachines` answer it nowhere.

`associate_gateway_to_server.rs` states the unqualified opposite twice. Its handler says an ARN naming no record is "the same condition every other operation of this service refuses for an ARN it holds nothing under: a missing resource, not a malformed request" — but three operations of this service refuse exactly that condition as precisely a malformed request. Its `missing_resource` helper doc says this operation "cannot word the condition differently from the ones that resolve the same ARNs on their own" — but `GetGateway` resolves the same `GatewayArn` on its own and words it as `InvalidParameter`. The same unqualified sentence survives in `disassociate_gateway_from_server.rs`: a record-less gateway is "refused the way every other operation of this service refuses an ARN it holds no record under".

Nothing about the wire behaviour is wrong: both association operations answer `GatewayNotFound`/`HypervisorNotFound` correctly, and the carved-out operations answer `InvalidParameter` correctly (pinned on both sides by `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs`). What is wrong is that a handler comment is the contract a maintainer reads for "which refusal must an operation that resolves one of these ARNs answer?", and these two copies state a service-wide scope the single source they point at disclaims — the same defect that was already corrected for the census copies in `put_maintenance_start_time.rs` (which now names the operations that report the resource missing and excludes "the three of which `INVALID_PARAMETER` names") and in `put_hypervisor_property_mappings.rs` ("AS THE SUBJECT of the call"). The fix is to qualify the two sentences the way those censuses already are, leaving every response and every existing test unchanged.

## Evidence

The single source, carrying the carve-out — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:372-380`:
```
/// WHICH operations those are is a recorded fact per operation, not a property of the
/// member: a gateway ARN that resolves to nothing is refused with the answer AWS is recorded
/// giving THAT operation, and this service's two answers for it are this one and
/// [`invalid_request_parameters`] (stated at [`INVALID_PARAMETER`]), which names the request
/// invalid instead and says nothing about any resource. The second answer is what the
/// recordings show for `GetGateway` and `UpdateGatewaySoftwareNow`, and for the operation
/// whose gateway ARN is one PARAMETER of something the caller asked this service to judge
/// (`TestHypervisorConfiguration`, whose whole request is the configuration under test).
/// Every other operation that acts on the gateway an ARN names answers this one.
```
and for the other ARN this operation carries — `src/state.rs:344-348`:
```
/// Read that scope like [`GATEWAY_NOT_FOUND`]'s own: this is the answer of the operations
/// the record is the SUBJECT of, not of every member that carries a hypervisor ARN. An
/// operation that resolves such an ARN for something else settles that something else
/// first and never reaches the lookup, so it answers this nowhere. There are two:
```

Surviving total claim #1 — `src/ops/associate_gateway_to_server.rs:258-263`:
```
                // Either end naming no record is the same condition every other operation
                // of this service refuses for an ARN it holds nothing under: a missing
                // resource, not a malformed request. So the refusal is read off
                // `crate::state::MissingResource` here too — the status, the `ErrorCode`
                // naming WHICH end is missing, and the sentence — and this operation
                // carries it in the same modelled shape the rest of the service does.
```
and the same file's helper doc — `src/ops/associate_gateway_to_server.rs:170-173`:
```
/// the sentence — are read off [`crate::state::MissingResource`] and put together by
/// [`crate::state::MissingResource::refusal`], the one place this service chooses that
/// refusal, so this operation cannot word the condition differently from the ones that
/// resolve the same ARNs on their own.
```

Surviving total claim #2 — `src/ops/disassociate_gateway_from_server.rs:209-214`:
```
            // A gateway that was never created, or one already deleted, is simply absent
            // from the store — the `ResourceNotFoundException` this operation models,
            // refused the way every other operation of this service refuses an ARN it
            // holds no record under: the status, the `ErrorCode` and the sentence are all
            // read off `crate::state::MissingResource`, the one place this service chooses
            // that refusal, rather than composed here.
```

The operations that falsify both — `src/ops/get_gateway.rs:190-199` (same `GatewayArn`, resolved on its own, worded differently):
```
        let resolved = state.gateway(&input.gateway_arn);
        let Some(gateway) = resolved else {
            // The refusal is not composed here: AWS answers this read of an ARN it holds no
            // gateway under by refusing the REQUEST as carrying invalid parameters, so the
            // arm is routed to `crate::state::invalid_request_parameters`
            return Err(crate::state::invalid_request_parameters(
                GetGatewayErrorModeled::ValidationException,
            ));
```
`src/ops/update_gateway_software_now.rs:217-219`:
```
            return Err(crate::state::invalid_request_parameters(
                UpdateGatewaySoftwareNowErrorModeled::ValidationException,
            ));
```
`src/ops/test_hypervisor_configuration.rs:282-286`:
```
        if store.gateway(&input.gateway_arn).is_none() {
            return Err(crate::state::invalid_request_parameters(
                TestHypervisorConfigurationErrorModeled::ValidationException,
            ));
        }
```

The crate's own CORRECTED formulation of the identical sentence, already applied elsewhere — `src/ops/put_maintenance_start_time.rs:92-102`:
```
//!   this service chooses how it refuses an ARN it holds no record under, so this is the
//!   same answer — status, `ErrorCode` and sentence alike — every other operation of this
//!   service that REPORTS the gateway an ARN names as missing gives (`delete_gateway`,
//!   `update_gateway_information`, `associate_gateway_to_server`,
//!   `disassociate_gateway_from_server`, `put_bandwidth_rate_limit_schedule`,
//!   `get_bandwidth_rate_limit_schedule`, ... ), and not the answer of an operation whose
//!   recordings show the whole REQUEST refused for such an ARN instead, the three of which
//!   [`crate::state::INVALID_PARAMETER`] names.
```

Test coverage: `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs` pins BOTH answers over the wire (so the fix is doc-only and changes no response and no test); `tests/all/gateway_server_association.rs` and `tests/all/gateway_server_disassociation.rs` pin the two handlers' own refusals; `tests/all/error_census_states_what_the_handler_answers.rs` only checks that an entry says whether its OWN handler constructs a shape, so a cross-operation scope claim inside a comment is unchecked — which is why these two copies survived. Distinct from the open issue `20261226T153939Z-backup-gateway-getbandwidthratelimitschedule-error-response`, which enumerates only `get_bandwidth_rate_limit_schedule` and `put_bandwidth_rate_limit_schedule` (plus a `put_maintenance_start_time` sentence since corrected) and names neither association handler.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:372-380` and read the carve-out on `GATEWAY_NOT_FOUND`: a gateway ARN that resolves to nothing has TWO answers in this service, and `GetGateway`, `UpdateGatewaySoftwareNow` and `TestHypervisorConfiguration` take `invalid_request_parameters`, which "names the request invalid instead and says nothing about any resource".
2. Read `src/state.rs:344-348`: for a hypervisor ARN the code is "the answer of the operations the record is the SUBJECT of, not of every member that carries a hypervisor ARN", with two operations that answer it nowhere.
3. Open `src/ops/associate_gateway_to_server.rs:258-263` and read the unqualified claim: a record-less ARN is "the same condition every other operation of this service refuses ... a missing resource, not a malformed request".
4. Open `src/ops/associate_gateway_to_server.rs:170-173`: "this operation cannot word the condition differently from the ones that resolve the same ARNs on their own".
5. Open `src/ops/get_gateway.rs:190-199`: it resolves the same `GatewayArn` on its own and words a record-less one as `ValidationException`/`InvalidParameter` through `crate::state::invalid_request_parameters` — the opposite of both sentences above.
6. Open `src/ops/disassociate_gateway_from_server.rs:209-214` and read the same unqualified claim: "refused the way every other operation of this service refuses an ARN it holds no record under".
7. Run `grep -rn 'MissingResource' src/ops/get_gateway.rs src/ops/update_gateway_software_now.rs` — no match: the arm the two comments claim every operation answers is never constructed in those handlers.
8. Compare with `src/ops/put_maintenance_start_time.rs:92-102`, where the identical sentence is already qualified to the operations that REPORT the resource missing and explicitly excludes the three that do not.
