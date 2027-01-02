// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events this service publishes as a COMPOSITION and a STAGE move.
//!
//! # The rule this module implements
//!
//! IVS real-time is an event SOURCE and not only a control plane a client polls: every
//! transition its own state machines already model is announced on the account's default
//! event bus ([`DEFAULT_EVENT_BUS`]) under the `source` this service owns
//! ([`EVENT_SOURCE`]), with the `detail-type` of the RESOURCE that moved — a server-side
//! composition's under [`COMPOSITION_STATE_CHANGE_DETAIL_TYPE`], a stage's under
//! [`STAGE_UPDATE_DETAIL_TYPE`] — naming exactly that one resource's ARN in the envelope's
//! `resources`, and carrying in the event's `detail` the name of the transition beside the
//! identifiers a read of that same resource reports for it. A rule on that bus whose
//! `EventPattern` matches then delivers the envelope to that rule's targets, which is how a
//! client reacts to a broadcast — starting a pipeline when a destination's output begins,
//! closing the object set when it ends, keeping presence when a participant publishes or
//! stops publishing — without calling IVS again, and a rule patterned on another source, on
//! another detail-type or on another stage receives nothing.
//!
//! # How a transition becomes an event
//!
//! Nothing here decides WHEN anything moves: the instants the records hold do
//! ([`super::CompositionRecord::materialize_due`] for a composition and its destinations)
//! and the data-plane seams do (the one place a session's occurrences are recorded,
//! [`super::record_participant_event`]). The move itself PRODUCES the event, in those same
//! places, so a transition the clock materialised on a read is announced exactly like one a
//! `StopComposition` wrote and no writer has to remember to announce itself. The event is
//! parked on this store ([`super::ComAmazonawsIvsrealtimeAmazoninteractivevideoservicerealtimeState::park_bus_events`])
//! and leaves it exactly once ([`super::ComAmazonawsIvsrealtimeAmazoninteractivevideoservicerealtimeState::take_bus_events`]),
//! so two callers at one instant cannot publish one transition twice and a state nothing
//! moved into publishes nothing.
//!
//! The event's `time` is the instant the resource reached that state — the deadline the
//! clock ran out, not the call that happened to write it down — so an event and a read of
//! the same resource report one timeline. Its Region is the Region of the RESOURCE the event
//! is about, read off that resource's own ARN, so an event is published onto the bus of the
//! Region whose endpoint created the resource.
//!
//! WHO publishes:
//!
//! * the operation that reported the composition or the stage, once it has released this
//!   store ([`announce_bus_events`]);
//! * this store's own clock PUMP ([`drive_bus_clock`]), which waits for the earliest instant
//!   the store owes and publishes what falls due with no further call from anybody — the stop
//!   a stage left without participants earns every composition of it, above all, which no
//!   call of the caller's ever makes;
//! * the service that serves the CONSUMER's read of the queue a rule delivers to, through
//!   the register of owed queue deliveries ([`::service_common::due_queue_deliveries`]), so a
//!   publication does not depend on that one task surviving. The hand-over materialises what
//!   this store's clock had ALREADY made due at the instant of that read and publishes what
//!   those moves owe; it decides nothing about when anything moves.
//!
//! Publication is made with NO store guard held: EventBridge is reached the way every
//! emulated service reaches another, through the framework's in-process callback
//! ([`::service_common::eventbridge_client`]), so this crate names no other service's crate.
//! It is best effort — an emulator with no EventBridge mounted has nowhere to publish — so a
//! failure is traced and the IVS call's own answer stands; what it is not is silent loss: the
//! events of a request that failed are PARKED AGAIN
//! ([`super::ComAmazonawsIvsrealtimeAmazoninteractivevideoservicerealtimeState::give_back_bus_events`]),
//! so the next call or hand-over publishes them rather than dropping them.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

/// The `source` of every event this service publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`, and
/// the namespace this service's ARNs and IAM actions carry is `ivs`.
pub const EVENT_SOURCE: &str = "aws.ivs";

