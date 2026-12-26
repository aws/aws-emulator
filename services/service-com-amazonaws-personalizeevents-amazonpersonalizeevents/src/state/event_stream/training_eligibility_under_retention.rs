// SPDX-License-Identifier: CC0-1.0

//! Which record of a stream model training uses, once RETENTION has had its say.
//!
//! RULE: an ingested record is used in model training exactly when it is the FIRST record
//! the stream holds under its own event id ("Amazon Personalize uses the event ID to
//! distinguish unique events. Any subsequent events after the first with the same event ID
//! are not used in model training": `smithy_query(query="doc", shape="Event",
//! member="eventId")`, word for word the same on `ActionInteraction$eventId`) — and the
//! stream that question is asked of is the one the push ingesting the record LEAVES
//! behind, retention included: a push at the cap drops the oldest record as it appends, so
//! a record whose own arrival evicts the last record the stream held under its id is the
//! first with that id, not a subsequent one.
//!
//! Both halves of that are pinned here: the retention rule itself over a table of small
//! caps and arrival orders, where the position of the record under the arriving id decides
//! the answer, and both event streams end to end through the production router, where the
//! record the push drops is the only one the stream held under the id the next call sends.

use std::collections::VecDeque;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{push_retaining_most_recent, EventIdCounts};
use crate::state::{
    service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState,
    MAX_ACTION_INTERACTIONS_PER_TRACKER, MAX_EVENTS_PER_TRACKER,
};

/// The region the request's SigV4 credential scope names; nothing in this service is
/// regional, the scope is what routes.
const REGION: &str = "us-east-1";

/// The dataset group the tracker belongs to, as `CreateEventTracker` would record it.
const GROUP: &str = "arn:aws:personalize:us-east-1:123456789012:dataset-group/demo";

/// The group's Action interactions dataset, whose existence is what makes the tracking id
/// one an action-interaction stream can be ingested through. Registered without a schema,
/// so it constrains no record: which columns a record is judged against is another rule,
/// pinned by its own suite.
const ACTION_INTERACTIONS_DATASET: &str =
    "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTION_INTERACTIONS";

/// The tracking id the control plane would have minted for the group's tracker.
const TRACKING_ID: &str = "tracker-1";

/// The most records one call may carry: `PutEvents$eventList` and
/// `PutActionInteractions$actionInteractions` are both `@length(min: 1, max: 10)`
/// (`smithy_query(query="operation", operation="PutEvents,PutActionInteractions")`), so
/// filling a stream to its cap takes that many records per call.
const MAX_BATCH: usize = 10;

/// A stand-in record of a stream, carrying only what the retention rule reads and decides:
/// the event id the record is held under, and whether the push that appended it found it
/// the first the stream holds under that id.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    event_id: String,
    first_under_its_id: bool,
}

/// One arrival into a stand-in stream, under the one retention rule both streams push by.
fn push_under_retention(
    stream: &mut VecDeque<Held>,
    event_ids: &mut EventIdCounts,
    retained: usize,
    event_id: &str,
) {
    push_retaining_most_recent(
        stream,
        event_ids,
        retained,
        |record| record.event_id.as_str(),
        event_id,
        |first_under_its_id| Held {
            event_id: event_id.to_string(),
            first_under_its_id,
        },
    );
}

/// The invariant a stream satisfies while retention has dropped no record an id's
/// surviving records were judged against: a record is used in model training exactly when
/// it is the first the stream holds under its own event id.
///
/// A stored record's answer is a fact about the push that ingested it and no later push
/// revises it, so this reads a stream whose history of each retained id is itself retained
/// — which is every stream a caller builds out of distinct ids, and so every stream below.
fn assert_training_follows_retention(case: &str, held: &[(String, bool)]) {
    let mut seen: Vec<&str> = Vec::new();
    for (position, (event_id, used_in_model_training)) in held.iter().enumerate() {
        let first = !seen.contains(&event_id.as_str());
        assert_eq!(
            *used_in_model_training, first,
            "case {case:?}: record {position} ({event_id:?}) is{} the first the stream \
             holds under its id, so used_in_model_training must be {first}, got \
             {used_in_model_training}",
            if first { "" } else { " not" }
        );
        seen.push(event_id);
    }
}

