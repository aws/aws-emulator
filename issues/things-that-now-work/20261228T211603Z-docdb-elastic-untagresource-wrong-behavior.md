Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# The tag-write suite's stated rule names the wrong not-found class (modelled ResourceNotFoundException with a resourceType), contradicting its own assertions and both tag-write handlers

_Filed: 2026-12-28T21:16:03Z_
_Operation: UntagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/resource_tag_writes.rs` opens with the rule the suite claims to assert for `TagResource` and `UntagResource`, and that rule states the refusal for an ARN the store holds no resource under as the service's own modelled `404 ResourceNotFoundException` "whose `resourceType` follows the ARN's own resource segment".

That is not what this crate does, and the SAME FILE says so twice over:

* its own constants (lines 42-47) state the opposite — the refusal is the shared tagging frontend's `NotFoundException`, "not the service's own modelled not-found", whose "sentence names neither the resource looked for nor the ARN asked about";
* its own assertion (lines 736-739) requires `resourceType` and `resourceId` to be ABSENT from the body, i.e. the exact opposite of the header's "whose `resourceType` follows the ARN's own resource segment";
* the handlers answer `state::tagged_resource_not_found()`, which builds an UNMODELLED `NotFoundException` carrying `message` and nothing else — no `resourceType`, no `resourceId`.

The sibling suite for the tag READ (`tests/all/resource_tags.rs:9-11`) words the very same rule correctly, so the write suite is the single stale statement in the tagging area.

The code is right and the suite's assertions are right; the suite's STATED rule is wrong. Its two supporting constants `CLUSTER_TYPE`/`SNAPSHOT_TYPE` are documented (line 33) as "The AWS resource type NAMES this service reports in `resourceType`" while the suite uses them only as local kind labels and never asserts a `resourceType` at all. A maintainer who reads the stated rule as the contract — it is the first thing in the file, and it is the only place in the crate that says the tag writes answer the modelled not-found — would change `tag_resource.rs`/`untag_resource.rs` to raise `ResourceNotFoundException` and regress the already-fixed tag-not-found class and header behaviour.

## Evidence

The stated rule, `tests/all/resource_tag_writes.rs:5-12`:
```
//! The rule these suites assert: **a tagging write edits the tag map persisted on the
//! record its `resourceArn` names, and nothing else** — `TagResource` MERGES the map it
//! carries into the stored one (...), `UntagResource` removes exactly the keys it names and is a no-op
//! for a key the resource does not carry, and a write against an ARN this emulator
//! holds no resource under is refused 404 `ResourceNotFoundException` — whose
//! `resourceType` follows the ARN's own resource segment — with nothing persisted.
```

The same file, `tests/all/resource_tag_writes.rs:42-47`:
```
/// The wire error CODE, and the whole message, an ARN-addressed tag call answers for an
/// ARN that names no resource: the shared tagging frontend in front of this service
/// refuses it, not the service's own modelled not-found, so the code is that frontend's
/// and the sentence names neither the resource looked for nor the ARN asked about.
const TAGGING_NOT_FOUND_CODE: &str = "NotFoundException";
const TAGGING_NOT_FOUND_SENTENCE: &str = "Resource was not found";
```

And what it actually asserts, `tests/all/resource_tag_writes.rs:724-739`:
```
            assert_eq!(
                error_code(&body),
                TAGGING_NOT_FOUND_CODE,
...
            // The generic refusal names no resource back: a tag call addresses any
            // resource class through one ARN member.
            assert!(
                body["resourceType"].is_null() && body["resourceId"].is_null(),
                "case {case:?}: the generic refusal names no resource, got {body}"
            );
```

The handler, `src/ops/untag_resource.rs:153-159` (identically `src/ops/tag_resource.rs:157-163`):
```
        let Some(tags) = guard.tags_of_mut(&input.resource_arn) else {
            // An ARN-addressed tag call is served by the shared tagging frontend in front
            // of this service, so an ARN that resolves to no resource is refused with that
            // frontend's own code and generic sentence rather than with this service's
            // modelled not-found.
            return Err(state::tagged_resource_not_found());
        };
```

What that constructor builds, `src/state.rs:1595-1601`:
```
pub fn tagged_resource_not_found<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        TAGGING_NOT_FOUND_CODE,
        TAGGING_NOT_FOUND_STATUS,
        TAGGED_RESOURCE_NOT_FOUND,
    )
}
```
with `src/state.rs:1584` `pub const TAGGING_NOT_FOUND_CODE: &str = "NotFoundException";` and `src/state.rs:1571` `pub const TAGGED_RESOURCE_NOT_FOUND: &str = "Resource was not found";` — a payload that carries neither `resourceType` nor `resourceId`, unlike `not_found()` (`src/state.rs:1554-1559`) which populates both.

The correct wording of the same rule, `tests/all/resource_tags.rs:6-11`:
```
//! The rule these suites assert: **`ListTagsForResource` reports exactly the tag map
//! persisted on the resource its `resourceArn` names** — ... and, when this emulator holds no resource under that ARN, the shared
//! tagging frontend's 404 `NotFoundException` stating its generic sentence and nothing
//! else.
```

Stale constant doc, `tests/all/resource_tag_writes.rs:33-40`:
```
/// The AWS resource type NAMES this service reports in `resourceType`.
...
const CLUSTER_TYPE: &str = "Cluster";
const SNAPSHOT_TYPE: &str = "Snapshot";
```
used only as kind labels at lines 304 and 631-638; no `resourceType` is asserted anywhere in the file.

Test coverage: `tests/all/resource_tag_writes.rs::writing_tags_on_an_absent_resource_is_a_not_found`, `tests/all/tagging_frontend_not_found_class.rs`, `tests/all/tagging_not_found_sentence.rs` and `tests/all/tag_write_refusal_error_type.rs` all pin the frontend `NotFoundException` behaviour the handlers implement; none of them pins the stated rule.

## Steps to Reproduce

1. Read the module header of `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/tests/all/resource_tag_writes.rs` lines 5-12 — the rule it says the suite asserts for the tag writes ends "...is refused 404 `ResourceNotFoundException` — whose `resourceType` follows the ARN's own resource segment".
2. Read lines 42-47 of the same file: `TAGGING_NOT_FOUND_CODE = "NotFoundException"`, documented as the frontend's own code, "not the service's own modelled not-found".
3. Read lines 724-739 of the same file: the test asserts `error_code(&body) == "NotFoundException"` and that `body["resourceType"]` and `body["resourceId"]` are null.
4. Read `src/ops/untag_resource.rs:153-159` and `src/ops/tag_resource.rs:157-163`: both answer `state::tagged_resource_not_found()`.
5. Read `src/state.rs:1584-1601`: that constructor answers the unmodelled `NotFoundException` / `"Resource was not found"` with no `resourceType` and no `resourceId`.
6. Compare with `tests/all/resource_tags.rs:6-11`, which states the same rule correctly for the tag read.
