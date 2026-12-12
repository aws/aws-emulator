Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 066a5eff012d0acc091009740aae9ef8cd59d962

# DeleteTarget writes LastModifiedTimestamp without the no-change guard its five sibling mutators apply, and is the one mutating path the "every modifying call moves the instant" census omits

_Filed: 2026-12-08T04:51:17Z_
_Operation: DeleteTarget | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `066a5eff012d0acc091009740aae9ef8cd59d962`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Six handlers in this crate write `rule.last_modified_timestamp`, and five of them (Subscribe, Unsubscribe, UpdateNotificationRule, TagResource, UntagResource) first establish that the call actually left the rule holding something different and only then move the instant — each of them stating that rule in its own comment as "the same step every other mutator of a stored rule in this crate takes" plus "a call that ... modified nothing ... leaves that instant alone too".

`DeleteTarget` is the sixth, and it is the only one that writes the instant unconditionally. Worse, it decides WHICH rules to touch from a different data structure than the one it writes: the loop is driven by `store.rules_subscribed_to(&input.target_address)` — the ACCOUNT-WIDE target registry (`state.targets`) — while the write is to each rule's own `targets` vector, and the handler never checks that the `retain` removed anything before stamping the rule. Its sibling `Unsubscribe` performs exactly the same `retain` on the same vector and does check (`let before = rule.targets.len(); ... let detached = rule.targets.len() != before;`).

So the correctness of the stamp rests on an unchecked assumption that the registry and every rule's own `targets` list can never disagree — an invariant nothing in the crate asserts, and one the state module itself does not trust elsewhere: `targets_in_account_order` defensively filters out registry subscriptions whose rule ARNs are absent from `state.rules` (state.rs:542-547). Any future divergence (or any new path that drops a target from a rule without unregistering it) silently moves `LastModifiedTimestamp` on a rule nothing changed, which `DescribeNotificationRule` then reports.

The same handler is also absent from the suite that owns the rule: the census in `tests/all/tag_resource.rs` declares "every modifying call moves it forward, whichever path writes" and then lists only tagResource, subscribe, untagResource and updateNotificationRule. `DeleteTarget` appears in no timestamp assertion anywhere in `tests/` (grep for `LastModifiedTimestamp` hits only `tag_resource.rs` and `notification_rule_lifecycle.rs`), so neither half of the stated rule is asserted for this path: the stamp could be deleted outright and the whole test target would still pass.

## Evidence

The unguarded write — `src/ops/delete_target.rs:161-181`:
```rust
        // Every rule of the ACCOUNT subscribing to the address, resolved once. The
        // registry that answers it is keyed by address alone, and it lives in `state.rs`.
        let subscribed = store.rules_subscribed_to(&input.target_address);

        if !subscribed.is_empty() && !input.force_unsubscribe_all {
            return Err(invalid(target_still_in_use(subscribed.len())));
        }

        // ONE instant for every rule this call touches: they all stopped carrying the
        // target at the same moment.
        let modified_at = st::now_timestamp();
        for arn in &subscribed {
            if let Some(rule) = store.rule_mut(arn) {
                rule.targets
                    .retain(|target| target.target_address != input.target_address);
                rule.last_modified_timestamp = modified_at;
            }
```

The sibling that performs the SAME write with the guard — `src/ops/unsubscribe.rs:179-186`:
```rust
            let before = rule.targets.len();
            rule.targets
                .retain(|target| target.target_address != input.target_address);
            let detached = rule.targets.len() != before;
            if detached {
                rule.last_modified_timestamp = st::now_timestamp();
            }
```

The rule the crate states, in the four other mutators' own comments:
- `src/ops/subscribe.rs:270-278`: "Subscribing MODIFIES the rule, so a call that leaves it carrying different targets moves the instant ... — the same step every other mutator of a stored rule in this crate takes. A call that re-states a subscription the rule already holds modified nothing, so it leaves that instant alone too".
- `src/ops/update_notification_rule.rs:298-307`: "the same step every other mutator of a stored rule in this crate takes. A call that only re-states what the rule already holds (or names no member at all) modified nothing, so it leaves that instant alone too".
- `src/ops/tag_resource.rs:234-242` and `src/ops/untag_resource.rs:241-247`: the same sentence again ("A call that removed nothing modified nothing, so that instant stays where it was.").

The state module does not trust registry/rule agreement either — `src/state.rs:542-547`, inside `targets_in_account_order`:
```rust
            .filter(|(_, _, _, subscription)| {
                subscription
                    .rules
                    .iter()
                    .any(|arn| self.rules.contains_key(arn.as_str()))
            })
```

The census that omits this path — `tests/all/tag_resource.rs:1202-1259`:
```rust
/// RULE: the instant belongs to the RULE, not to one operation — so every modifying call
/// moves it forward, whichever path writes, and a call that only REPORTS the rule leaves
/// it (and everything else a later caller sees) alone.
...
    let steps: Vec<(&str, String, Value)> = vec![
        ("tagResource adds a key", ...),
        ("subscribe attaches a target", ...),
        ("untagResource removes a key", ...),
        ("updateNotificationRule changes the status", ...),
        ("tagResource replaces a value", ...),
        ("untagResource removes the last key", ...),
    ];
```
No row for `/deleteTarget` (nor `/unsubscribe`), and `tests/all/delete_target.rs` asserts only addresses and registry membership (its module doc, lines 6-16, lists four rules, none about the instant).

## Steps to Reproduce

1. Read `src/ops/delete_target.rs:172-181`: the loop iterates the ARNs the account-wide registry returned, calls `rule.targets.retain(...)`, then assigns `rule.last_modified_timestamp = modified_at` with no test of whether the retain removed anything.
2. Read `src/ops/unsubscribe.rs:179-186`: the same `retain` on the same vector, but guarded by `let before = rule.targets.len(); ... if detached`.
3. Read the four comments quoted above (`subscribe.rs:270-278`, `update_notification_rule.rs:298-307`, `tag_resource.rs:234-242`, `untag_resource.rs:241-247`): each states the instant moves only when the call left the rule holding something different, and calls that "the same step every other mutator of a stored rule in this crate takes".
4. Run `grep -rn LastModifiedTimestamp tests/`: hits are only in `tests/all/tag_resource.rs` and `tests/all/notification_rule_lifecycle.rs`; `tests/all/delete_target.rs` never reads the instant, so neither the bump nor its absence is asserted for `DeleteTarget`.
5. Read `tests/all/tag_resource.rs:1202-1259`: the census that declares the rule holds for "every modifying call ... whichever path writes" lists four paths and omits `DeleteTarget`.
