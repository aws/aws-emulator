// SPDX-License-Identifier: CC0-1.0

//! What STARTING a durable execution takes, and what became of the start: the name a start
//! that named none is given, the outcome its run settles the execution on, what else the
//! starting invocation contributes, and the four answers a start can come to.
//!
//! Split out of [`super`] so the one concern lives in one file; every name it defines is
//! re-exported by the module root, so a handler still reaches it as `crate::state::…`.

use super::*;

/// A fresh durable execution NAME, for a start that named none.
///
/// `Invoke$DurableExecutionName` is optional and documents the default: "If not
/// specified, Lambda generates a unique identifier automatically." The generated name is
/// a fresh UUID's hexadecimal, which is unique and satisfies that member's own
/// `@length(1, 64)` and `^[a-zA-Z0-9-_]+$`.
#[must_use]
pub fn mint_durable_execution_name() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

/// What the RUN of a durable execution's function came to, which is what the execution is
/// settled on ([`DurableExecutionRecord::settle`]).
#[derive(Debug, Clone)]
pub enum DurableOutcome {
    /// The handler returned; the JSON result it produced, when it produced text at all.
    Succeeded(Option<String>),
    /// The run did not produce a result: the error it ended on.
    Failed(ErrorObject),
    /// The run was ended by a bound of TIME rather than by the handler
    /// ([`execution::Stop::out_of_time`]): the error that stop was reported as.
    ///
    /// It is held apart from [`DurableOutcome::Failed`] because the span one invocation of
    /// the function was given is not the span its EXECUTION has: `ExecutionTimeout` "applies
    /// to the entire durable execution, not individual function invocations", so an execution
    /// that still owes that timeout is ended by it — as the `TIMED_OUT` the clock makes due
    /// ([`DurableExecutionRecord::materialize`]) — and not by one run of its handler running
    /// out of time.
    OutOfTime(ErrorObject),
}

/// What the INVOCATION that starts a durable execution contributes to it, beside the name, the
/// version and the payload: the facts about the call that are kept on the execution it starts.
///
/// Held as one value rather than as a run of parameters because both are properties of the
/// invocation, decided before the execution exists and never changed afterwards.
#[derive(Debug, Clone, Default)]
pub struct DurableExecutionStartContext<'a> {
    /// The `TenantId` the invocation named, and `None` for one that named no tenant: the
    /// execution keeps the tenant whose work it is, and a durable execution NAME is not scoped
    /// by it ([`FunctionRecord::start_durable_execution_for_tenant`]).
    pub tenant_id: Option<&'a str>,
    /// The X-Ray tracing header the invocation runs under, which the execution keeps and
    /// `GetDurableExecution$TraceHeader` reports
    /// ([`DurableExecutionRecord::trace_header`]).
    pub trace_header: Option<&'a str>,
    /// Whether the invocation WAITS for the outcome of the execution it names, which only the
    /// synchronous invocation type does (`InvocationType` `RequestResponse`: "keep the
    /// connection open until the function returns a response", against `Event`, whose "API
    /// response only includes a status code").
    ///
    /// It is what decides whether the PAYLOAD a start carrying a name the function already
    /// holds is weighed against the held execution's input
    /// ([`FunctionRecord::start_durable_execution_for_tenant`]): a caller that waits for an
    /// outcome cannot be answered the outcome of other work, while a caller that is told only
    /// that its request was accepted is de-duplicated onto the execution the name addresses.
    pub awaits_the_outcome: bool,
}

/// What became of a [`FunctionRecord::start_durable_execution`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DurableExecutionStart {
    /// A new execution was stored; the ARN it is addressed by.
    Started(String),
    /// The function already held an execution of that name carrying the same payload, so
    /// nothing was stored and that execution answers the start: "Lambda returns the
    /// existing execution instead of creating a duplicate."
    AlreadyStarted(String),
    /// The function already held an execution of that name carrying a DIFFERENT payload,
    /// which is the state the modelled `DurableExecutionAlreadyStartedException`
    /// describes. Nothing was stored.
    ///
    /// The ARN is the EXISTING execution's, which the refusal names so the caller can reach the
    /// execution already running under the name it asked for — whoever started it, because the
    /// name is the FUNCTION's ([`FunctionRecord::start_durable_execution_for_tenant`]).
    NameAlreadyStarted(String),
    /// The function already holds [`MAX_DURABLE_EXECUTIONS`], so the start was refused
    /// and nothing was stored.
    LimitExceeded,
}
