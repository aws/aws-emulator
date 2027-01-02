// SPDX-License-Identifier: CC0-1.0

//! The CHECKPOINTS a durable execution's own run writes: one history event per OPERATION of
//! the execution that started, succeeded, failed an attempt of or was cancelled.
//!
//! # The rule this module implements
//!
//! A durable execution's history is "all the steps, callbacks, and events that occurred
//! during the execution" (`GetDurableExecutionHistory`), and the model carries one event type
//! per thing that happens to one OPERATION of it: an operation is of an `OperationType`
//! (`EXECUTION`, `CONTEXT`, `STEP`, `WAIT`, `CALLBACK`, `CHAINED_INVOKE`), an
//! `OperationAction` is taken on it (`START`, `SUCCEED`, `FAIL`, `RETRY`, `CANCEL`), and the
//! `EventType` the pair names is the event the history takes — `StepStarted`,
//! `StepSucceeded` and `StepFailed` for a step, `WaitStarted`, `WaitSucceeded` and
//! `WaitCancelled` for a wait, `ContextStarted`, `ContextSucceeded` and `ContextFailed` for a
//! context — each carrying the one details member of its own type ([`append_checkpoint`]). So
//! EVERY operation a durable handler runs is recorded, not only the units of work it runs as
//! steps: a client that reconstructs an execution's progress reads the wait it took where it
//! took it.
//!
//! The durable-execution SDK a managed runtime ships is what drives those operations and
//! checkpoints each one as it happens ("this API is used by the Lambda durable functions SDK
//! to checkpoint completed steps", `CheckpointDurableExecution`), so the events are written
//! WHILE the handler runs rather than invented afterwards by a read: a client polling the
//! history of a running execution sees what has already happened, and one reading a settled
//! execution sees every attempt the run really made.
//!
//! # How an operation reaches the history
//!
//! The run of a durable function is handed a journal ([`DurableStepJournal`]) addressing the
//! execution it IS — the function it belongs to and the execution's name — and the runtime's
//! own durable SDK reports each checkpoint through it
//! ([`super::execution::durable_sdk_guest`]). Every record is one thing the run DID, so this
//! module only appends what it is told: no operation is reported that the run did not take,
//! and an execution that is no longer `RUNNING` — one a caller stopped, or one the clock timed
//! out — takes no further event, because its history is closed.
//!
//! The SAME appender serves the modelled `CheckpointDurableExecution` call
//! ([`super::durable_checkpoint`]), so a checkpoint reaching this execution's history through
//! the API becomes the same event, by the same rule, as one the run reports in process.

use super::*;

// The four details members a CALLBACK's own events carry, which this service's shapes declare
// beside the ones a step and a wait carry: `super::*` re-exports what the state module itself
// uses, and these are reached through the operations' own types.
use crate::ops::{
    CallbackFailedDetails, CallbackStartedDetails, CallbackSucceededDetails,
    CallbackTimedOutDetails, ChainedInvokeFailedDetails, ChainedInvokeStartedDetails,
    ChainedInvokeStoppedDetails, ChainedInvokeSucceededDetails, ChainedInvokeTimedOutDetails,
};

/// The member names of the document the runtime's durable SDK reports one checkpoint as.
///
/// They are the model's own members of an `OperationUpdate`: the operation's `Type`, the
/// `Action` taken on it, its `Id` and `Name`, the attempt it is of, the `Payload` a
/// successful one produced and the `Error` a failed one carried.
const TYPE_MEMBER: &str = "type";
/// See [`TYPE_MEMBER`].
const ACTION_MEMBER: &str = "action";
/// See [`TYPE_MEMBER`].
const ID_MEMBER: &str = "id";
/// See [`TYPE_MEMBER`]: the id of the operation this one runs INSIDE, which
/// `OperationUpdate$ParentId` names.
const PARENT_ID_MEMBER: &str = "parentId";
/// See [`TYPE_MEMBER`].
const NAME_MEMBER: &str = "name";
/// See [`TYPE_MEMBER`]: the further categorization of the operation, which
/// `OperationUpdate$SubType` carries and `Event$SubType` reports.
const SUB_TYPE_MEMBER: &str = "subType";
/// See [`TYPE_MEMBER`].
const ATTEMPT_MEMBER: &str = "attempt";
/// See [`TYPE_MEMBER`].
const PAYLOAD_MEMBER: &str = "payload";
/// See [`TYPE_MEMBER`].
const ERROR_MEMBER: &str = "error";
/// See [`TYPE_MEMBER`].
const NEXT_ATTEMPT_DELAY_MEMBER: &str = "nextAttemptDelaySeconds";
/// See [`TYPE_MEMBER`]: the span a WAIT was asked for, which is the model's own
/// `WaitOptions$WaitSeconds` ("the number of seconds to wait").
const WAIT_SECONDS_MEMBER: &str = "waitSeconds";

/// See [`TYPE_MEMBER`]: the id of the CALLBACK an operation of that type is the wait for,
/// which `CallbackStartedDetails$CallbackId` reports.
const CALLBACK_ID_MEMBER: &str = "callbackId";
/// See [`TYPE_MEMBER`]: the `CallbackOptions$TimeoutSeconds` the callback was configured with.
const CALLBACK_TIMEOUT_MEMBER: &str = "timeoutSeconds";
/// See [`TYPE_MEMBER`]: the `CallbackOptions$HeartbeatTimeoutSeconds` it was configured with.
const CALLBACK_HEARTBEAT_MEMBER: &str = "heartbeatTimeoutSeconds";

/// See [`TYPE_MEMBER`]: the function a CHAINED INVOCATION invoked, which
/// `ChainedInvokeOptions$FunctionName` names and `ChainedInvokeStartedDetails$FunctionName`
/// reports.
const FUNCTION_NAME_MEMBER: &str = "functionName";
/// See [`TYPE_MEMBER`]: the `ChainedInvokeOptions$TenantId` that invocation carried.
const TENANT_ID_MEMBER: &str = "tenantId";
/// See [`TYPE_MEMBER`]: the durable EXECUTION a chained invocation started, which
/// `ChainedInvokeStartedDetails$DurableExecutionArn` reports — the run reports it on the
/// checkpoint that ends the invocation, because the handle is what `Invoke` answered it with.
const DURABLE_EXECUTION_ARN_MEMBER: &str = "durableExecutionArn";

/// The `OperationType` of the unit of work a durable handler runs through `context.step(…)`
/// (`smithy_query(query="shape", shape="OperationType")`: `EXECUTION`, `CONTEXT`, `STEP`,
/// `WAIT`, `CALLBACK`, `CHAINED_INVOKE`).
pub const STEP_TYPE: &str = "STEP";

/// The `OperationType` of the span a durable handler waits through `context.wait(…)`; see
/// [`STEP_TYPE`].
pub const WAIT_TYPE: &str = "WAIT";

/// The `OperationType` of a child CONTEXT a durable handler runs its operations inside; see
/// [`STEP_TYPE`].
pub const CONTEXT_TYPE: &str = "CONTEXT";

/// The `OperationType` of the execution ITSELF, which is the operation whose outcome settles
/// the execution rather than one its history takes a step-shaped event for; see
/// [`STEP_TYPE`].
pub const EXECUTION_TYPE: &str = "EXECUTION";

/// The `OperationType` of the invocation of ANOTHER function a durable handler runs through
/// `context.invoke(…)` ([`super::execution::durable_sdk_guest`]); see [`STEP_TYPE`].
pub const CHAINED_INVOKE_TYPE: &str = "CHAINED_INVOKE";

/// The `OperationSubType` the durable programming model names a CHILD CONTEXT's operation
/// with: the operation of the model the handler called to open it
/// (`DurableContext.run_in_child_context`).
///
/// `OperationUpdate$SubType` is "the subtype of the operation, providing additional
/// categorization" and `Event$SubType` reports it back, so the subtype is how a reader of a
/// history tells WHICH operation of the programming model an operation of a given `Type` was
/// — and a context is opened by exactly one of them.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.durable-history-reports-failed-child-context-error`, where the events of each
/// context a handler ran carry this subtype beside the context's own name.
pub const RUN_IN_CHILD_CONTEXT_SUB_TYPE: &str = "RunInChildContext";

