Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: d466a7bb48410d2061183b180fea3ddcd50b6e74

# The shared domain-name rule says every wire layer words its refusal from the clause, while the 2009-04-15 layer throws the clause away (and refusal_message.rs claims a no-echo rule the same layer breaks)

_Filed: 2026-12-28T22:02:39Z_
_Operation: StartDomainExport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d466a7bb48410d2061183b180fea3ddcd50b6e74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the SimpleDB domain-name syntax rule once, in `crate::state::simpledb_domains::domain_name_violation`, and that rule returns a `DomainNameViolation` whose whole reason for existing is to say WHICH clause a name missed. The enum's own doc states, as a fact about the crate, that the clause is what the wire layers word their sentence from. Only one of the crate's two wire layers does that. The v2 export reader (`crate::state::domain_name_rejection`, reached by `StartDomainExport`'s handler and by `ListExports`') matches on the clause and words either the length requirement or the alphabet requirement. The 2009-04-15 reader (`sdb_query_api::domain_name_refusal`) calls the same function and discards the clause with `.map(|_| ...)`, wording one whole-rule sentence for every violation — and its own doc states the opposite rule to the enum's doc ("The whole rule is stated in the refusal"). So two doc comments in one crate state contradictory rules about the same shared function, and the enum's claim about "the wire layers" is false for half of them.

Both WORDINGS are pinned by this crate's own end-to-end suites with stated recorded sources, so the code is not the side to change: the clause-specific v2 sentence is pinned in tests/all/domain_name_syntax.rs and the whole-rule query sentence in tests/all/simpledb_query_api.rs. The false statement is the shared doc, which tells a reader (and the next editor of either surface) that a clause-less refusal cannot exist in this crate.

Same class, same shared refusal vocabulary: `crate::state::refusal_message`'s header also states a service-wide rule the second surface breaks — "nothing a caller sent is reflected back out of this service" — while `sdb_query_api::envelope::invalid_parameter_value`, which words the very domain-name refusal above (and whose sibling `envelope::no_such_domain` calls into refusal_message itself), interpolates the caller's submitted value verbatim into the message. That echo is pinned by the same suite, so again the overclaiming sentence is the wrong side.

## Evidence

Side 1 — the shared rule's doc, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/simpledb_domains.rs:39-42:
```
/// Which clause of Amazon SimpleDB's domain-name syntax a name misses.
///
/// A refusal states the requirement the submitted value missed rather than the whole
/// rule, so the clause is what the wire layers word their sentence from.
```
Side 2 — the 2009-04-15 wire layer discards the clause, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:353-368:
```
/// The whole rule is stated in the refusal, because what the caller
/// has to fix is the rule rather than the one way this value missed it.
fn domain_name_refusal(value: &str) -> Option<QueryApiError> {
    crate::state::simpledb_domains::domain_name_violation(value).map(|_| {
        envelope::invalid_parameter_value(
            DOMAIN_NAME_PARAMETER,
            value,
            &format!(
                "{DOMAIN_NAME_PARAMETER} must be between {min} and {max} characters long and \
                 may contain only a-z, A-Z, 0-9, '_', '-' and '.'.",
```
(`.map(|_| ...)` — the `DomainNameViolation` the shared rule produced is bound to `_` and never read.)
The other wire layer DOES word from the clause, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:854-864:
```
pub fn domain_name_rejection(domain_name: &str) -> Option<String> {
    let requirement = match simpledb_domains::domain_name_violation(domain_name)? {
        simpledb_domains::DomainNameViolation::Length => format!(
            "be between {min} and {max} characters long",
...
        simpledb_domains::DomainNameViolation::Character => {
            DOMAIN_NAME_CHARACTER_REQUIREMENT.to_string()
```
reached from the handler at services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:240 (`if let Some(why) = crate::state::domain_name_rejection(&input.domain_name)`).

Test coverage proving the code is pinned on both sides (so the doc is the wrong side):
- tests/all/domain_name_syntax.rs:62-72 pins the clause-specific v2 sentences — `length_requirement()` = "be between 3 and 255 characters long" and `CHARACTER_REQUIREMENT` = "only contain letters, numbers, underscores, periods, and hyphens" — per violation class, for `StartDomainExport` and `ListExports`.
- tests/all/simpledb_query_api.rs:1020-1045 pins the whole-rule query sentence for BOTH violation classes: `"Value (\"{too_short_domain}\") for parameter DomainName is invalid. {domain_rule}"` and `"Value (\"two words\") for parameter DomainName is invalid. {domain_rule}"`.

Second contradiction, same refusal vocabulary — src/state/refusal_message.rs:23-25:
```
//! No sentence here interpolates a value the request supplied: the requirement, or the
//! resource, is what the caller has to fix, never the one value that missed it, so
//! nothing a caller sent is reflected back out of this service.
```
versus src/service/sdb_query_api/envelope.rs:220-226, which words this service's own refusals on the second wire:
```
pub fn invalid_parameter_value(parameter: &str, value: &str, reason: &str) -> QueryApiError {
    QueryApiError {
        status: CLIENT_ERROR_STATUS,
        code: "InvalidParameterValue",
        message: format!("Value (\"{value}\") for parameter {parameter} is invalid. {reason}"),
```
and that same file calls back into the module it contradicts (envelope.rs:232-239, `no_such_domain()` → `crate::state::refusal_message::no_such_resource`), so refusal_message is demonstrably shared with the surface that echoes caller text. The echo is pinned by tests/all/simpledb_query_api.rs:1143 and tests/all/indexed_parameter_group_reading.rs:149.

## Steps to Reproduce

1. Read services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/simpledb_domains.rs:39-42 — the DomainNameViolation enum's doc states that the clause is what the wire layers word their sentence from.
2. Read src/service/sdb_query_api.rs:353-368 — the 2009-04-15 wire layer binds that clause to `_` and words one whole-rule sentence for every violation, with a doc stating the opposite rule.
3. Read src/state.rs:854-864 and src/ops/start_domain_export.rs:240 — the v2 wire layer, reached by this operation's handler, does word the sentence from the clause, so the two layers apply contradictory rules to one shared function.
4. Run tests/all/domain_name_syntax.rs and tests/all/simpledb_query_api.rs: both wordings are asserted with stated recorded sources, so no response can change — only the false shared statement can.
5. Read src/state/refusal_message.rs:23-25 against src/service/sdb_query_api/envelope.rs:220-226 and 232-239 for the second contradiction in the same refusal vocabulary.
