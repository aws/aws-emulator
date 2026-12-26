Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: c3dbbf76826cedbb661c53272d5aba3db507cd37

# RedeemCredits calls a credit entering the ledger "one of the two events that can make an application due", while three sibling writers and the pass's own module doc name more than two

_Filed: 2026-12-26T13:43:20Z_
_Operation: RedeemCredits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c3dbbf76826cedbb661c53272d5aba3db507cd37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The comment that justifies running the credit-application pass in `RedeemCredits` states there are exactly TWO events that can make a credit application due. The crate itself contradicts that count in three other places: `TransferCredit` says the move of a credit between accounts is such an event "exactly as a credit entering the ledger and a bill being recorded are" (a third), `UpdateBillingPreferences` says a `credit/{creditId}/status` write is one too (a fourth), and the pass's own module doc enumerates "every write that puts a credit or a charge in the store, and every read of the credits the applications are taken out of" — which is also where `GetCredits` runs it. The stale census is the one place a maintainer looks to learn which paths owe the pass, so a new write path can be added without it on the strength of a count the crate's other call sites already disprove.

## Evidence

services/service-com-amazonaws-billing-awsbilling/src/ops/redeem_credits.rs:291-301:
```
        // "The credit is then automatically applied to subsequent bills according to
        // the standard credit application order." A credit entering the ledger is one
        // of the two events that can make an application due, so the
        // credit-application pass runs here: ...
        let applications = store.apply_credits_to_bills(now);
```
Contradicted by services/service-com-amazonaws-billing-awsbilling/src/ops/transfer_credit.rs:419-439:
```
        // A credit is applied to the bills of the account that OWNS it, and this
        // transfer has just changed that account — so the move is one of the events
        // that can make an application to a bill due, exactly as a credit entering
        // the ledger and a bill being recorded are.
        ...
        let applications = store.apply_credits_to_bills(now);
```
and by services/service-com-amazonaws-billing-awsbilling/src/ops/update_billing_preferences.rs:536-542:
```
        // ... A credit that participates again owes the
        // bills this store already records every application it covers, exactly
        // as a credit entering the ledger or moving to another account of the
        // family does, so the credit-application pass runs here as it does at
        // those events ...
        if sets_credit_status {
            let applications = state.apply_credits_to_bills(now);
```
and by the pass's own doc — services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:183-188: "Convergent and so safe to run at every event that can make an application due — every write that puts a credit or a charge in the store, and every read of the credits the applications are taken out of ...".
The call sites that exist today are five: redeem_credits.rs:301, split_credit.rs:488, transfer_credit.rs:439, update_billing_preferences.rs:542, get_credits.rs:233, plus state/recorded_charges.rs:275 and state/support_charges.rs:255.

Test coverage that must stay unchanged: tests/all/credit_application.rs, tests/all/credit_transfer_application.rs, tests/all/credit_status_preference.rs and tests/all/credit_pass_runs_at_the_clock.rs.

## Steps to Reproduce

1. Read services/service-com-amazonaws-billing-awsbilling/src/ops/redeem_credits.rs:291-301 — "A credit entering the ledger is one of the two events that can make an application due".
2. Read services/service-com-amazonaws-billing-awsbilling/src/ops/transfer_credit.rs:419-423 and src/ops/update_billing_preferences.rs:536-542, each naming a further event of the same kind.
3. Grep the crate for `apply_credits_to_bills` and count the distinct events it is run at (redeem, split, transfer, preference status write, charge recording, credit read) — more than the two the RedeemCredits comment states.
