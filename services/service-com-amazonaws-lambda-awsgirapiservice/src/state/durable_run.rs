// SPDX-License-Identifier: CC0-1.0

//! What the RUN of a durable function's invocation does to the EXECUTION that invocation
//! started.
//!
//! A durable execution is the handle on one invocation of a durable function: `Invoke`
//! registers it and answers its `DurableExecutionArn` ("The ARN of the durable execution
//! that was started"), and `GetDurableExecution` reports its `Status`, which is "`RUNNING`,
//! `SUCCEEDED`, `FAILED`, `TIMED_OUT`, [or] `STOPPED`". So the terminal status is whatever
//! the INVOCATION came to, and this module is the one place that reads a run's outcome as
//! that status ([`run_outcome`]) and settles the stored execution on it ([`settle`]).
//!
//! It is called where the run HAPPENS rather than where the execution is read: an execution
//! whose invocation has finished is already in its terminal status when the next read
//! arrives, and no read invents a transition. The only other transitions an execution has
//! are the ones that were already owed — the `ExecutionTimeout` the clock owes
//! ([`super::DurableExecutionRecord::materialize`]) and the stop a caller makes
//! ([`super::DurableExecutionRecord::stop`]) — and neither of them is re-opened by a run
//! settling afterwards.
//!
//! One outcome is NOT the execution's: a run the platform ended at a bound of TIME. The span
//! a run is given is one invocation's, and `DurableConfig$ExecutionTimeout` "applies to the
//! entire durable execution, not individual function invocations", so such a run leaves an
//! execution that still owes its own timeout RUNNING, to be ended by that timeout as the
//! `TIMED_OUT` it is.

use super::*;

/// The member the EVENT a durable function's handler is given carries the execution's ARN in:
/// `DurableExecutionArn`, the name the model gives that value everywhere else it appears (the
/// member `Invoke` answers it in, and the label every durable-execution operation addresses an
/// execution by).
///
/// A durable invocation's handler is the run OF an execution, and every durable operation it
/// makes — the checkpoint it records, the heartbeat it sends, the state it reads — addresses
/// that execution and presents its current checkpoint token. Neither value is derivable inside
/// the handler: the execution is registered by the invocation that started it, and the token is
/// minted with it. So the event the handler is handed carries both, which is what lets a handler
/// written against this programming model checkpoint at all, and hand the pair to a caller that
/// drives the execution from outside.
pub const DURABLE_EXECUTION_ARN_MEMBER: &str = "DurableExecutionArn";

/// The member that event carries the execution's current checkpoint token in: `CheckpointToken`,
/// the name the model gives it on every operation that takes one
/// (`smithy_query(query="operation", operation="CheckpointDurableExecution")` — a required
/// member of the checkpoint's own request, and a required query parameter of the state read).
/// See [`DURABLE_EXECUTION_ARN_MEMBER`].
pub const CHECKPOINT_TOKEN_MEMBER: &str = "CheckpointToken";

/// The member that event carries the execution state the run begins from in:
/// `InitialExecutionState`.
///
/// A durable handler is written against a programming model that REPLAYS: the SDK inside the
/// function resumes the execution from the operations it has already taken, so the event the
/// run is handed states them — the same `Operations` that `GetDurableExecutionState` reports and
/// that a checkpoint answers under `NewExecutionState`. Neither value is derivable inside the
/// handler, so it travels in the event beside the pair above.
pub const INITIAL_EXECUTION_STATE_MEMBER: &str = "InitialExecutionState";

/// The members the execution state document carries, which are the model's own for the state a
/// checkpoint answers (`smithy_query(query="shape", shape="CheckpointUpdatedExecutionState")`:
/// `Operations` and `NextMarker`).
const OPERATIONS_MEMBER: &str = "Operations";
/// See [`OPERATIONS_MEMBER`].
const NEXT_MARKER_MEMBER: &str = "NextMarker";

