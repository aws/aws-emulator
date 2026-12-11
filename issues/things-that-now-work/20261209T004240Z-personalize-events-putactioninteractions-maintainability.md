Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 284a4819b33013452897bbdc8fd78e6712239b11

# The event-stream retention rule (drop the oldest record and forget its event id) is implemented twice in EventTracker, once per stream

_Filed: 2026-12-09T00:42:40Z_
_Operation: PutActionInteractions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `284a4819b33013452897bbdc8fd78e6712239b11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both event-stream puts reach their stream through the one ingestion pass in `src/state/event_stream.rs`, whose `EventStreamRecord` trait exists precisely so the claim/push pair is the only per-stream difference (`PutActionInteractions` -> `StoredActionInteraction::push` -> `EventTracker::push_action_interaction`, `PutEvents` -> `StoredEvent::push` -> `EventTracker::push_event`). But the RULE those two pushes implement — "if the stream is at its cap, pop the oldest record and remove that record's event id from this stream's de-duplication set, then push_back" — is written out twice, once per stream, in `src/state.rs`. The second copy's own doc-comment states that it is the same rule ("Same retention rule as [`EventTracker::push_event`]"), which is the admission that the rule has two copies. The two halves of the rule must stay in step (the comment above the first copy explains why the id must be forgotten together with the record: "the de-duplication set stays the size of the stream it guards"); because the copies are independent, a change to one — the `>=` boundary, or forgetting the dropped id — can silently leave the other behind, and the only thing that would catch it is that each stream happens to have its own test. One generic helper over (deque, id set, cap, id-of-record), called by both pushes, would state the rule once; every response and every existing test stays byte-for-byte identical, since the behaviour is unchanged.

## Evidence

First copy — `services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:319-336`:
```
    /// Append an item-interaction event, retaining the most recent
    /// [`MAX_EVENTS_PER_TRACKER`].
    ///
    /// A record that falls out of retention takes its event id with it: [`claim_event_id`]
    /// holds one record per id, so the id of the dropped record is held by nothing else
    /// and the de-duplication set stays the size of the stream it guards.
    ///
    /// [`claim_event_id`]: EventTracker::claim_event_id
    pub fn push_event(&mut self, event: StoredEvent) {
        // One push adds one record, and this is the only way the stream grows, so it is
        // at most AT the cap here: one drop makes room.
        if self.events.len() >= MAX_EVENTS_PER_TRACKER {
            if let Some(dropped) = self.events.pop_front() {
                self.event_ids.remove(&dropped.event_id);
            }
        }
        self.events.push_back(event);
    }
```

Second copy, which names the duplication itself — `src/state.rs:338-348`:
```
    /// Append an action-interaction event, retaining the most recent
    /// [`MAX_ACTION_INTERACTIONS_PER_TRACKER`]. Same retention rule as
    /// [`EventTracker::push_event`].
    pub fn push_action_interaction(&mut self, interaction: StoredActionInteraction) {
        if self.action_interactions.len() >= MAX_ACTION_INTERACTIONS_PER_TRACKER {
            if let Some(dropped) = self.action_interactions.pop_front() {
                self.action_interaction_event_ids.remove(&dropped.event_id);
            }
        }
        self.action_interactions.push_back(interaction);
    }
```

The crate already localises every other per-stream difference behind one trait — `src/state/event_stream.rs:44-79`:
```
pub trait EventStreamRecord: Sized {
...
    /// Append this record to the stream it belongs to, under that stream's retention.
    fn push(self, tracker: &mut EventTracker);
```
with `impl EventStreamRecord for StoredEvent { ... fn push(self, tracker: &mut EventTracker) { tracker.push_event(self); } }` (`event_stream.rs:64-66`) and `impl EventStreamRecord for StoredActionInteraction { ... fn push(self, tracker: &mut EventTracker) { tracker.push_action_interaction(self); } }` (`event_stream.rs:76-78`), reached from `put_action_interactions.rs:219` and `put_events.rs:217` (`crate::state::ingest_event_stream_records(...)`), and the state module's own header claims one implementation per rule — `src/state.rs:9-14`: "it also holds the few rules the five handlers share ... and the whole ingestion pass of each kind of put ... so the operation files agree on one implementation of each instead of carrying five copies that can drift apart."

Test coverage that pins the behaviour both copies must keep (so a de-duplicating refactor is verifiable): `tests/all/ingestion.rs:1560 an_event_stream_retains_its_most_recent_records_and_forgets_what_it_dropped` (asserts the stream stays at `MAX_EVENTS_PER_TRACKER` and that `remembered_event_ids` never outgrows it), `tests/all/ingestion.rs:1679 an_action_interaction_stream_retains_its_most_recent_records` (the same two assertions for `MAX_ACTION_INTERACTIONS_PER_TRACKER` and `remembered_interaction_event_ids`), and `tests/all/ingestion.rs:982 the_two_streams_of_a_tracker_de_duplicate_independently` (the two sets stay separate).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs` and read `EventTracker::push_event` (lines 327-336) and `EventTracker::push_action_interaction` (lines 341-348): the same three-step rule — at-cap check, `pop_front` plus `remove` of the dropped record's event id, `push_back` — appears in both, differing only in the collection, the id set and the cap constant.
2. Note the second method's own doc comment: "Same retention rule as [`EventTracker::push_event`]".
3. Note that the crate already routes both streams through one ingestion pass (`src/state/event_stream.rs:94 ingest_event_stream_records`, called from `put_events.rs:217` and `put_action_interactions.rs:219`) and through one trait method per difference (`EventStreamRecord::push`), so the retention rule is the one piece left with two copies.
4. Confirm the behaviour is pinned by `tests/all/ingestion.rs:1560`, `tests/all/ingestion.rs:1679` and `tests/all/ingestion.rs:982`, so stating the rule once (a helper taking the deque, the id set, the cap and a record's id) must leave every response and every one of those assertions unchanged.
