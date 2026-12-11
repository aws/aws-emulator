Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: b35a37ebf3037bac33d4ac2bf4f63727ff6140fe

# The state module's idempotency-token section states the token mapping is released with the record for every create, while ClientTokens' own doc carves the codegen job out of exactly that rule

_Filed: 2026-12-08T23:01:55Z_
_Operation: StartCodegenJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b35a37ebf3037bac33d4ac2bf4f63727ff6140fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` states the idempotency-token rule twice, at two levels, and the two statements disagree about the codegen job.

The module-level section "## The idempotency token" states the rule as holding for EVERY create of the service without exception: "Every create of this service that carries a `clientToken` remembers it the same way ... a retry is answered from that record, and the mapping is released with the record, so no kind's token map can outlive its records". There is no qualification, and the four kinds it generalises over are the four creates (`CreateComponent`, `CreateForm`, `CreateTheme`, `StartCodegenJob`), each of which remembers a token through `ClientTokens::remember`.

The doc on `ClientTokens` itself — the very type the module doc points at as the one place the rule lives — says the opposite for one of those kinds: "The codegen job is the kind whose map rests on no removal: this service models no delete of a job, so nothing releases its tokens and its map is bounded by [`CODEGEN_JOB_QUOTA`] through the one entry each start remembers."

So the file both asserts that the mapping is released with the record for every create's token and asserts that nothing releases the codegen job's. The code sides with the second statement: `ClientTokens::release` is reached only from `remove_record`, which only `remove_component`, `remove_form` and `remove_theme` call — there is no `remove_codegen_job`, so `codegen_job_tokens` is written by `StartCodegenJob` and never released.

This is the same shape of defect as the already-fixed ClientTokens quota census (20261206T082113Z-amplifyuibuilder-deletetheme-wrong-behavior) and the fixed cursor-counter census: a doc enumerating which kinds a shared rule covers is at odds with the per-kind statement of the same rule, so an editor reading the module doc first is told the codegen-job token map is released on removal, which the type's own doc explicitly denies and no code does. Fixing it means amending the module-level sentence to carry the carve-out the type's doc already states — not reversing anything the earlier fix introduced.

## Evidence

The blanket claim — `services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs:83-94`:
```
//! ## The idempotency token
//!
//! Every create of this service that carries a `clientToken` remembers it the
//! same way, and there is ONE place that rule lives: [`ClientTokens`], the map
//! each stored kind keeps beside its records. A token names the record it
//! created within the (appId, environmentName) the create addressed, a retry is
//! answered from that record, and the mapping is released with the record, so no
//! kind's token map can outlive its records — the three steps differ only in
//! which collection the record is resolved in and where that record carries its
//! id, exactly as [`classify_id_miss`], [`record_named`], [`remove_record`] and
//! [`ComAmazonawsAmplifyuibuilderAmplifyuibuilderState::mint_unused_id`] factor
//! the store's sibling per-kind rules.
```

The carve-out, in the same file, on the type the sentence above names — `src/state.rs:366-375`:
```
/// The one place the idempotency-token rule lives, in the one shape every stored
/// kind of this service holds it in: a `clientToken` names the record it created,
/// scoped to the (appId, environmentName) the create addressed; a retry reports
/// that record ([`Self::replayed`]); and the mapping is forgotten when the record
/// is removed ([`Self::release`]), so a token map cannot outlive the records its
/// entries name — the condition [`COMPONENT_QUOTA`], [`FORM_QUOTA`] and
/// [`THEME_QUOTA`] bound the store under, one quota per deletable kind. The
/// codegen job is the kind whose map rests on no removal: this service models no
/// delete of a job, so nothing releases its tokens and its map is bounded by
/// [`CODEGEN_JOB_QUOTA`] through the one entry each start remembers.
```

The code that settles which of the two is true — `release` is reached only through `remove_record`, `src/state.rs:1694-1711`:
```rust
fn remove_record<T>(
    collections: &mut HashMap<EnvironmentKey, Vec<T>>,
    tokens: &mut ClientTokens,
    ...
    tokens.release(&key, id);
    Some(removed)
}
```
and its only three callers are `remove_component` (`src/state.rs:949-963`), `remove_form` (`src/state.rs:1117-1131`) and `remove_theme` (`src/state.rs:1324-1338`). There is no `remove_codegen_job` anywhere in the crate, while `StartCodegenJob` does remember a token: `src/ops/start_codegen_job.rs:249-251`
```rust
        if let Some(token) = input.client_token {
            store.remember_codegen_job_token(key, token, id);
        }
```

Coverage: `tests/all/client_token_bookkeeping.rs` and `tests/all/client_token_release_under_the_quota.rs` exercise the replay/remember/release rule per kind; nothing pins the module-level sentence, which is why the two statements can disagree.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs at line 83 and read the "## The idempotency token" section: "Every create of this service that carries a `clientToken` ... the mapping is released with the record, so no kind's token map can outlive its records".
2. Read the doc on `ClientTokens` in the same file at lines 366-375: "The codegen job is the kind whose map rests on no removal: this service models no delete of a job, so nothing releases its tokens".
3. Grep the crate for `release(` and for `remove_record(`: `ClientTokens::release` is called only from `remove_record` (state.rs:1709), whose only callers are `remove_component` (state.rs:955), `remove_form` (state.rs:1123) and `remove_theme` (state.rs:1330). There is no `remove_codegen_job`.
4. Confirm `StartCodegenJob` nonetheless populates a `ClientTokens` map: src/ops/start_codegen_job.rs:249-251 calls `store.remember_codegen_job_token(...)`.
5. Conclude the module-level section states a rule for every create's token that the type's own doc and the code deny for one of them.
