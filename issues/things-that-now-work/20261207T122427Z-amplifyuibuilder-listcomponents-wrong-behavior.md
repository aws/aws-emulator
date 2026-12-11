Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 634a224719043ec43648a8577816a559af6ff25d

# The seam-list census is a hand-typed constant, so a seam added to src/service.rs without a bullet is checked by nothing — contradicting the constant's own doc

_Filed: 2026-12-07T12:24:27Z_
_Operation: ListComponents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `634a224719043ec43648a8577816a559af6ff25d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/seam_list_states_the_code.rs` is the suite that holds `src/service.rs`'s seam list to the seams that file actually implements. Its module doc claims the check generalises over EVERY seam the file implements, so that "a seam this service edits later is covered without a new row", and the doc of the `SEAMS` constant claims "The test checks this list against the file both ways, so a seam added to or dropped from the file without its bullet fails here".

Neither claim holds for the code under those comments. `SEAMS` is a hand-typed `const SEAMS: [Seam; 5]`, and the only enumeration the test performs is `for seam in SEAMS`. Nothing anywhere in the suite reads the `impl Service for EmulatedService` block of `src/service.rs` to discover which seams the file implements. So the "added to the file" direction does not exist: a seam implemented in `src/service.rs` but absent from `SEAMS` and from the module-doc bullet list is checked by nothing at all, and the header-count assertion (`list.counted == Some(list.bullets.len())`) only compares the header's number word with the bullets it already has — it never compares either against the file.

The "dropped from the file" direction is also incomplete. `body_of(source, seam.name)` — the only statement that consults the file — is reached after `if !seam.answers_an_option { continue; }`. `can_handle` carries `answers_an_option: false`, so its row short-circuits before `body_of` runs: removing `can_handle` from `src/service.rs` entirely leaves this suite green, even though its bullet would still be in the module doc.

The consequence is the harm the suite states it exists to prevent: the seam list and the code can drift in the one direction (a newly overridden seam) that silently leaves an editor with no documented rule for behaviour this service depends on — and this service does override three seams (`override_operation`, `override_refusal`, `override_routing_error`) whose wiring is what makes every response leave untyped and through the front door.

## Evidence

The claim, in the suite's module doc — services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/tests/all/seam_list_states_the_code.rs:13-16:

    //! The rows span what the rule generalises over: EVERY seam of
    //! `smithy_server_runtime::Service` this file implements is checked, whichever way it is
    //! worded and whether it keeps the default or replaces it, so a seam this service edits
    //! later is covered without a new row.

The same claim on the constant — tests/all/seam_list_states_the_code.rs:46-49:

    /// The seams this file implements, as `smithy_server_runtime::Service` declares them. The
    /// test checks this list against the file both ways, so a seam added to or dropped from
    /// the file without its bullet fails here.
    const SEAMS: [Seam; 5] = [

The code under it — tests/all/seam_list_states_the_code.rs:290-307 (the only iteration in the suite, over the hand-typed constant; the only consultation of the file is `body_of`, reached only for option-answering seams):

        for seam in SEAMS {
            let case = seam.name;
            let count = bulleted.get(seam.name).copied().unwrap_or_default();
            assert_eq!(
                count, 1,
                "case {case:?}: every seam this file implements is bulleted exactly once, got \
                 {count} bullets for it"
            );
            ...
            if !seam.answers_an_option {
                continue;
            }
            let body = body_of(source, seam.name);

The only other assertion that could have closed the loop compares the header's count with the bullets, never with the file — tests/all/seam_list_states_the_code.rs:280-288:

        assert_eq!(
            list.counted,
            Some(list.bullets.len()),
            "case \"the seam list's header\": the header counts {:?} seams but the list has {} \
             bullets ({:?})",

The row whose body is never read — tests/all/seam_list_states_the_code.rs:66-69:

        Seam {
            name: "can_handle",
            answers_an_option: false,
        },

The file the claim is about does implement these seams and nothing derives that set — src/service.rs:117, 127, 147, 194, 208 declare `can_handle`, `override_operation`, `override_refusal`, `override_routing_error`, `override_framework_error`, and src/service.rs:16-17 states the counted header the suite parses:

    //! Five opt-in seams are yours to change; every one defaults to the framework's
    //! own behaviour, so an unedited service still routes and answers correctly:

Test coverage: `seam_list_states_the_code.rs::the_seam_list_documents_each_seam_once_and_states_what_the_code_does` (line 269) and `::a_request_that_names_no_operation_leaves_through_the_front_door` (line 348) are the suite's two tests; both pass today, and both would keep passing with a sixth seam implemented in `src/service.rs` and documented nowhere.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/tests/all/seam_list_states_the_code.rs and read lines 13-16 and 46-48: the suite claims every seam `src/service.rs` implements is checked, and that a seam added to or dropped from that file without its bullet fails here.
2. Read lines 49-70: `SEAMS` is a hand-typed constant of five rows; nothing derives it from `src/service.rs`.
3. Grep the whole suite for any scan of the file's `impl Service` block (e.g. `impl Service`, `fn override`, `trait`): the only place the file is consulted is `body_of(source, seam.name)` at line 307, called with a name that already comes from `SEAMS`.
4. Conclude that adding a sixth `Service` seam to src/service.rs, with no bullet and no `SEAMS` row, fails no assertion: `list.counted == list.bullets.len()` still holds (neither changed) and the `for seam in SEAMS` loop never sees it.
5. Confirm the second hole: `can_handle` has `answers_an_option: false` (line 66-69), so line 304-306 `continue`s before `body_of`, and deleting `fn can_handle` from src/service.rs:117 leaves the suite green while its bullet stays in the module doc.
