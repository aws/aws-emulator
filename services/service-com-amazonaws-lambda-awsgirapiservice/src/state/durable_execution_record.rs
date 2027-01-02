// SPDX-License-Identifier: CC0-1.0

//! The record of ONE durable execution of a function: what it holds, and what the clock owes
//! it.
//!
//! Split out of [`super`] so the record of this resource, and the readings that move it
//! between its statuses, live together in one file; every name it defines is re-exported by
//! the module root, so a handler still reaches it as `crate::state::…`.

/// What ONE listing of these records SELECTS — the start-time window it has to describe, and
/// the selection a `Marker` of it belongs to — lives in [`listing`]; see the module's own
/// header. Its items are re-exported here and by the module root, so a handler names them as
/// `crate::state::…`.
pub mod listing;
pub use listing::{
    durable_execution_window_refusal, DurableExecutionListing, DURABLE_EXECUTION_WINDOW_MESSAGE,
};

use super::*;

/// One durable execution of a function.
///
/// Held per function on [`FunctionRecord::durable_executions`] and keyed by its name,
/// because a durable execution's name identifies it within the function it belongs to:
/// `Invoke`'s own `DurableExecutionAlreadyStartedException` says "Each durable execution
/// name must be unique within the function".
///
/// The execution is a resource with a lifetime of its own. It starts
/// [`EXECUTION_STATUS_RUNNING`], and the move to [`EXECUTION_STATUS_TIMED_OUT`] is owed
/// by the CLOCK rather than by anybody calling: `DurableConfig$ExecutionTimeout` is "the
/// maximum time (in seconds) that a durable execution can run before timing out. This
/// timeout applies to the entire durable execution", so the record stores the instant
/// that timeout falls due and [`DurableExecutionRecord::materialize`] applies whatever
/// the clock has already made due. Nothing here ever reports a result the execution did
/// not produce.
#[derive(Debug, Clone)]
pub struct DurableExecutionRecord {
    /// The execution's name, as the call that started it named it.
    pub name: String,
    /// The `TenantId` the invocation that started it carried, and `None` for one started by
    /// an invocation that named no tenant.
    ///
    /// It is whose work the execution is — the tenant every run of it is served for — and not
    /// part of how it is NAMED: "each durable execution name must be unique within the
    /// function", so a start naming an execution the function already holds is de-duplicated
    /// onto it whatever tenant it carries
    /// ([`FunctionRecord::start_durable_execution_for_tenant`]).
    pub tenant_id: Option<String>,
    /// The id this emulator derives for the execution, which its ARN carries beside the
    /// name; see [`durable_execution_id`].
    pub execution_id: String,
    /// The X-Ray TRACING CONTEXT the invocation that started this execution ran under, as
    /// that invocation's own execution environment reports it in `_X_AMZN_TRACE_ID`
    /// ([`crate::state::execution::trace_context`]).
    ///
    /// It is the value `GetDurableExecution$TraceHeader` reports — "the trace headers
    /// associated with the durable execution", whose `XAmznTraceId` is "the X-Ray trace header
    /// associated with the durable execution" — so a client correlates the execution with the
    /// chain its start belonged to. Held per execution because the context "changes with each
    /// invocation": it is a value of the START rather than of the function, and every later
    /// replay of the execution runs under the context the start was given.
    ///
    /// Absent only for an execution started with no invocation behind it, which nothing on the
    /// wire produces.
    pub trace_header: Option<String>,
    /// The version label the execution runs under (`$LATEST` or a published version),
    /// which its ARN carries and which `ListDurableExecutionsByFunction`'s `Qualifier`
    /// filters on.
    pub version: String,
    /// The model's `ExecutionStatus` the execution currently carries.
    pub status: String,
    /// When the execution started, which the model's `StartTimestamp` reports.
    pub started: SystemTime,
    /// The payload the call that started the execution carried, which the model's
    /// `InputPayload` reports and which a later start of the SAME name is compared
    /// against: `Invoke$DurableExecutionName` documents that a repeat "with the same
    /// payload" answers the execution already started and a repeat whose "payload differs"
    /// is refused, so the payload is part of the execution's identity.
    ///
    /// What it can hold is bounded on both sides: one payload by the invocation payload
    /// ceiling `Invoke` checks BEFORE a start is attempted, and the number of them by
    /// [`MAX_DURABLE_EXECUTIONS`] per function.
    pub input_payload: Vec<u8>,
    /// When the execution ended, once it reached a terminal status; the model's
    /// `EndTimestamp`, which is absent while it is still running.
    pub ended: Option<SystemTime>,
    /// Why the execution ended, once it ended for a reason a caller gave: the model's
    /// `GetDurableExecution$Error`, "An object that contains error information".
    ///
    /// It is only ever the error object the call that ENDED the execution carried
    /// (`StopDurableExecution$Error`, "Optional error details explaining why the
    /// execution is being stopped"), so no read ever reports an error the execution did
    /// not end with.
    pub error: Option<ErrorObject>,
    /// The customer managed key the function's `DurableConfig` named for the execution's
    /// payload data, when it named one.
    pub kms_key_arn: Option<String>,
    /// The result the execution's function RETURNED, once it ended successfully: "The JSON
    /// result returned by the durable execution if it completed successfully. This field is
    /// only present when the execution status is `SUCCEEDED`."
    ///
    /// It is only ever what the RUN of the function produced
    /// ([`DurableExecutionRecord::settle`]), so no read reports a result the execution did
    /// not produce.
    pub result: Option<String>,
    /// When the execution's `ExecutionTimeout` falls due, while it is running and the
    /// function's `DurableConfig` set one.
    pub timeout_due: Option<SystemTime>,
    /// Everything that has happened to this execution, oldest first, which
    /// `GetDurableExecutionHistory` reports: "Retrieves the execution history for a
    /// durable execution, showing all the steps, callbacks, and events that occurred
    /// during the execution."
    ///
    /// The log is APPEND-ONLY and it is the only record of what happened: an event is
    /// appended by the call that made it happen (the start, and the stop), by the RUN of the
    /// execution as it takes each operation ([`durable_steps`]), or by the clock
    /// transition that fell due ([`DurableExecutionRecord::materialize`]), so nothing
    /// reading the history ever invents an event. `EventId` is "the unique identifier for
    /// this event. Event IDs increment sequentially", which is the position in this
    /// vector, counted from 1 ([`DurableExecutionRecord::next_event`]).
    ///
    /// It is bounded by what can append to it: one event for the start, one for the
    /// TERMINAL transition — the timeout the clock owes, or the stop a caller makes —
    /// which can happen only once, because neither moves an execution that has already
    /// ended, and the checkpoints of its run, which stop at
    /// [`durable_steps::MAX_STEP_EVENTS`].
    pub history: Vec<Event>,
    /// The CHECKPOINT TOKEN this execution's next checkpoint must carry: "a unique token
    /// that identifies the current checkpoint state […] Each checkpoint operation consumes
    /// this token and returns a new one."
    ///
    /// Minted when the execution starts and rotated by every checkpoint that is applied
    /// ([`durable_checkpoint`]), so a token a checkpoint already consumed is no longer the
    /// current one — which is what makes the history append-only rather than a log two
    /// out-of-order checkpoints can rewrite.
    pub checkpoint_token: String,
    /// The last checkpoint a `ClientToken` identified, and the token it was answered:
    /// "an optional idempotency token to ensure that duplicate checkpoint requests are
    /// handled correctly. If provided, Lambda uses this token to detect and handle duplicate
    /// requests within a 15-minute window."
    pub answered_checkpoint: Option<AnsweredCheckpoint>,
    /// The CALLBACKS this execution has minted, keyed by the id a client addresses each one
    /// by ([`durable_callbacks`]).
    ///
    /// A callback is the wait a handler takes for something outside the execution to finish,
    /// so it is held for as long as the execution is: what a client signalled it with is part
    /// of what happened to the execution. Bounded by
    /// [`durable_callbacks::MAX_EXECUTION_CALLBACKS`].
    pub callbacks: BTreeMap<String, durable_callbacks::CallbackRecord>,
    /// The PAUSE, the RESUME and the DELETION a caller has asked of this execution, and the
    /// instants the clock owes each of those moves at ([`durable_pause`]).
    pub lifecycle: DurableLifecycle,
    /// The PAUSE this execution ANSWERED, as the call that was accepted stated it.
    ///
    /// "If you repeat a request with the same client token and parameters within 15 minutes,
    /// Lambda doesn't pause the execution again and returns a successful response instead of
    /// an error" (`PauseDurableExecution$ClientToken`, and `ResumeDurableExecution$ClientToken`
    /// says the same of a resume), so the token an accepted call carried identifies THAT
    /// request for the whole window — however far the move it asked for has got in the
    /// meantime. The pending move itself is cleared the instant it takes effect (and a resume
    /// of a pause that had not taken effect clears both), so the accepted request is
    /// remembered here as well: a repeat inside the window is answered success again with
    /// nothing applied a second time ([`DurableExecutionRecord::pause`],
    /// [`DurableExecutionRecord::resume`]).
    pub answered_pause: Option<durable_pause::PauseRequest>,
    /// The RESUME this execution answered; see [`Self::answered_pause`].
    pub answered_resume: Option<durable_pause::ResumeRequest>,
    /// What the RUN of this execution's function came to while the execution was PAUSED, held
    /// until the execution is running again.
    ///
    /// "While an execution is paused, Lambda doesn't invoke your function, but pending
    /// operations such as waits and callbacks continue to complete"
    /// (`PauseDurableExecution`), and a paused execution is one that has not ended: the work
    /// its run had already done is not lost by the pause and is not reported as an outcome
    /// while the execution is paused either. So an outcome a run reports against a paused
    /// execution WAITS here, and the resume — which "changes to `RUNNING` when Lambda
    /// processes the request" — is what settles the execution on it
    /// ([`Self::settle`] and `durable_pause::materialize_lifecycle`).
    pub paused_outcome: Option<DurableOutcome>,
}

