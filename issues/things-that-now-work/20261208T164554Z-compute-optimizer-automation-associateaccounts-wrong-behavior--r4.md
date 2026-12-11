Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 3ff710ae9523b9618cd5ce7196e5edbbf6733098

# AssociateAccounts judges the organization-enrollment-configuration refusal AHEAD of the client-token ledger, so the retry of a SERVED association is answered 400 instead of replayed

_Filed: 2026-12-08T16:45:54Z_
_Operation: AssociateAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3ff710ae9523b9618cd5ce7196e5edbbf6733098`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states a single ordering rule for a tokened write: a gate that only governs PERFORMING the call — including the standing an organization enrollment configuration takes away — is judged AFTER the client-token ledger, and "Only the service-wide enrollment gate ... stands ahead of the ledger". `CreateAutomationRule` follows that order and its comment names it, spelling out why nothing is lost by doing so ("only a served one records it, and `classify_token` is a pure read").

`AssociateAccounts` breaks that order: it calls `guard.account_a_configuration_applies_to(..)` and returns `InvalidParameterValueException` BEFORE it calls `guard.classify_token(..)`. So once an organization enrollment configuration comes to apply to an account that an already-served `AssociateAccounts` named, the byte-identical retry of that served call is refused 400 instead of being replayed, and the handler's own `TokenOutcome::Replay` arm ("A retry of the same association: the accounts are already associated, so the answer is recomputed from the store and nothing is stored again") becomes unreachable in exactly the state a retry has to survive.

The pre-ledger placement is justified in the handler comment only by "no client token is consumed" — but as the sibling create's comment records, `classify_token` is a pure read and only a served call reaches `record_token`, so the gate consumes nothing and stores nothing below the ledger either. (The paired `DisassociateAccounts` handler carries the identical ordering; that half is already filed under its own operation. This is the `AssociateAccounts` handler, whose own code and own replay arm are quoted below.)

## Evidence

The rule the crate states — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/served_create_replays_after_a_lost_scope.rs:11-18:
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

The sibling handler that follows it — src/ops/create_automation_rule.rs:291 (`match guard.classify_token(client_token, Self::NAME, &request_fingerprint) {`) then :345-355:
```
        // Judged only once the ledger above has said this request has not been
        // served yet, which is where every other tokened write and initiation of
        // this service judges standing (`UpdateAutomationRule`,
        // `StartAutomationEvent`, `RollbackAutomationEvent`): a retry the ledger
        // recognises mints no rule and so applies no action anywhere, and is
        // answered with what the first call produced. Placing it here still
        // leaves a refused create consuming neither its client token (only a
        // served one records it, and `classify_token` is a pure read) nor a rule
        // id, because nothing below is written before it.
        if !guard.may_scope_rule_to(
```

The handler that breaks it — src/ops/associate_accounts.rs:260-272:
```
        // would change nothing any reader resolves. Refused as a whole, AHEAD
        // of the token ledger and of the store, so nothing is stored for any
        // account the request names and no client token is consumed.
        if let Some(account_id) = guard.account_a_configuration_applies_to(&hierarchy, &requested) {
            return Err(AssociateAccountsErrorModeled::InvalidParameterValueException(
                InvalidParameterValueException {
                    message: Some(crate::state::configured_account_message(&account_id)),
                },
            )
            .into());
        }

        match guard.classify_token(client_token, Self::NAME, &request_fingerprint) {
```

The replay arm this ordering makes unreachable — src/ops/associate_accounts.rs:314-317:
```
            // A retry of the same association: the accounts are already
            // associated, so the answer is recomputed from the store and nothing
            // is stored again — in particular no timestamp is re-stamped.
            crate::state::TokenOutcome::Replay(_) => {}
```

The put that can make the gate fire after the association was served — src/ops/put_organization_enrollment_configuration.rs:261-265 refuses only a management-account target, so a member account the association named may be configured afterwards; src/state/organization_enrollment.rs:693-698 then drops that account's direct association mode, and `configuration_applies_to_account` (src/state/organization_enrollment.rs:1062-1069) reports true for it.

Test coverage: `tests/all/configured_account_membership_refusal.rs::the_refusal_is_per_call_and_consumes_no_client_token` (:348-412) drives `AssociateAccounts` only with tokens the ledger has no record of (`"membership-token-1"` at :370, `"membership-token-2"` at :403), which `classify_token` answers `Fresh` for whichever side of the ledger the gate sits on — so that suite passes unchanged with the gate moved below the ledger. No test covers the retry of a SERVED association after a configuration appears.

## Steps to Reproduce

1. `UpdateEnrollmentConfiguration {"status": "Active"}` -> 200 (opens the service-wide enrollment gate for the caller).
2. `AssociateAccounts {"accountIds": ["222222222222"], "clientToken": "a"}` -> 200, body reports `accountIds: ["222222222222"]`; the ledger now holds `a` for AssociateAccounts with this request fingerprint.
3. `PutOrganizationEnrollmentConfiguration {"target": {"accountId": "222222222222"}, "organizationRuleMode": "AnyAllowed"}` -> 200, so an organization enrollment configuration now applies to 222222222222.
4. Replay the step-2 call byte for byte: `AssociateAccounts {"accountIds": ["222222222222"], "clientToken": "a"}`.
5. Observed: 400 `InvalidParameterValueException` from `crate::state::configured_account_message`, because the gate at src/ops/associate_accounts.rs:263 fired before `classify_token` at :272 — the `TokenOutcome::Replay` arm at :317 is never reached, contradicting tests/all/served_create_replays_after_a_lost_scope.rs:16-18 and the sibling ordering at src/ops/create_automation_rule.rs:291/:355.