/// The `detail-type` of the event a server-side COMPOSITION's transitions are published
/// under.
pub const COMPOSITION_STATE_CHANGE_DETAIL_TYPE: &str = "IVS Composition State Change";

/// The `detail-type` of the event a STAGE's transitions are published under.
pub const STAGE_UPDATE_DETAIL_TYPE: &str = "IVS Stage Update";

/// The event bus this service publishes onto.
///
/// The events an AWS service generates go to the account's default event bus, which is the
/// bus a rule carrying no `EventBusName` is created on.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// `detail.event_name` of the event that announces a composition's session beginning — the
/// composition reaching [`super::COMPOSITION_STATE_ACTIVE`].
pub const EVENT_NAME_SESSION_START: &str = "Session Start";

/// `detail.event_name` of the event that announces a composition's session being over — the
/// composition reaching [`super::COMPOSITION_STATE_STOPPED`], whichever of the two ways the
/// model documents ended it.
pub const EVENT_NAME_SESSION_END: &str = "Session End";

/// `detail.event_name` of the event that announces one destination's output beginning — the
/// destination reaching [`super::DESTINATION_STATE_ACTIVE`].
pub const EVENT_NAME_DESTINATION_START: &str = "Destination Start";

/// `detail.event_name` of the event that announces one destination's output being over — the
/// destination reaching [`super::DESTINATION_STATE_STOPPED`]. For an S3 destination this is
/// what tells a consumer the object set under that destination's recording prefix is
/// complete.
pub const EVENT_NAME_DESTINATION_END: &str = "Destination End";

/// `detail.event_name` of the event that announces a participant starting to publish to a
/// stage — the occurrence this service records as [`super::EVENT_PUBLISH_STARTED`].
pub const EVENT_NAME_PARTICIPANT_PUBLISHED: &str = "Participant Published";

/// `detail.event_name` of the event that announces a publishing participant's media ending —
/// the occurrence this service records as [`super::EVENT_PUBLISH_STOPPED`].
pub const EVENT_NAME_PARTICIPANT_UNPUBLISHED: &str = "Participant Unpublished";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a drain holding more transitions than that publishes them
/// in several requests rather than one the service would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// How many unpublished events this store holds at once.
///
/// A composition owes at most one event per destination plus one per session end, and a
/// publishing participant two, so this is far above what any run produces and only bounds a
/// deployment whose events nothing ever publishes — one assembled without EventBridge. Past
/// it the oldest parked event is dropped rather than the store grown, and the drop is traced.
pub const MAX_PENDING_BUS_EVENTS: usize = 512;

/// The shortest wait one wake-up of the clock pump makes.
///
/// A due instant already in the past is materialised on the NEXT wake-up, not on this one's
/// instant, so the pump always hands the runtime back and a wake-up that materialises nothing
/// cannot turn the loop into a spin.
const MIN_CLOCK_WAIT: Duration = Duration::from_millis(100);

/// The longest wait one wake-up makes before it looks at the store again.
///
/// Every instant a composition owes falls due within a minute of the one before it, so a wait
/// is never near this value; it is a backstop, so a due instant far in the future cannot park
/// the pump indefinitely.
const MAX_CLOCK_WAIT: Duration = Duration::from_secs(2);

/// How many wake-ups one pump makes before it stands down.
///
/// A backstop, not a budget: what the store owes is already finite (the composition map is
/// bounded by [`MAX_COMPOSITIONS`] and each composition owes at most the handful of
/// transitions its lifecycle has), and every wake-up either materialises a due instant or
/// publishes what one produced. The cap guarantees termination, and the next call starts a
/// fresh pump.
const MAX_CLOCK_WAKE_UPS: usize = 10_000;

