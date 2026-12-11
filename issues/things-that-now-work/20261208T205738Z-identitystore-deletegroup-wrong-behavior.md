Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 953b9b084e2ce467063eea557bc84148cf06d306

# DeleteGroup's handler doc states DeleteUser answers not-found for an absent user; the sibling, its doc and its test all do the opposite

_Filed: 2026-12-08T20:57:38Z_
_Operation: DeleteGroup | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `953b9b084e2ce467063eea557bc84148cf06d306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `DeleteGroup` handler's module header justifies its own idempotent empty-200 by contrasting it with a sibling behaviour the crate does not have: it says `DeleteUser` reports a user it does not hold as not-found, and that "the two are deliberately left as their own recordings describe them". `delete_user.rs` says and does the exact opposite — an absent user id is the same empty success, and the not-found is reserved for an identity store the account does not have — and the crate's own `tests/all/delete_user.rs` pins that. So one handler's doc asserts a deliberate divergence between the two deletes that does not exist in the code, in the sibling's doc, or in the suite.

Nothing about the responses is wrong today: both deletes are idempotent, which is what the FIXED issue 20261029T220001Z required. The defect is the stale claim left behind in `delete_group.rs`, which tells the next reader that the non-idempotent `DeleteUser` behaviour is current and intentional — i.e. it invites reinstating exactly the behaviour that issue removed. The fix is to correct the sentence (DeleteGroup and DeleteUser answer an absent resource the same way); no response and no existing test changes. The same file family carries a second stale statement about this operation: `state.rs:68` still says group capacity "is released by `DeleteGroup` once that operation is implemented", while `DeleteGroup` is implemented and already releases it through `IdentityStoreData::remove_group`.

## Evidence

src/ops/delete_group.rs:9-16 — "The operation is `@idempotent` ... so a delete that finds no such GROUP still answers an empty 200 ... the sibling `DeleteUser` reports a user it does not hold as not found instead, which is the behaviour its own issue and units fixed, so the two are deliberately left as their own recordings describe them."

Contradicted by src/ops/delete_user.rs:11-14 — "The operation is `@idempotent`, so a delete of a user id the store no longer holds removes nothing and answers the same empty success; the modelled `ResourceNotFoundException` is reserved for an identity store this account does not have."

And by the code at src/ops/delete_user.rs:230-235:
```
audit.ended(if store.remove_user(&user_key).is_some() {
    crate::state::OUTCOME_DELETED
} else {
    crate::state::OUTCOME_UNCHANGED
});
Ok(DeleteUserOutput {})
```

Pinned by tests/all/delete_user.rs:364-386 — "An `@idempotent` delete of a user id the store does not hold is the empty success; only an identity store this account does not have is the modelled not-found", looping `DeleteUser` on `UNCREATED_ID` through `ok(...)` and `assert_empty_body`.

Second stale statement: src/state.rs:66-69 — "The number of groups one identity store will hold. ... capacity is released by `DeleteGroup` once that operation is implemented." — while src/state.rs:905-925 `remove_group` already releases it and src/ops/delete_group.rs:242 calls it.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-identitystore-awsidentitystore/src/ops/delete_group.rs` lines 9-16 and note the claim that `DeleteUser` answers not-found for a user the store does not hold.
2. Read `src/ops/delete_user.rs` lines 11-14 and 225-236: an absent user id removes nothing and returns `Ok(DeleteUserOutput {})`.
3. Run the crate's own suite: `tests/all/delete_user.rs:364-386` asserts HTTP 200 with an empty body for `DeleteUser` on `UNCREATED_ID`, so the DeleteGroup header's description of its sibling is false.
4. Read `src/state.rs:66-69` and compare with `src/state.rs:905-925` (`remove_group`) and `src/ops/delete_group.rs:242`: the capacity the comment says is released "once that operation is implemented" is already released.