impl DurableExecutionRecord {
    /// Bring this record up to whatever the clock has already made due.
    ///
    /// The ONLY transition it applies is the one the clock owed at `now`: a running
    /// execution whose `ExecutionTimeout` has fallen due has run past "the maximum time
    /// (in seconds) that a durable execution can run before timing out", so it is
    /// [`EXECUTION_STATUS_TIMED_OUT`] and it ended when that timeout fell due. It would
    /// have been owed at the same instant even if nobody had called.
    pub fn materialize(&mut self, now: SystemTime) {
        // The pause, the resume and the timeout a paused execution owes, each at the instant
        // the clock made it due ([`durable_pause`]): they are applied first, because a pause
        // that fell due takes the execution out of `RUNNING` and a resume that fell due puts
        // it back, and the rest of this reads the status it is in now.
        self.materialize_lifecycle(now);
        if self.status != EXECUTION_STATUS_RUNNING {
            return;
        }
        // Whatever the clock owed the execution's own CALLBACKS first: a callback whose window
        // closed is closed at the instant it closed, which is before any `ExecutionTimeout`
        // that fell due afterwards closes the history
        // ([`DurableExecutionRecord::timeout_callbacks`]).
        self.timeout_callbacks(now);
        if let Some(due) = self.timeout_due.filter(|due| now >= *due) {
            self.time_out(due);
        }
    }

