Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 3156c3ea09781f85f6f9bce4853c048b45529345

# CreateScope's idempotency replay ignores the Region the request was made in, so a token reused in another Region answers with the first Region's scope and mints nothing

_Filed: 2026-12-08T22:28:16Z_
_Operation: CreateScope | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3156c3ea09781f85f6f9bce4853c048b45529345`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A scope's Region is part of its stored identity in this crate: it is the Region the create request was made in, it is the Region segment of the `scopeArn` the create answers with, and it is what the per-account/Region `SCOPE_QUOTA` is counted against. But the `@idempotencyToken` replay path compares only `targets` and `tags`, and `scope_idempotency` is keyed by the token alone — nothing in the comparison, and nothing in the map's key, carries a Region.

So a `CreateScope` signed for Region B, carrying a `clientToken` that already minted a scope in Region A with the same `targets`/`tags`, is treated as a replay: the handler returns before the Region-B quota check and before the mint, and answers 200 with Region A's `scopeId` and Region A's `scopeArn`. The caller asked for a scope in Region B, is told the call succeeded, and Region B still holds no scope (its quota slot remains free, so a later tokenless create there succeeds and mints a second, different scope). That is exactly what the handler's own comment says the comparison exists to prevent: the request did not ask for "the same scope".

The same code shape exists on `CreateMonitor`/`CreatePerformanceMonitor` (their replays also return an ARN built from the first call's Region), but only the scope record stores a Region as identity and only the scope quota is counted per Region, which is why this is filed on `CreateScope`.

No test pins the cross-Region case: every replay assertion in the suite is made in the harness's single default Region (tests/all/scope_target_set.rs:287-336), so comparing the Region leaves those assertions unchanged.

## Evidence

The rule the handler states, src/ops/create_scope.rs:189-191:
```
// The `@idempotent` replay: the same `clientToken` answers with the scope
// it already minted, and only when this request asks for the same scope —
// a token reused with different parameters is a conflict.
```
The code under it, src/ops/create_scope.rs:192-206, resolves the token with no Region in the lookup and answers with whatever scope it finds:
```
if let Some(token) = input.client_token.as_deref() {
    let minted = state.scope_idempotency.get(token).cloned();
    if let Some(scope) = minted.and_then(|scope_id| state.scopes.get(&scope_id)) {
        if scope.matches_create(&input) {
            return Ok(output(scope));
        }
```
The comparison it calls, src/state.rs:313-324 — the doc defines it as "Whether this record is the one `CreateScope` would mint for `input` — the comparison an idempotent replay makes before answering with it, so a `clientToken` reused with DIFFERENT parameters conflicts instead of quietly answering with the first call's scope", while the body compares two members only:
```
pub fn matches_create(&self, input: &CreateScopeInput) -> bool {
    same_targets(&self.targets, &deduped_targets(&input.targets))
        && self.tags == tags_of(input.tags.as_ref())
}
```
What the mint actually derives from the request, and which the comparison therefore omits — src/ops/create_scope.rs:184 `let region = crate::state::request_region(ctx.parts());`, used at line 245 for the ARN (`crate::state::resource_arn(&region, crate::state::SCOPE_RESOURCE, &scope_id)`), at line 249 for the record (`region,`), and at line 213 for the quota (`if state.scopes_in_region(&region) >= crate::state::SCOPE_QUOTA`).

That the Region is identity, src/state.rs:277-281:
```
/// The Region this scope lives in: the one the create request was made in,
/// which is also its ARN's Region segment. A scope is a per-account/Region
/// resource, so this is what [`SCOPE_QUOTA`] is counted per
pub region: String,
```
and src/state.rs:1070-1078 (`scopes_in_region`): "How many scopes this account holds in `region` — what [`SCOPE_QUOTA`] is counted against, so a create claims a slot in the Region its request was made in and leaves every other Region's slot alone."

Test coverage: tests/all/scope_quota.rs:253-316 pins "each Region holds its own scope" via `create_scope_in(region, ...)` but never with a shared `clientToken`; tests/all/scope_target_set.rs:287-336 pins the replay comparison only within one Region.

## Steps to Reproduce

1. Sign a `CreateScope` for us-east-1 with body {"targets": [{"region": "us-east-1", "targetIdentifier": {"targetId": {"accountId": "123456789012"}, "targetType": "ACCOUNT"}}], "clientToken": "<uuid T>"} — 200, note the returned `scopeId` and `scopeArn` (ARN Region segment us-east-1).
2. Sign the IDENTICAL body (same `clientToken` T) for eu-west-1 and call `CreateScope` again.
3. Observe 200 with the FIRST call's `scopeId` and an `scopeArn` whose Region segment is us-east-1, not eu-west-1 — the handler took the replay branch at src/ops/create_scope.rs:192-206 before the Region-B quota check.
4. Confirm nothing was minted in eu-west-1: sign a tokenless `CreateScope` for eu-west-1 with the same body — it succeeds with a NEW `scopeId` (the Region's `SCOPE_QUOTA` slot was never claimed by step 2), so the step-2 success reported a scope that never existed in the Region the request addressed.
