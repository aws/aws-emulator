Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: 7fbb14e5ef1a613010b57948ece71956e64cefc5

# The "word a server error and attribute it in one step" rule is implemented twice in state/audit.rs, so the two copies can drift

_Filed: 2027-01-02T08:04:14Z_
_Operation: SendActivationCode | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7fbb14e5ef1a613010b57948ece71956e64cefc5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AuditedCall` carries two assemblers for the modelled `InternalServerException` a state-changing call of this service answers, and they are the same logic written twice: set the record's outcome, then build the exception from the sentence handed in. The only thing that differs between the two copies is WHICH outcome constant is named. The crate itself states that this is one rule ("Wording the error and attributing it are ONE step on purpose"), yet the step is coded once per outcome, so a change to how this service assembles or words a server error — another member on the shape, a prefix on the sentence, a different way of marking the record — has to be made in both bodies, and a change made in one silently leaves the other behind.

This is the same defect shape as the already-fixed `activateemailcontact-maintainability` finding ("The 'modelled 400 blaming one named input member' envelope is assembled twice in state.rs, so the two copies can drift"), applied to the server-error envelope instead of the 400 envelope. The fix is the same shape too: one private assembler taking the outcome and the sentence, with the two public methods naming their outcome through it. Every response and every existing test stays byte-for-byte unchanged — the outcome each method sets and the message each returns are exactly what they are today.

## Evidence

Both copies, in the same file:

services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state/audit.rs:128-133
```rust
    pub fn store_unavailable(&mut self, why: &str) -> InternalServerException {
        self.ended(OUTCOME_UNAVAILABLE);
        InternalServerException {
            message: why.to_string(),
        }
    }
```

services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state/audit.rs:141-146
```rust
    pub fn failed_to_serve(&mut self, why: &str) -> InternalServerException {
        self.ended(OUTCOME_FAILED);
        InternalServerException {
            message: why.to_string(),
        }
    }
```

The rule the two copies implement, stated once above the second of them — audit.rs:138-140:
```rust
    /// Wording the error and attributing it are ONE step on purpose: a server error is
    /// the emulator failing, not a refusal, so no exit that answers one can leave the
    /// outcome at the [`OUTCOME_REFUSED`] fallback.
```

Both are reached from handlers of this service: `SendActivationCode` is the one operation that reaches BOTH — src/ops/send_activation_code.rs:186-188 `audited.store_unavailable(crate::state::STORE_UNAVAILABLE)` and src/ops/send_activation_code.rs:236-238 `audited.failed_to_serve("the activation code could not be generated")`.

Precedent for this exact defect shape in this crate (already fixed): issue `20261213T054151Z-notificationscontacts-activateemailcontact-maintainability.md` — "The 'modelled 400 blaming one named input member' envelope is assembled twice in state.rs, so the two copies can drift".

Test coverage that pins both copies and must keep passing unchanged:
* `src/state/audit.rs:196` `a_server_error_is_never_attributed_as_a_refusal` — drives `store_unavailable` and `failed_to_serve` and asserts the outcome each records (`OUTCOME_UNAVAILABLE` / `OUTCOME_FAILED`).
* `src/state/audit.rs:246` `a_server_error_is_worded_with_the_reason_it_was_handed` — drives both methods and asserts `message` is the sentence handed in.

## Steps to Reproduce

1. Open services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state/audit.rs and read lines 128-146.
2. Observe that `AuditedCall::store_unavailable` and `AuditedCall::failed_to_serve` have identical bodies apart from the outcome constant passed to `self.ended(..)`: both call `self.ended(<outcome>)` and then return `InternalServerException { message: why.to_string() }`.
3. Read the doc comment at lines 138-140, which states that wording the error and attributing it are ONE step — a rule now coded once per outcome rather than once.
4. Simulate a drift: change only `store_unavailable` (e.g. prefix the sentence, or stop calling `self.ended`). Nothing in the crate flags that `failed_to_serve` still does it the old way; `cargo test -p service-com-amazonaws-notificationscontacts-notificationscontacts` still exercises the two methods through separate assertions in `a_server_error_is_never_attributed_as_a_refusal` and `a_server_error_is_worded_with_the_reason_it_was_handed`, so the two server-error exits of SendActivationCode can answer differently.
5. Confirm the fix is response-preserving: collapsing both into one private assembler parameterised by the outcome leaves every status, body and outcome identical, and both existing unit tests pass unchanged.
