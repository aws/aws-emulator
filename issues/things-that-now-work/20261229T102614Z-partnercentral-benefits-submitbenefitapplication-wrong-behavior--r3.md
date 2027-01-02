Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 7515cf1a9ebd97b6b0ae8516f5ff3bf19fcbbb7e

# set_status documents recording a status transition with `touch` alone, the write the crate's own revision rule forbids and no handler makes

_Filed: 2026-12-29T10:26:14Z_
_Operation: SubmitBenefitApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7515cf1a9ebd97b6b0ae8516f5ff3bf19fcbbb7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BenefitApplication::set_status` tells its callers to record the transition "with touch or revise, whichever that transition is", offering `touch` — which advances `UpdatedAt` without moving the revision or closing a recall's idempotency window — as a legitimate way to record a status change. The crate's rule immediately below says the opposite: `revise` documents that EVERY call that changes the stored record moves the revision, "equally a status transition the caller drove", and `touch`'s own doc says "every change to the stored application also moves its revision, so a handler records its write with revise". All three status transitions in the crate (submit, cancel, recall) accordingly call `revise`, and `touch` is a `pub` method with exactly one caller in the whole crate — `revise` itself. The sanctioned-but-unused option is exactly the behaviour a fixed issue removed ("A submit moves the application's status but leaves Revision unchanged, while the other two status transitions bump it"), so the doc under `set_status` still directs a caller to the write that was reverted, on a method the crate exports.

## Evidence

state.rs:1313-1317 (set_status): "/// Neither `UpdatedAt` nor the revision is touched here: the caller records the write" / "/// with [`BenefitApplication::touch`] or [`BenefitApplication::revise`], whichever" / "/// that transition is." followed by `pub fn set_status(&mut self, status: &str, reason: Option<String>)`.

state.rs:1290-1296 (touch, the option it offers): "/// The timestamp half of recording a write: every change to the stored application" / "/// also moves its revision, so a handler records its write with" / "/// [`BenefitApplication::revise`], which advances both." / `pub fn touch(&mut self, now_millis: i64) { self.updated_at_millis = bump_millis(self.updated_at_millis, now_millis); }`

state.rs:1373-1386 (revise, the rule): "The revision is the application's optimistic-concurrency token — the `Revision` a write has to carry to be accepted — so EVERY call that changes the stored record moves it: a change to the application's own content, and equally a status transition the caller drove" / "Any such change also ENDS a recall's idempotency window".

The three transitions all take the other branch: ops/submit_benefit_application.rs:207-210 `application.set_status(crate::state::STATUS_IN_REVIEW, None); application.revise(now);`; ops/cancel_benefit_application.rs:252-253 `application.set_status(crate::state::STATUS_CANCELED, input.reason); application.revise(now);`; ops/recall_benefit_application.rs:324-328 `application.set_status(crate::state::STATUS_PENDING_SUBMISSION, Some(input.reason)); application.revise(now);`. `grep '\.touch(' ` over the crate returns exactly one call site: state.rs:1385, inside `revise`.

Test coverage: tests/all/status_transition_revision.rs pins that every status transition moves the revision, i.e. the `touch`-only option the doc offers is pinned not to exist.

## Steps to Reproduce

1. Read state.rs:1313-1317 and note that a caller of `set_status` is told to record the transition with `touch` OR `revise`.
2. Read state.rs:1290-1296 and state.rs:1373-1386 and note both state that every change to the record — a caller-driven status transition included — moves the revision, so `touch` alone is not a valid way to record one.
3. grep '\.touch(' across the crate: the only call site is state.rs:1385 inside `revise`; no handler records a transition with `touch`.
4. Compare with the fixed issue 'A submit moves the application's status but leaves Revision unchanged, while the other two status transitions bump it': the sentence still documents that reverted write as an option on an exported method.