/// One row of the retention table: a cap, the ids that arrive in order, and the stream
/// that leaves — each retained record with the answer its own push arrived at.
#[derive(Debug)]
struct RetentionCase {
    label: &'static str,
    retained: usize,
    arrivals: &'static [&'static str],
    expected: &'static [(&'static str, bool)],
}

/// The decision is a fact about the stream the push LEAVES, so the record the push itself
/// evicts does not keep a later record out of model training — while a record under the
/// arriving id that the eviction did not reach still does.
#[test]
fn retention_decides_whether_an_arriving_record_is_the_first_under_its_id() {
    // Rows differ along what the rule generalises over: the cap, how full the stream is,
    // where the records under the arriving id sit, and how many of them there are.
    let cases = [
        RetentionCase {
            label: "a cap of one, the same id again: the arrival evicts the only record under it",
            retained: 1,
            arrivals: &["a", "a"],
            expected: &[("a", true)],
        },
        RetentionCase {
            label: "a cap of one, a new id",
            retained: 1,
            arrivals: &["a", "b"],
            expected: &[("b", true)],
        },
        RetentionCase {
            label: "at the cap, the evicted record is the only one under the arriving id",
            retained: 3,
            arrivals: &["a", "b", "c", "a"],
            expected: &[("b", true), ("c", true), ("a", true)],
        },
        // The eviction drops ONE record under the arriving id and the stream keeps
        // another, so the arrival is a subsequent event with that id after all — and the
        // record the eviction left at the front keeps the answer its own push gave it,
        // since what a push decided about a stored record is not revised by a later one.
        RetentionCase {
            label: "at the cap, another record under the arriving id survives the eviction",
            retained: 3,
            arrivals: &["a", "a", "b", "a"],
            expected: &[("a", false), ("b", true), ("a", false)],
        },
        RetentionCase {
            label: "at the cap, the eviction does not touch the arriving id",
            retained: 2,
            arrivals: &["a", "b", "b"],
            expected: &[("b", true), ("b", false)],
        },
        RetentionCase {
            label: "at the cap, an id dropped by an earlier push returning",
            retained: 2,
            arrivals: &["a", "b", "c", "a"],
            expected: &[("c", true), ("a", true)],
        },
        RetentionCase {
            label: "below the cap, a repeat is a subsequent event",
            retained: 5,
            arrivals: &["a", "b", "a"],
            expected: &[("a", true), ("b", true), ("a", false)],
        },
        RetentionCase {
            label: "below the cap, distinct ids are each the first with their own",
            retained: 5,
            arrivals: &["a", "b", "c"],
            expected: &[("a", true), ("b", true), ("c", true)],
        },
    ];

    for case in cases {
        let label = case.label;
        let mut stream: VecDeque<Held> = VecDeque::new();
        let mut event_ids = EventIdCounts::default();
        for arrival in case.arrivals {
            push_under_retention(&mut stream, &mut event_ids, case.retained, arrival);
        }

        let got: Vec<(String, bool)> = stream
            .iter()
            .map(|held| (held.event_id.clone(), held.first_under_its_id))
            .collect();
        let expected: Vec<(String, bool)> = case
            .expected
            .iter()
            .map(|(event_id, first)| ((*event_id).to_string(), *first))
            .collect();
        assert_eq!(
            got, expected,
            "case {label:?}: expected the stream {expected:?}, got {got:?}"
        );

        // The ids the stream holds records under stay a description of the records it
        // actually retains — which is what makes the decision above readable off them.
        for (event_id, _) in &got {
            let records_under = got.iter().filter(|(held, _)| held == event_id).count();
            assert_eq!(
                event_ids.records_under(event_id),
                records_under,
                "case {label:?}: expected {records_under} record(s) held under \
                 {event_id:?}, got {}",
                event_ids.records_under(event_id)
            );
        }
        let mut distinct: Vec<&String> = got.iter().map(|(event_id, _)| event_id).collect();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            event_ids.len(),
            distinct.len(),
            "case {label:?}: expected {} distinct ids held, got {}",
            distinct.len(),
            event_ids.len()
        );
    }
}

