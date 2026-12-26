Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 13e3cdb6fee790eeb2bb0790da585ccc03ad72c0

# A record that evicts the last record under its own event id is stored flagged as a subsequent event, contradicting the crate's retention rule

_Filed: 2026-12-22T09:37:52Z_
_Operation: PutEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `13e3cdb6fee790eeb2bb0790da585ccc03ad72c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ingest_event_stream_records` decides `used_in_model_training` by asking the stream whether it already holds a record under the event id, and only THEN pushes the record — and that same push is what evicts the oldest record when the stream is at its retention cap. When the evicted record is the only one the stream held under the id the new record was sent with, the new record is stored flagged `used_in_model_training = false` even though, after the push, it is the first and only record the stream holds under that id.

The store is then self-contradictory on its own documented invariant: `crate::state` says that once an id's last record has fallen out of retention the id is "unseen again, so the next record sent under it is the first with that id", and the crate's own test helper states and asserts exactly that invariant over the retained stream (`used_in_model_training` is true iff the record is the first the stream holds under its id). A reader of the stream — model training, a dataset export, the inference plane — therefore sees a single record under an id that claims to be a repeat of a record no longer anywhere in the store.

The same defect is in `PutActionInteractions`, which ingests through the same pass over its own stream; it is one bug in `ingest_event_stream_records`, reported here against the first operation that calls it.

## Evidence

Rule the crate states for itself — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:66-71:
```
//! * an event stream and an action-interaction stream retain their most recent
//!   [`MAX_EVENTS_PER_TRACKER`] / [`MAX_ACTION_INTERACTIONS_PER_TRACKER`] records; a
//!   push past that drops the OLDEST record and forgets its hold on its event id in
//!   step, so the ids a stream holds records under can never outgrow the records
//!   themselves (an id whose last record fell out of retention is unseen again, so the
//!   next record sent under it is the first with that id);
```
and again on the push helper, src/state/event_stream.rs:108-112: "A record that falls out of retention takes its own hold on its event id with it, so the counts stay a description of the records the stream actually retains (an id whose last record fell out of retention is therefore unseen again, and the next record sent under it is the first with that id)."

The code decides BEFORE the eviction — src/state/event_stream.rs:338-348:
```
    for (record, event_id, properties) in validated {
        let event_id = event_id.unwrap_or_else(|| generate_event_id(generated_event_ids));
        ...
        let used_in_model_training = !Stored::holds_event_id(tracker, &event_id);
        ...
        store(record, settled, properties).push(tracker);
```
and the eviction happens inside that `push`, src/state/event_stream.rs:122-128:
```
    if stream.len() >= retained {
        if let Some(dropped) = stream.pop_front() {
            event_ids.forget_one(event_id_of(&dropped));
        }
    }
    event_ids.hold_one(event_id_of(&record));
```

The invariant the stored stream is supposed to satisfy, tests/all/ingestion.rs:971-987:
```
/// The training half of the rule, over a stream as it stands: an event is used in model
/// training exactly when it is the FIRST the stream holds under its own event id, and
/// `expected_trained` of them are.
fn assert_training_eligibility(label: &str, stored: &[StoredEvent], expected_trained: usize) {
    let mut seen: Vec<&str> = Vec::new();
    for (position, held) in stored.iter().enumerate() {
        let first = !seen.contains(&held.event_id.as_str());
        assert_eq!(
            held.used_in_model_training, first,
```
Existing coverage stops short of this row: tests/all/ingestion.rs:1656 `an_event_stream_retains_its_most_recent_records_and_forgets_what_it_dropped` re-sends `e-0` only AFTER some earlier call already evicted it (line 1738-1756), so the eviction and the decision never happen in the same push; no row sends an id that is still held by the record the very same push drops.

## Steps to Reproduce

1. Register an event tracker: `state.register_event_tracker("tracker-1", Some(group_arn))`.
2. POST /events repeatedly until the tracker's item-interaction stream holds exactly MAX_EVENTS_PER_TRACKER records, with distinct eventIds "e-0" … "e-999" so the FRONT (oldest) record is the only one held under "e-0".
3. POST /events once more with `eventList: [{ "eventId": "e-0", "eventType": "click", "sentAt": 1764000000 }]`.
4. Read the tracker's `events` deque: it holds exactly one record whose `event_id == "e-0"` (the original was evicted by this very push) and that record's `used_in_model_training` is `false`.
5. Expected per src/state.rs:70-71 and tests/all/ingestion.rs:974-984: the record is the first the stream holds under its id, so `used_in_model_training` must be `true`; `assert_training_eligibility` driven over this stream fails.