    /// Settle this execution on what the RUN of its function came to, at `now`.
    ///
    /// A durable execution is the handle on ONE invocation of a durable function, so the
    /// status it ends in is the one that invocation's run produced: a handler that returned
    /// makes the execution [`EXECUTION_STATUS_SUCCEEDED`] carrying the result it returned,
    /// and a run that failed — a handler that raised, a run this emulator could not make at
    /// all — makes it [`EXECUTION_STATUS_FAILED`] carrying the error that failure is. Nothing
    /// here reports a result or an error the run did not produce.
    ///
    /// A run a bound of TIME ended ([`DurableOutcome::OutOfTime`]) settles an execution that
    /// still owes its OWN timeout on nothing: `ExecutionTimeout` is "the maximum time (in
    /// seconds) that a durable execution can run before timing out. This timeout applies to
    /// the entire durable execution, not individual function invocations", so the execution
    /// is still RUNNING until that timeout falls due and then ends
    /// [`EXECUTION_STATUS_TIMED_OUT`] ([`Self::materialize`]) — the status of an execution
    /// the service itself ended, which is not the `FAILED` of a handler that raised. An
    /// execution of a function whose configuration names no timeout is ended by that stop
    /// like any other failure, because nothing else would ever end it.
    ///
    /// An execution already in a terminal status is NOT moved and nothing is appended: a
    /// caller's `StopDurableExecution` and the timeout the clock owed both end it for good,
    /// and the run of a stopped execution cannot re-open it.
    ///
    /// An execution that is PAUSED, or whose accepted pause has not taken effect yet, is not
    /// one that has ended: the outcome WAITS on the record ([`Self::paused_outcome`]) and the
    /// resume settles the execution on it, so a paused execution that is resumed still reaches
    /// the status its run produced.
    pub fn settle(&mut self, outcome: &DurableOutcome, now: SystemTime) {
        if self.is_paused() {
            if matches!(outcome, DurableOutcome::OutOfTime(_)) && self.timeout_due.is_some() {
                return;
            }
            self.paused_outcome = Some(outcome.clone());
            return;
        }
        if self.status != EXECUTION_STATUS_RUNNING {
            return;
        }
        if matches!(outcome, DurableOutcome::OutOfTime(_)) && self.timeout_due.is_some() {
            return;
        }
        // The instant the execution ended, at the resolution every report of it shares
        // ([`execution_instant`]).
        let now = execution_instant(now);
        self.ended = Some(now);
        self.timeout_due = None;
        // The history records what happened, so the terminal transition is appended as the
        // event it is, carrying what the run produced. `Truncated` "indicates if the …
        // payload was truncated due to size limits": the whole result the run produced is
        // kept, so nothing here is truncated.
        match outcome {
            DurableOutcome::Succeeded(result) => {
                self.status = EXECUTION_STATUS_SUCCEEDED.to_string();
                self.result = result.clone();
                let mut event = self.execution_event(EVENT_TYPE_EXECUTION_SUCCEEDED, now);
                event.execution_succeeded_details = Some(ExecutionSucceededDetails {
                    result: EventResult {
                        payload: result.clone(),
                        truncated: Some(false),
                    },
                });
                self.history.push(event);
            }
            DurableOutcome::Failed(error) | DurableOutcome::OutOfTime(error) => {
                self.status = EXECUTION_STATUS_FAILED.to_string();
                self.error = Some(error.clone());
                let mut event = self.execution_event(EVENT_TYPE_EXECUTION_FAILED, now);
                event.execution_failed_details = Some(ExecutionFailedDetails {
                    error: EventError {
                        payload: Some(error.clone()),
                        truncated: Some(false),
                    },
                });
                self.history.push(event);
            }
        }
    }

