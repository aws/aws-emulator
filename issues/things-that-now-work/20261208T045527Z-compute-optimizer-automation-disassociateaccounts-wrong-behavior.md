Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 066a5eff012d0acc091009740aae9ef8cd59d962

# DisassociateAccounts judges the organization-enrollment-configuration refusal AHEAD of the client-token ledger, so the retry of a SERVED disassociation is answered 400 instead of replayed

_Filed: 2026-12-08T04:55:27Z_
_Operation: DisassociateAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `066a5eff012d0acc091009740aae9ef8cd59d962`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Same defect as on the paired membership operation, in its own handler. The crate states that a gate which only governs PERFORMING a tokened call — including the standing "an organization enrollment configuration takes away" — is judged AFTER the client-token ledger, and that "Only the service-wide enrollment gate ... stands ahead of the ledger". `CreateAutomationRule` follows that order and its comment names it.

`DisassociateAccounts` evaluates `guard.account_a_configuration_applies_to(..)` before `guard.classify_token(..)`. So once a configuration comes to apply to an account that an already-served `DisassociateAccounts` named, the byte-identical retry of that served call is refused 400 `InvalidParameterValueException` instead of being replayed — and the handler's own `TokenOutcome::Replay` arm ("A retry of the same removal: the accounts already carry no association, so the answer is recomputed from the store and nothing is stored again") becomes unreachable in exactly the state a retry has to survive.

The pre-ledger placement is justified in the comment by "no client token is consumed", but as `CreateAutomationRule`'s comment records, only a served call records its token and `classify_token` is a pure read, so the gate consumes nothing and stores nothing below the ledger either.

## Evidence

The rule — services/.../tests/all/served_create_replays_after_a_lost_scope.rs:11-18:
```
//! A gate that only governs PERFORMING the call — the caller's standing in the
//! accounts the rule would apply its actions in, which an association grants and
//! a disassociation or an organization enrollment configuration takes away — is
//! therefore judged after the ledger, exactly where this service's other tokened
//! writes and initiations judge standing (`UpdateAutomationRule`,
//! `StartAutomationEvent`, `RollbackAutomationEvent`). Only the service-wide
//! enrollment gate, which decides whether the service acts for this caller at
//! all, stands ahead of the ledger.
```
and in the sibling handler — services/.../src/ops/create_automation_rule.rs:346-354 ("Judged only once the ledger above has said this request has not been served yet, which is where every other tokened write and initiation of this service judges standing ... Placing it here still leaves a refused create consuming neither its client token (only a served one records it, and `classify_token` is a pure read) nor a rule id"), with `classify_token` at :291 and `may_scope_rule_to` at :355.

The handler that breaks it — services/.../src/ops/disassociate_accounts.rs:261-275:
```
        // would change nothing any reader resolves. Refused as a whole, AHEAD
        // of the token ledger and of the store, so nothing is removed for any
        // account the request names and no client token is consumed.
        if let Some(account_id) = guard.account_a_configuration_applies_to(&hierarchy, &requested) {
            return Err(
                DisassociateAccountsErrorModeled::InvalidParameterValueException(
                    InvalidParameterValueException {
                        message: Some(crate::state::configured_account_message(&account_id)),
                    },
                )
                .into(),
            );
        }

        match guard.classify_token(client_token, Self::NAME, &request_fingerprint) {
```

The replay arm the ordering makes unreachable — services/.../src/ops/disassociate_accounts.rs:283-287:
```
            // A retry of the same removal: the accounts already carry no
            // association, so the answer is recomputed from the store and
            // nothing is stored again — in particular no timestamp is
            // re-stamped.
            crate::state::TokenOutcome::Replay(_) => {}
```

Test coverage: `tests/all/configured_account_membership_refusal.rs::the_refusal_is_per_call_and_consumes_no_client_token` (:348-412) drives both membership operations but only with a FRESH `clientToken` (`"membership-token-1"`, :370), which `classify_token` answers `Fresh` for either way, so that suite passes unchanged with the gate moved below the ledger. No test covers the retry of a SERVED disassociation after a configuration appears.

## Steps to Reproduce

1. `UpdateEnrollmentConfiguration {"status": "Active"}` -> 200.
2. `AssociateAccounts {"accountIds": ["222222222222"]}` -> 200 (arranges the association a removal acts on).
3. `DisassociateAccounts {"accountIds": ["222222222222"], "clientToken": "d"}` -> 200, body reports `accountIds: ["222222222222"]`; the ledger now holds `d` for DisassociateAccounts with this fingerprint.
4. `PutOrganizationEnrollmentConfiguration {"target": {"accountId": "222222222222"}, "organizationRuleMode": "NoneAllowed"}` -> 200.
5. Replay the step-3 call byte for byte: `DisassociateAccounts {"accountIds": ["222222222222"], "clientToken": "d"}`.
6. Observed: 400 InvalidParameterValueException "accountIds includes account 222222222222, which an organization enrollment configuration applies to." — the gate at src/ops/disassociate_accounts.rs:264 fired before `classify_token` at :275, so the `TokenOutcome::Replay` arm at :287 is never reached, contradicting tests/all/served_create_replays_after_a_lost_scope.rs:16-18.