/// One wire answer, reduced to what a client can branch on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: String,
}

/// This service alone on a fresh engine, driven in-process through the production router.
/// The engine is kept so the suite can seed the registry the control plane fills and read
/// back what ingestion persisted — this service answers an empty body, so the stored stream
/// is the whole observable result.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour. The header is still what routes the request.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn post(&self, uri: &str, body: &Value) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/personalize/aws4_request, \
             SignedHeaders=host, Signature=deadbeef"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", format!("personalize-events.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        Reply {
            status,
            error_type,
            body,
        }
    }

    /// Register the tracker as `CreateEventTracker` would, against the dataset group it was
    /// minted for, with that group's Action interactions dataset beside it.
    fn seed_tracker(&self) {
        let store = self.store();
        let mut guard = store.lock();
        guard
            .register_event_tracker(TRACKING_ID, Some(GROUP.to_string()))
            .expect("the store accepts the tracker");
        guard
            .register_dataset(ACTION_INTERACTIONS_DATASET)
            .expect("the store accepts the group's Action interactions dataset");
    }

    fn store(
        &self,
    ) -> ::engine::ServiceState<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState> {
        service_state(&*self.engine).expect("the shared engine holds this service's store")
    }

    /// Every record the tracker's `stream` retains, in ingestion order: the event id it was
    /// ingested under and whether model training uses it.
    fn stored(&self, stream: Stream) -> Vec<(String, bool)> {
        let store = self.store();
        let guard = store.lock();
        let Some(tracker) = guard.event_trackers.get(TRACKING_ID) else {
            return Vec::new();
        };
        match stream {
            Stream::ItemInteractions => tracker
                .events
                .iter()
                .map(|event| (event.event_id.clone(), event.used_in_model_training))
                .collect(),
            Stream::ActionInteractions => tracker
                .action_interactions
                .iter()
                .map(|held| (held.event_id.clone(), held.used_in_model_training))
                .collect(),
        }
    }

    /// How many DISTINCT event ids the tracker's `stream` holds records under.
    fn remembered_event_ids(&self, stream: Stream) -> usize {
        let store = self.store();
        let guard = store.lock();
        guard
            .event_trackers
            .get(TRACKING_ID)
            .map_or(0, |tracker| match stream {
                Stream::ItemInteractions => tracker.event_ids.len(),
                Stream::ActionInteractions => tracker.action_interaction_event_ids.len(),
            })
    }

    /// Ingest `ids` into `stream`, one call per [`MAX_BATCH`] of them.
    async fn ingest(&self, stream: Stream, ids: &[String]) {
        for chunk in ids.chunks(MAX_BATCH) {
            let reply = self.post(stream.route(), &stream.body(chunk)).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected HTTP 200 ingesting {chunk:?}, got {} / {:?} {:?}",
                stream.route(),
                reply.status,
                reply.error_type,
                reply.body
            );
        }
    }
}

/// One of the two event streams a tracker ingests, and everything that differs between
/// them: the route, the request a record arrives in and how much of the stream is retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stream {
    ItemInteractions,
    ActionInteractions,
}

impl Stream {
    const ALL: [Stream; 2] = [Stream::ItemInteractions, Stream::ActionInteractions];

    fn route(self) -> &'static str {
        match self {
            Stream::ItemInteractions => "/events",
            Stream::ActionInteractions => "/action-interactions",
        }
    }

    /// How many of its most recent records this stream retains.
    fn retained(self) -> usize {
        match self {
            Stream::ItemInteractions => MAX_EVENTS_PER_TRACKER,
            Stream::ActionInteractions => MAX_ACTION_INTERACTIONS_PER_TRACKER,
        }
    }

    /// The call that ingests one record per id, carrying only the members the model makes
    /// required of this stream's record plus the `eventId` each is sent under.
    fn body(self, event_ids: &[String]) -> Value {
        match self {
            Stream::ItemInteractions => json!({
                "trackingId": TRACKING_ID,
                "sessionId": "session-1",
                "eventList": event_ids
                    .iter()
                    .map(|event_id| json!({
                        "eventType": "click",
                        "sentAt": 1_764_000_000u64,
                        "eventId": event_id,
                    }))
                    .collect::<Vec<Value>>(),
            }),
            Stream::ActionInteractions => json!({
                "trackingId": TRACKING_ID,
                "actionInteractions": event_ids
                    .iter()
                    .map(|event_id| json!({
                        "actionId": "action-1",
                        "sessionId": "session-1",
                        "timestamp": 1_764_000_000u64,
                        "eventType": "Taken",
                        "eventId": event_id,
                    }))
                    .collect::<Vec<Value>>(),
            }),
        }
    }
}