/// The owner this service's hand-over is recorded under in the shared register of owed queue
/// deliveries: the service principal this service acts as, so however many calls record it
/// the register holds ONE record for this service.
const OWED_DELIVERIES_OWNER: &str = "ivs.amazonaws.com";

/// One transition of one resource of this service, waiting to be published.
///
/// Every field is read off the record this service's own reads are projected from, so the
/// event reports the resource a read of the same instant reports and never a second,
/// invented copy of it.
#[derive(Debug, Clone)]
pub struct BusEvent {
    /// The `detail-type` the envelope carries — which RESOURCE moved.
    pub detail_type: &'static str,
    /// The ARN of that one resource, which the envelope names in its `resources` and whose
    /// Region decides which Region's bus the event is published onto.
    pub resource_arn: String,
    /// The `detail.event_name` this event announces, one of the `EVENT_NAME_*` constants.
    pub event_name: &'static str,
    /// The event's whole `detail`, `event_name` included.
    pub detail: ::serde_json::Value,
    /// WHEN the resource reached that state — the instant its own record puts the transition
    /// at, not the instant this event happened to be published.
    pub at: SystemTime,
}

impl super::CompositionRecord {
    /// The event one transition of this composition is announced as.
    ///
    /// `destination_id` is the `Destination$id` of the destination the transition belongs to
    /// — "unique identifier for this destination, assigned by IVS", the same id
    /// `GetComposition` reports in `Composition$destinations` — and `None` for a transition
    /// of the composition's session as a whole, which no single destination owns.
    pub(super) fn bus_event(
        &self,
        event_name: &'static str,
        destination_id: Option<&str>,
        at: SystemTime,
    ) -> BusEvent {
        let mut detail = ::serde_json::json!({
            "event_name": event_name,
            "stage_arn": self.stage_arn,
        });
        if let (Some(object), Some(id)) = (detail.as_object_mut(), destination_id) {
            object.insert("id".to_string(), ::serde_json::Value::String(id.to_string()));
        }
        BusEvent {
            detail_type: COMPOSITION_STATE_CHANGE_DETAIL_TYPE,
            resource_arn: self.arn.clone(),
            event_name,
            detail,
            at,
        }
    }
}

/// The event one occurrence of a stage session is announced as, or `None` for an occurrence
/// this service records that a stage announces no event for.
///
/// The occurrences a stage publishes are the ones that change what the stage is CARRYING:
/// a participant starting to publish to it and a publishing participant's media ending
/// ([`super::EVENT_PUBLISH_STARTED`] / [`super::EVENT_PUBLISH_STOPPED`]). An occurrence of
/// any other name announces nothing rather than an event name nothing documents.
pub(super) fn stage_update_event(
    stage_arn: &str,
    session_id: &str,
    participant_id: &str,
    user_id: &str,
    occurrence: &str,
    at: SystemTime,
) -> Option<BusEvent> {
    let event_name = match occurrence {
        super::EVENT_PUBLISH_STARTED => EVENT_NAME_PARTICIPANT_PUBLISHED,
        super::EVENT_PUBLISH_STOPPED => EVENT_NAME_PARTICIPANT_UNPUBLISHED,
        _ => return None,
    };
    Some(BusEvent {
        detail_type: STAGE_UPDATE_DETAIL_TYPE,
        resource_arn: stage_arn.to_string(),
        event_name,
        detail: ::serde_json::json!({
            "event_name": event_name,
            "session_id": session_id,
            "participant_id": participant_id,
            "user_id": user_id,
        }),
        at,
    })
}

