Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmguiconnect#SSMGuiConnect
Issue-Commit: 601cca9b323e177a9ebd9cb1e72f9e411e3b6174

# Build the list-element violation path through the shared `element_member_path` instead of restating the 1-based position rule

_Filed: 2026-12-27T06:41:15Z_
_Operation: UpdateConnectionRecordingPreferences | Class: maintainability_

> _Note: this issue was identified against the code base at commit `601cca9b323e177a9ebd9cb1e72f9e411e3b6174`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::preference_violations` — the function `UpdateConnectionRecordingPreferences` consults before it writes — hand-rolls the `<list>.<position>.member.<member>` tail of the violation path, including the `index + 1` 1-based-position conversion, with a raw `path::join`/`path::element` span. The `service-common` crate, ALREADY a declared dependency of this crate and already imported from three of its files, exposes exactly that span as `service_common::validation::element_member_path(list_member, position, element_member)`, whose own documentation states it is "the shared home for it" precisely so that "each crate restating the 1-based rule" cannot come to "spell one position differently", and that crates carrying their own copy "are to be migrated onto this one rather than copied again".

The spelling is already written twice inside THIS crate: once in production (`state.rs`) and once in the crate's own `@pattern`-wording test (`src/state/pattern_refusal_wording.rs`), which reconstructs the identical five-segment path by hand. Both copies independently restate that a list element names its 1-based position followed by the collection step; if the framework's path builder ever changed that spelling, the production path and the shared helper (and the test's copy) could disagree, and `constraint_message`/`length_bound_sentence` match on that exact path text to decide how a refusal is worded.

The fix is confined to the production call site and changes no byte of any response: `path::join` concatenates its segments with `.`, so `path::join(&[path::member("ConnectionRecordingPreferences"), path::member("RecordingDestinations"), element_member_path("S3Buckets", index, "BucketName")])` produces the identical string, and the refusal sentence is in any case built from the member path alone. No dependency and no lockfile entry is added — `service-common` is already in `[dependencies]`. (The crate's stated reason for hand-rolling elsewhere — `mint_client_token`: "adding any dependency to this crate puts an entry in the workspace `Cargo.lock`" — therefore does not apply, and nothing in `preference_violations` states a justification for spelling the span itself.)

## Evidence

Hand-rolled span (production) — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:782-792`:
```
        .map(|(index, bucket)| Violation {
            // Spelled by the framework's own path builder, position included, so the
            // violation names the member exactly as the boundary walk would have — and
            // `constraint_message` maps that one spelling to the model's dotted path.
            path: path::join(&[
                path::member("ConnectionRecordingPreferences"),
                path::member("RecordingDestinations"),
                path::member("S3Buckets"),
                path::element(index + 1),
                path::member("BucketName"),
            ]),
```

The shared helper that already owns that span, and asks to be migrated onto — `services/common/src/validation.rs:3778-3796`:
```
/// The path of `element_member` on element `position` (0-BASED) of the list member
/// `list_member`, as the framework's own constraint walk spells one: the list member, the
/// element's 1-based position and the collection step, then the element's member —
/// `assetModelHierarchies.2.member.childAssetModelId`.
///
/// Pure [`path`] plumbing, and the shared home for it: a service that words its own clause
/// about a member of a list element has to name that member exactly as the walk names it,
/// and each crate restating the 1-based rule is how two of them come to spell one position
/// differently. Several service crates still carry their own copy
/// (`grep -rn 'fn element_member_path' services/*/src`); they are to be migrated onto this
/// one rather than copied again.
#[must_use]
pub fn element_member_path(list_member: &str, position: usize, element_member: &str) -> String {
    path::join(&[
        path::member(list_member),
        path::element(position + 1),
        path::member(element_member),
    ])
}
```

The same five-segment spelling restated a SECOND time inside this crate, in its own test — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state/pattern_refusal_wording.rs:227-233`:
```
        path: path::join(&[
            path::member("ConnectionRecordingPreferences"),
            path::member("RecordingDestinations"),
            path::member("S3Buckets"),
            path::element(1),
            path::member("BucketName"),
        ]),
```

The substitution is byte-identical because `join` is a plain `.`-concatenation — `vendor/smithy-schema-server/src/constraints.rs:86-101`:
```
    /// A list element names its 1-based position, then the collection step.
    pub fn element(position: usize) -> String {
        format!("{position}.{COLLECTION_STEP}")
    }
...
    /// Join segments into the path a message states.
    pub fn join(segments: &[String]) -> String {
        segments.join(".")
    }
```

No dependency is added — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/Cargo.toml:28`:
```
service-common = { path = "../common" }
```
already imported at `src/state.rs:795` (`::service_common::validation::quoted_echo_up_to`), `src/service.rs:93` and `src/state/authorization.rs:97`.

The call site reached from the handler — `src/state.rs:756-757` (`refuse_preferences` -> `preference_violations`) via `src/ops/update_connection_recording_preferences.rs:212`:
```
        if let Some(message) = crate::state::refuse_preferences(&input.connection_recording_preferences) {
```

Existing tests that pin the output and must keep passing unchanged: `src/state/pattern_refusal_wording.rs:128` `a_pattern_refusal_names_the_member_and_withholds_the_requirement`, `src/state/pattern_refusal_wording.rs:225` `the_sentence_drops_the_pattern_the_violation_record_carries` (asserts the sentence withholds `".1.member."`), `src/state/violation_value_elision.rs:129`, `tests/all/pattern_validation_message.rs:59`, and `tests/all/connection_recording_preferences.rs:1294` `an_input_outside_a_modeled_constraint_is_refused`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:782-792` and read the `path::join(&[... path::element(index + 1), path::member("BucketName")])` span inside `preference_violations`.
2. Open `services/common/src/validation.rs:3778-3796` and read `element_member_path`, whose doc states it is the shared home for that span and that crates carrying their own copy are to be migrated onto it.
3. Confirm `service-common` is already a dependency (`Cargo.toml:28`) and already imported by this very function (`src/state.rs:795`), so the migration adds nothing to `Cargo.toml` or `Cargo.lock`.
4. Confirm the substitution is byte-identical: `vendor/smithy-schema-server/src/constraints.rs:99-101` joins segments with `.`, so nesting the helper's already-joined tail inside the outer `path::join` yields the same string.
5. Note the same spelling is restated a second time in this crate at `src/state/pattern_refusal_wording.rs:227-233`, so the 1-based rule currently lives in three places (production, this crate's test, and the shared helper).
6. Replace the production span with `path::join(&[path::member("ConnectionRecordingPreferences"), path::member("RecordingDestinations"), ::service_common::validation::element_member_path("S3Buckets", index, "BucketName")])` and run the crate's suites (`pattern_refusal_wording`, `violation_value_elision`, `pattern_validation_message`, `connection_recording_preferences`) — every status, code, message and body is unchanged.
