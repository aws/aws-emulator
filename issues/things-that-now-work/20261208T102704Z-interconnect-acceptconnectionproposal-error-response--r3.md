Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: e583e5a203fec3f31bb3f6baf53952184cd25de8

# An acceptance retry on a deleted connection's activationKey flips from InterconnectClientException to ResourceNotFoundException once the record is evicted, so the answer depends on the clock the handler says it does not

_Filed: 2026-12-08T10:27:04Z_
_Operation: AcceptConnectionProposal | Class: error-response_

> _Note: this issue was identified against the code base at commit `e583e5a203fec3f31bb3f6baf53952184cd25de8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AcceptConnectionProposal` deliberately bypasses the crate's one proposal resolution (`ComAmazonawsInterconnectInterconnectState::proposal_in`) and resolves the activation key against the raw `activation_keys` index plus `connection_in`, so a connection a `DeleteConnection` has been made on is still resolved and is then refused by the STATE check (`acceptance_possible_in`) with `InterconnectClientException` + `proposal_not_acceptable_message`, which names the connection id and its state.

That refusal is not stable over time. The same clock-driven pass that settles states also removes a terminal record together with both of its reverse-index entries — on retention elapsing (`DELETED_RECORD_RETENTION`, state.rs:99, with `remove_connection` dropping the `activation_keys` entry at state.rs:437-443), and earlier than that whenever the store is at `MAX_STORED_RECORDS` and `make_room_for_one` drops the oldest terminal record (state.rs:605-618). Once that happens the very same, byte-identical acceptance request resolves to nothing and is answered with `ResourceNotFoundException` + `proposal_not_retrievable_message` instead.

So one and the same well-formed request gets two different modelled error shapes (and two different messages — one naming the connection and its state, one naming nothing), decided purely by how much time passed or how many other records the account created in between. The handler's own doc forbids exactly that, and the crate's sibling idempotent resolution (`idempotent_create_in`) is written the way it is precisely to avoid it: it filters out a connection a delete has been made on, so the later eviction "changes nothing a caller can observe". `proposal_in`, the resolution this handler skips, applies the same filter and states that it covers this operation too ("nothing left to describe or confirm").

## Evidence

The resolution that deliberately skips the shared one — services/service-com-amazonaws-interconnect-interconnect/src/ops/accept_connection_proposal.rs:269-278:
```
    // ... Unlike the proposal READ
    // (`crate::state::proposal_in`), which serves nothing once a `DeleteConnection`
    // has been made on the connection, the record is resolved here whatever state it
    // is in: the state is what refuses the acceptance below, and the refusal reports
    // it.
    let stored = store
        .activation_keys
        .get(&input.activation_key)
        .and_then(|connection_id| store.connection_in(region, connection_id));
```

The two different answers for the same request — accept_connection_proposal.rs:279-288 (record already gone):
```
    let Some(stored) = stored else {
        return Err(
            AcceptConnectionProposalErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::proposal_not_retrievable_message()),
```
and accept_connection_proposal.rs:298-310 (record still held, state `deleting`/`deleted`):
```
    if !crate::state::acceptance_possible_in(&connection.state) {
        return Err(
            AcceptConnectionProposalErrorModeled::InterconnectClientException(
                InterconnectClientException {
                    message: crate::state::proposal_not_acceptable_message(
                        &connection.id,
                        &connection.state,
                    ),
```

The rule this breaks, in the same handler's own doc — accept_connection_proposal.rs:427-432:
```
    /// The acceptance is this operation's to make, and no amount of elapsed time takes
    /// it away: ... and the answer to one and the same well-formed request
    /// does not depend on how long the caller took to make it.
```

The sibling resolution that implements that rule for the same condition — services/service-com-amazonaws-interconnect-interconnect/src/state.rs:504-519:
```
/// ... That is also what
/// keeps the answer to one and the same well-formed request independent of the
/// clock: the retention that later evicts the record changes nothing a caller can
/// observe, because the token stopped naming a resource when the delete was made.
pub fn idempotent_create_in(...) -> Option<(&IdempotentCreate, &StoredConnection)> {
    let created = self.idempotency_tokens.get(&idempotency_key(region, token))?;
    let stored = self
        .connection_in(region, &created.connection_id)
        .filter(|stored| !is_deleted_or_deleting(&stored.connection.state))?;
```

The skipped resolution, whose own doc says it covers the acceptance ("confirm") too — state.rs:478-490:
```
/// ... And a connection a `DeleteConnection` has been made on
/// resolves to nothing either: the record stays readable BY ITS IDENTIFIER so a
/// caller polling the delete sees the teardown and then the terminal state, but
/// the connectivity the proposal offered is going or gone, so the key names
/// nothing left to describe or confirm — the same answer a key that was never
/// issued gets.
pub fn proposal_in(&self, region: &str, activation_key: &str) -> Option<&StoredConnection> {
    self.activation_keys
        .get(activation_key)
        .and_then(|connection_id| self.connection_in(region, connection_id))
        .filter(|stored| !is_deleted_or_deleting(&stored.connection.state))
}
```

What makes the flip reachable — state.rs:91-99 ("Once the retention has elapsed the record and its two reverse-index entries are removed by the same clock-driven pass that settles states, so a delete really does release the memory and the identifier then reads as absent" / `DELETED_RECORD_RETENTION: Duration = Duration::from_secs(300)`), state.rs:429-431 (`for id in evicted { self.remove_connection(&id); }`), state.rs:437-443 (`remove_connection` retains `activation_keys` only for other ids) and state.rs:605-618 (`make_room_for_one` drops the oldest terminal record as soon as the store reaches `MAX_STORED_RECORDS`, with no wait at all).

Test coverage: tests/all/acceptance_does_not_race_the_clock.rs pins the clock-independence rule, but its longest row waits 900 ms (`Wait::PastTheProgression`, lines 71-86) and no row deletes the connection first, so neither the pre-eviction nor the post-eviction answer for a deleted proposal is pinned. tests/all/connection_lifecycle.rs covers the delete lifecycle but not an acceptance made after it.

## Steps to Reproduce

1. Boot the emulator and `CreateConnection` on a published Environment, so an activationKey names a proposal.
2. `DeleteConnection` on that connection and poll `GetConnection` until `state` is `deleted`.
3. `AcceptConnectionProposal` with that activationKey and a valid attachPoint — observe `InterconnectClientException` with "…<id> … <state>" from `proposal_not_acceptable_message` (state.rs:2231).
4. Make the record leave the store without changing the request: either wait out `DELETED_RECORD_RETENTION` (state.rs:99, 300 s) and issue any connection operation so `materialise_due_transitions` runs, or create and delete connections until the store reaches `MAX_STORED_RECORDS` so `make_room_for_one` (state.rs:605-618) drops that terminal record.
5. Re-issue the IDENTICAL `AcceptConnectionProposal` from step 3 — observe `ResourceNotFoundException` with `proposal_not_retrievable_message` instead.
6. Confirm the cause: accept_connection_proposal.rs:275-278 resolves the key without `proposal_in`'s `!is_deleted_or_deleting` filter, so the answer is the state refusal while the record is held and the not-found refusal once it is evicted — which accept_connection_proposal.rs:427-432 and state.rs:504-508 both say must not happen.
7. Contrast `DescribeConnectionProposal` (describe_connection_proposal.rs:189-190), which resolves through `proposal_in` and therefore answers `ResourceNotFoundException` both before and after the eviction.
