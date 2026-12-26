Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: bf1a69100b744209d2aa576a8d4c069766a0cc9e

# The delete's header says it "writes nothing but the configuration" while its own body writes enrollment statuses and drops associations

_Filed: 2026-12-26T14:32:29Z_
_Operation: DeleteOrganizationEnrollmentConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf1a69100b744209d2aa576a8d4c069766a0cc9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`delete_organization_enrollment_configuration.rs` opens with a flat claim about the scope of the write it performs: "the delete writes nothing but the configuration, so no account's enrollment status and no association moves with it." The handler under that header then calls `crate::state::ObservedOrganization::observe(&*self.engine)` before taking this service's store lock, and that call does exactly the two things the header denies:

* `enable_automation_where_configured(..)` -> `enable_automation(..)`, which assigns `enrollment.status = ENROLLED_STATUS` and stamps `enrollment.last_updated_timestamp` for every opted-in member account a stored configuration affects — an account's enrollment status moving as part of serving this delete;
* `drop_rule_modes_where_configured(..)`, which takes `enrollment.organization_rule_mode` away and re-stamps `enrollment.last_updated_timestamp` — the very record `AssociateAccounts` writes, i.e. an association moving as part of serving this delete.

The handler's OWN body comment, twelve lines above the call, states the opposite of its header: it says observing "applies both halves of the stored organization enrollment configurations ... so the accounts this delete leaves enabled, and the accounts whose own rule mode the configuration had taken precedence over, are the ones the configuration covered right up to the moment it was removed." Both statements are about the same request and the same store; they cannot both stand.

The writes themselves are deliberate (they are what the fixed issue 20261216T224251Z required, and `src/state/observed_organization.rs:32-36` argues they were owed whether or not anybody called). What is wrong is the header, which tells a reader that a `DeleteOrganizationEnrollmentConfiguration` call can never be the call that first flips a member account's `status` to Active or that drops its association — both of which a later `ListAccounts` / `GetEnrollmentConfiguration` reports. This is distinct from the open issue 20261226T092403Z, whose census covers only the six READING handlers and never considers this mutation.

## Evidence

The claim — `services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/delete_organization_enrollment_configuration.rs:16-19`:
```
//! "Automation stays enabled for affected accounts and earlier account
//! associations aren't restored": the delete writes nothing but the
//! configuration, so no account's enrollment status and no association moves
//! with it.
```

The same file's body comment, which says the opposite — `src/ops/delete_organization_enrollment_configuration.rs:203-210`:
```
        // Observing the organization also applies both halves of the stored
        // organization enrollment configurations to it as it stands now, which
        // is how such a configuration reaches a member account the organization
        // placed under its target, or that opted in to Compute Optimizer, after
        // the put (`crate::state::ObservedOrganization`) — so the accounts this
        // delete leaves enabled, and the accounts whose own rule mode the
        // configuration had taken precedence over, are the ones the
        // configuration covered right up to the moment it was removed.
```

The call it describes — `src/ops/delete_organization_enrollment_configuration.rs:211`:
```
        let hierarchy = crate::state::ObservedOrganization::observe(&*self.engine).hierarchy;
```

What `observe` does — `src/state/observed_organization.rs:59-61` and `:68-72`:
```
    /// Called BEFORE a handler takes this service's own store lock, like the two
    /// snapshot reads it is built from, so no call holds two stores at once and
    /// the brief write it makes is over before the handler's own guard exists.
```
```
        if let Some(state) = service_state(engine) {
            state
                .lock()
                .apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now());
        }
```

The enrollment-status write — `src/state/automation_enablement.rs:71-83` (reached from `enable_automation_where_configured`, `src/state/organization_enrollment.rs:883-885`):
```
        let enrollment = self.enrollments.entry(account_id.to_string()).or_default();
        let mut changed = false;
        if enrollment.status != ENROLLED_STATUS {
            enrollment.status = ENROLLED_STATUS.to_string();
            changed = true;
        }
```

The association write — `src/state/organization_enrollment.rs:809-815`:
```
        for account_id in covered {
            if let Some(enrollment) = self.enrollments.get_mut(&account_id) {
                if enrollment.organization_rule_mode.take().is_some() {
                    enrollment.last_updated_timestamp = Some(at);
                    changed = true;
```
and `src/state.rs:4031-4039`, where `associate_account` writes that same `organization_rule_mode` — so what is taken away there is what an association recorded.

Test coverage of the writes this header denies: `tests/all/organization_configuration_reaches_accounts_that_join_later.rs` (the enabling half reaching an account that joins a configured node after the put) and `tests/all/configuration_drops_rule_modes_of_accounts_that_join_later.rs` (the rule-mode half dropping such an account's association). No test asserts that this delete leaves enrollment statuses and associations untouched.

## Steps to Reproduce

1. Read `src/ops/delete_organization_enrollment_configuration.rs:16-19`: the header states "the delete writes nothing but the configuration, so no account's enrollment status and no association moves with it."
2. Read the same file's `handle` body at line 211: it calls `crate::state::ObservedOrganization::observe(&*self.engine)`.
3. Follow `observe` to `src/state/observed_organization.rs:68-72`: it takes `state.lock()` and calls `apply_organization_enrollment_configurations(..)`.
4. Follow that to `src/state/organization_enrollment.rs:747-748`: it runs `enable_automation_where_configured(..)` and `drop_rule_modes_where_configured(..)`.
5. Follow the first to `src/state/automation_enablement.rs:71-83`: it assigns `enrollment.status = ENROLLED_STATUS` and `enrollment.last_updated_timestamp` — an account's enrollment status moving during this delete.
6. Follow the second to `src/state/organization_enrollment.rs:810-814`: it removes `enrollment.organization_rule_mode` (what `src/state.rs:4031-4039` calls the association) and re-stamps `last_updated_timestamp`.
7. Compare with the same handler's body comment at lines 203-210, which documents both of those writes as things this delete performs. The header and the body contradict each other about one request.