/// The EXECUTION STATE a run begins from: the operations the execution has already taken, as
/// the `Operation` documents every reader of them reports.
///
/// A durable execution outlives the invocations that run it, and a run is handed the state it
/// BEGINS FROM so the handler resumes past the operations already taken rather than taking them
/// again: that is what makes a further invocation of a durable function a REPLAY. So the
/// document carries every operation the execution holds, folded from its history exactly as
/// `GetDurableExecutionState` reports them
/// ([`crate::ops::get_durable_execution_state::operations_of`], which is also where a context
/// that has completed hides the children a replay does not resume from). A freshly started
/// execution holds one operation, the execution ITSELF, folded from the `ExecutionStarted`
/// event its start appended.
///
/// Nothing is composed from the request: an execution whose history does not open with that
/// event reports no operation at all.
#[must_use]
pub fn initial_execution_state(execution: &DurableExecutionRecord) -> ::serde_json::Value {
    let operations: Vec<::serde_json::Value> =
        crate::ops::get_durable_execution_state::operations_of(execution)
            .iter()
            .map(operation_document)
            .collect();
    ::serde_json::json!({
        OPERATIONS_MEMBER: operations,
        // Every operation the execution holds is reported in the one document, so no further
        // page of them is announced.
        NEXT_MARKER_MEMBER: ::serde_json::Value::Null,
    })
}

