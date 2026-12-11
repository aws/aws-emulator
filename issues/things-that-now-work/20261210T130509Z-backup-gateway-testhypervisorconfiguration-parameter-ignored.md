Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: b2be9d813edd3dfb44eb81d3af2d5242aa50fb33

# The handler's reason for refusing a missing gateway as InvalidParameter rests on the credentials being part of the configuration tested, which the same file's module doc denies

_Filed: 2026-12-10T13:05:09Z_
_Operation: TestHypervisorConfiguration | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `b2be9d813edd3dfb44eb81d3af2d5242aa50fb33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TestHypervisorConfiguration` drops both of its credential members: the handler never reads `input.username` or `input.password`, and nothing in the store could resolve them (an import deliberately persists neither, `src/ops/import_hypervisor_configuration.rs:210-212`). That choice is stated and pinned, so the behaviour is not what is wrong here.

What is wrong is that the SAME FILE gives two incompatible accounts of it, and the one that is wrong is load-bearing. The module doc says the credentials are not part of what the operation judges at all ("The hypervisor's `Username` and `Password` decide nothing and are not persisted"). The inline comment inside `handle` says the opposite — that the thing under test is "a CONFIGURATION — the gateway, the host and the credentials together" — and that sentence is the stated REASON for this operation's one behavioural departure from the rest of the service: it is why a `GatewayArn` naming no gateway is refused as an invalid REQUEST (`ValidationException` / `InvalidParameter`) instead of taking the service-wide missing-gateway answer (`MissingResource::Gateway`) that `get_gateway`, `delete_gateway`, `update_gateway_information`, `put_maintenance_start_time`, `get_bandwidth_rate_limit_schedule`, `put_bandwidth_rate_limit_schedule` and `disassociate_gateway_from_server` all give. `crate::state::MissingResource::Gateway`'s doc carves that exception out in the same terms ("An operation whose `GatewayArn` is one parameter of something it was asked to judge instead refuses the whole request").

So a maintainer who asks "why does this operation answer that condition differently?" is handed a premise the file's own doc, its own code and its own test suite all deny: the credentials are two of the three things the comment says are judged together, and they are judged not at all. The stale half is the inline comment, which should state the configuration this service actually tests — the gateway and the host, resolved out of the store — so that the `InvalidParameter` departure rests on a reason the file does not contradict. The behaviour, the responses and the pinned rows must not change.

## Evidence

The module doc, which says the credentials decide nothing — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/test_hypervisor_configuration.rs:21-26`:
```
//! The hypervisor's `Username` and `Password` decide nothing and are not persisted: they
//! are `@sensitive` credentials of the hypervisor, no record of this service holds a
//! hypervisor's credentials to resolve them against (see
//! [`crate::state::StoredHypervisor`]), and a credential a store does not hold cannot
//! leak out of one. Their modelled length and pattern are refused at the boundary before
//! this handler runs.
```

The inline comment inside `handle`, 200 lines later, which says they are part of what is judged — and uses that to justify the `InvalidParameter` departure — `src/ops/test_hypervisor_configuration.rs:224-236`:
```
        // What this operation is asked to do is test a CONFIGURATION — the gateway, the
        // host and the credentials together — so a `GatewayArn` that names no gateway
        // makes the request itself one this service will not act on rather than naming a
        // resource the caller asked to read: it is refused with the common
        // `ValidationException` and `crate::state::INVALID_PARAMETER` through the one
        // constructor for that condition (`crate::state::invalid_request_parameters`), not
        // through `crate::state::MissingResource`. ...
        if store.gateway(&input.gateway_arn).is_none() {
            return Err(crate::state::invalid_request_parameters(
                TestHypervisorConfigurationErrorModeled::ValidationException,
            ));
        }
```

The code under that comment: the whole `handle` body (`src/ops/test_hypervisor_configuration.rs:179-267`) reads `input.gateway_arn` and `input.host` and never `input.username` or `input.password` — the members the model declares and documents (`src/ops/test_hypervisor_configuration.rs:91-93`):
```
//! * `Password` (Password, len 1..100, pattern ^[ -~]+$) — The password for the hypervisor.
//! * `Username` (Username, len 1..100, pattern ^[ -\.0-\[\]-~]*[!-\.0-\[\]-~][
//!   -\.0-\[\]-~]*$) — The username for the hypervisor.
```

The service-wide rule the comment's premise is used to depart from — `src/state.rs:3556-3563`:
```
    /// Named directly by every operation that resolves a gateway in order to read, write or
    /// act on it; ... An operation whose `GatewayArn` is one parameter of
    /// something it was asked to judge instead refuses the whole request
    /// ([`invalid_request_parameters`]), so it never reaches this arm — the reason is
    /// written out at [`INVALID_PARAMETER`].
    Gateway,
```

The test suite that pins the behaviour (so the code is not the half to change) — `tests/all/hypervisor_configuration_test.rs:10-17`:
```
//! The rule under test: the test is answered from the records this service holds — it
//! passes with an empty 200 when the `GatewayArn` names a gateway in the store AND the
//! `Host` is one the store holds a hypervisor configuration for, it refuses a gateway the
//! store does not hold as an invalid REQUEST (`ValidationException` / `InvalidParameter`),
//! ...
//! credentials decide nothing, the gateway's own association decides nothing, and the test
//! writes nothing, so the store is byte-for-byte what it was before every call.
```
driven over a credential table at `tests/all/hypervisor_configuration_test.rs:141-143, 225-230` (`("no credentials at all", None)` and rows at each published bound), and the import that persists neither credential — `src/ops/import_hypervisor_configuration.rs:210-212`:
```
        // `Username` and `Password` are `@sensitive` credentials no response member
        // carries, so they are not persisted: nothing in this service reads them, and a
        // credential a store does not hold cannot leak out of one.
```

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/test_hypervisor_configuration.rs:21-26` and read the module doc: "The hypervisor's `Username` and `Password` decide nothing and are not persisted".
2. Read the inline comment in the same file at `:224-226`: "What this operation is asked to do is test a CONFIGURATION — the gateway, the host and the credentials together".
3. Read the whole `handle` body at `:179-267` and `grep -n "username\|password" src/ops/test_hypervisor_configuration.rs`: neither member is read anywhere in it — only `input.gateway_arn` and `input.host` are.
4. Note that the sentence at `:224-226` is the stated reason for this operation refusing a missing gateway with `crate::state::invalid_request_parameters` (`:232-236`) instead of the `MissingResource::Gateway` answer the seven other gateway operations give — the exception `src/state.rs:3556-3563` carves out in the same "one parameter of something it was asked to judge" terms.
5. Confirm the code side is pinned, so the comment is the stale half: `tests/all/hypervisor_configuration_test.rs:10-17` states the rule ("credentials decide nothing") and `:141-143, 225-230` drive it over absent credentials and both published bounds; `src/ops/import_hypervisor_configuration.rs:210-212` shows no record holds a credential to compare against.
6. Conclude the inline comment should name the configuration this service really tests (the gateway and the host, resolved out of the store), so the `InvalidParameter` departure rests on a premise the same file does not deny, with no response and no pinned row changed.