impl ComAmazonawsIvsrealtimeAmazoninteractivevideoservicerealtimeState {
    /// Park `events` on this store, to be published once the guard is released.
    ///
    /// Bounded ([`MAX_PENDING_BUS_EVENTS`]): past the bound the OLDEST parked event is
    /// dropped, because the transitions a consumer has not been told about yet are the most
    /// recent ones, and the drop is TRACED so a deployment whose events go nowhere can be
    /// told from one that published them all.
    pub fn park_bus_events(&mut self, events: Vec<BusEvent>) {
        for event in events {
            if self.pending_bus_events.len() >= MAX_PENDING_BUS_EVENTS {
                let dropped = self.pending_bus_events.remove(0);
                ::tracing::warn!(
                    resource = %dropped.resource_arn,
                    event_name = %dropped.event_name,
                    limit = MAX_PENDING_BUS_EVENTS,
                    "the unpublished IVS RealTime events are at their bound, so the oldest one \
                     is dropped rather than the store grown"
                );
            }
            self.pending_bus_events.push(event);
        }
    }

    /// Take every event this store holds and has not published, oldest transition first.
    ///
    /// Call it right after materialising what the clock owed, with the events those moves
    /// produced still parked, and then PUBLISH what it hands back with the guard released
    /// ([`announce_bus_events`]) — on the paths where the operation goes on to REFUSE its
    /// caller as much as on the one where it answers, since the moves happened either way.
    /// The events leave the store here, so two callers cannot publish one transition twice.
    pub fn take_bus_events(&mut self) -> Vec<BusEvent> {
        let mut events = std::mem::take(&mut self.pending_bus_events);
        events.sort_by_key(|event| event.at);
        events
    }

    /// Park `events` again: they were taken out to be published and the publication did not
    /// go through, so the next call or hand-over publishes them rather than losing them.
    ///
    /// They go back AHEAD of anything parked since, so the transitions of one resource stay
    /// in the order it reached them.
    pub fn give_back_bus_events(&mut self, events: Vec<BusEvent>) {
        if events.is_empty() {
            return;
        }
        let mut parked = std::mem::take(&mut self.pending_bus_events);
        self.pending_bus_events = events;
        self.pending_bus_events.append(&mut parked);
        while self.pending_bus_events.len() > MAX_PENDING_BUS_EVENTS {
            self.pending_bus_events.pop();
        }
    }
}

/// Publish every transition this call observed, and record how this store hands over the ones
/// still to fall due.
///
/// The ONE call an operation makes: `engine` is the handler's own `self.engine`, and `ctx`
/// the request being answered. Called by the operations that report a composition or a
/// stage, AFTER they have released this service's store: a publication reaches EventBridge's
/// own handler, which matches the event against the account's rules and delivers it to their
/// targets, so holding this store across it would serialise every other IVS call behind that
/// fan-out.
pub async fn announce_bus_events<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) {
    let region = request_region(ctx);
    record_owed_in(engine, &region);
    drive_bus_clock(engine, ctx);
    let Some(state) = service_state(&**engine) else {
        return;
    };
    publish_due(&state, ctx.callback(), &region).await;
}

/// Record how this store hands over what its clock owes, and keep its clock pump running,
/// WITHOUT publishing here.
///
/// What a door whose own work is a WRITE calls: a write holds this store across the whole
/// call, and a publication may not be made with that guard held, so such a door records the
/// hand-over, starts the pump that publishes what the clock owes
/// ([`drive_bus_clock`]) and leaves the publishing to it, to the next door that reports the
/// resource ([`announce_bus_events`]), or to the service that serves the consumer's read of
/// the queue a rule delivers to.
pub fn record_owed_bus_events<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) {
    record_owed_in(engine, &request_region(ctx));
    drive_bus_clock(engine, ctx);
}

// ---------------------------------------------------------------------------
// The clock pump
//
// A client that reacts to a composition through an EventBridge rule makes NO further IVS
// call: it reads the queue the rule delivers to, and nothing else. So the transitions the
// clock owes — the `STARTING` -> `ACTIVE` a start owes, the `STOPPING` -> `STOPPED` an end
// owes, and the stop a stage left without participants earns every composition of it — have
// to be materialised and announced as they fall due, with no request to hang them on. That is
// what the pump below is: ONE in-process task per store that waits for the earliest instant
// this store owes, materialises what is then due (the same call every operation makes) and
// publishes what that produced.
//
// It changes WHEN nothing: `materialize_due_compositions` applies only what a stored due
// instant has already made due, so a caller reading before that instant still sees the
// transient state and two reads at one instant still answer alike. The task waits for the
// clock so that no request has to.
// ---------------------------------------------------------------------------

