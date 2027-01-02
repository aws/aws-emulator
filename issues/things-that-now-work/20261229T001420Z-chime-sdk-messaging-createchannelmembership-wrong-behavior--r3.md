Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 2dc233c6ac01a3d57e32c63c02f8ad40808f405d

# moderation_refusal's census claims it decides member adds and removals, while those two go through membership_write_refusal and own_membership_refusal — which the same file documents as admitting a WIDER set of callers

_Filed: 2026-12-29T00:14:20Z_
_Operation: CreateChannelMembership | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2dc233c6ac01a3d57e32c63c02f8ad40808f405d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ChannelRecord::moderation_refusal` is introduced in `state.rs` as the ONE gate behind every action the moderator role carries, and its census enumerates those actions explicitly, naming "adding and removing members" among them and asserting that all of them "admit exactly the same callers".

Neither of those two actions is decided by that function. Adding a member — the single add and the batch add alike — is decided by `ChannelRecord::membership_write_refusal`, whose own doc, 50 lines below in the same `impl` block, states the opposite about who is admitted: the model's `Mode` rule over THREE roles, so that "the channel's own members add members to an UNRESTRICTED channel". Removing a member is decided by `own_membership_refusal` when the caller removes its own membership, and only reaches `moderation_refusal` when it removes someone else's.

So the set of callers admitted to a member add is strictly wider than the set `moderation_refusal` admits (a plain, unbanned member of an UNRESTRICTED channel passes one and is refused by the other), and the set admitted to a self-removal is a different set again. The behaviour the handlers implement is the one the model's `Mode` documentation states and the one this crate's tests pin (`membership_add_roles.rs::moderators_and_members_keep_the_mode_rule`, `own_membership_write_refusal.rs`); it is the CENSUS in `moderation_refusal` that is stale, and it is the statement a maintainer reads first when asking which gate a membership write passes.

The defect to fix is the census: `moderation_refusal`'s list must stop claiming the member add and the self-removal, which the crate decides elsewhere and deliberately admits more callers to. The gate itself and every response must stay exactly as they are — narrowing `membership_write_refusal` to the moderator/administrator pair would break the modelled `Mode` rule and the tests above.

## Evidence

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2271-2277` — "/// One function, so every action the moderator role carries — editing the channel,\n/// setting its expiry, deleting it, adding and removing members, moderators and bans,\n/// redacting a message, associating a channel flow, listing the sub-channels — admits\n/// exactly the same callers and words the refusal the one way this service words it." followed by `pub fn moderation_refusal(&self, caller: &str, administers: bool) -> Option<&'static str> { (!administers && !self.moderates(caller)).then_some(INSUFFICIENT_ACCESS_MESSAGE) }`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2330-2357` — the gate the adds actually call, contradicting that census in the same file: "/// The model states the rule on `CreateChannelRequest`'s `Mode` over THREE roles:\n/// administrators of the channel's app instance, moderators of the channel and the\n/// channel's own members add members to an UNRESTRICTED channel, and only\n/// administrators and moderators add members to a RESTRICTED one." and the code `let admitted = administers || self.moderates(caller) || (self.mode != "RESTRICTED" && !self.is_banned(caller) && self.is_member(caller));`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_membership.rs:277` — `if let Some(refusal) = channel.membership_write_refusal(&input.chime_bearer, administers) {` — the add passes `membership_write_refusal`, not `moderation_refusal` (which it reaches at line 285 only for the HIDDEN type).

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/batch_create_channel_membership.rs:302` — the same: `if let Some(refusal) = channel.membership_write_refusal(&input.chime_bearer, administers) {`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_membership.rs:234-251` — the REMOVAL splits: `if input.member_arn == input.chime_bearer { ... if let Some(refusal) = channel.own_membership_refusal(&input.chime_bearer) { return Err(forbidden(refusal)); } } else { ... if let Some(refusal) = channel.moderation_refusal(&input.chime_bearer, administers) {` — so only the removal of ANOTHER identity's membership is the census's.

* Test coverage pinning the wider set as correct: `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/membership_add_roles.rs:283-312` — "/// RULE: the other two roles the model's `Mode` documentation names are unchanged by the\n/// ... an UNRESTRICTED channel." `async fn moderators_and_members_keep_the_mode_rule()`; and `tests/all/own_membership_write_refusal.rs` for the self-removal path.

## Steps to Reproduce

1. Read `src/state.rs:2271-2277`: `moderation_refusal`'s census names "adding and removing members" among the actions it decides and states they "admit exactly the same callers".
2. Read `src/ops/create_channel_membership.rs:277` and `src/ops/batch_create_channel_membership.rs:302`: both adds call `membership_write_refusal`, never `moderation_refusal`, for the add decision.
3. Read `src/state.rs:2348-2356`: `membership_write_refusal` admits a third caller the census's gate refuses — `self.mode != "RESTRICTED" && !self.is_banned(caller) && self.is_member(caller)` — and its own doc states that as the model's rule over THREE roles.
4. Read `src/ops/delete_channel_membership.rs:234-251`: a caller removing its OWN membership is decided by `own_membership_refusal`, a fourth set again.
5. Expected (from the two docs read together): `moderation_refusal`'s census lists only the actions it actually decides; the add and the self-removal are named where their own gates are documented.
6. Actual: one function's doc claims two actions it does not decide, and asserts a caller set the sibling gate's own doc and `tests/all/membership_add_roles.rs::moderators_and_members_keep_the_mode_rule` both contradict.