    /// Stop this execution at `now`, for the reason `error` gives, and report the instant
    /// it stopped.
    ///
    /// "Stops a running durable execution. The execution transitions to STOPPED status and
    /// cannot be resumed. Any in-progress operations are terminated" — so an execution that
    /// has not ended becomes [`EXECUTION_STATUS_STOPPED`], ends at `now`, keeps the error the
    /// caller gave as the reason it ended, and owes no timeout any more. Every status an
    /// execution has not ended in is one the stop is admitted from ([`Self::is_live`]): a
    /// PAUSED execution is one a bulk stop stops ("specify RUNNING, PAUSED, or both […] the
    /// job stops each execution by calling StopDurableExecution as you",
    /// `StopDurableExecutionsByFunction`), and a pause that has not taken effect yet is one of
    /// the "in-progress operations" this stop terminates.
    ///
    /// An execution already in a terminal status is NOT moved and nothing is appended: it
    /// cannot be resumed, so it cannot be stopped a second time, and the model declares no
    /// state error for the attempt. The instant reported is then the one the execution
    /// really ended at, so a repeat of the same stop answers the same `StopTimestamp` as
    /// the stop that performed it.
    pub fn stop(&mut self, error: Option<ErrorObject>, now: SystemTime) -> SystemTime {
        // The instant the execution ended, at the resolution every report of it shares
        // ([`execution_instant`]): the `StopTimestamp` answered here and the end instant
        // the `STOPPED` status-change event carries are one instant.
        let now = execution_instant(now);
        if !self.is_live() {
            return self.ended.unwrap_or(now);
        }
        // "Any in-progress operations are terminated": the operations the run had open when the
        // stop reached it are closed here, while the execution is still running and its history
        // still takes events — a run blocked on work outside itself can close nothing once the
        // execution has ended (`durable_steps::terminate_open_operations`).
        durable_steps::terminate_open_operations(self, error.as_ref(), now);
        self.status = EXECUTION_STATUS_STOPPED.to_string();
        self.ended = Some(now);
        self.timeout_due = None;
        self.error = error.clone();
        // The history records what happened, and `ExecutionStoppedDetails$Error` is
        // REQUIRED: the event carries the error object the stop named, and carries none
        // inside that envelope for a stop that named no reason. The whole object the call
        // sent is kept, so nothing about it is truncated.
        let mut event = self.execution_event(EVENT_TYPE_EXECUTION_STOPPED, now);
        event.execution_stopped_details = Some(ExecutionStoppedDetails {
            error: EventError {
                payload: error,
                truncated: Some(false),
            },
        });
        self.history.push(event);
        now
    }