impl super::CompositionRecord {
    /// The next instant the clock owes this composition a transition at, or `None` when it
    /// owes none — a composition whose end has already finished.
    ///
    /// Read off the stored instants, exactly as [`Self::state_at`] is: the activation a start
    /// owes, the stop a stage holding nobody earns it, and the `STOPPED` an end that has
    /// begun owes one [`COMPOSITION_STOP_SPAN`] later.
    pub(super) fn next_transition_due(&self) -> Option<SystemTime> {
        let mut due: Option<SystemTime> = None;
        let mut owes = |instant: Option<SystemTime>| {
            if let Some(instant) = instant {
                due = Some(due.map_or(instant, |held: SystemTime| held.min(instant)));
            }
        };
        if self.state == COMPOSITION_STATE_STARTING {
            owes(Some(self.active_at));
        }
        if self.is_running() {
            owes(self.empty_stage_stop_at);
        }
        if self.state == COMPOSITION_STATE_STOPPING {
            owes(self.ended_at.map(|ended| ended + COMPOSITION_STOP_SPAN));
        }
        due
    }
}

impl ComAmazonawsIvsrealtimeAmazoninteractivevideoservicerealtimeState {
    /// What the clock pump waits for next, or `None` — having RELEASED its claim — when this
    /// store owes nothing more.
    ///
    /// An event still parked is work of its own: a publication that did not go through is
    /// parked again, so the pump stays awake to try it rather than leaving it to the next
    /// call.
    fn next_transition_due_or_release_pump(
        &mut self,
        now: SystemTime,
        generation: u64,
    ) -> Option<SystemTime> {
        if !self.pending_bus_events.is_empty() {
            return Some(now);
        }
        match self
            .compositions
            .values()
            .filter_map(super::CompositionRecord::next_transition_due)
            .min()
        {
            Some(due) => Some(due),
            None => {
                self.release_bus_clock_pump(generation);
                None
            }
        }
    }

    /// Claim the single clock pump for this store: the claim's GENERATION when the caller
    /// may start one, and `None` when a pump is already running against it.
    ///
    /// The claim is TAKEN OVER from a pump whose task has already ended while still holding
    /// it — a wake-up that panicked, or a runtime that went away — because the claim is what
    /// stops a second pump from starting, so a claim held by a task that is over would stop
    /// every later call from ever starting one again.
    fn start_bus_clock_pump(&mut self) -> Option<u64> {
        let ended = self
            .bus_clock_pump
            .as_ref()
            .is_some_and(::tokio::task::JoinHandle::is_finished);
        if self.bus_clock_pump_running && !ended {
            return None;
        }
        if let Some(previous) = self.bus_clock_pump.take() {
            previous.abort();
        }
        self.bus_clock_pump_running = true;
        self.bus_clock_pump_generation = self.bus_clock_pump_generation.wrapping_add(1);
        Some(self.bus_clock_pump_generation)
    }

    /// Release the claim `generation` names, so the next call starts a pump again.
    ///
    /// Only that generation's: a pump that ends on the wake-up cap must not clear a claim a
    /// pump started since is holding, or two pumps would run against one store.
    fn release_bus_clock_pump(&mut self, generation: u64) {
        if self.bus_clock_pump_generation == generation {
            self.bus_clock_pump_running = false;
            self.bus_clock_pump = None;
        }
    }

    /// Keep the running pump's task handle, aborting the one it replaces — but only while the
    /// claim is still this pump's, so a handle whose claim has moved on is dropped rather than
    /// aborting the live pump.
    fn set_bus_clock_pump(&mut self, generation: u64, handle: ::tokio::task::JoinHandle<()>) {
        if self.bus_clock_pump_generation != generation || !self.bus_clock_pump_running {
            return;
        }
        if let Some(replaced) = self.bus_clock_pump.replace(handle) {
            replaced.abort();
        }
    }
}