/// ONE operation of that state, under the MODEL's own member names
/// (`smithy_query(query="shape", shape="Operation")`): what identifies it, where it stands, and
/// the one details member of its own type.
///
/// The members are the model's because the state a run is handed is the state every reader of
/// the execution is answered — a handler replaying from it and a client reading
/// `GetDurableExecutionState` read one description of one operation.
fn operation_document(operation: &crate::ops::Operation) -> ::serde_json::Value {
    let mut document = ::serde_json::Map::new();
    let mut text = |member: &str, value: Option<&String>| {
        if let Some(value) = value {
            document.insert(
                member.to_string(),
                ::serde_json::Value::String(value.clone()),
            );
        }
    };
    text("Id", Some(&operation.id));
    text("Type", Some(&operation.r#type));
    text("Status", Some(&operation.status));
    text("Name", operation.name.as_ref());
    text("ParentId", operation.parent_id.as_ref());
    text("SubType", operation.sub_type.as_ref());
    document.insert(
        "StartTimestamp".to_string(),
        ::serde_json::json!(operation.start_timestamp.as_secs_f64()),
    );
    if let Some(ended) = operation.end_timestamp {
        document.insert(
            "EndTimestamp".to_string(),
            ::serde_json::json!(ended.as_secs_f64()),
        );
    }
    if let Some(details) = &operation.execution_details {
        document.insert(
            "ExecutionDetails".to_string(),
            ::serde_json::json!({ "InputPayload": details.input_payload }),
        );
    }
    if let Some(details) = &operation.context_details {
        document.insert(
            "ContextDetails".to_string(),
            ::serde_json::json!({
                "ReplayChildren": details.replay_children,
                "Result": details.result,
                "Error": details.error.as_ref().map(error_members),
            }),
        );
    }
    if let Some(details) = &operation.step_details {
        document.insert(
            "StepDetails".to_string(),
            ::serde_json::json!({
                "Attempt": details.attempt,
                "Result": details.result,
                "Error": details.error.as_ref().map(error_members),
            }),
        );
    }
    if let Some(details) = &operation.wait_details {
        document.insert(
            "WaitDetails".to_string(),
            ::serde_json::json!({
                "ScheduledEndTimestamp": details
                    .scheduled_end_timestamp
                    .map(|at| at.as_secs_f64()),
            }),
        );
    }
    if let Some(details) = &operation.callback_details {
        document.insert(
            "CallbackDetails".to_string(),
            ::serde_json::json!({
                "CallbackId": details.callback_id,
                "Result": details.result,
                "Error": details.error.as_ref().map(error_members),
            }),
        );
    }
    if let Some(details) = &operation.chained_invoke_details {
        document.insert(
            "ChainedInvokeDetails".to_string(),
            ::serde_json::json!({
                "Result": details.result,
                "Error": details.error.as_ref().map(error_members),
            }),
        );
    }
    ::serde_json::Value::Object(document)
}

/// The members of the `ErrorObject` an operation that FAILED carries, under the model's own
/// names ([`ERROR_MESSAGE_MODELLED`] and the rest) — the same error object every read of that
/// operation reports.
fn error_members(error: &ErrorObject) -> ::serde_json::Value {
    ::serde_json::json!({
        ERROR_MESSAGE_MODELLED: error.error_message,
        ERROR_TYPE_MODELLED: error.error_type,
        ERROR_DATA_MODELLED: error.error_data,
        STACK_TRACE_MODELLED: error.stack_trace,
    })
}

/// The EVENT the invocation that CONTINUES the durable execution `name` of `function` is
/// handed, and `None` for an execution the store no longer holds or that can take no further
/// run.
///
/// A durable execution outlives the invocations that run it: an invocation the platform ended
/// at a bound of TIME leaves an execution that still owes its own `ExecutionTimeout` RUNNING,
/// and what continues it is a further invocation of the handler — handed the execution's own
/// handle, its CURRENT checkpoint token and the operations it has already taken
/// ([`initial_execution_state`]), so the handler resumes past them rather than taking them
/// again. The event is composed from the payload the execution was STARTED with, which is the
/// input every invocation of it runs on.
#[must_use]
pub fn continuation_event(
    state: &::engine::ServiceState<ComAmazonawsLambdaAwsgirapiserviceState>,
    function: &str,
    name: &str,
) -> Option<Vec<u8>> {
    let store = state.lock();
    let record = store.functions.get(function)?;
    let execution = record.durable_executions.get(name)?;
    if !execution.is_live() {
        return None;
    }
    let arn = record.durable_execution_arn(execution);
    let token = execution.current_checkpoint_token()?.to_string();
    let begins_from = initial_execution_state(execution);
    Some(durable_handler_event(
        &execution.input_payload,
        &arn,
        &token,
        &begins_from,
    ))
}

/// The EVENT the handler of a durable invocation is given: the payload the caller sent, with
/// the execution's ARN, its current checkpoint token and the execution state the run begins
/// from added to it.
///
/// A payload that is not a JSON OBJECT carries nothing addressable: there is no member position
/// to state them at, so such a payload is handed over exactly as it arrived rather than
/// wrapped in something the caller did not send. The caller's own members are never replaced
/// either — a payload that already states one of them keeps the value it sent, which is what
/// keeps this from rewriting a handler's own data.
///
/// The payload the execution RECORDS is the caller's own (`InputPayload`, "the input payload
/// that was provided when the execution was started"), so only the event the run is handed
/// carries them.
#[must_use]
pub fn durable_handler_event(
    payload: &[u8],
    execution_arn: &str,
    checkpoint_token: &str,
    initial_execution_state: &::serde_json::Value,
) -> Vec<u8> {
    let Ok(::serde_json::Value::Object(mut event)) =
        ::serde_json::from_slice::<::serde_json::Value>(payload)
    else {
        return payload.to_vec();
    };
    event
        .entry(DURABLE_EXECUTION_ARN_MEMBER.to_string())
        .or_insert_with(|| ::serde_json::Value::String(execution_arn.to_string()));
    event
        .entry(CHECKPOINT_TOKEN_MEMBER.to_string())
        .or_insert_with(|| ::serde_json::Value::String(checkpoint_token.to_string()));
    event
        .entry(INITIAL_EXECUTION_STATE_MEMBER.to_string())
        .or_insert_with(|| initial_execution_state.clone());
    ::serde_json::Value::Object(event)
        .to_string()
        .into_bytes()
}

/// The members a runtime's error document carries, which is where the error of a handler
/// that FAILED is read from: the runtimes report `errorMessage` and `errorType`
//  (`super::execution`'s own `error_document` writes both).
const ERROR_MESSAGE_MEMBER: &str = "errorMessage";
/// See [`ERROR_MESSAGE_MEMBER`].
const ERROR_TYPE_MEMBER: &str = "errorType";

/// The member the RESPONSE ENVELOPE a durable handler answers names the execution's outcome in.
///
/// A durable function's handler does not answer the caller of `Invoke`: it answers the DURABLE
/// RUNTIME, and what it answers is an envelope naming the outcome of the EXECUTION and the result
/// that outcome carries. The two members are the ones every read of the execution reports them
/// under (`smithy_query(query="operation", operation="GetDurableExecution")`: `Status` is the
/// execution's `ExecutionStatus` and `Result` "the JSON result returned by the durable execution
/// if it completed successfully"), because they ARE that execution's own outcome, stated by the
/// run that produced it. So the service settles the execution on the envelope and answers the
/// invoker the RESULT it carries, never the envelope itself.
const ENVELOPE_STATUS_MEMBER: &str = "Status";
/// See [`ENVELOPE_STATUS_MEMBER`].
const ENVELOPE_RESULT_MEMBER: &str = "Result";
/// The member such an envelope states the error of a FAILED outcome in: the `Error` every read
/// of the execution reports that failure under, which is an `ErrorObject`
/// ([`envelope_error`]) — the same error object `ExecutionFailedDetails$Error` carries.
const ENVELOPE_ERROR_MEMBER: &str = "Error";

/// The members of that error object, as the MODEL names them (`smithy_query(query="shape",
/// shape="ErrorObject")`: `ErrorMessage`, "a human-readable error message", `ErrorType`, "the
/// error type", `ErrorData`, "machine-readable error data", and `StackTrace`, "stack trace
/// information for the error").
///
/// An envelope states the execution's outcome in the members every read of it reports that
/// outcome under, so the error inside it is stated in the model's own member names; a handler
/// whose error is its RUNTIME's error document states the same facts under that document's
/// spelling instead ([`ERROR_MESSAGE_MEMBER`], [`ERROR_TYPE_MEMBER`]), so each member is read
/// under either name ([`envelope_error`]).
const ERROR_MESSAGE_MODELLED: &str = "ErrorMessage";
/// See [`ERROR_MESSAGE_MODELLED`].
const ERROR_TYPE_MODELLED: &str = "ErrorType";
/// See [`ERROR_MESSAGE_MODELLED`].
const ERROR_DATA_MODELLED: &str = "ErrorData";
/// See [`ERROR_MESSAGE_MODELLED`].
const STACK_TRACE_MODELLED: &str = "StackTrace";
/// The runtime error-document spelling of [`ERROR_DATA_MODELLED`]; see
/// [`ERROR_MESSAGE_MEMBER`].
const ERROR_DATA_MEMBER: &str = "errorData";
/// The runtime error-document spelling of [`STACK_TRACE_MODELLED`]; see
/// [`ERROR_MESSAGE_MEMBER`].
const STACK_TRACE_MEMBER: &str = "stackTrace";

/// What ONE run of a durable execution reported as that execution's outcome: the envelope the
/// handler answered, read ([`response_envelope`]).
#[derive(Debug, Clone)]
pub struct DurableResponse {
    /// The outcome the envelope named, one of the statuses a RUN can settle an execution on.
    status: String,
    /// The result that outcome carries, as the text the model types `Result` as; `None` for an
    /// outcome carrying none.
    result: Option<String>,
    /// The error a FAILED outcome carries, where the envelope stated one.
    error: Option<ErrorObject>,
}

impl DurableResponse {
    /// What the INVOKER of a synchronous invocation is answered: the result the envelope
    /// carries, and for an outcome it reports as FAILED the error document that failure is —
    /// the same document every runtime's failure is answered as ([`error_document`]).
    #[must_use]
    pub fn answered_payload(&self) -> Vec<u8> {
        if self.failed() {
            return error_document(&self.error.clone().unwrap_or_default());
        }
        self.result.clone().unwrap_or_default().into_bytes()
    }

    /// Whether the envelope named a FAILED outcome, which a synchronous invocation reports as
    /// the unhandled failure it is ("an unhandled error is still HTTP 200").
    #[must_use]
    pub fn failed(&self) -> bool {
        self.status == super::EXECUTION_STATUS_FAILED
    }

    /// The outcome the execution is settled on for this envelope.
    #[must_use]
    pub fn outcome(&self) -> DurableOutcome {
        if self.failed() {
            return DurableOutcome::Failed(self.error.clone().unwrap_or_default());
        }
        DurableOutcome::Succeeded(self.result.clone().filter(|result| !result.is_empty()))
    }
}

/// `payload` read as the RESPONSE ENVELOPE a durable handler answers, and `None` for an answer
/// that is not one (see [`ENVELOPE_STATUS_MEMBER`]).
///
/// An envelope is a JSON OBJECT that states the execution's own outcome and nothing else: a
/// `Status` naming one of the outcomes a RUN can settle an execution on — `SUCCEEDED` or
/// `FAILED`, the two a run itself produces, the others being the clock's and a caller's — the
/// `Result` that outcome carries as the text the model types it as, and the `Error` a failed one
/// carries. An answer stating any other member is the handler's own value and is answered as it
/// is, so a handler whose data happens to be keyed `Status` is never read as an envelope.
#[must_use]
pub fn response_envelope(payload: &[u8]) -> Option<DurableResponse> {
    let ::serde_json::Value::Object(document) =
        ::serde_json::from_slice::<::serde_json::Value>(payload).ok()?
    else {
        return None;
    };
    let stated = document.keys().all(|member| {
        matches!(
            member.as_str(),
            ENVELOPE_STATUS_MEMBER | ENVELOPE_RESULT_MEMBER | ENVELOPE_ERROR_MEMBER
        )
    });
    if !stated {
        return None;
    }
    let status = document
        .get(ENVELOPE_STATUS_MEMBER)
        .and_then(::serde_json::Value::as_str)?;
    if status != super::EXECUTION_STATUS_SUCCEEDED && status != super::EXECUTION_STATUS_FAILED {
        return None;
    }
    // The result is the TEXT the model types it as ("the JSON result returned by the durable
    // execution", a string), so an envelope stating it as anything else states no result this
    // service can report and is no envelope; `null` is an outcome that carries none.
    let result = match document.get(ENVELOPE_RESULT_MEMBER) {
        None | Some(::serde_json::Value::Null) => None,
        Some(::serde_json::Value::String(result)) => Some(result.clone()),
        Some(_) => return None,
    };
    let error = document
        .get(ENVELOPE_ERROR_MEMBER)
        .filter(|_| status == super::EXECUTION_STATUS_FAILED)
        .map(envelope_error);
    Some(DurableResponse {
        status: status.to_string(),
        result,
        error,
    })
}

/// `stated` read as the `ErrorObject` a FAILED outcome carries: EVERY member of that object the
/// failure stated, which is what a read of the execution reports as its `Error` and what the
/// `ExecutionFailed` event of its history carries.
///
/// The error is the failure's own statement of itself, so none of it is dropped: its type, its
/// message, the machine-readable data it was raised with and the stack it carries all travel
/// onto the execution, because `Error` is the only machine-readable statement of why a durable
/// execution failed — a client that retries selectively branches on `ErrorType` and reads
/// `ErrorData`.
///
/// Each member is read under the MODEL's own name ([`ERROR_MESSAGE_MODELLED`] and the rest) and,
/// failing that, under the spelling a runtime's error document gives the same fact
/// ([`ERROR_MESSAGE_MEMBER`] and the rest), so a failure stated as the error object every read
/// reports and one stated as the document the handler's own runtime writes are read as the one
/// error they both are. An error stated as plain TEXT carries no members at all, so it is that
/// failure's message.
fn envelope_error(stated: &::serde_json::Value) -> ErrorObject {
    let text = |modelled: &str, document: &str| {
        stated
            .get(modelled)
            .or_else(|| stated.get(document))
            .and_then(::serde_json::Value::as_str)
            .map(str::to_string)
    };
    ErrorObject {
        error_message: text(ERROR_MESSAGE_MODELLED, ERROR_MESSAGE_MEMBER)
            .or_else(|| stated.as_str().map(str::to_string)),
        error_type: text(ERROR_TYPE_MODELLED, ERROR_TYPE_MEMBER),
        error_data: text(ERROR_DATA_MODELLED, ERROR_DATA_MEMBER),
        // `StackTrace` is a list of frames, so what is carried are the frames it states and
        // nothing a frame is not.
        stack_trace: stated
            .get(STACK_TRACE_MODELLED)
            .or_else(|| stated.get(STACK_TRACE_MEMBER))
            .and_then(::serde_json::Value::as_array)
            .map(|frames| {
                frames
                    .iter()
                    .filter_map(::serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            }),
    }
}

/// The outcome a durable execution is settled on for the run `run`.
///
/// A handler that RETURNED makes the execution succeed carrying the result it returned —
/// the model types `Result` as the JSON text of that result, so a payload that is not text
/// is reported as no result rather than as mangled text — and a handler that answered the
/// durable runtime with the RESPONSE ENVELOPE its outcome is stated in ([`response_envelope`])
/// makes it reach the outcome that envelope names. A run that FAILED makes it fail
/// carrying the error the run reported: the `errorType` and `errorMessage` of the error
/// document the function's own runtime produced, or, for a run this emulator could not make
/// at all, the reason it could not — with no error type, because no function raised.
///
/// A run the PLATFORM ended at a bound of TIME is reported as [`DurableOutcome::OutOfTime`]
/// rather than as a failure of the handler's: the span a run is given is one invocation's,
/// and `ExecutionTimeout` "applies to the entire durable execution, not individual function
/// invocations", so what such a stop does to the execution is the execution's own timeout to
/// decide ([`super::DurableExecutionRecord::settle`]).
#[must_use]
pub fn run_outcome(run: &Result<Invoked, Unrunnable>) -> DurableOutcome {
    let invoked = match run {
        Ok(invoked) => invoked,
        Err(why) => {
            return DurableOutcome::Failed(ErrorObject {
                error_message: Some(unrunnable_reason(why)),
                ..ErrorObject::default()
            })
        }
    };
    if invoked.function_error.is_none() {
        // The run of a durable execution answers the durable runtime with the RESPONSE ENVELOPE
        // naming that execution's own outcome ([`response_envelope`]), so the execution is
        // settled on the outcome the envelope states and its result is the `Result` that
        // outcome carries. An answer that is not an envelope is the value the handler returned,
        // and the execution succeeds carrying it as it is.
        if let Some(answered) = response_envelope(&invoked.payload) {
            return answered.outcome();
        }
        return DurableOutcome::Succeeded(
            String::from_utf8(invoked.payload.clone())
                .ok()
                .filter(|result| !result.is_empty()),
        );
    }
    // The document the run FAILED with, wherever the run keeps it: for a response-streaming
    // run the payload is the bytes the handler had already written and the document is kept
    // beside them, so one failure is read the same way however it was produced
    // ([`Invoked::error_document`]).
    let document = invoked
        .error_document()
        .and_then(|document| ::serde_json::from_str::<::serde_json::Value>(&document).ok());
    let member = |name: &str| {
        document
            .as_ref()
            .and_then(|document| document.get(name))
            .and_then(::serde_json::Value::as_str)
            .map(str::to_string)
    };
    let error = ErrorObject {
        error_message: member(ERROR_MESSAGE_MEMBER),
        error_type: member(ERROR_TYPE_MEMBER),
        ..ErrorObject::default()
    };
    if invoked
        .stopped
        .is_some_and(super::execution::Stop::out_of_time)
    {
        return DurableOutcome::OutOfTime(error);
    }
    DurableOutcome::Failed(error)
}

/// Settle the durable execution `name` of `function` on `outcome`, if the store still holds
/// it, and report what the execution came to: its `Status` and the error it holds.
///
/// Reported by a run whose own invocation is not stated, so the invocation's end is not
/// recorded ([`settle_of_invocation`]).
pub fn settle(
    state: &::engine::ServiceState<ComAmazonawsLambdaAwsgirapiserviceState>,
    function: &str,
    name: &str,
    outcome: &DurableOutcome,
) -> Option<(String, Option<ErrorObject>)> {
    settle_of_invocation(state, function, name, outcome, None)
}

/// [`settle`] for a run whose own INVOCATION is stated, which is every run this service makes.
///
/// Nothing is created here: an execution the store no longer holds — a function deleted
/// while its invocation ran — is one there is nothing to settle, and nothing is reported for
/// it.
///
/// The invocation ENDED by producing this outcome, so the execution's history records its end
/// before what the execution came to ([`super::durable_callbacks::record_invocation_completed`]):
/// a durable execution outlives the invocations that run it, so the invocation that ran it to a
/// terminal status is recorded as having ended exactly as one that suspended on a callback is.
pub fn settle_of_invocation(
    state: &::engine::ServiceState<ComAmazonawsLambdaAwsgirapiserviceState>,
    function: &str,
    name: &str,
    outcome: &DurableOutcome,
    invocation: Option<&super::durable_callbacks::RunningInvocation>,
) -> Option<(String, Option<ErrorObject>)> {
    let mut store = state.lock();
    let now = SystemTime::now();
    let execution = store
        .functions
        .get_mut(function)
        .and_then(|function| function.durable_executions.get_mut(name))?;
    // Whatever the clock ALREADY owed is applied first, so a run that finishes after its
    // execution's `ExecutionTimeout` fell due does not overwrite the timeout that was owed
    // at that earlier instant, and a run a bound of time ended just before that instant
    // leaves the execution to the timeout it still owes ([`DurableOutcome::OutOfTime`]).
    execution.materialize(now);
    // The invocation's own end, recorded while the history is still the one this run's
    // execution keeps: an execution that has already ended takes no further event, so an
    // invocation reporting an outcome to a closed execution records nothing.
    if let Some(invocation) = invocation.filter(|_| execution.is_live()) {
        let ended_with = match outcome {
            DurableOutcome::Succeeded(_) => None,
            DurableOutcome::Failed(error) | DurableOutcome::OutOfTime(error) => Some(error),
        };
        super::durable_callbacks::record_invocation_completed(
            execution,
            invocation,
            ended_with,
            super::execution_instant(now),
        );
    }
    execution.settle(outcome, now);
    Some((execution.status.clone(), execution.error.clone()))
}

/// The error document an invocation whose run the EXECUTION's own timeout ended answers, as a
/// runtime's error document is written: the members the execution holds and no others.
///
/// A synchronous invocation reports what the execution it started came to, and an execution
/// its `ExecutionTimeout` ended came to that timeout
/// ([`super::durable_pause::execution_timed_out_error`]) rather than to anything the handler
/// or its sandbox reported — "this timeout applies to the entire durable execution, not
/// individual function invocations".
#[must_use]
pub fn error_document(error: &ErrorObject) -> Vec<u8> {
    let mut document = ::serde_json::Map::new();
    if let Some(message) = &error.error_message {
        document.insert(
            ERROR_MESSAGE_MEMBER.to_string(),
            ::serde_json::Value::String(message.clone()),
        );
    }
    if let Some(kind) = &error.error_type {
        document.insert(
            ERROR_TYPE_MEMBER.to_string(),
            ::serde_json::Value::String(kind.clone()),
        );
    }
    ::serde_json::Value::Object(document)
        .to_string()
        .into_bytes()
}

/// Why the function an invocation addressed never ran, in one sentence — the same reading
/// the asynchronous queue records on its own entry, so a caller is told one thing about one
/// run however they read it. The subject is the EXECUTION, which is the work this run is.
fn unrunnable_reason(why: &Unrunnable) -> String {
    super::async_invocation::unrunnable_reason(why, THIS_EXECUTION)
}

/// What the reason sentences call the work a durable execution's run is.
const THIS_EXECUTION: &str = "this durable execution";
