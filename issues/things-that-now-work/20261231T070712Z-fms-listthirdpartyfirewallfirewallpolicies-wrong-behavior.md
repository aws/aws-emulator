Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: f71388ceef4c1429a2f7fd1482620b1f51a9df30

# ListThirdPartyFirewallFirewallPolicies' module doc states it materialises the clock-due association transition, but the handler holds a read-only guard and settles nothing

_Filed: 2026-12-31T07:07:12Z_
_Operation: ListThirdPartyFirewallFirewallPolicies | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f71388ceef4c1429a2f7fd1482620b1f51a9df30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler's module doc closes with the same sentence every settling reader of this crate carries — "A REPORTING operation: the single write it makes is materialising the association transition the CLOCK had already made due". The handler under it takes an immutable guard (`let store = state.lock();`) and never calls `ThirdPartyFirewallRecord::settle`, so it makes no write at all; its inline comment at the same site says the opposite of the module doc ("a transition that was owed at an earlier instant counts here whether or not anybody has materialised it yet").

It is the only one of the four operations over `third_party_firewalls` that diverges from its own doc: every sibling that claims the settle performs it (`GetThirdPartyFirewallAssociationStatus` takes `state.lock()` mutably and calls `record.settle(now)`; `AssociateThirdPartyFirewall` and `DisassociateThirdPartyFirewall` settle through `start_onboarding` / `start_offboarding`), and every operation whose doc says "it writes nothing" writes nothing. A reader of this file cannot tell which side is the contract — the doc asserting a persisted transition, or the code asserting a purely derived read — and the two cannot both be the rule.

## Evidence

The doc's claim — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/list_third_party_firewall_firewall_policies.rs:38-40:
```
//! A REPORTING operation: the single write it makes is materialising the association
//! transition the CLOCK had already made due, which was owed whether or not anybody
//! called.
```
The code under it — same file, lines 211 and 225-231 (no `mut`, no settle):
```
        let store = state.lock();
...
        let onboarded = store
            .third_party_firewalls
            .get(&input.third_party_firewall)
            // Decided from the CLOCK-derived status, so a transition that was
            // owed at an earlier instant counts here whether or not anybody has
            // materialised it yet.
            .is_some_and(|record| record.is_onboarded_at(now));
```
The sibling whose identical doc claim IS honoured — src/ops/get_third_party_firewall_association_status.rs:7-8 and 192/207:
```
//! Marketplace subscription to that vendor. A REPORTING operation: the only
//! write it makes is materialising the transition the CLOCK already made due
...
        let mut store = state.lock();
...
                record.settle(now);
```
and the rule the settle is the persisted form of — src/state.rs:943-951: "once `settles_at` has passed, the status IS the terminal one ... Materialising it is the ONLY write a reporting operation makes."

Test coverage: tests/all/third_party_firewall_firewall_policies.rs and tests/all/third_party_firewall_association/clock_derived_association_status.rs assert the clock-derived status this listing gates on; neither asserts whether the listing persists the due transition, which is why the doc and the code can disagree without a test failing.

## Steps to Reproduce

1. Read services/service-com-amazonaws-fms-awsfms-20180101/src/ops/list_third_party_firewall_firewall_policies.rs:38-40 — the module doc states the operation makes one write: materialising the clock-due association transition.
2. Read the handler body at lines 210-239 of the same file — the guard is `let store = state.lock();` (immutable) and no `settle` call appears anywhere in the file; `grep -n settle` on the file returns nothing.
3. Compare with src/ops/get_third_party_firewall_association_status.rs, whose identical doc claim is backed by `let mut store = state.lock();` and `record.settle(now);`.
4. Observe the effect on the store: call AssociateThirdPartyFirewall, wait past crate::state::ASSOCIATION_SETTLE, then call only ListThirdPartyFirewallFirewallPolicies — the record still carries settles_to/settles_at and marketplace_onboarding_status NOT_COMPLETE, i.e. the write the module doc promises was not made.