/// The `OperationSubType` the durable programming model names a WAIT FOR CALLBACK's operation
/// with: the operation of the model the handler called to open it
/// (`DurableContext.wait_for_callback`), exactly as a child context is named by the call that
/// opens it ([`RUN_IN_CHILD_CONTEXT_SUB_TYPE`]).
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.durable-history-reports-callback-timeout-error-type`, where every event of each wait
/// a handler took — the `CallbackStarted` and the terminal event that closed it — carries this
/// subtype, which is what lets a reader group one execution's history by the operation family
/// without enumerating every `EventType`.
pub const CALLBACK_SUB_TYPE: &str = "Callback";

/// The `OperationSubType` the durable programming model ITSELF names an operation of the
/// `OperationType` `operation` with, and `None` for a type whose operations the model names no
/// subtype for.
///
/// A subtype is "the subtype of the operation, providing additional categorization"
/// (`OperationUpdate$SubType`), so it belongs to the operation rather than to one event of it:
/// where the programming model's own call is what opened the operation, that call's family is
/// the categorization, and every event of the operation reports it. An operation the handler
/// itself named — a step, a wait, a chained invocation — is categorized by nothing but the
/// subtype its checkpoint carried, so none is supplied for it.
#[must_use]
pub fn model_sub_type(operation: &str) -> Option<&'static str> {
    if operation == super::durable_callbacks::CALLBACK_TYPE {
        Some(CALLBACK_SUB_TYPE)
    } else {
        None
    }
}

/// The `OperationAction` values a checkpoint carries (`smithy_query(query="shape",
/// shape="OperationAction")`: `START`, `SUCCEED`, `FAIL`, `RETRY`, `CANCEL`).
pub const START_ACTION: &str = "START";
/// See [`START_ACTION`].
pub const SUCCEED_ACTION: &str = "SUCCEED";
/// See [`START_ACTION`].
pub const FAIL_ACTION: &str = "FAIL";
/// See [`START_ACTION`].
pub const CANCEL_ACTION: &str = "CANCEL";

/// The model's `EventType` for a step that was scheduled (`smithy_query(query="shape",
/// shape="EventType")`).
pub const EVENT_TYPE_STEP_STARTED: &str = "StepStarted";

/// The model's `EventType` for an attempt of a step that RETURNED; see
/// [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_STEP_SUCCEEDED: &str = "StepSucceeded";

/// The model's `EventType` for an attempt of a step that RAISED; see
/// [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_STEP_FAILED: &str = "StepFailed";

/// The model's `EventType` for a WAIT that began; see [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_WAIT_STARTED: &str = "WaitStarted";

/// The model's `EventType` for a WAIT whose span elapsed; see [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_WAIT_SUCCEEDED: &str = "WaitSucceeded";

/// The model's `EventType` for a WAIT that was cut off before its span elapsed; see
/// [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_WAIT_CANCELLED: &str = "WaitCancelled";

/// The model's `EventType` for a child CONTEXT that began; see [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CONTEXT_STARTED: &str = "ContextStarted";

/// The model's `EventType` for a child CONTEXT that returned; see
/// [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CONTEXT_SUCCEEDED: &str = "ContextSucceeded";

/// The model's `EventType` for a child CONTEXT that raised; see [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CONTEXT_FAILED: &str = "ContextFailed";

/// The model's `EventType` for a CHAINED INVOCATION that began; see
/// [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CHAINED_INVOKE_STARTED: &str = "ChainedInvokeStarted";

/// The model's `EventType` for a CHAINED INVOCATION that answered; see
/// [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CHAINED_INVOKE_SUCCEEDED: &str = "ChainedInvokeSucceeded";

/// The model's `EventType` for a CHAINED INVOCATION that did not answer — the service
/// refused it, or the function it invoked failed; see [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CHAINED_INVOKE_FAILED: &str = "ChainedInvokeFailed";

/// The model's `EventType` for a CHAINED INVOCATION whose child execution ended at its own
/// `ExecutionTimeout`; see [`EVENT_TYPE_STEP_STARTED`].
///
/// It is a DISTINCT shape from the failed one (`ChainedInvokeTimedOutDetails` beside
/// `ChainedInvokeFailedDetails`), so a reader of the history tells a child that timed out from
/// a child that errored — which is why the event is chosen from the invoked execution's own
/// terminal status ([`Checkpoint::event_type`]).
pub const EVENT_TYPE_CHAINED_INVOKE_TIMED_OUT: &str = "ChainedInvokeTimedOut";

/// The model's `EventType` for a CHAINED INVOCATION something cut off before it answered,
/// which is the operation being CANCELLED; see [`EVENT_TYPE_STEP_STARTED`].
pub const EVENT_TYPE_CHAINED_INVOKE_STOPPED: &str = "ChainedInvokeStopped";

/// The member names the runtime's error document carries inside a failed operation's `error`.
const ERROR_TYPE_MEMBER: &str = "errorType";
/// See [`ERROR_TYPE_MEMBER`].
const ERROR_MESSAGE_MEMBER: &str = "errorMessage";
/// See [`ERROR_TYPE_MEMBER`].
const STACK_TRACE_MEMBER: &str = "stackTrace";
/// See [`ERROR_TYPE_MEMBER`]: `ErrorObject$ErrorData`, the member an error of the durable
/// surface itself carries beside its message (a checkpoint of a chained invocation carries the
/// error object the execution it invoked ENDED with, whichever members that object holds).
const ERROR_DATA_MEMBER: &str = "errorData";

/// How many checkpoints ONE execution's history may be grown by.
///
/// The history is append-only and nothing removes an execution, so the number of events a
/// single run can write is bounded here rather than by how many operations a handler chooses
/// to take. Past it the run still runs — an operation is the handler's own work, and nothing
/// about it depends on being recorded — and its further checkpoints are not recorded.
pub const MAX_STEP_EVENTS: usize = 1_000;

/// How many updates ONE checkpoint may carry.
///
/// `OperationUpdates` carries no `@length` in the model, so the number of updates a
/// `CheckpointDurableExecution` request carries is the CALLER's; this is the emulator's own
/// ceiling on it, set at the number of events one execution's history may be grown by
/// ([`MAX_STEP_EVENTS`]) — past that a checkpoint carries updates no history could take. It is
/// what keeps the work of applying one checkpoint bounded, the way every other
/// caller-driven batch of this crate is bounded, so a request past it is refused rather than
/// applied.
pub const MAX_CHECKPOINT_UPDATES: usize = MAX_STEP_EVENTS;

/// The most one checkpoint may carry of what the operation produced, in bytes.
///
/// AWS publishes it for this very operation: `OperationUpdate$Payload` is "the payload for
/// successful operations. The maximum payload size is 6 MB for synchronous `EXECUTION`
/// operations […] and 256 KB for `CONTEXT`, `STEP`, `WAIT`, and `CALLBACK` operations"
/// (`smithy_query(query="shape", shape="OperationUpdate")`). An operation's result and the
/// error of a failed attempt are each held to it, so what one checkpoint adds to the store is
/// bounded whatever the handler returned, and `Truncated` — "indicates if the … payload was
/// truncated due to size limits" — reports a value this ceiling cut.
pub const MAX_STEP_PAYLOAD_BYTES: usize = 256 * 1024;

/// The most one checkpoint may carry of the ERROR a failed or cancelled operation carried, in
/// bytes — the error's fields TOGETHER.
///
/// AWS publishes it on the member itself: `OperationUpdate$Error` is "the error information for
/// failed operations. The combined size of all error fields is limited to 1 MB"
/// (`smithy_query(query="shape", shape="OperationUpdate")`), which is a bound of its own and
/// not the payload ceiling above — a failed operation's error may therefore carry more than one
/// successful operation's result. `Truncated` reports an error this ceiling cut
/// ([`clipped_error`]).
pub const MAX_ERROR_BYTES: usize = 1024 * 1024;

/// The most one checkpoint DOCUMENT may carry at the host seam the guest reports it through
/// ([`super::execution::python`]), in bytes: the ceilings above, with room for the
/// members named beside them (the operation's id, its name, and a failed attempt's error).
///
/// The seam is bounded for the reason every other guest-to-host seam of this crate is: a
/// handler decides what it checkpoints, so a document past this is refused rather than stored,
/// and one invocation cannot turn a step into an unbounded write.
pub const MAX_CHECKPOINT_BYTES: usize = MAX_STEP_PAYLOAD_BYTES + MAX_ERROR_BYTES;

/// The longest an operation's NAME is kept, in bytes: the model's own `OperationName` length
/// (`smithy_query(query="shape", shape="Operation")`: `@length(min: 1, max: 256)`), which is
/// what a read reports it as.
const MAX_STEP_NAME_BYTES: usize = 256;

/// The longest an operation's SUBTYPE is kept, in bytes: the model's own `OperationSubType`
/// length (`smithy_query(query="shape", shape="Event")`, `Event$SubType`:
/// `@length(min: 1, max: 32)`), which is what a read reports it as.
const MAX_SUB_TYPE_BYTES: usize = 32;

/// `text` cut to at most `ceiling` bytes, and whether it had to be cut.
///
/// The cut is taken on a character boundary, so what is kept is still text — the same reading
/// the run's own log is capped by ([`super::execution`]).
fn clipped(text: String, ceiling: usize) -> (String, bool) {
    if text.len() <= ceiling {
        return (text, false);
    }
    let mut end = ceiling;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut kept = text;
    kept.truncate(end);
    (kept, true)
}

/// ONE checkpoint of ONE operation of a durable execution: the operation it is of, what
/// happened to it, and what that carried.
///
/// The members are the model's own `OperationUpdate` ones, so a checkpoint the run reports
/// in process and a checkpoint the modelled `CheckpointDurableExecution` call carries are
/// the same thing and become the same event ([`append_checkpoint`]).
#[derive(Debug, Clone, Default)]
pub struct Checkpoint {
    /// The `OperationType` the operation is of ([`STEP_TYPE`], [`WAIT_TYPE`], …).
    pub operation: String,
    /// The `OperationAction` taken on it ([`START_ACTION`], …).
    pub action: String,
    /// The operation's own id, which `Event$Id` reports.
    pub id: Option<String>,
    /// The id of the operation this one runs INSIDE, which `OperationUpdate$ParentId` names
    /// ("the unique identifier of the parent operation, if this operation is running within a
    /// child context") and `Event$ParentId` reports. `None` for an operation the execution
    /// itself runs rather than one a child context does.
    pub parent_id: Option<String>,
    /// The operation's customer-provided name, which `Event$Name` reports.
    pub name: Option<String>,
    /// The operation's further categorization, which `OperationUpdate$SubType` carries and
    /// `Event$SubType` reports — the operation of the programming model the handler took,
    /// where the operation is one that names itself ([`RUN_IN_CHILD_CONTEXT_SUB_TYPE`]).
    pub sub_type: Option<String>,
    /// Which attempt of the operation this checkpoint is of, which
    /// `RetryDetails$CurrentAttempt` reports.
    pub attempt: i32,
    /// How long before the attempt that follows a failed one, which
    /// `RetryDetails$NextAttemptDelaySeconds` reports.
    pub next_attempt_delay_seconds: Option<i32>,
    /// What a successful operation produced ("the payload for successful operations").
    pub payload: Option<String>,
    /// The error a failed or cancelled operation carried.
    pub error: Option<ErrorObject>,
    /// The span a WAIT was asked for, in seconds, which `WaitOptions$WaitSeconds` names and
    /// `WaitStartedDetails$Duration` reports.
    pub wait_seconds: Option<i32>,
    /// The id of the CALLBACK this operation is the wait for, which
    /// `CallbackStartedDetails$CallbackId` reports — minted where the callback is
    /// ([`super::durable_callbacks::mint_callback_id`]).
    pub callback_id: Option<String>,
    /// The `CallbackOptions$TimeoutSeconds` the callback was configured with, which
    /// `CallbackStartedDetails$Timeout` reports.
    pub callback_timeout_seconds: Option<i32>,
    /// The `CallbackOptions$HeartbeatTimeoutSeconds` it was configured with, which
    /// `CallbackStartedDetails$HeartbeatTimeout` reports.
    pub callback_heartbeat_timeout_seconds: Option<i32>,
    /// The function a CHAINED INVOCATION invoked, which
    /// `ChainedInvokeStartedDetails$FunctionName` reports — as the operation NAMED it, which is
    /// one of the documented `FunctionName` forms.
    pub function_name: Option<String>,
    /// The `ChainedInvokeOptions$TenantId` that invocation carried, which
    /// `ChainedInvokeStartedDetails$TenantId` reports.
    pub tenant_id: Option<String>,
    /// The durable EXECUTION a chained invocation started, as `Invoke` answered its handle.
    pub durable_execution_arn: Option<String>,
    /// The `ExecutionStatus` that execution is in, read off the STORED execution the handle
    /// above names rather than off anything the run reported
    /// ([`DurableStepJournal::record`]), and `None` where the checkpoint names no execution or
    /// this endpoint holds none under that handle.
    ///
    /// A chained invocation of a durable function IS that execution, so its terminal status is
    /// the outcome of the invocation and decides which event the history takes for it
    /// ([`Checkpoint::event_type`]).
    pub durable_execution_status: Option<String>,
}

impl Checkpoint {
    /// The model's `EventType` the operation and the action taken on it name, and `None` for
    /// a pair the model declares no event for — a retried attempt, whose next attempt is the
    /// event the history takes, or an operation whose outcome is not one of this execution's
    /// history events at all.
    #[must_use]
    pub fn event_type(&self) -> Option<&'static str> {
        match (self.operation.as_str(), self.action.as_str()) {
            (STEP_TYPE, START_ACTION) => Some(EVENT_TYPE_STEP_STARTED),
            (STEP_TYPE, SUCCEED_ACTION) => Some(EVENT_TYPE_STEP_SUCCEEDED),
            (STEP_TYPE, FAIL_ACTION) => Some(EVENT_TYPE_STEP_FAILED),
            (WAIT_TYPE, START_ACTION) => Some(EVENT_TYPE_WAIT_STARTED),
            (WAIT_TYPE, SUCCEED_ACTION) => Some(EVENT_TYPE_WAIT_SUCCEEDED),
            (WAIT_TYPE, CANCEL_ACTION) => Some(EVENT_TYPE_WAIT_CANCELLED),
            (CONTEXT_TYPE, START_ACTION) => Some(EVENT_TYPE_CONTEXT_STARTED),
            (CONTEXT_TYPE, SUCCEED_ACTION) => Some(EVENT_TYPE_CONTEXT_SUCCEEDED),
            (CONTEXT_TYPE, FAIL_ACTION) => Some(EVENT_TYPE_CONTEXT_FAILED),
            // A CHAINED INVOCATION: the one a durable handler started, the one the invoked
            // function answered, the one that did not answer — because the service refused the
            // invocation or the function it reached failed — and the one something cut off
            // before it answered, which is the operation being CANCELLED.
            (CHAINED_INVOKE_TYPE, START_ACTION) => Some(EVENT_TYPE_CHAINED_INVOKE_STARTED),
            (CHAINED_INVOKE_TYPE, SUCCEED_ACTION) => Some(EVENT_TYPE_CHAINED_INVOKE_SUCCEEDED),
            // An invocation that did not answer: WHICH of the three events the history takes
            // for it follows from the terminal status of the durable execution it invoked,
            // where it invoked one ([`Self::chained_invoke_outcome`]).
            (CHAINED_INVOKE_TYPE, FAIL_ACTION) => {
                Some(self.chained_invoke_outcome(EVENT_TYPE_CHAINED_INVOKE_FAILED))
            }
            (CHAINED_INVOKE_TYPE, CANCEL_ACTION) => {
                Some(self.chained_invoke_outcome(EVENT_TYPE_CHAINED_INVOKE_STOPPED))
            }
            // A CALLBACK: the one the handler minted and is waiting on, the one a client
            // completed or failed, and the one whose window the clock closed — which is the
            // operation being CANCELLED, the action the model has for an operation nothing
            // completed ([`super::durable_callbacks`]).
            (CALLBACK_TYPE, START_ACTION) => Some(EVENT_TYPE_CALLBACK_STARTED),
            (CALLBACK_TYPE, SUCCEED_ACTION) => Some(EVENT_TYPE_CALLBACK_SUCCEEDED),
            (CALLBACK_TYPE, FAIL_ACTION) => Some(EVENT_TYPE_CALLBACK_FAILED),
            (CALLBACK_TYPE, CANCEL_ACTION) => Some(EVENT_TYPE_CALLBACK_TIMED_OUT),
            _ => None,
        }
    }

    /// Which event a chained invocation that did not answer is recorded as: the one the
    /// terminal status of the durable execution it invoked names, and `otherwise` for an
    /// invocation of a function that started no durable execution of its own — or one whose
    /// execution is not in a terminal status, which settled nothing.
    ///
    /// A chained invocation of a DURABLE function IS that execution, so what the execution came
    /// to is what the invocation came to: an execution its own `ExecutionTimeout` ended is
    /// `ChainedInvokeTimedOut` and one a caller stopped is `ChainedInvokeStopped`, each a
    /// distinct event (and a distinct details shape) from the `ChainedInvokeFailed` of an
    /// invocation that failed — which is what lets a reader of the history tell a child that
    /// timed out or was stopped from a child that errored.
    #[must_use]
    fn chained_invoke_outcome(&self, otherwise: &'static str) -> &'static str {
        match self.durable_execution_status.as_deref() {
            Some(EXECUTION_STATUS_TIMED_OUT) => EVENT_TYPE_CHAINED_INVOKE_TIMED_OUT,
            Some(EXECUTION_STATUS_STOPPED) => EVENT_TYPE_CHAINED_INVOKE_STOPPED,
            Some(EXECUTION_STATUS_FAILED) => EVENT_TYPE_CHAINED_INVOKE_FAILED,
            _ => otherwise,
        }
    }

    /// The checkpoint `document` reports, read as one: the JSON one `OperationUpdate` is
    /// reported as by the runtime's own durable SDK, and `None` for a document that is no
    /// checkpoint of an operation — the history holds what the run did, so a record this
    /// cannot place becomes no event.
    #[must_use]
    pub fn from_document(document: &str) -> Option<Self> {
        let update = ::serde_json::from_str::<::serde_json::Value>(document).ok()?;
        let text = |name: &str| {
            update
                .get(name)
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        };
        let whole = |name: &str| {
            update
                .get(name)
                .and_then(::serde_json::Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
        };
        Some(Self {
            operation: text(TYPE_MEMBER)?,
            action: text(ACTION_MEMBER)?,
            id: text(ID_MEMBER),
            parent_id: text(PARENT_ID_MEMBER),
            name: text(NAME_MEMBER),
            sub_type: text(SUB_TYPE_MEMBER),
            attempt: whole(ATTEMPT_MEMBER).unwrap_or_default().max(0),
            next_attempt_delay_seconds: whole(NEXT_ATTEMPT_DELAY_MEMBER)
                .filter(|seconds| *seconds >= 0),
            payload: text(PAYLOAD_MEMBER),
            error: checkpoint_error(update.get(ERROR_MEMBER)),
            wait_seconds: whole(WAIT_SECONDS_MEMBER).filter(|seconds| *seconds >= 0),
            callback_id: text(CALLBACK_ID_MEMBER),
            callback_timeout_seconds: whole(CALLBACK_TIMEOUT_MEMBER)
                .filter(|seconds| *seconds >= 0),
            callback_heartbeat_timeout_seconds: whole(CALLBACK_HEARTBEAT_MEMBER)
                .filter(|seconds| *seconds >= 0),
            function_name: text(FUNCTION_NAME_MEMBER),
            tenant_id: text(TENANT_ID_MEMBER),
            durable_execution_arn: text(DURABLE_EXECUTION_ARN_MEMBER),
            // Never read off the document: the status of the execution a chained invocation
            // started is the STORE's ([`DurableStepJournal::record`]).
            durable_execution_status: None,
        })
    }
}

/// The identity one OPERATION of an execution has already been recorded with: what its own
/// earlier history events carry.
///
/// `Event$Name`, `Event$ParentId` and `Event$SubType` report the operation's own name, the
/// context it runs inside and its categorization — facts about the operation rather than about
/// one event of it — so an event appended for an operation that is already in the history
/// reports what that operation was recorded with, and only an update that states one of them
/// itself changes it.
#[derive(Debug, Default)]
struct RecordedIdentity {
    /// `Event$Name`: "the customer-provided name for this operation".
    name: Option<String>,
    /// `Event$ParentId`: the operation this one runs inside.
    parent_id: Option<String>,
    /// `Event$SubType`: the further categorization the operation carried.
    sub_type: Option<String>,
}

/// The identity the operation `id` of `execution` has already been recorded with: the latest
/// value each member carries among that operation's own events, and nothing for an operation
/// the history does not hold yet.
fn recorded_identity(execution: &DurableExecutionRecord, id: &str) -> RecordedIdentity {
    let mut carried = RecordedIdentity::default();
    for event in &execution.history {
        if event.id.as_deref() != Some(id) {
            continue;
        }
        if event.name.is_some() {
            carried.name.clone_from(&event.name);
        }
        if event.parent_id.is_some() {
            carried.parent_id.clone_from(&event.parent_id);
        }
        if event.sub_type.is_some() {
            carried.sub_type.clone_from(&event.sub_type);
        }
    }
    carried
}

/// The durable executions the chained invocations of `execution` that were CUT OFF had started,
/// as the handles each of their start events recorded.
///
/// A chained invocation of a durable function IS an execution of that function
/// (`ChainedInvokeStartedDetails$DurableExecutionArn`, named onto the start event when the child
/// registers — [`name_chained_child`]), so a chained invocation that something cut off leaves a
/// CHILD execution behind: the work the parent was waiting on, which nothing of the parent can
/// close any more. These are the handles of those children, read off the history alone.
///
/// Only the legs recorded as STOPPED are reported: a leg that answered, failed or timed out
/// settled its child itself.
#[must_use]
pub fn chained_children_cut_off(execution: &DurableExecutionRecord) -> Vec<String> {
    let mut stopped: Vec<&str> = Vec::new();
    for event in &execution.history {
        if event.event_type.as_deref() == Some(EVENT_TYPE_CHAINED_INVOKE_STOPPED) {
            if let Some(id) = event.id.as_deref() {
                stopped.push(id);
            }
        }
    }
    execution
        .history
        .iter()
        .filter(|event| event.id.as_deref().is_some_and(|id| stopped.contains(&id)))
        .filter_map(|event| {
            event
                .chained_invoke_started_details
                .as_ref()
                .and_then(|details| details.durable_execution_arn.clone())
        })
        .collect()
}

/// Close every operation of `execution` that was still OPEN when the execution ended, at the
/// instant `at` it ended, recording `error` as the reason for the operations whose own event
/// carries one.
///
/// "Stops a running durable execution. […] Any in-progress operations are terminated"
/// (`StopDurableExecution`): an operation the run had started and nothing had closed is cut off
/// by the ending, so the history records the cut-off at that instant rather than leaving the
/// operation open for an event nothing can append once the execution is terminal — a run still
/// blocked on work outside itself can no longer close anything
/// ([`append_checkpoint`] takes nothing on an execution that has ended), so an operation left
/// open here would stay open for ever.
///
/// WHICH operations take one is the MODEL's: a wait and a chained invocation each have an event
/// for being cut off by something outside the operation — `WaitCancelled` ("details about why
/// the wait operation was cancelled") and `ChainedInvokeStopped` ("details about a chained
/// invocation that was stopped"), the latter carrying the reason as its REQUIRED error — while a
/// step, a context and a callback have no event for one nothing finished, so each of those stays
/// as its own last event left it.
///
/// Called BEFORE the execution moves into its terminal status, because the events are of the
/// execution that was still running when the stop reached it.
pub fn terminate_open_operations(
    execution: &mut DurableExecutionRecord,
    error: Option<&ErrorObject>,
    at: SystemTime,
) {
    // Where each operation of this execution stands, and which family it belongs to, read off
    // the one record of what happened to it: its own history events, in the order they were
    // appended, so the operations are closed in the order they were opened.
    let mut standing: Vec<(String, &'static str, OperationState)> = Vec::new();
    for event in &execution.history {
        let Some(id) = event.id.as_deref() else {
            continue;
        };
        let Some(left) = event_leaves_operation(event) else {
            continue;
        };
        let family = match event.event_type.as_deref() {
            Some(EVENT_TYPE_WAIT_STARTED) => Some(WAIT_TYPE),
            Some(EVENT_TYPE_CHAINED_INVOKE_STARTED) => Some(CHAINED_INVOKE_TYPE),
            _ => None,
        };
        match standing.iter_mut().find(|(held, _, _)| held == id) {
            Some((_, held, state)) => {
                *state = left;
                if let Some(family) = family {
                    *held = family;
                }
            }
            None => standing.push((id.to_string(), family.unwrap_or_default(), left)),
        }
    }
    for (id, family, _) in standing
        .iter()
        .filter(|(_, family, state)| !family.is_empty() && *state == OperationState::Open)
    {
        let checkpoint = Checkpoint {
            operation: (*family).to_string(),
            action: CANCEL_ACTION.to_string(),
            id: Some(id.clone()),
            attempt: 1,
            // The reason the operation was cut off, for the event whose own details carry one;
            // the event that carries none drops it ([`append_checkpoint`]).
            error: error.cloned(),
            ..Checkpoint::default()
        };
        append_checkpoint(execution, &checkpoint, at);
    }
}

/// Append the history event `checkpoint` is to `execution`, at the instant `now` it
/// happened, and report whether one was appended.
///
/// The event is the one the operation's type and the action taken on it name
/// ([`Checkpoint::event_type`]), carrying the details member of that type and nothing else:
/// the operation's own id and name, the attempt it is of, the payload a successful one
/// produced, the error a failed or cancelled one carried, and the span a wait was asked for.
///
/// NOTHING is appended when the execution's history is already closed — an execution a caller
/// stopped or the clock timed out takes no further event — when it has already taken as many
/// checkpoints as one may grow it by ([`MAX_STEP_EVENTS`]), or when the pair names no event.
///
/// A PAUSED execution's history is NOT closed: the execution has not ended, and "while an
/// execution is paused, Lambda doesn't invoke your function, but pending operations such as
/// waits and callbacks continue to complete" (`PauseDurableExecution`) — so an operation that
/// completes while the execution is paused, or while an accepted pause has not taken effect
/// yet, is recorded where it happened ([`DurableExecutionRecord::is_live`]).
///
/// What one checkpoint can ADD to the store is bounded here, because a handler decides what
/// it checkpoints: the payload and the error are each held to [`MAX_STEP_PAYLOAD_BYTES`] and
/// the operation's name to the length the model gives one, and a value a ceiling cut is
/// reported as `Truncated`.
pub fn append_checkpoint(
    execution: &mut DurableExecutionRecord,
    checkpoint: &Checkpoint,
    now: SystemTime,
) -> bool {
    if !execution.is_live() {
        return false;
    }
    if execution.history.len() >= MAX_STEP_EVENTS {
        return false;
    }
    let Some(event_type) = checkpoint.event_type() else {
        return false;
    };
    let now = execution_instant(now);
    // The operation this event is one OF may already have been recorded by an earlier
    // checkpoint of the same execution, and an update that restates none of the operation's
    // identity does not change it: the name, the nesting and the subtype are facts about the
    // OPERATION rather than about one of its events, so every event of one operation reports
    // the same ones ([`recorded_identity`]).
    let carried = checkpoint
        .id
        .as_deref()
        .map(|id| recorded_identity(execution, id))
        .unwrap_or_default();
    let retry_details = RetryDetails {
        current_attempt: checkpoint.attempt,
        next_attempt_delay_seconds: checkpoint.next_attempt_delay_seconds,
    };
    let mut event = execution.next_event(event_type, now);
    event.id = checkpoint.id.clone();
    // The operation this one runs INSIDE, when a child context runs it: `Event$ParentId` is
    // what a reader of the history reconstructs that nesting from, and it is the operation's
    // own fact rather than one of this event.
    event.parent_id = checkpoint.parent_id.clone().or(carried.parent_id);
    // The operation's own name, kept at the length the model gives one.
    event.name = checkpoint
        .name
        .clone()
        .or(carried.name)
        .map(|name| clipped(name, MAX_STEP_NAME_BYTES).0);
    // …and the further categorization the operation carried, which is the operation's own fact
    // rather than one of this event: `Event$SubType` reports what
    // `OperationUpdate$SubType` carried, kept at the width that member declares
    // (`@length(min: 1, max: 32)`) — and, for an operation the programming model's own call
    // opened, that call's family where the checkpoint named no subtype of its own
    // ([`model_sub_type`]).
    event.sub_type = checkpoint
        .sub_type
        .clone()
        .or(carried.sub_type)
        .or_else(|| model_sub_type(&checkpoint.operation).map(str::to_string))
        .map(|sub_type| clipped(sub_type, MAX_SUB_TYPE_BYTES).0);
    // "The JSON response payload from the step operation": what the operation's own work
    // produced, held to what one checkpoint may carry of it and reported as `Truncated` when
    // that ceiling cut it.
    let result = || {
        let (payload, truncated) = match checkpoint.payload.clone() {
            Some(payload) => {
                let (payload, truncated) = clipped(payload, MAX_STEP_PAYLOAD_BYTES);
                (Some(payload), truncated)
            }
            None => (None, false),
        };
        EventResult {
            payload,
            truncated: Some(truncated),
        }
    };
    let failure = || {
        let (error, truncated) = clipped_error(checkpoint.error.clone());
        EventError {
            payload: error,
            truncated: Some(truncated),
        }
    };
    match event_type {
        EVENT_TYPE_STEP_STARTED => event.step_started_details = Some(StepStartedDetails {}),
        EVENT_TYPE_STEP_SUCCEEDED => {
            event.step_succeeded_details = Some(StepSucceededDetails {
                result: result(),
                retry_details,
            });
        }
        EVENT_TYPE_STEP_FAILED => {
            event.step_failed_details = Some(StepFailedDetails {
                error: failure(),
                retry_details,
            });
        }
        EVENT_TYPE_WAIT_STARTED => {
            // `WaitStartedDetails` carries "the duration to wait, in seconds" and "the date
            // and time when the wait operation is scheduled to complete", which is that span
            // after the instant the wait began. Both are REQUIRED, and the span a checkpoint
            // carries is already the whole number of seconds `WaitOptions$WaitSeconds` names
            // one in, held at or above the `DurationSeconds` floor of 0.
            let seconds = checkpoint.wait_seconds.unwrap_or_default().max(0);
            let scheduled_end = u64::try_from(seconds)
                .ok()
                .and_then(|seconds| now.checked_add(Duration::from_secs(seconds)))
                .unwrap_or(now);
            event.wait_started_details = Some(WaitStartedDetails {
                duration: seconds,
                scheduled_end_timestamp: ::aws_smithy_types::DateTime::from(scheduled_end),
            });
        }
        EVENT_TYPE_WAIT_SUCCEEDED => {
            // "The wait duration, in seconds" — the span the wait that just elapsed was
            // asked for, and none reported for a checkpoint that named none.
            event.wait_succeeded_details = Some(WaitSucceededDetails {
                duration: checkpoint.wait_seconds,
            });
        }
        EVENT_TYPE_WAIT_CANCELLED => {
            // A CANCELLED wait is not a FAILED one: the error a cancellation carried says why
            // the operation was cut off, and the event that records the cut-off carries no
            // error of its own, so what a reader of the history sees for a cancelled wait is a
            // cancellation rather than a failure-shaped body. `WaitCancelledDetails$Error` is
            // optional, so the details are the empty object they are.
            event.wait_cancelled_details = Some(WaitCancelledDetails { error: None });
        }
        EVENT_TYPE_CONTEXT_STARTED => {
            event.context_started_details = Some(ContextStartedDetails {});
        }
        EVENT_TYPE_CONTEXT_SUCCEEDED => {
            event.context_succeeded_details = Some(ContextSucceededDetails { result: result() });
        }
        EVENT_TYPE_CONTEXT_FAILED => {
            event.context_failed_details = Some(ContextFailedDetails { error: failure() });
        }
        // The CHAINED INVOCATION events, each carrying the one details member of its own type:
        // the function the operation invoked and the input it was handed, the answer it came
        // back with, and the error of one that did not answer or was cut off.
        EVENT_TYPE_CHAINED_INVOKE_STARTED => {
            // `ChainedInvokeStartedDetails$FunctionName` is REQUIRED: a checkpoint of a chained
            // invocation starting that names no function is not an event this history can take.
            let Some(function_name) = checkpoint.function_name.clone() else {
                return false;
            };
            // "The JSON input payload provided to the chained invocation": the payload of the
            // operation that STARTED, which is what the invocation carried, and none reported
            // for one that carried none.
            event.chained_invoke_started_details = Some(ChainedInvokeStartedDetails {
                function_name,
                tenant_id: checkpoint.tenant_id.clone(),
                input: checkpoint.payload.is_some().then(|| {
                    let held = result();
                    EventInput {
                        payload: held.payload,
                        truncated: held.truncated,
                    }
                }),
                executed_version: None,
                durable_execution_arn: None,
            });
        }
        EVENT_TYPE_CHAINED_INVOKE_SUCCEEDED => {
            event.chained_invoke_succeeded_details =
                Some(ChainedInvokeSucceededDetails { result: result() });
        }
        EVENT_TYPE_CHAINED_INVOKE_FAILED => {
            event.chained_invoke_failed_details =
                Some(ChainedInvokeFailedDetails { error: failure() });
        }
        EVENT_TYPE_CHAINED_INVOKE_TIMED_OUT => {
            event.chained_invoke_timed_out_details =
                Some(ChainedInvokeTimedOutDetails { error: failure() });
        }
        EVENT_TYPE_CHAINED_INVOKE_STOPPED => {
            event.chained_invoke_stopped_details =
                Some(ChainedInvokeStoppedDetails { error: failure() });
        }
        // The CALLBACK events, each carrying the one details member of its own type: the id the
        // handler's durable context minted and the timeouts it was configured with, the result
        // a client completed it with, and the error a failure or a closed window carried.
        EVENT_TYPE_CALLBACK_STARTED => {
            // `CallbackStartedDetails$CallbackId` is REQUIRED: a checkpoint of a callback
            // starting that names no id is not an event this history can take.
            let Some(callback_id) = checkpoint.callback_id.clone() else {
                return false;
            };
            event.callback_started_details = Some(CallbackStartedDetails {
                callback_id,
                timeout: checkpoint.callback_timeout_seconds,
                heartbeat_timeout: checkpoint.callback_heartbeat_timeout_seconds,
            });
        }
        EVENT_TYPE_CALLBACK_SUCCEEDED => {
            event.callback_succeeded_details = Some(CallbackSucceededDetails { result: result() });
        }
        EVENT_TYPE_CALLBACK_FAILED => {
            event.callback_failed_details = Some(CallbackFailedDetails { error: failure() });
        }
        EVENT_TYPE_CALLBACK_TIMED_OUT => {
            event.callback_timed_out_details = Some(CallbackTimedOutDetails { error: failure() });
        }
        // Every event [`Checkpoint::event_type`] names is built above; a type it does not
        // name reached none of these arms.
        _ => return false,
    }
    execution.history.push(event);
    true
}

/// Where one OPERATION of an execution stands, as its own history events leave it.
///
/// An operation is OPEN from the event that started it until the event that ended it: the
/// model's `EventType` carries one event per thing that happens to one operation
/// ([`Checkpoint::event_type`]), so the latest event an operation's id carries is where that
/// operation stands. An id the history holds no event for is an operation the execution does
/// not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationState {
    /// Its latest event STARTED it, so it is still running: a close of it is the event that
    /// ends it, and a second start of it would start an operation that already exists.
    Open,
    /// Its latest event was a failed ATTEMPT with another to come, so the operation has
    /// neither ended nor a run in flight: the attempt that follows it may both begin and end
    /// it. It is the state a read of the execution reports as `PENDING`
    /// ([`crate::ops::get_durable_execution_state`]).
    Retrying,
    /// Its latest event ENDED it — it succeeded, failed with no attempt left, was cancelled,
    /// timed out or was stopped — so there is nothing left to close.
    Closed,
}

/// Where the history `event` leaves the operation it belongs to, and `None` for an event that is
/// of no one operation's lifecycle.
///
/// One pair of `OperationType` and `OperationAction` names one event
/// ([`Checkpoint::event_type`]): the START of each type is the event that opens it, and every
/// other outcome the model carries for that type — the success, the failure, the cancellation,
/// the timeout and the stop — is an event that ends it. The ONE event that ends nothing is a
/// failed ATTEMPT of a step with another attempt to come: `RetryDetails$NextAttemptDelaySeconds`
/// is "the delay before the next attempt", so such a step is waiting for that attempt rather
/// than finished — the same reading every report of an operation takes of it
/// (`crate::ops::get_durable_execution_state`, where it is the `PENDING` status), and the shape a
/// retried step really has here is the attempts of ONE operation under one id.
///
/// The EXECUTION's own events are not here: an execution's lifecycle is its own
/// ([`super::durable_pause`]) rather than one operation's.
#[must_use]
fn event_leaves_operation(event: &Event) -> Option<OperationState> {
    match event.event_type.as_deref()? {
        EVENT_TYPE_STEP_STARTED
        | EVENT_TYPE_WAIT_STARTED
        | EVENT_TYPE_CONTEXT_STARTED
        | EVENT_TYPE_CHAINED_INVOKE_STARTED
        | EVENT_TYPE_CALLBACK_STARTED => Some(OperationState::Open),
        EVENT_TYPE_STEP_FAILED => Some(
            match event.step_failed_details.as_ref().is_some_and(|details| {
                details
                    .retry_details
                    .next_attempt_delay_seconds
                    .is_some_and(|seconds| seconds >= 0)
            }) {
                true => OperationState::Retrying,
                false => OperationState::Closed,
            },
        ),
        EVENT_TYPE_STEP_SUCCEEDED
        | EVENT_TYPE_WAIT_SUCCEEDED
        | EVENT_TYPE_WAIT_CANCELLED
        | EVENT_TYPE_CONTEXT_SUCCEEDED
        | EVENT_TYPE_CONTEXT_FAILED
        | EVENT_TYPE_CHAINED_INVOKE_SUCCEEDED
        | EVENT_TYPE_CHAINED_INVOKE_FAILED
        | EVENT_TYPE_CHAINED_INVOKE_TIMED_OUT
        | EVENT_TYPE_CHAINED_INVOKE_STOPPED
        | EVENT_TYPE_CALLBACK_SUCCEEDED
        | EVENT_TYPE_CALLBACK_FAILED
        | EVENT_TYPE_CALLBACK_TIMED_OUT => Some(OperationState::Closed),
        _ => None,
    }
}

/// Where the operation `id` of `execution` stands, and `None` for an id this execution holds
/// no operation under.
///
/// Read off the execution's own HISTORY — the one record of what happened to each operation —
/// so the state a checkpoint is judged against is the state every reader of the execution
/// reports ([`crate::ops::get_durable_execution_state::operations_of`] folds the same events).
#[must_use]
pub fn operation_state(execution: &DurableExecutionRecord, id: &str) -> Option<OperationState> {
    let mut state = None;
    for event in &execution.history {
        if event.id.as_deref() != Some(id) {
            continue;
        }
        if let Some(left) = event_leaves_operation(event) {
            state = Some(left);
        }
    }
    state
}

/// The journal one RUN of a durable function writes its checkpoints into: the handle on the
/// execution that run IS.
///
/// Cloned onto the run's own thread, so it carries the store rather than borrowing it, and
/// addresses the execution by the identity the run was started under: the function's name and
/// the execution's name, which is what identifies an execution within its function
/// (`Invoke$DurableExecutionName`: "each durable execution name must be unique within the
/// function").
#[derive(Clone)]
pub struct DurableStepJournal {
    /// This service's store, where the execution's history lives.
    state: ::engine::ServiceState<ComAmazonawsLambdaAwsgirapiserviceState>,
    /// The function the execution belongs to.
    function: String,
    /// The execution's own name.
    execution: String,
    /// The INVOCATION this run is, where the caller that built the journal stated it: what the
    /// history needs to record that invocation's own end
    /// ([`durable_callbacks::RunningInvocation`]). `None` for a journal built for no invocation
    /// of this service's, which ends none.
    invocation: Option<durable_callbacks::RunningInvocation>,
}

impl ::std::fmt::Debug for DurableStepJournal {
    /// The store itself is not reported: what identifies a journal is the execution it writes
    /// to.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("DurableStepJournal")
            .field("function", &self.function)
            .field("execution", &self.execution)
            .finish_non_exhaustive()
    }
}

impl DurableStepJournal {
    /// The journal for the execution `execution` of `function`.
    #[must_use]
    pub fn new(
        state: &::engine::ServiceState<ComAmazonawsLambdaAwsgirapiserviceState>,
        function: &str,
        execution: &str,
    ) -> Self {
        Self {
            state: ::engine::ServiceState::clone(state),
            function: function.to_string(),
            execution: execution.to_string(),
            invocation: None,
        }
    }

    /// The same journal, for the INVOCATION `invocation` states.
    ///
    /// The invocation is what the execution's history records an end for when the handler
    /// suspends on work outside the execution
    /// ([`durable_callbacks::EVENT_TYPE_INVOCATION_COMPLETED`]), and neither the id nor the
    /// instant is derivable from the execution — both are the run's own — so the caller that
    /// starts the run states them here.
    #[must_use]
    pub fn of_invocation(mut self, invocation: durable_callbacks::RunningInvocation) -> Self {
        self.invocation = Some(invocation);
        self
    }

    /// What is LEFT of the `ExecutionTimeout` of the execution this journal writes to, at
    /// `now` — and `None` for an execution whose function names no timeout, or that the store
    /// no longer holds.
    ///
    /// `DurableConfig$ExecutionTimeout` is "the maximum time (in seconds) that a durable
    /// execution can run before timing out. This timeout applies to the entire durable
    /// execution, not individual function invocations", so this is the span the RUN of that
    /// execution has ([`super::execution::run_invocation`]): the execution's own timeout
    /// falls due at one instant ([`DurableExecutionRecord::timeout_due`]) however many spans
    /// its handler spends inside it, and an execution whose timeout has already fallen due
    /// has nothing left. Nothing here is written: the span is read off the stored execution.
    #[must_use]
    pub fn execution_timeout_left(&self, now: SystemTime) -> Option<Duration> {
        let store = self.state.lock();
        let due = store
            .functions
            .get(&self.function)?
            .durable_executions
            .get(&self.execution)?
            .timeout_due?;
        Some(due.duration_since(now).unwrap_or_default())
    }

    /// Answer ONE call the run made about a CALLBACK of the execution it is the run of: the
    /// callback a `wait_for_callback` MINTS, and what that callback has come to while the
    /// handler waits on it ([`super::durable_callbacks`]).
    ///
    /// `document` is the JSON the runtime's own durable SDK states the call as. The one bound
    /// that is this seam's is the same one a checkpoint carries ([`MAX_CHECKPOINT_BYTES`]), so
    /// a handler cannot turn a callback into an unbounded write.
    #[must_use]
    pub fn callback(&self, document: &str) -> String {
        if document.len() > MAX_CHECKPOINT_BYTES {
            return ::serde_json::json!({
                "refused": format!(
                    "a durable execution's callback may carry at most {MAX_CHECKPOINT_BYTES} \
                     bytes"
                ),
            })
            .to_string();
        }
        super::durable_callbacks::answered_for_run_of_invocation(
            &self.state,
            &self.function,
            &self.execution,
            document,
            self.invocation.as_ref(),
        )
    }

    /// Answer ONE call the run made about the durable execution a CHAINED INVOCATION of it
    /// started: the status that execution is in and the error it ended with.
    ///
    /// A chained invocation of a durable function IS that execution, so what the invocation
    /// came to is what the execution came to — and that is the SERVICE's to say: it is read
    /// off the store here rather than asked of the API by the run, so the outcome of a
    /// chained invocation does not depend on what the invoking function is itself allowed to
    /// read. Resolving the handle also applies whatever the clock already made due, so an
    /// execution whose own `ExecutionTimeout` fell due is already `TIMED_OUT` when it is
    /// reported here.
    ///
    /// `execution_arn` is the handle `Invoke` answered the invocation with, and a handle this
    /// endpoint holds no execution under is answered with no status at all — never with one
    /// the store does not hold. The one bound that is this seam's is the same one a checkpoint
    /// carries ([`MAX_CHECKPOINT_BYTES`]).
    #[must_use]
    pub fn invoked(&self, execution_arn: &str) -> String {
        if execution_arn.len() > MAX_CHECKPOINT_BYTES {
            return EMPTY_DOCUMENT.to_string();
        }
        let now = execution_instant(SystemTime::now());
        let mut store = self.state.lock();
        let Some(invoked) = durable_execution_outcome(&mut store, execution_arn, now) else {
            return EMPTY_DOCUMENT.to_string();
        };
        let mut answered = ::serde_json::Map::new();
        answered.insert(STATUS_ANSWER.to_string(), invoked.status.as_str().into());
        // The error the OPERATION failed with: an invoked execution its own `ExecutionTimeout`
        // ended did not fail with an error of its own — what failed is the chained invocation
        // waiting on it, which is reported as the operation's own timeout
        // ([`chained_invoke_timed_out_error`]) — while an execution that failed or was stopped
        // failed with the error it ended with. It is spelled the way the error document of a
        // checkpoint spells one, so what the run reports back for the operation is the error
        // this service handed it.
        let failed_with = match invoked.status.as_str() {
            EXECUTION_STATUS_TIMED_OUT => {
                Some(chained_invoke_timed_out_error(invoked.timeout_seconds))
            }
            _ => invoked.error,
        };
        if let Some(error) = failed_with {
            answered.insert(ERROR_MEMBER.to_string(), error_document(&error));
        }
        ::serde_json::Value::Object(answered).to_string()
    }

    /// RESERVE the `DurableExecutionName` the chained invocation `document` names is to start
    /// its child execution under, and answer that name.
    ///
    /// `document` is the JSON the runtime's own durable SDK states the call as: the id of the
    /// chained-invoke operation and the function the invocation is about to invoke. A chained
    /// invocation of a DURABLE function is one execution of that function, and the model
    /// reports that execution's handle on the operation's own start event
    /// (`ChainedInvokeStartedDetails$DurableExecutionArn`) — but the handle does not exist
    /// until `Invoke` REGISTERS the execution, which is after the event was appended. So the
    /// name the registration will key it under is drawn here and reserved on the function the
    /// invocation addresses, and the registration itself names the child on this execution's
    /// event ([`name_chained_child`]).
    ///
    /// Nothing is reserved — and the answer names no name — for a target this endpoint cannot
    /// resolve, or one whose version is not configured for durable execution: such an
    /// invocation starts no execution, so there is no child to name. The one bound that is this
    /// seam's is the same one a checkpoint carries ([`MAX_CHECKPOINT_BYTES`]).
    #[must_use]
    pub fn chained_child(&self, document: &str) -> String {
        if document.len() > MAX_CHECKPOINT_BYTES {
            return EMPTY_DOCUMENT.to_string();
        }
        let Ok(asked) = ::serde_json::from_str::<::serde_json::Value>(document) else {
            return EMPTY_DOCUMENT.to_string();
        };
        let text = |name: &str| {
            asked
                .get(name)
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        };
        let (Some(operation_id), Some(function_name)) =
            (text(ID_MEMBER), text(FUNCTION_NAME_MEMBER))
        else {
            return EMPTY_DOCUMENT.to_string();
        };
        let now = execution_instant(SystemTime::now());
        let mut store = self.state.lock();
        // The target is resolved in the Region the INVOKING function lives in: a chained
        // invocation reaches the endpoint the run that took it was addressed at.
        let Some(region) = store
            .functions
            .get(&self.function)
            .map(|record| record.region.clone())
        else {
            return EMPTY_DOCUMENT.to_string();
        };
        let Ok((record, version)) = resolve_function(&mut store, &function_name, None, &region, now)
        else {
            return EMPTY_DOCUMENT.to_string();
        };
        // Only an invocation of a DURABLE function starts an execution of its own, so only
        // such a target has a child handle for the operation's event to name.
        if record
            .config_of(&version)
            .is_none_or(|config| config.durable_config.is_none())
        {
            return EMPTY_DOCUMENT.to_string();
        }
        // A reservation this function's own executions already answer was consumed by the
        // start that registered it, and one this same operation made before is the reservation
        // of an invocation that was refused: neither names a child this invocation is about to
        // start, so both are dropped rather than kept.
        let registered: Vec<String> = record
            .chained_invoke_origins
            .keys()
            .filter(|name| record.durable_executions.contains_key(*name))
            .cloned()
            .collect();
        for name in registered {
            record.chained_invoke_origins.remove(&name);
        }
        record.chained_invoke_origins.retain(|_, origin| {
            origin.function != self.function
                || origin.execution != self.execution
                || origin.operation_id != operation_id
        });
        if record.chained_invoke_origins.len() >= MAX_CHAINED_INVOKE_ORIGINS
            || record.durable_executions.len() >= MAX_DURABLE_EXECUTIONS
        {
            return EMPTY_DOCUMENT.to_string();
        }
        // The name is the one `Invoke` would have drawn for an invocation that named none
        // ([`mint_durable_execution_name`]), drawn here instead so the registration is the one
        // this reservation names: a name the function already answers for would address
        // another execution, so it is not reserved.
        let drawn = (0..NAME_DRAWS)
            .map(|_| mint_durable_execution_name())
            .find(|name| {
                !record.durable_executions.contains_key(name)
                    && !record.chained_invoke_origins.contains_key(name)
            });
        let Some(name) = drawn else {
            return EMPTY_DOCUMENT.to_string();
        };
        record.chained_invoke_origins.insert(
            name.clone(),
            ChainedInvokeOrigin {
                function: self.function.clone(),
                execution: self.execution.clone(),
                operation_id,
            },
        );
        let mut answered = ::serde_json::Map::new();
        answered.insert(DURABLE_EXECUTION_NAME_ANSWER.to_string(), name.into());
        ::serde_json::Value::Object(answered).to_string()
    }

    /// Whether the execution this journal writes to is PAUSED, as the document the runtime's
    /// own durable SDK reads.
    ///
    /// "While an execution is paused, Lambda doesn't invoke your function" and "if an
    /// invocation is in progress, the execution status changes to `PAUSING` until the
    /// invocation reaches its next checkpoint, and then changes to `PAUSED`"
    /// (`PauseDurableExecution`), so the run of a paused execution takes no further operation
    /// until the execution is running again: this is the reading it asks before each
    /// checkpoint it reports. Reading it is also what applies whatever the CLOCK already made
    /// due, so a pause that fell due holds the run from that instant and a resume that fell
    /// due lets it on from that one. An execution this store no longer holds pauses nothing.
    #[must_use]
    pub fn paused(&self) -> String {
        let now = execution_instant(SystemTime::now());
        let mut store = self.state.lock();
        let paused = store
            .functions
            .get_mut(&self.function)
            .and_then(|function| function.durable_executions.get_mut(&self.execution))
            .is_some_and(|execution| {
                execution.materialize(now);
                execution.is_paused()
            });
        ::serde_json::json!({ PAUSED_ANSWER: paused }).to_string()
    }

    /// Record the checkpoint `document` reports, as the history event it is.
    ///
    /// `document` is the JSON one `OperationUpdate` is reported as by the runtime's own
    /// durable SDK. A document this module cannot read as a checkpoint records nothing: the
    /// history holds what the run did, so a record it cannot place is not turned into an
    /// event.
    pub fn record(&self, document: &str) {
        if document.len() > MAX_CHECKPOINT_BYTES {
            return;
        }
        let Some(mut checkpoint) = Checkpoint::from_document(document) else {
            return;
        };
        let now = execution_instant(SystemTime::now());
        let mut store = self.state.lock();
        // A chained invocation of a DURABLE function is the execution it started, so what that
        // execution came to is read off the STORE — never off what the run reported — and is
        // what decides the event this checkpoint becomes
        // ([`Checkpoint::chained_invoke_outcome`]).
        if let Some(invoked) = checkpoint.durable_execution_arn.clone() {
            checkpoint.durable_execution_status =
                durable_execution_status(&mut store, &invoked, now);
        }
        let Some(execution) = store
            .functions
            .get_mut(&self.function)
            .and_then(|function| function.durable_executions.get_mut(&self.execution))
        else {
            return;
        };
        // An execution whose history is already closed takes no further event: whatever the
        // clock owed is applied first, so a run still reporting checkpoints past the
        // `ExecutionTimeout` that fell due does not append to an execution that had already
        // timed out.
        execution.materialize(now);
        append_checkpoint(execution, &checkpoint, now);
    }
}

/// The `ExecutionStatus` the store holds for the durable execution `execution_arn` names, and
/// `None` for a handle this endpoint holds no execution under.
///
/// Resolving the handle is also what brings that execution up to whatever the clock already
/// made due, so an execution whose own `ExecutionTimeout` fell due is already `TIMED_OUT` when
/// its status is read here. The Region is the handle's own, because a durable execution is a
/// resource of the Region its ARN names.
fn durable_execution_status(
    store: &mut ComAmazonawsLambdaAwsgirapiserviceState,
    execution_arn: &str,
    now: SystemTime,
) -> Option<String> {
    durable_execution_outcome(store, execution_arn, now).map(|invoked| invoked.status)
}

/// What the durable execution a chained invocation started has come to; see
/// [`durable_execution_status`].
struct InvokedExecution {
    /// The `ExecutionStatus` it is in.
    status: String,
    /// The error it ENDED with, where it ended with one.
    error: Option<ErrorObject>,
    /// The `ExecutionTimeout` it ran under, in whole seconds — the span a timeout of it is
    /// reported after.
    timeout_seconds: i32,
}

/// What the durable execution `execution_arn` names has come to, and `None` for a handle this
/// endpoint holds no execution under. See [`durable_execution_status`].
fn durable_execution_outcome(
    store: &mut ComAmazonawsLambdaAwsgirapiserviceState,
    execution_arn: &str,
    now: SystemTime,
) -> Option<InvokedExecution> {
    let region = ::service_common::arn::parse(execution_arn)?.region;
    let (record, name) = resolve_durable_execution(store, execution_arn, region, now).ok()?;
    record
        .durable_executions
        .get(&name)
        .map(|execution| InvokedExecution {
            status: execution.status.clone(),
            error: execution.error.clone(),
            timeout_seconds: execution.execution_timeout_seconds(),
        })
}

/// The `ErrorObject` a chained invocation whose invoked execution ran past its
/// `ExecutionTimeout` failed with: the error of the OPERATION that timed out, naming the
/// operation's own type and the span it waited out.
///
/// The invoked execution ended on ITS timeout carrying its own sentence
/// (`super::durable_pause`'s), which is what a read of that execution reports; what the
/// INVOKING execution records for the operation is this one, because the operation that timed
/// out is the chained invocation.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out`, where the
/// `ChainedInvokeTimedOut` event's error carries exactly this type and this sentence — fixed
/// text around the operation type the model names ([`CHAINED_INVOKE_TYPE`]) and the span the
/// invoked execution was bounded to.
fn chained_invoke_timed_out_error(seconds: i32) -> ErrorObject {
    ErrorObject {
        error_type: Some(CHAINED_INVOKE_TIMEOUT_ERROR_TYPE.to_string()),
        error_message: Some(format!(
            "{CHAINED_INVOKE_TYPE} timed out after {seconds} seconds."
        )),
        error_data: None,
        stack_trace: None,
    }
}

/// The `ErrorObject$ErrorType` of [`chained_invoke_timed_out_error`].
const CHAINED_INVOKE_TIMEOUT_ERROR_TYPE: &str = "ChainedInvoke.Timeout";

/// The member the answer of [`DurableStepJournal::invoked`] carries the invoked execution's
/// `ExecutionStatus` under, and the document that answer is for a handle this endpoint holds
/// no execution under: one carrying no status at all.
const STATUS_ANSWER: &str = "status";

/// The member the answer of [`DurableStepJournal::paused`] carries whether the execution the
/// run belongs to is paused under.
const PAUSED_ANSWER: &str = "paused";

/// Whether the document [`DurableStepJournal::paused`] built reports an execution that is
/// PAUSED: the one the run may not be let on from.
///
/// Read by the seam the run asks over ([`super::execution::python`]), which is what waits
/// between two readings while the execution is paused — the EXECUTION's own wait rather than
/// the invocation's, exactly as the wait between two readings of an open callback is
/// ([`super::durable_callbacks::answer_is_still_waiting`]). An answer that reports no execution
/// at all reports none paused.
#[must_use]
pub fn answer_is_paused(answered: &str) -> bool {
    ::serde_json::from_str::<::serde_json::Value>(answered)
        .ok()
        .as_ref()
        .and_then(|answer| answer.get(PAUSED_ANSWER))
        .and_then(::serde_json::Value::as_bool)
        == Some(true)
}
/// See [`STATUS_ANSWER`].
const EMPTY_DOCUMENT: &str = "{}";

/// The member the answer of [`DurableStepJournal::chained_child`] carries the
/// `DurableExecutionName` the chained invocation is to start its child under.
const DURABLE_EXECUTION_NAME_ANSWER: &str = "durableExecutionName";

/// How many chained invocations of other executions may be waiting to start an execution of
/// ONE function at a time ([`ChainedInvokeOrigin`]).
///
/// A reservation lives only for the span of the one `Invoke` call the invoking run is blocked
/// in, and is taken off the function by the start that consumes it, so what this bounds is
/// the reservations that were never consumed — one per chained invocation the service refused.
/// It is set at the number of executions one function may hold
/// ([`MAX_DURABLE_EXECUTIONS`]), because past that no start of this function registers
/// anything for a reservation to name.
pub const MAX_CHAINED_INVOKE_ORIGINS: usize = MAX_DURABLE_EXECUTIONS;

/// How many names [`DurableStepJournal::chained_child`] draws before giving up on finding one
/// the function does not already hold.
///
/// A minted name is a fresh UUID ([`mint_durable_execution_name`]), so one draw collides with
/// nothing in practice; this is what keeps the search BOUNDED rather than a loop that trusts
/// the randomness.
const NAME_DRAWS: usize = 8;

/// WHICH chained invocation of WHICH durable execution is about to start an execution of a
/// function: the reservation [`DurableStepJournal::chained_child`] makes and the start that
/// registers the child consumes ([`name_chained_child`]).
#[derive(Debug, Clone)]
pub struct ChainedInvokeOrigin {
    /// The function the INVOKING execution belongs to.
    pub function: String,
    /// The invoking execution's own name.
    pub execution: String,
    /// The id of the chained-invoke OPERATION, whose `ChainedInvokeStarted` event the child's
    /// handle is published onto.
    pub operation_id: String,
}

/// Name the durable execution `execution_arn` — registered as `execution_name` of `function` —
/// on the `ChainedInvokeStarted` event of the chained invocation that reserved it, and report
/// whether one was named.
///
/// `ChainedInvokeStartedDetails$DurableExecutionArn` is "the Amazon Resource Name (ARN) that
/// identifies the durable execution" the chained invocation started, so the event that STARTED
/// the operation is where the child is named — which is what lets a client reading the invoking
/// execution's history while the child still runs address that child. The handle does not
/// exist when the event is appended (the invocation has not been made yet), so it is published
/// here, from the registration that mints it and before the child's handler runs: nothing is
/// named until the child really exists, and an invocation that registered no execution names
/// nothing at all.
///
/// The reservation is CONSUMED, so one registration names one operation and a start no chained
/// invocation reserved names nothing.
pub fn name_chained_child(
    store: &mut ComAmazonawsLambdaAwsgirapiserviceState,
    function: &str,
    execution_name: &str,
    execution_arn: &str,
) -> bool {
    let Some(origin) = store
        .functions
        .get_mut(function)
        .and_then(|record| record.chained_invoke_origins.remove(execution_name))
    else {
        return false;
    };
    let Some(invoking) = store
        .functions
        .get_mut(&origin.function)
        .and_then(|record| record.durable_executions.get_mut(&origin.execution))
    else {
        return false;
    };
    // The LAST event of that operation that started it: an operation is checkpointed by its
    // own id, so the event carrying the started details under that id is the one this child
    // belongs to.
    let named = invoking.history.iter_mut().rev().find_map(|event| {
        if event.id.as_deref() != Some(origin.operation_id.as_str()) {
            return None;
        }
        event.chained_invoke_started_details.as_mut()
    });
    let Some(details) = named else {
        return false;
    };
    details.durable_execution_arn = Some(execution_arn.to_string());
    true
}

/// `error` as the error DOCUMENT a checkpoint carries one as — the spelling
/// [`checkpoint_error`] reads, so an error the run reports back for an operation is the one it
/// was handed. A member the error does not carry is left out rather than stated empty.
fn error_document(error: &ErrorObject) -> ::serde_json::Value {
    let mut document = ::serde_json::Map::new();
    for (name, held) in [
        (ERROR_TYPE_MEMBER, error.error_type.as_deref()),
        (ERROR_MESSAGE_MEMBER, error.error_message.as_deref()),
        (ERROR_DATA_MEMBER, error.error_data.as_deref()),
    ] {
        if let Some(held) = held {
            document.insert(name.to_string(), held.into());
        }
    }
    if let Some(frames) = error.stack_trace.as_ref() {
        document.insert(STACK_TRACE_MEMBER.to_string(), frames.as_slice().into());
    }
    ::serde_json::Value::Object(document)
}

/// The `ErrorObject` a FAILED or CANCELLED operation's checkpoint carried, read out of the
/// error document the runtime reports an exception as: its type, its message and the
/// handler's own stack.
fn checkpoint_error(error: Option<&::serde_json::Value>) -> Option<ErrorObject> {
    let error = error?;
    let member = |name: &str| {
        error
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .map(str::to_string)
    };
    Some(ErrorObject {
        error_message: member(ERROR_MESSAGE_MEMBER),
        error_type: member(ERROR_TYPE_MEMBER),
        error_data: member(ERROR_DATA_MEMBER),
        stack_trace: error
            .get(STACK_TRACE_MEMBER)
            .and_then(::serde_json::Value::as_array)
            .map(|frames| {
                frames
                    .iter()
                    .filter_map(::serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            }),
    })
}

/// `error` with the text it carries held to what one operation's ERROR may carry
/// ([`MAX_ERROR_BYTES`]), and whether that ceiling cut any of it — which is what the event
/// reports as `Truncated`.
///
/// The ceiling is on the error's fields TOGETHER, as the member's own documentation states it,
/// so the budget is spent across the members in turn and a member the budget no longer covers
/// is cut rather than kept whole.
fn clipped_error(error: Option<ErrorObject>) -> (Option<ErrorObject>, bool) {
    let Some(error) = error else {
        return (None, false);
    };
    let mut truncated = false;
    let mut left = MAX_ERROR_BYTES;
    let mut hold = |held: Option<String>| {
        let (kept, cut) = clipped(held?, left);
        left -= kept.len();
        truncated |= cut;
        Some(kept)
    };
    let error_message = hold(error.error_message);
    let error_type = hold(error.error_type);
    let error_data = hold(error.error_data);
    let stack_trace = error.stack_trace.map(|frames| {
        frames
            .into_iter()
            .map(|frame| {
                let (kept, cut) = clipped(frame, left);
                left -= kept.len();
                truncated |= cut;
                kept
            })
            .collect()
    });
    (
        Some(ErrorObject {
            error_message,
            error_type,
            error_data,
            stack_trace,
        }),
        truncated,
    )
}
