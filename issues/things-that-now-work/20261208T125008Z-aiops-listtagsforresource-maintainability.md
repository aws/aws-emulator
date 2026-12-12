Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: c930132b07862879c695d17df5576b4fdcac02a6

# The tagging surface's "resolve resourceArn or answer the frontend's 404" step is implemented three times instead of single-homed in state

_Filed: 2026-12-08T12:50:08Z_
_Operation: ListTagsForResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c930132b07862879c695d17df5576b4fdcac02a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's stated doctrine is that a rule — and even the COMPOSITION of rules — every operation has to state the same way lives exactly once in `crate::state`. That doctrine was already applied to the policy operations: the "which 404" two-step was pulled out of `get_investigation_group_policy.rs` / `delete_investigation_group_policy.rs` into `state::resolved_policy_group` + `state::policy_group` / `state::policy_group_mut`, so neither handler decides it any more.

The analogous step for the TAGGING surface is still written out three times. Each of `ListTagsForResource`, `TagResource` and `UntagResource` resolves `resourceArn` through the group lookup and, on absence, builds the tagging frontend's own 404 itself — the same `group`/`group_mut` call, the same `Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)`, under the same four-line comment copied verbatim into all three files. `crate::state` owns only the MESSAGE (`TAGGING_RESOURCE_NOT_FOUND`); the decision to answer the frontend's shape instead of this service's modelled `ResourceNotFoundException` for an unresolvable `resourceArn` lives in the handlers, in triplicate.

That is the same drift the policy duplication allowed, one copy worse: a change to which shape or which message the tagging surface reports an absent resource with has to be made in three files, and nothing fails if only one or two are edited — the crate still compiles and the remaining operations keep the old answer, even though `tests/all/tagging_frontend_errors.rs` exists precisely to assert that all three answer identically.

The fix mirrors the accepted precedent: one state-level resolver pair (reporting and mutating, as `policy_group`/`policy_group_mut` already are) that hands back the group or the tagging frontend's not-found payload, which each handler lifts into its own `Scaffolded::NotFoundException` variant. Every status, error code, message and success body stays byte-identical, so no response and no existing test changes.

## Evidence

The doctrine, in this crate's own state module — `services/service-com-amazonaws-aiops-aiops/src/state.rs:416-420`:
```
// Two wordings, each single-homed here so every operation states the same failure
// the same way: the `ValidationException` message a bad input is refused with
// ([`validation_exception_message`], [`validation_message`]) and the
// `ResourceNotFoundException` message an absent resource is reported with
// ([`investigation_group_not_found`], [`investigation_group_policy_not_found`]).
```
and the precedent it was already applied to — `src/state.rs:296-318`:
```
    /// The group `identifier` names in `request_region` for a POLICY operation that
    /// needs a stored document, or the not-found answer the absent one of the two
    /// resources is reported through — the two-step every policy operation shares,
    /// through its one home ([`resolved_policy_group`]).
    pub fn policy_group(
...
    pub fn policy_group_mut(
```

Copy 1 — `src/ops/list_tags_for_resource.rs:168-174`:
```
        let group = store.group(&input.resource_arn, &region).ok_or_else(|| {
            // A tagging call is served by the tagging frontend, whose absent-resource
            // answer is 404 `NotFoundException` rather than this service's own
            // modelled `ResourceNotFoundException`; see
            // `crate::state::TAGGING_RESOURCE_NOT_FOUND`.
            crate::scaffolded::Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)
        })?;
```

Copy 2 — `src/ops/tag_resource.rs:202-210`:
```
        let group = store
            .group_mut(&input.resource_arn, &region)
            .ok_or_else(|| {
                // A tagging call is served by the tagging frontend, whose absent-resource
                // answer is 404 `NotFoundException` rather than this service's own
                // modelled `ResourceNotFoundException`; see
                // `crate::state::TAGGING_RESOURCE_NOT_FOUND`.
                crate::scaffolded::Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)
            })?;
```

Copy 3 — `src/ops/untag_resource.rs:185-193`:
```
        let group = store
            .group_mut(&input.resource_arn, &region)
            .ok_or_else(|| {
                // A tagging call is served by the tagging frontend, whose absent-resource
                // answer is 404 `NotFoundException` rather than this service's own
                // modelled `ResourceNotFoundException`; see
                // `crate::state::TAGGING_RESOURCE_NOT_FOUND`.
                crate::scaffolded::Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)
            })?;
```

`grep -n TAGGING_RESOURCE_NOT_FOUND src` shows the selection happening in all three handlers while `crate::state:1397` owns only the sentence:
```
src/state.rs:1397: pub const TAGGING_RESOURCE_NOT_FOUND: &str = "Resource was not found";
src/ops/list_tags_for_resource.rs:173: crate::scaffolded::Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)
src/ops/untag_resource.rs:192: crate::scaffolded::Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)
src/ops/tag_resource.rs:209: crate::scaffolded::Scaffolded::not_found(crate::state::TAGGING_RESOURCE_NOT_FOUND)
```

Test coverage that must stay green and byte-identical — `tests/all/tagging_frontend_errors.rs:11-20`, which pins exactly this shared step for all three operations:
```
//! The rule under test: the operations bound directly on the service — the shared
//! TAGGING surface, `ListTagsForResource`, `TagResource` and `UntagResource`, the only
//! three in the service shape's own `operations` list
//! (`smithy_query(query="digest")`) — report a `resourceArn` that resolves to no
//! resource as HTTP 404 with the tagging frontend's own error code
//! `NotFoundException`, in the `x-amzn-errortype` header a restJson1 client resolves
//! the error shape from AND in the body's `__type`
```
plus `tests/all/resource_tags.rs`, `tests/all/tag_write_last_modified_stamp.rs` and `tests/all/untag_resource_record_stamp.rs`, which exercise the resolved (200) path of the same three handlers.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-aiops-aiops/src/ops/list_tags_for_resource.rs:168-174`: the resolve-`resourceArn`-or-tagging-404 step, with its four-line comment
2. Read `src/ops/tag_resource.rs:202-210` and `src/ops/untag_resource.rs:185-193`: the same step and the same comment again, twice more
3. Compare with `src/state.rs:296-318`, where the policy operations' analogous two-step was single-homed as `policy_group`/`policy_group_mut` over `resolved_policy_group` for exactly this reason
4. Change which shape or message the tagging surface reports an absent resource with in ONE of the three handlers: the crate still compiles and the other two keep the old answer, which is the drift this duplication allows
5. Note `grep -n TAGGING_RESOURCE_NOT_FOUND src` lists three handler call sites against one state-level constant
