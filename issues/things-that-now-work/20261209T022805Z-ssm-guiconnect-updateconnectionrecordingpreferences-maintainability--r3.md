Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: e9239b8d3197ae75eb5c2bd8d5c30667bc4c7a0e

# Two contradictory statements of the @pattern refusal rule in state.rs: BUCKET_NAME_PATTERN claims the pattern is reported in the message, the renderer withholds it

_Filed: 2026-12-09T02:28:05Z_
_Operation: UpdateConnectionRecordingPreferences | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e9239b8d3197ae75eb5c2bd8d5c30667bc4c7a0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states the rule for wording a `@pattern` refusal TWICE, and the two statements contradict each other:

* `constraint_message`'s doc states the implemented rule — a `@pattern` violation is worded from the member path ALONE, and the sentence states neither the offending value nor the regular expression the server holds. `invalid_value_sentence` is that rule's one implementation, and it interpolates only the member path.
* `BUCKET_NAME_PATTERN`'s doc, 130 lines further down in the same file, states the opposite: that the pattern is "Reported in the refusal message so a caller sees the requirement it failed, the way the framework's own `@pattern` violation does". Nothing reports it: the constant reaches only `ViolationKind::Pattern(..)` inside `refuse_preferences`, and the sentence this service words that violation with (`constraint_message` -> `violation_sentence` -> `invalid_value_sentence`) drops it.

So the constant's doc describes a message this crate cannot emit, and the crate's own wire test asserts the opposite — it requires the sentence to WITHHOLD the server's requirement. The two statements cannot both be maintained: a future fixer reading `BUCKET_NAME_PATTERN`'s doc as the rule (the doc sits directly on the value that would be interpolated) would add the pattern to the refusal message and break `pattern_validation_message::a_pattern_violation_is_worded_as_the_one_sentence`, which is exactly the regression the earlier reworded-message work removed.

The defect is confined to the stale statement: the implemented rule, every response and every existing test stay exactly as they are.

## Evidence

Side 1 — the implemented rule, stated and implemented:
`services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:529-531`:
```
/// * a `@pattern`: the member path alone ([`invalid_value_sentence`]), since the
///   requirement is a regular expression the server holds and this service states
///   neither it nor the value that failed it.
```
and its one implementation, `src/state.rs:566-568`:
```
pub fn invalid_value_sentence(member: &str) -> String {
    format!("The value provided for {member} isn't valid.")
}
```
reached for every `@pattern` violation at `src/state.rs:553-555`:
```
        ViolationKind::Pattern(_) => {
            Some(invalid_value_sentence(&model_member_path(&violation.path)))
        }
```
(note the pattern payload is discarded by the `_`).

Side 2 — the contradicting statement, on the constant itself, `src/state.rs:656-661`:
```
/// The modeled `@pattern` of `S3Bucket$BucketName`, copied verbatim from
/// `smithy_query(query="shape", shape="S3Bucket")` on this service's model.
///
/// Reported in the refusal message so a caller sees the requirement it failed, the
/// way the framework's own `@pattern` violation does.
pub const BUCKET_NAME_PATTERN: &str = r"(?=^.{3,63}$)(?!^(\d+\.)+\d+$)(...)";
```
Its only use is the `Violation` record `refuse_preferences` builds, `src/state.rs:770`:
```
            kind: ViolationKind::Pattern(BUCKET_NAME_PATTERN.to_string()),
```
whose message is then built by the renderer above (`src/state.rs:775`: `constraint_message(&violations)`), so the pattern never reaches a response.

Test coverage pinning side 1 over side 2 — `tests/all/pattern_validation_message.rs:147-161`:
```
        // The three things the sentence withholds: the aggregated envelope's prefix, the
        // value the caller sent, and the server's own requirement.
        for withheld in [
            "validation error",
            ".1.member.",
            "regular expression",
            owner.as_str(),
            bucket.as_str(),
        ] {
            assert!(
                !reply.message.contains(withheld),
```
That suite drives both `@pattern` members over the wire (rows at `tests/all/pattern_validation_message.rs:68-123`), and `tests/all/jit_node_access_gate_and_error_messages.rs:864-893` drives the handler-raised bucket-name refusals, so the implemented wording is fully covered and must not change.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:529-531` — the `@pattern` refusal states the member path alone and withholds the server's regular expression.
2. Read `src/state.rs:656-661` — `BUCKET_NAME_PATTERN`'s doc says the pattern is "Reported in the refusal message so a caller sees the requirement it failed".
3. Follow the constant's only use, `src/state.rs:770`, into `constraint_message` (`src/state.rs:541-558`) and `invalid_value_sentence` (`src/state.rs:566-568`): the `ViolationKind::Pattern` payload is matched with `_` and discarded, so no refusal message of this service ever carries the pattern.
4. Run `cargo test -p service-com-amazonaws-ssmguiconnect-ssmguiconnect pattern_validation_message` and observe the assertion at `tests/all/pattern_validation_message.rs:149-160` requiring the sentence to withhold "regular expression" — i.e. the behaviour `BUCKET_NAME_PATTERN`'s doc claims is forbidden by the crate's own test.