/// Over the wire, for either stream: a record sent under the id of the record its own
/// arrival drops is the first the stream holds under that id, while one sent under an id
/// the eviction leaves retained is a subsequent event with it.
#[tokio::test]
async fn an_arriving_record_is_judged_against_the_stream_its_own_push_leaves() {
    for stream in Stream::ALL {
        let route = stream.route();
        let emulator = Emulator::new();
        emulator.seed_tracker();

        // Fill the stream to its cap under distinct ids, so the FRONT record is the only
        // one held under the id it was sent with.
        let retained = stream.retained();
        let filling: Vec<String> = (0..retained).map(|index| format!("e-{index}")).collect();
        emulator.ingest(stream, &filling).await;
        let full = emulator.stored(stream);
        assert_eq!(
            full.len(),
            retained,
            "case {route:?} at the cap: expected the stream to hold its cap, got {}",
            full.len()
        );
        assert_training_follows_retention(&format!("{route} at the cap"), &full);
        assert!(
            full.iter().all(|(_, used)| *used),
            "case {route:?} at the cap: every id is distinct, so every record is the first \
             with its own, got {} trained of {}",
            full.iter().filter(|(_, used)| *used).count(),
            full.len()
        );

        // The id of the record this very push evicts: the stream holds no record under it
        // once the push is done, so the arriving record is the first with that id.
        let evicted = full
            .first()
            .map(|(event_id, _)| event_id.clone())
            .expect("the stream holds its cap");
        emulator
            .ingest(stream, std::slice::from_ref(&evicted))
            .await;
        let after = emulator.stored(stream);
        let case = format!("{route} re-sending the id of the record the push drops");
        assert_eq!(
            after.len(),
            retained,
            "case {case:?}: expected the stream to stay at its cap, got {}",
            after.len()
        );
        let under_evicted: Vec<bool> = after
            .iter()
            .filter(|(event_id, _)| *event_id == evicted)
            .map(|(_, used)| *used)
            .collect();
        assert_eq!(
            under_evicted,
            vec![true],
            "case {case:?}: the stream holds exactly one record under {evicted:?} — the \
             arriving one — so it is the first with that id and model training uses it, got \
             {under_evicted:?}"
        );
        assert_training_follows_retention(&case, &after);
        assert_eq!(
            emulator.remembered_event_ids(stream),
            retained,
            "case {case:?}: the ids held must not outgrow the records retained, got {}",
            emulator.remembered_event_ids(stream)
        );

        // The control row: an id whose record the eviction does NOT reach still makes the
        // arriving record a subsequent event with that id.
        let still_retained = after
            .get(after.len() / 2)
            .map(|(event_id, _)| event_id.clone())
            .expect("the stream holds its cap");
        emulator
            .ingest(stream, std::slice::from_ref(&still_retained))
            .await;
        let repeated = emulator.stored(stream);
        let case = format!("{route} re-sending an id the eviction leaves retained");
        let under_retained: Vec<bool> = repeated
            .iter()
            .filter(|(event_id, _)| *event_id == still_retained)
            .map(|(_, used)| *used)
            .collect();
        assert_eq!(
            under_retained,
            vec![true, false],
            "case {case:?}: the stream holds both records under {still_retained:?}, and only \
             the first of them is used in model training, got {under_retained:?}"
        );
        assert_training_follows_retention(&case, &repeated);
    }
}
