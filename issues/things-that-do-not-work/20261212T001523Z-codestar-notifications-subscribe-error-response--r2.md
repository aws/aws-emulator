Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 48ae0eed4340d693478e96828da83a59573779de

# Subscribe renders the per-rule target-bound refusal sentence inline, the one bound in this crate whose text is not declared beside the bound in crate::state

_Filed: 2026-12-12T00:15:23Z_
_Operation: Subscribe | Class: error-response_

> _Note: this issue was identified against the code base at commit `48ae0eed4340d693478e96828da83a59573779de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule for every bound it keeps: the refusal sentence is declared in `crate::state` beside the bound itself, so no handler renders a bound-refusal sentence of its own. Every other bound follows it — `MAX_RULES_PER_REGION` has `over_region_rule_limit`, `MAX_RULES_TOTAL` has `over_total_rule_limit`, `MAX_TAGS_PER_RULE` has `over_tag_limit`, and the create/tag/untag paths all take their text from those functions.

`Subscribe` is the exception. The per-rule target bound (`st::MAX_TARGETS_PER_RULE`) is declared in `state.rs` with NO text beside it, and the handler authors the refusal sentence inline with `format!` at the refusal site. So the one bound the crate refuses from a handler is also the one whose wording nothing else in the crate can see: a change to the bound, or to how this service words a bound refusal (which is exactly what the already-fixed CreateNotificationRule tag-bound issue changed for `over_tag_limit`), cannot reach this sentence, and no other path can state it. The existing test for the eleventh target pins only the status and the error code, not the message, so the inline sentence is unpinned as well.

The defect is the duplication of responsibility, not the words: moving the sentence to a `crate::state` function declared beside `MAX_TARGETS_PER_RULE` (as the three other bounds are) leaves the response body and every existing test byte-for-byte unchanged.

## Evidence

The rule the crate states for a bound refusal — `src/ops/create_notification_rule.rs:153-164`:
```rust
/// HTTP 400 `LimitExceededException`, the modelled shape — "One of the CodeStar
/// Notifications limits has been exceeded" — stating a bound this service keeps.
///
/// `message` is always the crate's ONE text for the bound that was met, as `crate::state`
/// declares it beside the bound itself, so no path renders a bound-refusal sentence of
/// its own that could drift from the one every other path states.
fn over_limit(message: String) -> CreateNotificationRuleError {
```

The same rule restated beside two of the bounds — `src/state.rs:164-173`:
```rust
/// How this service states that the account already holds as many notification rules as
/// one region keeps ([`MAX_RULES_PER_REGION`]): ONE text for the class, beside the bound
/// it states, so every path refusing that bound words it the same way. It interpolates
/// the bound and the region the request was signed for, and nothing else of the request.
pub fn over_region_rule_limit(region: &str) -> String {
```
and `src/state.rs:1178-1184`:
```rust
/// How this service states that a request would take a notification rule past
/// [`MAX_TAGS_PER_RULE`], or names more tag keys than one rule can hold: ONE text for the
/// class, so every tagging path states the bound the same way. It interpolates the bound
/// itself and nothing of the request.
pub fn over_tag_limit() -> String {
    format!("A notification rule holds at most {MAX_TAGS_PER_RULE} tags")
}
```

The bound that has no text beside it — `src/state.rs:1165-1167`:
```rust
/// The modelled maximum number of targets a notification rule carries
/// (`Targets`: `@length(min: 0, max: 10)`).
pub const MAX_TARGETS_PER_RULE: usize = 10;
```

The handler that words that bound itself — `src/ops/subscribe.rs:259-265`:
```rust
                None => {
                    if rule.targets.len() >= st::MAX_TARGETS_PER_RULE {
                        return Err(misconfigured(format!(
                            "A notification rule carries at most {} targets",
                            st::MAX_TARGETS_PER_RULE
                        )));
                    }
```

For contrast, the sibling paths that refuse a bound and take the text from `crate::state`: `src/ops/create_notification_rule.rs:334` (`over_limit(st::over_region_rule_limit(&region))`), `:341` (`over_limit(st::over_total_rule_limit())`), `src/ops/tag_resource.rs:137` and `src/ops/untag_resource.rs:138` (both `message: Some(crate::state::over_tag_limit())`).

Test coverage a fix must leave unchanged — `tests/all/notification_rule_lifecycle.rs:1974-1998` pins the status and code only, never the sentence:
```rust
    // `Targets` is `@length(min: 0, max: 10)`: the tenth address fits, the eleventh does
    // not.
    for index in 0..11 {
...
        let expected = if index < 10 { 200 } else { 400 };
...
            assert_eq!(
                error_code(&parsed),
                "ConfigurationException",
```
and `tests/all/describe_notification_rule_fidelity.rs:285` (`let max = codestar::state::MAX_TARGETS_PER_RULE;`), which exercises a rule at the bound without touching the refusal text.

## Steps to Reproduce

1. Read `src/ops/create_notification_rule.rs:155-158`: a bound refusal's `message` "is always the crate's ONE text for the bound that was met, as `crate::state` declares it beside the bound itself, so no path renders a bound-refusal sentence of its own".
2. Run `grep -n 'over_region_rule_limit\|over_total_rule_limit\|over_tag_limit\|MAX_TARGETS_PER_RULE' src/state.rs`: the first three bounds each have a text function declared beside them; `MAX_TARGETS_PER_RULE` (state.rs:1167) has none.
3. Read `src/ops/subscribe.rs:260-265`: the per-rule target bound is refused with a sentence built by `format!` at the refusal site, the only bound-refusal sentence authored outside `crate::state`.
4. Drive it over the wire: create a rule, then `POST /subscribe` eleven distinct `TargetAddress` values for it. The eleventh answers 400 `ConfigurationException` with `A notification rule carries at most 10 targets` — a sentence no other module of the crate can see or reuse, and which `tests/all/notification_rule_lifecycle.rs:1988-1998` does not assert.
