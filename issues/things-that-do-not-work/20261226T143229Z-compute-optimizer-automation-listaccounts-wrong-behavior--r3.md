Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: bf1a69100b744209d2aa576a8d4c069766a0cc9e

# compute_optimizer_opt_in.rs states ListAccounts reports exactly the Compute Optimizer opt-ins, while accounts_in_order reports the UNION with this service's own enrollment store

_Filed: 2026-12-26T14:32:29Z_
_Operation: ListAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf1a69100b744209d2aa576a8d4c069766a0cc9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/compute_optimizer_opt_in.rs` is the crate's stated home for "which accounts have opted in to Compute Optimizer", and its module doc states a rule about which accounts `ListAccounts` reports: "the accounts it reports are the ones recorded here". Its `iter_in_order` accessor repeats that rule: "the accounts the account listing reports, whatever this service's own enrollment store holds for each of them."

The code the listing actually answers from does something else. `accounts_in_order` seeds the reported set from THIS service's own Automation enrollment map and then EXTENDS it with the opt-ins, so the reported set is the union of the two stores, not the opt-ins. An account that `AssociateAccounts` named and that Compute Optimizer holds no record for at all is therefore reported by `ListAccounts`, although `compute_optimizer_opt_in.rs` says the reported accounts are the ones that module records.

The union is the behaviour the crate intends and pins (`tests/all/compute_optimizer_opt_in_account_listing.rs` drives a row `no-compute-optimizer-record-but-automation-enabled` and asserts that account IS reported), and `accounts_in_order`'s own doc is written for the union ("an account neither store records an instant for"). So the defect is the stale rule left in `compute_optimizer_opt_in.rs`: two statements in this crate about which accounts one operation reports, one of which the code under it breaks. A reader of the opt-in module is told the listing is restricted to the opt-ins and will size a change to `enable_automation`/`associate_account` on that false premise.

## Evidence

The rule as `compute_optimizer_opt_in.rs` states it — `services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state/compute_optimizer_opt_in.rs:12-18`:
```
//! The same fact is what the account listing REPORTS over: `ListAccounts` "[l]ists
//! the accounts in your organization that are enrolled in Compute Optimizer and
//! whether they have enabled Automation"
//! (`smithy_query(query="doc",shape="ListAccounts")`), so the accounts it reports
//! are the ones recorded here and the Automation enrollment of each is what its
//! `status` says
//! ([`...::accounts_in_order`]).
```
and restated on the accessor — `src/state/compute_optimizer_opt_in.rs:95-100`:
```
    /// Every account this snapshot holds an opt-in for, in ascending account id
    /// order — the accounts the account listing reports, whatever this service's
    /// own enrollment store holds for each of them.
    pub fn iter_in_order(&self) -> impl Iterator<Item = &str> {
```

The code that decides the reported set — `src/state.rs:3694-3695` (inside `accounts_in_order`, `src/state.rs:3688`):
```
        let mut account_ids: BTreeSet<&str> = self.enrollments.keys().map(String::as_str).collect();
        account_ids.extend(opt_ins.iter_in_order());
```
reached from `src/ops/list_accounts.rs:245`:
```
        let accounts = guard.accounts_in_order(at, &hierarchy, &opt_ins);
```

The same function's own doc is written for the union, not for the opt-ins — `src/state.rs:3683-3685`:
```
    /// A READ: it stores nothing. `at` is the instant the listing observes the
    /// store at, reported only for an account neither store records an instant
    /// for, ...
```

Test coverage that pins the union (so the fix is the doc, not the behaviour): `tests/all/compute_optimizer_opt_in_account_listing.rs:6-11` ("the listing reports one `AccountInfo` per account ENROLLED IN COMPUTE OPTIMIZER ... beside every account this service holds an Automation enrollment for") and the row `tests/all/compute_optimizer_opt_in_account_listing.rs:144-149`:
```
        Row {
            case: "no-compute-optimizer-record-but-automation-enabled",
            account_id: "121212121212",
            opt_in: OptIn::Absent,
            automation: Some(ACTIVE),
        },
```
whose `is_reported()` (`:74-76`) is `true` — an account with no Compute Optimizer record at all that the listing must report.

## Steps to Reproduce

1. Read `src/state/compute_optimizer_opt_in.rs:12-18`: the module states that the accounts `ListAccounts` reports "are the ones recorded here" (the Compute Optimizer opt-ins).
2. Read `src/state/compute_optimizer_opt_in.rs:95-100`: `iter_in_order` repeats it — "the accounts the account listing reports, whatever this service's own enrollment store holds for each of them."
3. Read `src/ops/list_accounts.rs:245` and follow `accounts_in_order` to `src/state.rs:3694-3695`: the reported set is seeded from `self.enrollments.keys()` and only then extended with `opt_ins.iter_in_order()` — the union, not the opt-ins.
4. Confirm the divergence is reachable: `tests/all/compute_optimizer_opt_in_account_listing.rs:144-149` seeds account `121212121212` with `OptIn::Absent` and an Automation enrollment, and `:74-76` requires the listing to report it.
5. Compare with `src/state.rs:3683-3685`, whose doc already describes the union ("an account neither store records an instant for"). The two statements in this crate about which accounts ListAccounts reports disagree.