/// Publish what the CLOCK owes this store's compositions, as it falls due, with no further
/// call from anybody.
///
/// At most one pump runs per store (the store carries the claim), it is bounded by
/// [`MAX_CLOCK_WAKE_UPS`] wake-ups, and it stands down as soon as the store owes nothing. With
/// no async runtime to spawn onto there is no pump, and what the clock owes is materialised by
/// the next operation — or by the hand-over this service records beside it
/// ([`record_owed_in`]) — instead.
fn drive_bus_clock<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(generation) = state.lock().start_bus_clock_pump() else {
        return;
    };
    let region = request_region(ctx);
    let callback = ctx.callback().clone();
    let pumped = ::engine::ServiceState::clone(&state);
    let handle = runtime.spawn(async move {
        // `true` only if the wake-up cap below is what ended the loop; a pump that ran out of
        // work has already released its claim inside the one critical section that observed
        // it ([`next_transition_due_or_release_pump`]).
        let mut capped = true;
        for _ in 0..MAX_CLOCK_WAKE_UPS {
            let now = SystemTime::now();
            let Some(due) = state
                .lock()
                .next_transition_due_or_release_pump(now, generation)
            else {
                capped = false;
                break;
            };
            // Every wake-up waits, even for an instant already past: that is what keeps the
            // backstop above from ever costing a CPU-bound spin, and it hands the runtime back
            // between wake-ups.
            let wait = due
                .duration_since(now)
                .unwrap_or_default()
                .clamp(MIN_CLOCK_WAIT, MAX_CLOCK_WAIT);
            ::tokio::time::sleep(wait).await;
            {
                let now = SystemTime::now();
                let mut store = state.lock();
                materialize_due_replications(&mut store, now);
                store.materialize_due_compositions(now);
            }
            publish_due(&state, &callback, &region).await;
        }
        if capped {
            // Only THIS pump's claim, so a pump started since is left holding its own.
            state.lock().release_bus_clock_pump(generation);
        }
    });
    // The handle is kept so the pump it replaces is aborted rather than merely forgotten, and
    // only while this pump's claim is still the live one.
    pumped.lock().set_bus_clock_pump(generation, handle);
}

/// Drain what this store owes and publish it, with no guard held across the publication.
///
/// The events of a publication that did not go through are parked again, so the next call or
/// hand-over publishes them.
async fn publish_due(
    state: &::engine::ServiceState<ComAmazonawsIvsrealtimeAmazoninteractivevideoservicerealtimeState>,
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) {
    // The guard is taken and dropped inside this statement.
    let events = state.lock().take_bus_events();
    if events.is_empty() {
        return;
    }
    let unpublished = publish(callback, region, &events).await;
    if !unpublished.is_empty() {
        state.lock().give_back_bus_events(unpublished);
    }
}