    /// The next history event of this execution: `event_type` at the instant `at` it
    /// happened, numbered by the events already recorded.
    ///
    /// `EventId` is "the unique identifier for this event. Event IDs increment
    /// sequentially", so it is the event's one-based position in
    /// [`DurableExecutionRecord::history`]; the caller fills in the one details member
    /// its type carries and appends the event.
    #[must_use]
    pub fn next_event(&self, event_type: &str, at: SystemTime) -> Event {
        Event {
            event_type: Some(event_type.to_string()),
            event_id: i32::try_from(self.history.len() + 1).unwrap_or(i32::MAX),
            event_timestamp: Some(::aws_smithy_types::DateTime::from(at)),
            ..Event::default()
        }
    }

    /// The next history event of the EXECUTION's OWN operation — the one every status it
    /// moves into is recorded as — which carries the execution's name beside what
    /// [`Self::next_event`] fills in.
    ///
    /// `Event$Name` is "the customer-provided name for this operation", and the operation an
    /// execution-level event is of IS the execution: the name its caller gave it
    /// (`Invoke$DurableExecutionName`, which is also what every read of the execution reports
    /// as its `DurableExecutionName`). So a client replaying the history reads the execution
    /// it is the history of off the event itself, rather than only off the operations
    /// recorded under it.
    #[must_use]
    pub fn execution_event(&self, event_type: &str, at: SystemTime) -> Event {
        let mut event = self.next_event(event_type, at);
        event.name = Some(self.name.clone());
        event
    }

    /// Whether this execution started strictly after `at`, which is what
    /// `ListDurableExecutionsByFunction`'s `StartedAfter` selects ("Filter executions
    /// that started after this timestamp").
    #[must_use]
    pub fn started_after(&self, at: ::aws_smithy_types::DateTime) -> bool {
        ::aws_smithy_types::DateTime::from(self.started).as_secs_f64() > at.as_secs_f64()
    }

    /// Whether this execution started strictly before `at`, which is what
    /// `ListDurableExecutionsByFunction`'s `StartedBefore` selects ("Filter executions
    /// that started before this timestamp").
    #[must_use]
    pub fn started_before(&self, at: ::aws_smithy_types::DateTime) -> bool {
        ::aws_smithy_types::DateTime::from(self.started).as_secs_f64() < at.as_secs_f64()
    }
}

/// Stop the execution `name` of the function held under `function`, and every durable execution
/// the chained invocations it was waiting on had started, for the reason `error` gives and at
/// the instant `now`; report the instant the execution itself stopped.
///
/// "Stops a running durable execution. […] Any in-progress operations are terminated": a chained
/// invocation of a durable function IS an execution of that function, so the in-progress
/// operation being terminated is that CHILD execution — work nothing of the stopped parent can
/// close any more, because a run whose execution has ended records nothing
/// (`durable_steps::append_checkpoint`). A child left running would wait for ever for something
/// the parent can no longer take: it is stopped with the same reason, at the same instant, and a
/// child of that child the same way, so the whole chain the stop cut off reaches a terminal,
/// readable status.
///
/// A child already in a terminal status is not moved ([`DurableExecutionRecord::stop`] answers
/// the instant it really ended), and each execution is visited once, so a chain that names an
/// execution twice is still walked once.
pub fn stop_durable_execution_chain(
    store: &mut ComAmazonawsLambdaAwsgirapiserviceState,
    function: &str,
    name: &str,
    error: Option<ErrorObject>,
    region: &str,
    now: SystemTime,
) -> SystemTime {
    let mut pending = vec![(function.to_string(), name.to_string())];
    let mut visited: ::std::collections::BTreeSet<(String, String)> =
        ::std::collections::BTreeSet::new();
    let mut stopped_at = None;
    while let Some((function, name)) = pending.pop() {
        if !visited.insert((function.clone(), name.clone())) {
            continue;
        }
        // The children the chained invocations this stop cut off had started, each addressed by
        // the handle its own start event recorded.
        let handles = {
            let Some(execution) = store
                .functions
                .get_mut(&function)
                .and_then(|record| record.durable_executions.get_mut(&name))
            else {
                continue;
            };
            let stopped = execution.stop(error.clone(), now);
            if stopped_at.is_none() {
                stopped_at = Some(stopped);
            }
            durable_steps::chained_children_cut_off(execution)
        };
        // …resolved the way every operation of this surface resolves one, which also tells
        // which function record holds it.
        for handle in handles {
            if let Ok((record, child)) = resolve_durable_execution(store, &handle, region, now) {
                let held = record.config.name.clone();
                pending.push((held, child));
            }
        }
    }
    stopped_at.unwrap_or_else(|| execution_instant(now))
}
