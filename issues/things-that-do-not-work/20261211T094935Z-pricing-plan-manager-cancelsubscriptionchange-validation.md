Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: f0075947f923c7190acbc035bec27fdc79b38862

# CancelSubscriptionChange never weighs the record's status, the one gate this crate says every operation that changes a subscription asks

_Filed: 2026-12-11T09:49:35Z_
_Operation: CancelSubscriptionChange | Class: validation_

> _Note: this issue was identified against the code base at commit `f0075947f923c7190acbc035bec27fdc79b38862`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::subscription_change_admission` is introduced as the single place the status gate lives for *every* operation that changes a subscription, and five of this crate's six mutators call it: `ApprovePaidSubscription`, `CancelSubscription` and `UpdateSubscription` call `status_admits_change` directly, and `AssociateResourcesToSubscription`/`DisassociateResourcesFromSubscription` reach it through `state_admits_a_resource_change`.

`CancelSubscriptionChange` is the exception: it resolves the record, checks only that a scheduled change exists and that the change is outside the processing window, and then writes (`record.scheduled_change = None; record.touch(now);`). The `SubscriptionChange` enum, documented as carrying "one variant per kind of change this service's mutators make", has no variant for the change this operation makes, so the rule the module states once is simply not asked on this path — the one mutator of a subscription that answers a question about the record's status with no reading of that status at all.

The model declares four statuses including `FAILED` ("The subscription encountered an error"); with the gate missing, this handler would admit a drop-the-pending-change write from any status the store can hold, while every sibling mutator refuses it with the shared business-rule sentence. I did not find a currently reachable status where the gate would fire (today only an `ACTIVE` record can carry a pending change), so the defect is that the crate's stated single-place rule has a hole rather than a wrong answer visible today.

## Evidence

The rule, stated as covering every such operation — `src/state.rs:49-51`:
```
/// Which statuses a stored subscription admits a change in — the rule every operation that
/// changes a subscription weighs the record's own status by, stated once.
pub mod subscription_change_admission;
```
and `src/state/subscription_change_admission.rs:23-33`: "So the record's STATUS is weighed before a mutator writes anything, and a status the operation's own documentation names no branch for is the modelled business-rule refusal … The mutators differ only in WHICH statuses the model names for them, so the statuses are listed here, once per kind of change ([`SubscriptionChange`]) … two mutators of one record cannot hold two readings of whether it admits a change".

The enumeration that omits this operation — `src/state/subscription_change_admission.rs:52-68`:
```
/// One variant per kind of change this service's mutators make, …
pub enum SubscriptionChange {
    Resources,      // Associate/Disassociate
    Cancellation,   // CancelSubscription
    Approval,       // ApprovePaidSubscription
    PlanTier,       // UpdateSubscription
}
```

The siblings that ask it: `src/ops/approve_paid_subscription.rs:218-230`, `src/ops/cancel_subscription.rs:222-234`, `src/ops/update_subscription.rs:230-242` (`if !crate::state::status_admits_change(... record.status) { return Err(... status_admission_refusal(...)) }`) and `src/state/subscription_resources.rs:332-343`:
```
fn state_admits_a_resource_change(record: &SubscriptionRecord) -> Result<(), ResourceChangeRefusal> {
    if !status_admits_change(SubscriptionChange::Resources, record.status) {
        return Err(ResourceChangeRefusal::Status(record.status));
    }
```

The path that does not — `src/ops/cancel_subscription_change.rs:204-256`: after `resolve_for_mutation` the only gates are `let Some(change) = record.scheduled_change.as_ref() else { … ValidationException … }` (lines 220-228) and the processing-window check (lines 234-249), and then the write `record.scheduled_change = None; record.touch(now);` (lines 255-256). `record.status` is never read.

That this operation is one of the crate's mutators of a subscription is the crate's own classification — `tests/all/every_mutator_dates_its_write_inside_its_guard.rs:13-18`: "This suite pins it for every OTHER mutator of a subscription — the cancel, the tier change in both directions, the approval, the resource removal and **the cancel of a pending change**".

No test asserts a status admission for `CancelSubscriptionChange`: `tests/all/cancel_change_refusal_classification.rs` (whole file) pins only the no-pending-change class and the pending-change conflict class, and `tests/all/subscription_change_admission.rs`'s table (`src/state/subscription_change_admission.rs:176-257`) has rows for the four enum variants only.

## Steps to Reproduce

1. Read src/state.rs:49-51 and src/state/subscription_change_admission.rs:23-33: the status gate is declared as the rule "every operation that changes a subscription" weighs, stated once.
2. Grep the crate for `status_admits_change`: it is called from src/ops/approve_paid_subscription.rs:218, src/ops/cancel_subscription.rs:222, src/ops/update_subscription.rs:230 and src/state/subscription_resources.rs:335 — i.e. from five of the six mutators.
3. Read src/ops/cancel_subscription_change.rs:204-256: the handler resolves the record, checks only `record.scheduled_change.is_some()` and the processing window, then writes `record.scheduled_change = None; record.touch(now);` without ever reading `record.status`.
4. Note src/state/subscription_change_admission.rs:57-68: `SubscriptionChange` declares "one variant per kind of change this service's mutators make" and has no variant for the change CancelSubscriptionChange makes, so no statuses are listed for it and no refusal can be worded for it.