/// Publish `events` onto the account's default EventBridge bus, and answer the ones that
/// could NOT be published.
///
/// Each event goes onto the bus of the Region of the RESOURCE it is about, which that
/// resource's own ARN names ([`arn_region`]) — `fallback_region` only for an ARN that names
/// none. Best effort: an emulator with no EventBridge mounted has nowhere to publish, so a
/// failure is traced and the operation's own answer stands; the events of such a request are
/// answered for the caller to park again rather than lost.
async fn publish(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    fallback_region: &str,
    events: &[BusEvent],
) -> Vec<BusEvent> {
    let mut unpublished: Vec<BusEvent> = Vec::new();
    // Grouped by Region and published in the order the transitions fell due, so a target
    // receives the states of one resource in the order it reached them.
    let mut regions: Vec<&str> = events
        .iter()
        .map(|event| arn_region(&event.resource_arn).unwrap_or(fallback_region))
        .collect();
    regions.sort_unstable();
    regions.dedup();
    for region in regions {
        let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
        let of_region: Vec<&BusEvent> = events
            .iter()
            .filter(|event| {
                arn_region(&event.resource_arn).unwrap_or(fallback_region) == region
            })
            .collect();
        for window in of_region.chunks(MAX_PUT_EVENTS_ENTRIES) {
            let mut request = client.put_events();
            for event in window {
                let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                    .event_bus_name(DEFAULT_EVENT_BUS)
                    .source(EVENT_SOURCE)
                    .detail_type(event.detail_type)
                    // The event's `time` is WHEN the resource reached that state:
                    // `PutEventsRequestEntry$Time` is "the time stamp of the event, per
                    // RFC3339. If no time stamp is provided, the time stamp of the PutEvents
                    // call is used."
                    .time(::aws_sdk_eventbridge::primitives::DateTime::from_millis(
                        epoch_millis(event.at),
                    ))
                    // Exactly the one resource the event is about.
                    .resources(&event.resource_arn)
                    .detail(event.detail.to_string())
                    .build();
                request = request.entries(entry);
            }
            if let Err(error) = request.send().await {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "an IVS RealTime event could not be published to EventBridge"
                );
                unpublished.extend(window.iter().map(|event| (*event).clone()));
            }
        }
    }
    unpublished
}

/// `at` as the epoch milliseconds an event's `time` carries.
fn epoch_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or_default()
}

/// This store's hand-over, as the register of owed queue deliveries holds it.
pub struct OwedBusEvents<Eng> {
    /// The shared engine this store lives in, held WEAKLY: the register is in that same
    /// engine, so a strong handle would keep it alive for as long as the register, which is
    /// for ever.
    engine: Weak<Eng>,
    /// The Region the recording call was served in, which is the Region an event whose own
    /// resource ARN names none is published in.
    region: String,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable about this record is which Region it falls back to and whether the
/// engine it is about is still here.
impl<Eng> ::std::fmt::Debug for OwedBusEvents<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OwedBusEvents")
            .field("engine", &self.engine.upgrade().is_some())
            .field("region", &self.region)
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> ::service_common::due_queue_deliveries::OwedDeliveries
    for OwedBusEvents<Eng>
{
    /// Materialise what this store's clock has already made due and publish what those moves
    /// owe: the same two steps every reporting door of this service applies, in the same
    /// order, with no store guard held across the publication.
    fn hand_over<'a>(
        &'a self,
        callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let Some(engine) = self.engine.upgrade() else {
                return;
            };
            let Some(state) = service_state(&*engine) else {
                return;
            };
            {
                // The one settle every reporting door performs: what the clock owes a
                // replication first, because a replication ending can be what left a
                // composited stage empty and so earned the composition its stop.
                let now = SystemTime::now();
                let mut store = state.lock();
                materialize_due_replications(&mut store, now);
                store.materialize_due_compositions(now);
            }
            publish_due(&state, callback, &self.region).await;
        })
    }
}

/// Record, in the shared register, how this store hands over what its due moves owe.
///
/// Called from the one place every door that reports a composition or a stage already goes
/// through ([`announce_bus_events`]) and from the doors that only record it
/// ([`record_owed_bus_events`]), under the one owner name, so the register
/// holds one record for this service however many calls are served. An engine that vends no
/// register records nothing, which is the position every read was in before the register
/// existed.
fn record_owed_in<Eng: Send + Sync + 'static>(engine: &Arc<Eng>, region: &str) {
    if let Some(register) =
        ::service_common::due_queue_deliveries::DueQueueDeliveries::of(&**engine)
    {
        register.owing(
            OWED_DELIVERIES_OWNER,
            Arc::new(OwedBusEvents {
                engine: Arc::downgrade(engine),
                region: region.to_string(),
            }),
        );
    }
}
